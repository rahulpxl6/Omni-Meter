//! Notification-area icon & Windows Toast notifications (`AppUserModelId = OmniMeter.Desktop.1`).

use super::{WM_APP_ALERT_CLICK, WM_APP_TRAY};
use omnimeter_core::config::{data_dir, TrayIconMode};
use omnimeter_core::pill_layout::{BRAND_BG_RGB, BRAND_BORDER_RGB, BRAND_CORAL_RGB};
use omnimeter_core::sys::APP_USER_MODEL_ID;
use omnimeter_ipc::{set_wide, shm::StudioPage};
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::core::{IInspectable, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPV5HEADER, BI_BITFIELDS,
    DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO,
    NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICONDATAW, NOTIFYICONDATAW_0, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, PostMessageW, HICON, ICONINFO, SM_CXSMICON,
};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastStyle {
    Telemetry,
    Warning,
    Wellbeing,
}

impl ToastStyle {
    const fn index(self) -> usize {
        match self {
            Self::Telemetry => 0,
            Self::Warning => 1,
            Self::Wellbeing => 2,
        }
    }
}

pub type AlertTarget = (StudioPage, Option<&'static str>);

pub fn decode_alert_target(page: WPARAM, section: LPARAM) -> Option<AlertTarget> {
    let page = match page.0 {
        1 => StudioPage::Overview,
        2 => StudioPage::Activity,
        3 => StudioPage::History,
        4 => StudioPage::Diagnostics,
        5 => StudioPage::Designer,
        6 => StudioPage::Settings,
        7 => StudioPage::Hardware,
        8 => StudioPage::ScreenTime,
        _ => return None,
    };
    let section = match section.0 {
        1 => Some("quotas"),
        2 => Some("monitoring"),
        _ => None,
    };
    Some((page, section))
}

#[derive(Clone, Copy, Debug)]
pub struct TrayIconInput {
    pub mode: TrayIconMode,
    pub dark_taskbar: bool,
    pub cpu_pct: f32,
    pub down_bps: f64,
    pub up_bps: f64,
    pub warn_cpu_pct: f32,
    pub hot_cpu_pct: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TrayVisualKey {
    kind: u8,
    primary: u8,
    secondary: u8,
    dark_taskbar: bool,
    size: u16,
}

/// Logarithmic bar quantization (0 = idle, 1..=12 = ~1 KB/s .. 100+ MB/s) so idle noise never churns GDI handles.
pub(crate) fn net_bar_level(bps: f64) -> u8 {
    if !bps.is_finite() || bps < 512.0 {
        0
    } else {
        let logv = (bps / 1024.0).max(1.0).log10();
        ((logv / 5.2 * 11.0).round() as u8 + 1).clamp(1, 12)
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn tray_visual_key(input: TrayIconInput) -> Option<TrayVisualKey> {
    tray_visual_key_sized(input, 16)
}

pub(crate) fn tray_visual_key_sized(input: TrayIconInput, size: u16) -> Option<TrayVisualKey> {
    match input.mode {
        TrayIconMode::Static => None,
        TrayIconMode::CpuLoad => {
            let pct = if input.cpu_pct.is_finite() {
                input.cpu_pct.clamp(0.0, 100.0)
            } else {
                0.0
            };
            let q = (pct / 5.0).round() as u8;
            let tier = if pct >= input.hot_cpu_pct {
                2
            } else if pct >= input.warn_cpu_pct {
                1
            } else {
                0
            };
            Some(TrayVisualKey {
                kind: 1,
                primary: q.min(20),
                secondary: tier,
                dark_taskbar: input.dark_taskbar,
                size,
            })
        }
        TrayIconMode::NetBandwidth => Some(TrayVisualKey {
            kind: 2,
            primary: net_bar_level(input.down_bps),
            secondary: net_bar_level(input.up_bps),
            dark_taskbar: input.dark_taskbar,
            size,
        }),
    }
}

struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0 .0));
            }
        }
    }
}

