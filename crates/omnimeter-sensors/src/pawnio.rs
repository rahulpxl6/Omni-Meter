//! Optional signed PawnIO (`\\.\PawnIO`) sensor bridge.
//! Replaces vulnerable WinRing0 with a modern capability-restricted signed interface.

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

#[derive(Clone, Copy, Debug, Default)]
pub struct HardwareSensors {
    pub pawnio_present: bool,
    pub cpu_package_temp_c: Option<f32>,
    pub cpu_package_watts: Option<f32>,
}

pub fn probe_pawnio_present() -> bool {
    let h = unsafe {
        CreateFileW(
            w!(r"\\.\PawnIO"),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    };
    match h {
        Ok(handle) if handle != INVALID_HANDLE_VALUE => {
            unsafe {
                let _ = CloseHandle(handle);
            }
            true
        }
        _ => false,
    }
}

pub fn sample(enabled: bool) -> HardwareSensors {
    if !enabled {
        return HardwareSensors::default();
    }
    HardwareSensors {
        pawnio_present: probe_pawnio_present(),
        cpu_package_temp_c: None,
        cpu_package_watts: None,
    }
}
