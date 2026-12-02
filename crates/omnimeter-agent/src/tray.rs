//! Notification-area icon & Windows Toast notifications (`AppUserModelId = OmniMeter.Desktop.1`).

use super::{WM_APP_ALERT_CLICK, WM_APP_TRAY};
use omnimeter_core::config::data_dir;
use omnimeter_core::pill_layout::{BRAND_BG_RGB, BRAND_BORDER_RGB, BRAND_CORAL_RGB};
use omnimeter_core::sys::APP_USER_MODEL_ID;
use omnimeter_ipc::set_wide;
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

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    added: bool,
    temporary_until: Option<Instant>,
    tip: String,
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

    pub fn notify(&mut self, title: &str, text: &str, warning: bool) {
        if send_winrt_toast(self.hwnd.0 as isize, title, text, warning).is_ok() {
            return;
        }
        if !self.added {
            self.set_visible(true);
            self.temporary_until = Some(Instant::now() + Duration::from_secs(30));
        }
        let mut nid = self.data();
        nid.uFlags |= NIF_INFO;
        set_wide(&mut nid.szInfoTitle, title);
        set_wide(&mut nid.szInfo, text);
        nid.dwInfoFlags = (if warning { NIIF_WARNING } else { NIIF_INFO }) | NIIF_RESPECT_QUIET_TIME;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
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

fn ensure_toast_logo_uri(warning: bool) -> Option<String> {
    let file_name = if warning { "toast-alert-v2.png" } else { "toast-badge-v2.png" };
    let path: PathBuf = data_dir().join(file_name);
    if !path.exists() {
        let sz = 64u32;
        let mut buf = vec![0u8; (sz * sz * 4) as usize];
        let c = sz as f32 * 0.5;
        let outer_r = c - 1.5;
        let ring_r = 16.5f32;
        let accent = if warning { [245, 168, 54] } else { BRAND_CORAL_RGB };
        for y in 0..sz {
            for x in 0..sz {
                let dx = x as f32 + 0.5 - c;
                let dy = y as f32 + 0.5 - c;
                let dist = (dx * dx + dy * dy).sqrt();
                let i = ((y * sz + x) * 4) as usize;
                if dist <= outer_r {
                    let edge_a = ((outer_r - dist).clamp(0.0, 1.0) * 255.0) as u8;
                    let is_border = dist >= outer_r - 2.2;
                    let ang = dy.atan2(dx);
                    let in_arc = (dist - ring_r).abs() <= 2.4 && (-2.55..=0.65).contains(&ang);
                    let in_dot = ((dx - 0.0).powi(2) + (dy - 7.5).powi(2)).sqrt() <= 3.6;
                    let rgb = if in_arc || in_dot {
                        accent
                    } else if is_border {
                        BRAND_BORDER_RGB
                    } else {
                        BRAND_BG_RGB
                    };
                    buf[i] = rgb[0];
                    buf[i + 1] = rgb[1];
                    buf[i + 2] = rgb[2];
                    buf[i + 3] = edge_a;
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

fn send_winrt_toast(hwnd_raw: isize, title: &str, body: &str, warning: bool) -> windows::core::Result<()> {
    let logo = ensure_toast_logo_uri(warning)
        .map(|u| format!("<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>", xml_escape(&u)))
        .unwrap_or_default();
    let tag_line = if warning {
        "OmniMeter Telemetry · Threshold Alert"
    } else {
        "OmniMeter Telemetry · System Studio"
    };
    let xml_str = format!(
        "<toast duration=\"short\" launch=\"alert\"><visual><binding template=\"ToastGeneric\">{logo}<text placement=\"attribution\">{}</text><text>{}</text><text>{}</text></binding></visual></toast>",
        xml_escape(tag_line),
        xml_escape(title),
        xml_escape(body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml_str))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    if hwnd_raw != 0 {
        let _ = toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, _| {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_ALERT_CLICK,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                Ok(())
            },
        ));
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
