//! Real Windows executable icon extraction -> cached GPUI `RenderImage` badges.
//!
//! Safely extracts small (16x16 / 32x32) shell icons from application `.exe` paths via
//! `SHGetFileInfoW(SHGFI_ICON | SHGFI_SMALLICON)` and converts top-down BGRA bitmaps into
//! premultiplied-ready RGBA `RenderImage`s without leaking GDI/ICON handles.

use gpui_kit::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use smallvec::smallvec;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

const MAX_CACHED_ICONS: usize = 512;

struct IconWorker {
    req_tx: mpsc::Sender<(String, String)>,
    res_rx: mpsc::Receiver<(String, Option<Arc<RenderImage>>)>,
}

impl IconWorker {
    fn spawn() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<(String, String)>();
        let (res_tx, res_rx) = mpsc::channel::<(String, Option<Arc<RenderImage>>)>();
        let _ = std::thread::Builder::new()
            .name("omnimeter-icon-loader".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                }
                while let Ok((cache_key, hint_path)) = req_rx.recv() {
                    let resolved = executable_path(&hint_path).or_else(|| {
                        (!hint_path.contains(['\\', '/']))
                            .then(|| installed_path(&hint_path.to_ascii_lowercase()))
                            .flatten()
                    });
                    let img = resolved.and_then(|p| extract_exe_icon(&p));
                    if res_tx.send((cache_key, img)).is_err() {
                        break;
                    }
                }
            });
        Self { req_tx, res_rx }
    }
}

pub struct AppIconCache {
    entries: HashMap<String, Option<Arc<RenderImage>>>,
    order: VecDeque<String>,
    pending: HashSet<String>,
    running_paths: HashMap<String, Option<String>>,
    worker: Option<IconWorker>,
}

impl Default for AppIconCache {
    fn default() -> Self {
        Self {
            entries: HashMap::with_capacity(64),
            order: VecDeque::with_capacity(64),
            pending: HashSet::with_capacity(32),
            running_paths: HashMap::with_capacity(64),
            worker: None,
        }
    }
}

impl AppIconCache {
    fn touch_order(order: &mut VecDeque<String>, cache_key: &str) {
        if let Some(pos) = order.iter().position(|k| k == cache_key) {
            order.remove(pos);
        }
        order.push_back(cache_key.to_string());
    }

    fn touch_lru(&mut self, cache_key: &str) {
        Self::touch_order(&mut self.order, cache_key);
    }

    pub fn drain_loaded(&mut self) -> bool {
        let Some(w) = self.worker.as_ref() else {
            return false;
        };
        let mut loaded = false;
        while let Ok((cache_key, img)) = w.res_rx.try_recv() {
            self.pending.remove(&cache_key);
            if self.entries.contains_key(&cache_key) {
                Self::touch_order(&mut self.order, &cache_key);
            } else {
                while self.entries.len() >= MAX_CACHED_ICONS {
                    if let Some(oldest) = self.order.pop_front() {
                        self.entries.remove(&oldest);
                    } else {
                        self.entries.clear();
                        break;
                    }
                }
                self.order.push_back(cache_key.clone());
            }
            self.entries.insert(cache_key, img);
            loaded = true;
        }
        loaded
    }

    pub fn set_running_paths(&mut self, paths: impl IntoIterator<Item = String>) -> bool {
        let mut next: HashMap<String, Option<String>> =
            HashMap::with_capacity(self.running_paths.len().max(16));
        for path in paths {
            if !Path::new(&path).is_absolute() {
                continue;
            }
            let Some(name) = Path::new(&path).file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            next.entry(name.to_ascii_lowercase())
                .and_modify(|saved| {
                    if saved
                        .as_ref()
                        .is_some_and(|prior| !prior.eq_ignore_ascii_case(&path))
                    {
                        *saved = None;
                    }
                })
                .or_insert(Some(path));
        }
        let changed = self.running_paths != next;
        self.running_paths = next;
        self.entries
            .retain(|k, v| v.is_some() || k.contains('\\') || k.contains('/'));
        self.order.retain(|k| self.entries.contains_key(k));
        changed
    }

    pub fn icon_for(&mut self, key: &str, file: &str) -> Option<Arc<RenderImage>> {
        let raw_lookup = [file, key]
            .into_iter()
            .find(|s| !s.is_empty())
            .map(|s| s.to_string())?;
        let exe_name = Path::new(&raw_lookup)
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or(&raw_lookup)
            .to_ascii_lowercase();
        let hint_path = if Path::new(&raw_lookup).is_absolute()
            || raw_lookup
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case(r"\Device\"))
        {
            raw_lookup.clone()
        } else if let Some(Some(running)) = self.running_paths.get(&exe_name) {
            running.clone()
        } else if exe_name.ends_with(".exe") {
            exe_name.clone()
        } else {
            return None;
        };
        let cache_key = hint_path.to_ascii_lowercase();
        if let Some(cached) = self.entries.get(&cache_key).cloned() {
            self.touch_lru(&cache_key);
            return cached;
        }
        if self.pending.insert(cache_key.clone()) {
            let worker = self.worker.get_or_insert_with(IconWorker::spawn);
            let _ = worker.req_tx.send((cache_key, hint_path));
        }
        None
    }
}

pub(crate) use omnimeter_core::sys::dos_device_path;

fn executable_path(path: &str) -> Option<String> {
    if existing_executable(Path::new(path)) {
        return Some(path.to_owned());
    }
    let translated = dos_device_path(path)?;
    existing_executable(Path::new(&translated)).then_some(translated)
}

fn existing_executable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && path.is_file()
}