pub struct Tray {
    hwnd: HWND,
    default_icon: HICON,
    dynamic_icon: Option<HICON>,
    visual_key: Option<TrayVisualKey>,
    added: bool,
    tip: String,
    balloon_target: Option<AlertTarget>,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Self {
        let default_icon = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            #[allow(clippy::manual_dangling_ptr)]
            LoadIconMetric(hinst, PCWSTR(1 as *const u16), LIM_SMALL).unwrap_or_default()
        };
        Self {
            hwnd,
            default_icon,
            dynamic_icon: None,
            visual_key: None,
            added: false,
            tip: "OmniMeter".into(),
            balloon_target: None,
        }
    }

    pub fn refresh_dpi(&mut self) {
        let next_default = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            #[allow(clippy::manual_dangling_ptr)]
            LoadIconMetric(hinst, PCWSTR(1 as *const u16), LIM_SMALL).unwrap_or_default()
        };
        if !next_default.is_invalid() {
            let old = std::mem::replace(&mut self.default_icon, next_default);
            if !old.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
        }
        self.visual_key = None;
        if self.added && self.dynamic_icon.is_none() {
            let mut nid = self.data();
            nid.uFlags = NIF_ICON;
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
    }

    fn active_icon(&self) -> HICON {
        self.dynamic_icon.unwrap_or(self.default_icon)
    }

    pub fn update_live_icon(&mut self, input: TrayIconInput) {
        if !self.added {
            self.visual_key = None;
            return;
        }
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as usize;
        let next_key = tray_visual_key_sized(input, size as u16);
        if self.visual_key == next_key {
            return;
        }
        let old_dyn = match next_key {
            None => {
                self.visual_key = None;
                self.dynamic_icon.take()
            }
            Some(k) => {
                let bgra = render_dynamic_tray_bgra(size, k);
                let Some(next_icon) = build_dynamic_tray_hicon(size, &bgra) else {
                    return;
                };
                self.visual_key = Some(k);
                self.dynamic_icon.replace(next_icon)
            }
        };
        if self.added {
            let mut nid = self.data();
            nid.uFlags = NIF_ICON;
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
        if let Some(old) = old_dyn {
            if !old.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
        }
    }

    pub fn update_tooltip(&mut self, next: &str) {
        if self.tip == next {
            return;
        }
        self.tip = next.to_string();
        if !self.added {
            return;
        }
        let mut nid = self.data();
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        set_wide(&mut nid.szTip, &self.tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn notify_card(
        &mut self,
        title: &str,
        line1: &str,
        line2: &str,
        attribution: &str,
        action_label: &str,
        (style, target): (ToastStyle, AlertTarget),
    ) {
        if send_winrt_toast(
            self.hwnd.0 as isize,
            title,
            line1,
            line2,
            attribution,
            action_label,
            (style, target),
        )
        .is_ok()
        {
            return;
        }
        let combined = if line2.is_empty() {
            line1.to_string()
        } else {
            format!("{line1}\n{line2}")
        };
        let warning = style == ToastStyle::Warning;
        if !self.added {
            return;
        }
        let mut nid = self.data();
        nid.uFlags |= NIF_INFO;
        set_wide(&mut nid.szInfoTitle, title);
        set_wide(&mut nid.szInfo, &combined);
        nid.dwInfoFlags =
            (if warning { NIIF_WARNING } else { NIIF_INFO }) | NIIF_RESPECT_QUIET_TIME;
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool() {
            self.balloon_target = Some(target);
        }
    }

    pub fn take_balloon_target(&mut self) -> Option<AlertTarget> {
        self.balloon_target.take()
    }

    pub fn tidy(&mut self, wanted: bool) {
        // Recover if an earlier NIM_ADD raced Explorer's TaskbarCreated startup.
        if wanted && !self.added {
            self.set_visible(true);
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: self.active_icon(),
            Anonymous: NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };
        set_wide(&mut nid.szTip, &self.tip);
        nid
    }

    pub fn set_visible(&mut self, visible: bool) {
        unsafe {
            if visible && !self.added {
                let nid = self.data();
                if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                    let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                    self.added = true;
                }
            } else if !visible && self.added {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
                self.added = false;
            }
        }
    }

    pub fn recreate(&mut self, visible: bool) {
        self.added = false;
        self.set_visible(visible);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.set_visible(false);
        if let Some(dyn_icon) = self.dynamic_icon.take() {
            if !dyn_icon.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(dyn_icon);
                }
            }
        }
        if !self.default_icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.default_icon);
            }
        }
    }
}

