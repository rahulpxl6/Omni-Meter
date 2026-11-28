//! Real Windows executable icon extraction -> cached GPUI `RenderImage` badges.
//!
//! Safely extracts small (16x16 / 32x32) shell icons from application `.exe` paths via
//! `SHGetFileInfoW(SHGFI_ICON | SHGFI_SMALLICON)` and converts top-down BGRA bitmaps into
//! premultiplied-ready RGBA `RenderImage`s without leaking GDI/ICON handles.

use gpui_kit::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use smallvec::smallvec;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

const MAX_CACHED_ICONS: usize = 96;

#[derive(Default)]
pub struct AppIconCache {
    entries: HashMap<String, Option<Arc<RenderImage>>>,
    order: VecDeque<String>,
}

impl AppIconCache {
    pub fn icon_for(&mut self, key: &str, file: &str) -> Option<Arc<RenderImage>> {
        let lookup = if !file.is_empty() && Path::new(file).exists() {
            file
        } else {
            key
        };
        if lookup.is_empty() {
            return None;
        }
        if let Some(cached) = self.entries.get(lookup) {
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
        let img = if Path::new(lookup).exists() {
            extract_exe_icon(lookup)
        } else {
            None
        };
        let k = lookup.to_string();
        self.order.push_back(k.clone());
        self.entries.insert(k, img.clone());
        img
    }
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