fn installed_path(name: &str) -> Option<String> {
    let key = HSTRING::from(format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}"
    ));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buffer = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let result = unsafe {
            RegGetValueW(
                root,
                &key,
                PCWSTR::null(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if result.is_ok() {
            let value = omnimeter_core::sys::from_wide(&buffer);
            let path = Path::new(value.trim().trim_matches('"'));
            if existing_executable(path)
                && path
                    .file_name()
                    .is_some_and(|filename| filename.eq_ignore_ascii_case(name))
            {
                return Some(path.to_string_lossy().into_owned());
            }
        }
    }

    let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
    let directory = match name {
        "svchost.exe" | "taskhostw.exe" | "dwm.exe" | "services.exe" | "lsass.exe" => {
            windows.join("System32")
        }
        "systemsettings.exe" => windows.join("ImmersiveControlPanel"),
        "explorer.exe" => windows,
        _ => return None,
    };
    let path = directory.join(name);
    existing_executable(&path).then(|| path.to_string_lossy().into_owned())
}

fn extract_exe_icon(path: &str) -> Option<Arc<RenderImage>> {
    unsafe {
        let wpath = HSTRING::from(path);
        let mut sfi = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            &wpath,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if ok == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let hicon = sfi.hIcon;
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }

        let mut bmp = BITMAP::default();
        let valid_color = !ii.hbmColor.is_invalid()
            && GetObjectW(
                ii.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut _ as *mut _),
            ) > 0;

        let out = if valid_color && bmp.bmWidth > 0 && bmp.bmHeight > 0 {
            let w = bmp.bmWidth.clamp(8, 64) as usize;
            let h = bmp.bmHeight.clamp(8, 64) as usize;
            let hdc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; w * h * 4];
            let got = GetDIBits(
                hdc,
                ii.hbmColor,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(hdc);
            if got > 0 {
                // gpui-fast's RenderImage expects premultiplied BGRA8 frames in `ImageBuffer<Rgba<u8>>`.
                // Premultiply RGB by alpha and keep Windows DIB `[b, g, r, a]` order cleanly.
                let any_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
                let img = ImageBuffer::from_fn(w as u32, h as u32, |x, y| {
                    let i = ((y as usize) * w + (x as usize)) * 4;
                    let b = bgra[i];
                    let g = bgra[i + 1];
                    let r = bgra[i + 2];
                    let a = if any_alpha {
                        bgra[i + 3]
                    } else if r > 0 || g > 0 || b > 0 {
                        255
                    } else {
                        0
                    };
                    let a16 = u16::from(a);
                    let pb = ((u16::from(b) * a16 + 127) / 255) as u8;
                    let pg = ((u16::from(g) * a16 + 127) / 255) as u8;
                    let pr = ((u16::from(r) * a16 + 127) / 255) as u8;
                    Rgba([pb, pg, pr, a])
                });
                Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
            } else {
                None
            }
        } else {
            None
        };

        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask);
        }
        let _ = DestroyIcon(hicon);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_historical_device_paths_without_matching_partial_volume_names() {
        let drives = [(r"\Device\HarddiskVolume3".into(), "C:".into())];
        assert_eq!(
            omnimeter_core::sys::translate_device_path(
                r"\device\harddiskvolume3\windows\svchost.exe",
                &drives
            ),
            Some(r"C:\windows\svchost.exe".into())
        );
        assert_eq!(
            omnimeter_core::sys::translate_device_path(
                r"\device\harddiskvolume30\windows\svchost.exe",
                &drives
            ),
            None
        );
    }

    #[test]
    fn set_running_paths_prunes_order_and_touch_lru_updates_recency() {
        let mut cache = AppIconCache::default();
        cache.entries.insert("stale.exe".into(), None);
        cache.order.push_back("stale.exe".into());
        cache.entries.insert(r"c:\app\a.exe".into(), None);
        cache.order.push_back(r"c:\app\a.exe".into());
        cache.entries.insert(r"c:\app\b.exe".into(), None);
        cache.order.push_back(r"c:\app\b.exe".into());

        cache.set_running_paths(vec![r"C:\App\A.exe".into()]);
        assert!(!cache.entries.contains_key("stale.exe"));
        assert!(!cache.order.iter().any(|k| k == "stale.exe"));
        assert_eq!(cache.order.len(), 2);

        let _ = cache.icon_for("a.exe", r"C:\App\A.exe");
        assert_eq!(
            cache.order.back().map(String::as_str),
            Some(r"c:\app\a.exe")
        );
    }
}