/// Renders a premultiplied-BGRA tray meter badge (`size * size * 4` bytes).
pub(crate) fn render_dynamic_tray_bgra(size: usize, key: TrayVisualKey) -> Vec<u8> {
    let sz = size.max(16);
    let mut out = vec![0u8; sz * sz * 4];
    let s = sz as f32;
    let margin = (s * 0.06).max(1.0);
    let half = s * 0.5 - margin;
    let radius = (s * 0.22).max(3.0);

    let (plate_rgb, border_rgb): ((u8, u8, u8), (u8, u8, u8)) = if key.dark_taskbar {
        ((20, 23, 30), (68, 76, 94))
    } else {
        ((30, 34, 44), (86, 96, 118))
    };

    let pad_x = (s * 0.20).round();
    let pad_top = (s * 0.22).round();
    let pad_bot = (s * 0.20).round();
    let track_top = pad_top;
    let track_bot = s - pad_bot;
    let track_h = (track_bot - track_top).max(4.0);

    for py in 0..sz {
        for px_i in 0..sz {
            let x = px_i as f32 + 0.5;
            let y = py as f32 + 0.5;
            let dx = (x - s * 0.5).abs() - (half - radius);
            let dy = (y - s * 0.5).abs() - (half - radius);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let plate_cov = (0.5 - dist).clamp(0.0, 1.0);
            if plate_cov <= 0.001 {
                continue;
            }

            let is_border = dist > -1.15;
            let mut r = if is_border { border_rgb.0 } else { plate_rgb.0 } as f32;
            let mut g = if is_border { border_rgb.1 } else { plate_rgb.1 } as f32;
            let mut b = if is_border { border_rgb.2 } else { plate_rgb.2 } as f32;

            if !is_border && y >= track_top && y <= track_bot {
                match key.kind {
                    1 => {
                        let bar_l = pad_x;
                        let bar_r = s - pad_x;
                        if x >= bar_l && x <= bar_r {
                            let frac = (key.primary as f32 / 20.0).clamp(0.0, 1.0);
                            let active_h = if key.primary == 0 {
                                0.0
                            } else {
                                (track_h * frac).max(2.0)
                            };
                            let fill_y = track_bot - active_h;
                            // Subtle groove every 25% so small icons read like a precision meter.
                            let rel = ((track_bot - y) / track_h).clamp(0.0, 1.0);
                            let is_tick = ((rel * 4.0).fract() < 0.08) && rel > 0.05 && rel < 0.96;
                            if y >= fill_y && !is_tick {
                                let (fr, fg, fb) = match key.secondary {
                                    2 => (244.0, 63.0, 94.0),  // Coral-red hot
                                    1 => (245.0, 158.0, 11.0), // Amber warning
                                    _ => (52.0, 211.0, 153.0), // Emerald normal
                                };
                                (r, g, b) = (fr, fg, fb);
                            } else {
                                (r, g, b) = (40.0, 46.0, 58.0);
                            }
                        }
                    }
                    _ => {
                        let mid = s * 0.5;
                        let gap = (s * 0.08).max(1.0);
                        let in_dl = x >= pad_x && x <= mid - gap * 0.5;
                        let in_ul = x >= mid + gap * 0.5 && x <= s - pad_x;
                        if in_dl || in_ul {
                            let lvl = if in_dl { key.primary } else { key.secondary };
                            let frac = (lvl as f32 / 12.0).clamp(0.0, 1.0);
                            let active_h = if lvl == 0 {
                                1.5
                            } else {
                                (track_h * frac).max(2.0)
                            };
                            let fill_y = track_bot - active_h;
                            if y >= fill_y {
                                let (fr, fg, fb) = if lvl == 0 {
                                    (74.0, 84.0, 102.0)
                                } else if in_dl {
                                    (251.0, 113.0, 133.0) // Coral Download
                                } else {
                                    (56.0, 189.0, 248.0) // Steel-Sky Upload
                                };
                                r = fr;
                                g = fg;
                                b = fb;
                            } else {
                                r = 40.0;
                                g = 46.0;
                                b = 58.0;
                            }
                        }
                    }
                }
            }

            let a = (plate_cov * 255.0).round().clamp(0.0, 255.0);
            let af = a / 255.0;
            let idx = (py * sz + px_i) * 4;
            out[idx] = (b * af).round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = (g * af).round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = (r * af).round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = a as u8;
        }
    }
    out
}

