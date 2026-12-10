//! Notification-area icon & Windows Toast notifications (`AppUserModelId = OmniMeter.Desktop.1`).

use super::{WM_APP_ALERT_CLICK, WM_APP_TRAY};
use omnimeter_core::config::data_dir;
use omnimeter_core::pill_layout::{BRAND_BG_RGB, BRAND_BORDER_RGB};
use omnimeter_core::sys::APP_USER_MODEL_ID;
use omnimeter_ipc::{set_wide, shm::StudioPage};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{HSTRING, IInspectable, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO,
    NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICONDATAW, NOTIFYICONDATAW_0, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PostMessageW, HICON};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastStyle {
    Telemetry,
    Warning,
    Wellbeing,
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

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    added: bool,
    temporary_until: Option<Instant>,
    tip: String,
    balloon_target: Option<AlertTarget>,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Self {
        let icon = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            #[allow(clippy::manual_dangling_ptr)]
            LoadIconMetric(hinst, PCWSTR(1 as *const u16), LIM_SMALL).unwrap_or_default()
        };
        Self {
            hwnd,
            icon,
            added: false,
            temporary_until: None,
            tip: "OmniMeter".into(),
            balloon_target: None,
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
            self.set_visible(true);
            self.temporary_until = Some(Instant::now() + Duration::from_secs(30));
        }
        let mut nid = self.data();
        nid.uFlags |= NIF_INFO;
        set_wide(&mut nid.szInfoTitle, title);
        set_wide(&mut nid.szInfo, &combined);
        nid.dwInfoFlags = (if warning { NIIF_WARNING } else { NIIF_INFO }) | NIIF_RESPECT_QUIET_TIME;
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool() {
            self.balloon_target = Some(target);
        }
    }

    pub fn take_balloon_target(&mut self) -> Option<AlertTarget> {
        self.balloon_target.take()
    }

    pub fn tidy(&mut self, wanted: bool) {
        if let Some(until) = self.temporary_until {
            if wanted {
                self.temporary_until = None;
            } else if Instant::now() >= until {
                self.temporary_until = None;
                self.set_visible(false);
            }
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: self.icon,
            Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 },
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
        if !self.icon.is_invalid() {
            unsafe { let _ = DestroyIcon(self.icon); }
        }
    }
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
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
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

fn ensure_toast_logo_uri(style: ToastStyle) -> Option<String> {
    let (file_name, start_rgb, mid_rgb, accent) = match style {
        ToastStyle::Warning => ("toast-warn-v4.png", [251u8, 191, 36], [245u8, 158, 11], [249u8, 115, 22]),
        ToastStyle::Wellbeing => ("toast-wellbeing-v4.png", [56u8, 189, 248], [45u8, 212, 191], [52u8, 211, 153]),
        ToastStyle::Telemetry => ("toast-badge-v4.png", [56u8, 189, 248], [139u8, 92, 246], [255u8, 71, 105]),
    };
    let path: PathBuf = data_dir().join(file_name);
    if !path.exists() {
        let sz = 128u32;
        let mut buf = vec![0u8; (sz * sz * 4) as usize];
        let c = sz as f32 * 0.5;
        let outer_r = c - 3.0;
        let rim_inner = outer_r - 2.5;
        let ring_r = 35.0f32;
        let ring_half_w = 5.8f32;
        let start_ang = 140.0_f32.to_radians();
        let end_ang = 40.0_f32.to_radians();
        let active_end_ang = (-16.0_f32).to_radians();
        let needle_ang = (-30.0_f32).to_radians();
        let track_rgb = [38u8, 46, 68];
        let lerp_u8 = |a: u8, b: u8, t: f32| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t.clamp(0.0, 1.0)).round() as u8
        };
        let rim_rgb = [
            ((u16::from(BRAND_BORDER_RGB[0]) * 3 + u16::from(accent[0])) / 4) as u8,
            ((u16::from(BRAND_BORDER_RGB[1]) * 3 + u16::from(accent[1])) / 4) as u8,
            ((u16::from(BRAND_BORDER_RGB[2]) * 3 + u16::from(accent[2])) / 4) as u8,
        ];
        let start_cap = (ring_r * start_ang.cos(), ring_r * start_ang.sin());
        let end_cap = (ring_r * end_ang.cos(), ring_r * end_ang.sin());
        let active_cap = (ring_r * active_end_ang.cos(), ring_r * active_end_ang.sin());
        let needle_tip = (27.5 * needle_ang.cos(), 27.5 * needle_ang.sin());
        let span_rad = (344.0_f32 - 140.0_f32).to_radians();

        for y in 0..sz {
            for x in 0..sz {
                let mut r_acc = 0.0f32;
                let mut g_acc = 0.0f32;
                let mut b_acc = 0.0f32;
                let mut a_acc = 0.0f32;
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
                        let top_t = ((c - py) / (outer_r * 2.0) + 0.5).clamp(0.0, 1.0);
                        let mut rgb = [
                            (BRAND_BG_RGB[0] as f32 + top_t * 10.0) as u8,
                            (BRAND_BG_RGB[1] as f32 + top_t * 13.0) as u8,
                            (BRAND_BG_RGB[2] as f32 + top_t * 20.0) as u8,
                        ];
                        if dist >= rim_inner {
                            rgb = rim_rgb;
                        }
                        let ang = dy.atan2(dx);
                        let in_gauge_span = !(ang > end_ang && ang < start_ang);
                        let cap_start_d = ((dx - start_cap.0).powi(2) + (dy - start_cap.1).powi(2)).sqrt();
                        let cap_end_d = ((dx - end_cap.0).powi(2) + (dy - end_cap.1).powi(2)).sqrt();
                        let cap_active_d = ((dx - active_cap.0).powi(2) + (dy - active_cap.1).powi(2)).sqrt();
                        let in_ring_band = (dist - ring_r).abs() <= ring_half_w;
                        let in_track = (in_ring_band && in_gauge_span)
                            || cap_start_d <= ring_half_w
                            || cap_end_d <= ring_half_w;
                        let in_active_span = ang >= start_ang || ang <= active_end_ang;
                        let in_active = (in_ring_band && in_active_span)
                            || cap_start_d <= ring_half_w
                            || cap_active_d <= ring_half_w;
                        let needle_d = dist_to_segment(dx, dy, 0.0, 0.0, needle_tip.0, needle_tip.1);
                        let hub_d = dist;

                        if in_track {
                            rgb = track_rgb;
                        }
                        if in_active {
                            let rel = if ang >= start_ang {
                                ang - start_ang
                            } else {
                                (std::f32::consts::TAU - start_ang) + ang
                            };
                            let frac = (rel / span_rad).clamp(0.0, 1.0);
                            rgb = if frac < 0.5 {
                                let k = frac * 2.0;
                                [lerp_u8(start_rgb[0], mid_rgb[0], k), lerp_u8(start_rgb[1], mid_rgb[1], k), lerp_u8(start_rgb[2], mid_rgb[2], k)]
                            } else {
                                let k = (frac - 0.5) * 2.0;
                                [lerp_u8(mid_rgb[0], accent[0], k), lerp_u8(mid_rgb[1], accent[1], k), lerp_u8(mid_rgb[2], accent[2], k)]
                            };
                        }
                        if needle_d <= 3.0 {
                            rgb = [250, 252, 255];
                        }
                        if (5.2..=8.4).contains(&hub_d) {
                            rgb = BRAND_BG_RGB;
                        }
                        if hub_d < 5.2 {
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
        .map(|u| format!("<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>", xml_escape(&u)))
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
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))?;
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
}
