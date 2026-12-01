//! Real Windows executable icon extraction -> cached GPUI `RenderImage` badges.
//!
//! Safely extracts small (16x16 / 32x32) shell icons from application `.exe` paths via
//! `SHGetFileInfoW(SHGFI_ICON | SHGFI_SMALLICON)` and converts top-down BGRA bitmaps into
//! premultiplied-ready RGBA `RenderImage`s without leaking GDI/ICON handles.

use gpui_kit::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use smallvec::smallvec;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

const MAX_CACHED_ICONS: usize = 96;

#[derive(Default)]
pub struct AppIconCache {
    entries: HashMap<String, Option<Arc<RenderImage>>>,
    order: VecDeque<String>,
    running_paths: HashMap<String, Option<String>>,
    installed_paths: HashMap<String, Option<String>>,
}

impl AppIconCache {
    pub fn set_running_paths(&mut self, paths: impl IntoIterator<Item = String>) {
        self.running_paths.clear();
        for path in paths {
            if !Path::new(&path).is_absolute() { continue; }
            let Some(name) = Path::new(&path).file_name().and_then(|name| name.to_str()) else { continue };
            self.running_paths.entry(name.to_ascii_lowercase())
                .and_modify(|saved| {
                    if saved.as_ref().is_some_and(|prior| !prior.eq_ignore_ascii_case(&path)) {
                        *saved = None;
                    }
                })
                .or_insert(Some(path));
        }
    }

    pub fn icon_for(&mut self, key: &str, file: &str) -> Option<Arc<RenderImage>> {
        let lookup = [file, key].into_iter().find_map(executable_path).or_else(|| {
                let name = [file, key].into_iter().find(|name| {
                    name.to_ascii_lowercase().ends_with(".exe")
                        && Path::new(name).file_name().and_then(|part| part.to_str()) == Some(*name)
                })?.to_ascii_lowercase();
                // Conflicting live paths must not borrow an icon from another executable.
                match self.running_paths.get(&name) {
                    Some(None) => return None,
                    Some(Some(path)) if existing_executable(Path::new(path)) => return Some(path.clone()),
                    _ => {}
                }
                if self.installed_paths.len() >= MAX_CACHED_ICONS && !self.installed_paths.contains_key(&name) {
                    self.installed_paths.clear();
                }
                self.installed_paths.entry(name.clone()).or_insert_with(|| installed_path(&name)).clone()
            })?;
        if let Some(cached) = self.entries.get(&lookup) {
            return cached.clone();
        }
        while self.entries.len() >= MAX_CACHED_ICONS {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                self.entries.clear();
                break;
            }
        }
        let img = extract_exe_icon(&lookup);
        self.order.push_back(lookup.clone());
        self.entries.insert(lookup, img.clone());
        img
    }
}

fn executable_path(path: &str) -> Option<String> {
    if existing_executable(Path::new(path)) { return Some(path.to_owned()); }
    if !path.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\Device\")) { return None; }

    static DRIVES: OnceLock<Vec<(String, String)>> = OnceLock::new();
    let drives = DRIVES.get_or_init(|| {
        let mask = unsafe { GetLogicalDrives() };
        (0..26).filter(|index| mask & (1 << index) != 0).filter_map(|index| {
            let drive = format!("{}:", char::from(b'A' + index as u8));
            let mut target = [0u16; 1024];
            let size = unsafe { QueryDosDeviceW(&HSTRING::from(&drive), Some(&mut target)) };
            (size > 0).then(|| (omnimeter_core::sys::from_wide(&target), drive))
        }).collect()
    });
    let translated = translate_device_path(path, drives)?;
    existing_executable(Path::new(&translated)).then_some(translated)
}

fn translate_device_path(path: &str, drives: &[(String, String)]) -> Option<String> {
    drives.iter().find_map(|(device, drive)| {
        let (prefix, suffix) = path.split_at_checked(device.len())?;
        (prefix.eq_ignore_ascii_case(device) && suffix.starts_with('\\')).then(|| format!("{drive}{suffix}"))
    })
}

fn existing_executable(path: &Path) -> bool {
    path.is_absolute() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && path.is_file()
}

fn installed_path(name: &str) -> Option<String> {
    let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}"));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buffer = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let result = unsafe {
            RegGetValueW(root, &key, PCWSTR::null(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None,
                Some(buffer.as_mut_ptr().cast()), Some(&mut bytes))
        };
        if result.is_ok() {
            let value = omnimeter_core::sys::from_wide(&buffer);
            let path = Path::new(value.trim().trim_matches('"'));
            if existing_executable(path)
                && path.file_name().is_some_and(|filename| filename.eq_ignore_ascii_case(name))
            {
                return Some(path.to_string_lossy().into_owned());
            }
        }
    }

    let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
    let directory = match name {
        "svchost.exe" | "taskhostw.exe" | "dwm.exe" | "services.exe" | "lsass.exe" => windows.join("System32"),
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
            && GetObjectW(ii.hbmColor, std::mem::size_of::<BITMAP>() as i32, Some(&mut bmp as *mut _ as *mut _)) > 0;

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
            let got = GetDIBits(hdc, ii.hbmColor, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
            let _ = DeleteDC(hdc);
            if got > 0 {
                // gpui-fast's RenderImage stores premultiplied/raw BGRA8 frames in `ImageBuffer<Rgba<u8>>`.
                // Keeping Windows DIB `[b, g, r, a]` order avoids swapping red and blue channels.
                let any_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
                let img = ImageBuffer::from_fn(w as u32, h as u32, |x, y| {
                    let i = ((y as usize) * w + (x as usize)) * 4;
                    let b = bgra[i];
                    let g = bgra[i + 1];
                    let r = bgra[i + 2];
                    let a = if any_alpha { bgra[i + 3] } else if r > 0 || g > 0 || b > 0 { 255 } else { 0 };
                    Rgba([b, g, r, a])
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
        assert_eq!(translate_device_path(r"\device\harddiskvolume3\windows\svchost.exe", &drives),
            Some(r"C:\windows\svchost.exe".into()));
        assert_eq!(translate_device_path(r"\device\harddiskvolume30\windows\svchost.exe", &drives), None);
    }
}