fn build_dynamic_tray_hicon(size: usize, bgra: &[u8]) -> Option<HICON> {
    if bgra.len() != size * size * 4 {
        return None;
    }
    let sz = i32::try_from(size).ok()?;
    let hdr = BITMAPV5HEADER {
        bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: sz,
        bV5Height: -sz, // top-down DIB
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };
    let mut bits_ptr = std::ptr::null_mut();
    let color_bmp = unsafe {
        CreateDIBSection(
            None,
            &hdr as *const BITMAPV5HEADER as *const BITMAPINFO,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
        .ok()?
    };
    let _color_guard = OwnedBitmap(color_bmp);
    if bits_ptr.is_null() {
        return None;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits_ptr as *mut u8, bgra.len());
    }
    let stride_bytes = size.div_ceil(16) * 2;
    let mask_bytes = vec![0u8; stride_bytes * size];
    let mask_bmp = unsafe { CreateBitmap(sz, sz, 1, 1, Some(mask_bytes.as_ptr() as *const _)) };
    if mask_bmp.is_invalid() {
        return None;
    }
    let _mask_guard = OwnedBitmap(mask_bmp);
    let ii = ICONINFO {
        fIcon: TRUE,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    unsafe { CreateIconIndirect(&ii).ok() }.filter(|h| !h.is_invalid())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let mut crc_buf = Vec::with_capacity(4 + payload.len());
    crc_buf.extend_from_slice(tag);
    crc_buf.extend_from_slice(payload);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
}

fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    let stride = w as usize * 4;
    for y in 0..h as usize {
        raw.push(0); // PNG filter None
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    // Uncompressed DEFLATE inside zlib wrapper (valid RFC 1950 / 1951).
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut off = 0usize;
    while off < raw.len() {
        let len = (raw.len() - off).min(65535);
        let final_blk = if off + len >= raw.len() { 1u8 } else { 0u8 };
        zlib.push(final_blk);
        zlib.extend_from_slice(&(len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[off..off + len]);
        off += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

static TOAST_LOGO_URIS: [OnceLock<Option<String>>; 3] = [const { OnceLock::new() }; 3];

pub(crate) fn prewarm_toast_logos() {
    for style in [
        ToastStyle::Telemetry,
        ToastStyle::Warning,
        ToastStyle::Wellbeing,
    ] {
        let _ = ensure_toast_logo_uri(style);
    }
}

fn ensure_toast_logo_uri(style: ToastStyle) -> Option<String> {
    TOAST_LOGO_URIS[style.index()]
        .get_or_init(|| build_toast_logo_uri(style))
        .clone()
}

fn build_toast_logo_uri(style: ToastStyle) -> Option<String> {
    let (file_name, accent) = match style {
        ToastStyle::Warning => ("toast-warn-v3.png", [245u8, 168, 54]),
        ToastStyle::Wellbeing => ("toast-wellbeing-v3.png", [96u8, 196, 168]),
        ToastStyle::Telemetry => ("toast-badge-v3.png", BRAND_CORAL_RGB),
    };
    let path: PathBuf = data_dir().join(file_name);
    if !path.exists() {
        let sz = 128u32;
        let mut buf = vec![0u8; (sz * sz * 4) as usize];
        let c = sz as f32 * 0.5;
        let outer_r = c - 3.0;
        let rim_inner = outer_r - 3.5;
        let ring_r = 34.0f32;
        let ring_half_w = 5.0f32;
        // Screen-space (+y down): 270 deg gauge sweep from bottom-left (+135 deg = 3*FRAC_PI_4)
        // clockwise through top (-90 deg) to bottom-right (+45 deg = FRAC_PI_4).
        let start_ang = 3.0 * std::f32::consts::FRAC_PI_4;
        let end_ang = std::f32::consts::FRAC_PI_4;
        let active_end_ang = -0.35_f32; // ~75% clockwise progress
        let needle_ang = -0.58_f32;
        let track_rgb = [54u8, 56, 70];
        let rim_rgb = [
            ((u16::from(BRAND_BORDER_RGB[0]) * 3 + u16::from(accent[0])) / 4) as u8,
            ((u16::from(BRAND_BORDER_RGB[1]) * 3 + u16::from(accent[1])) / 4) as u8,
            ((u16::from(BRAND_BORDER_RGB[2]) * 3 + u16::from(accent[2])) / 4) as u8,
        ];
        let start_cap = (ring_r * start_ang.cos(), ring_r * start_ang.sin());
        let end_cap = (ring_r * end_ang.cos(), ring_r * end_ang.sin());
        let active_cap = (ring_r * active_end_ang.cos(), ring_r * active_end_ang.sin());
        let needle_tip = (24.0 * needle_ang.cos(), 24.0 * needle_ang.sin());

        for y in 0..sz {
            for x in 0..sz {
                let mut r_acc = 0.0f32;
                let mut g_acc = 0.0f32;
                let mut b_acc = 0.0f32;
                let mut a_acc = 0.0f32;
                // 2x2 subpixel supersampling for crisp anti-aliased curves & needle.
                for sy in 0..2 {
                    for sx in 0..2 {
                        let px = x as f32 + 0.25 + 0.5 * sx as f32;
                        let py = y as f32 + 0.25 + 0.5 * sy as f32;
                        let dx = px - c;
                        let dy = py - c;
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist > outer_r + 0.5 {
                            continue;
                        }
                        let alpha = ((outer_r + 0.5 - dist).clamp(0.0, 1.0)) * 255.0;
                        let radial_t = (1.0 - (dist / outer_r)).clamp(0.0, 1.0);
                        let mut rgb = [
                            (BRAND_BG_RGB[0] as f32 + radial_t * 10.0) as u8,
                            (BRAND_BG_RGB[1] as f32 + radial_t * 10.0) as u8,
                            (BRAND_BG_RGB[2] as f32 + radial_t * 14.0) as u8,
                        ];
                        if dist >= rim_inner {
                            rgb = rim_rgb;
                        }
                        let ang = dy.atan2(dx);
                        let in_gauge_span = !(ang > end_ang && ang < start_ang);
                        let cap_start_d =
                            ((dx - start_cap.0).powi(2) + (dy - start_cap.1).powi(2)).sqrt();
                        let cap_end_d =
                            ((dx - end_cap.0).powi(2) + (dy - end_cap.1).powi(2)).sqrt();
                        let cap_active_d =
                            ((dx - active_cap.0).powi(2) + (dy - active_cap.1).powi(2)).sqrt();
                        let in_ring_band = (dist - ring_r).abs() <= ring_half_w;
                        let in_track = (in_ring_band && in_gauge_span)
                            || cap_start_d <= ring_half_w
                            || cap_end_d <= ring_half_w;
                        let in_active_span = ang >= start_ang || ang <= active_end_ang;
                        let in_active = (in_ring_band && in_active_span)
                            || cap_start_d <= ring_half_w
                            || cap_active_d <= ring_half_w;
                        let needle_d =
                            dist_to_segment(dx, dy, 0.0, 0.0, needle_tip.0, needle_tip.1);
                        let hub_d = dist;

                        if in_track {
                            rgb = track_rgb;
                        }
                        if in_active {
                            rgb = accent;
                        }
                        if needle_d <= 3.6 {
                            rgb = [248, 248, 252];
                        }
                        if (5.5..=8.5).contains(&hub_d) {
                            rgb = BRAND_BG_RGB;
                        }
                        if hub_d < 5.5 {
                            rgb = accent;
                        }

                        r_acc += rgb[0] as f32 * (alpha / 255.0);
                        g_acc += rgb[1] as f32 * (alpha / 255.0);
                        b_acc += rgb[2] as f32 * (alpha / 255.0);
                        a_acc += alpha;
                    }
                }
                let a = (a_acc * 0.25).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let a_norm = (a_acc * 0.25) / 255.0;
                    let i = ((y * sz + x) * 4) as usize;
                    buf[i] = (r_acc * 0.25 / a_norm).round().clamp(0.0, 255.0) as u8;
                    buf[i + 1] = (g_acc * 0.25 / a_norm).round().clamp(0.0, 255.0) as u8;
                    buf[i + 2] = (b_acc * 0.25 / a_norm).round().clamp(0.0, 255.0) as u8;
                    buf[i + 3] = a;
                }
            }
        }
        let png = encode_rgba_png(sz, sz, &buf);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(&path, png);
    }
    let norm = path.to_string_lossy().replace('\\', "/");
    Some(format!("file:///{norm}"))
}

fn send_winrt_toast(
    hwnd_raw: isize,
    title: &str,
    line1: &str,
    line2: &str,
    attribution: &str,
    action_label: &str,
    (style, (page, section)): (ToastStyle, AlertTarget),
) -> windows::core::Result<()> {
    let logo = ensure_toast_logo_uri(style)
        .map(|u| {
            format!(
                "<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>",
                xml_escape(&u)
            )
        })
        .unwrap_or_default();
    let line2_xml = if line2.trim().is_empty() {
        String::new()
    } else {
        format!("<text>{}</text>", xml_escape(line2))
    };
    let actions_xml = if action_label.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<actions><action content=\"{}\" arguments=\"open\"/></actions>",
            xml_escape(action_label)
        )
    };
    let xml_str = format!(
        "<toast duration=\"short\" launch=\"alert\"><visual><binding template=\"ToastGeneric\">{logo}<text hint-maxLines=\"1\">{}</text><text>{}</text>{line2_xml}<text placement=\"attribution\">{}</text></binding></visual>{actions_xml}</toast>",
        xml_escape(title),
        xml_escape(line1),
        xml_escape(attribution),
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml_str))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    if hwnd_raw != 0 {
        let section_code = match section {
            Some("quotas") => 1,
            Some("monitoring") => 2,
            _ => 0,
        };
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, _| {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_ALERT_CLICK,
                        WPARAM(page as usize),
                        LPARAM(section_code),
                    );
                }
                Ok(())
            },
        ))?;
    }
    let notifier =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))?;
    notifier.Show(&toast)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_png_signature_and_chunks() {
        let px = [255u8; 16 * 16 * 4];
        let png = encode_rgba_png(16, 16, &px);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.windows(4).any(|w| w == b"IHDR"));
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn dynamic_tray_visual_keys_and_bgra_renders() {
        let static_in = TrayIconInput {
            mode: TrayIconMode::Static,
            dark_taskbar: true,
            cpu_pct: 55.0,
            down_bps: 1_000_000.0,
            up_bps: 250_000.0,
            warn_cpu_pct: 80.0,
            hot_cpu_pct: 92.0,
        };
        assert_eq!(tray_visual_key(static_in), None);

        let cpu_low = tray_visual_key(TrayIconInput {
            mode: TrayIconMode::CpuLoad,
            cpu_pct: 20.0,
            ..static_in
        })
        .unwrap();
        let cpu_hot = tray_visual_key(TrayIconInput {
            mode: TrayIconMode::CpuLoad,
            cpu_pct: 96.0,
            ..static_in
        })
        .unwrap();
        assert_ne!(cpu_low, cpu_hot);
        assert_eq!(cpu_low.secondary, 0);
        assert_eq!(cpu_hot.secondary, 2);

        let px_cpu = render_dynamic_tray_bgra(24, cpu_hot);
        assert_eq!(px_cpu.len(), 24 * 24 * 4);
        assert!(px_cpu.as_chunks::<4>().0.iter().any(|c| c[3] == 255));
        assert!(px_cpu.as_chunks::<4>().0.iter().any(|c| c[3] == 0));

        assert_eq!(net_bar_level(100.0), 0);
        assert!(net_bar_level(10_000_000.0) > net_bar_level(10_000.0));
        let net_k = tray_visual_key(TrayIconInput {
            mode: TrayIconMode::NetBandwidth,
            ..static_in
        })
        .unwrap();
        let net_k_hi_dpi = tray_visual_key_sized(
            TrayIconInput {
                mode: TrayIconMode::NetBandwidth,
                ..static_in
            },
            32,
        )
        .unwrap();
        assert_ne!(net_k, net_k_hi_dpi);
        let px_net = render_dynamic_tray_bgra(24, net_k);
        assert_eq!(px_net.len(), 24 * 24 * 4);
        let hicon = build_dynamic_tray_hicon(24, &px_net).expect("dynamic HICON should construct");
        unsafe {
            let _ = DestroyIcon(hicon);
        }
    }
}
