//! Physical RAM, Commit Charge, Standby Cache, SMBIOS Speed, and Working Set Trimmer.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::ProcessStatus::{EmptyWorkingSet, GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::RemoteDesktop::{
    WTSEnumerateProcessesW, WTSFreeMemory, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW,
};
use windows::Win32::System::SystemInformation::{
    GetSystemFirmwareTable, GlobalMemoryStatusEx, FIRMWARE_TABLE_PROVIDER, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA};

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryReading {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub commit_bytes: u64,
    pub commit_limit_bytes: u64,
    pub kernel_paged_bytes: u64,
    pub kernel_nonpaged_bytes: u64,
    pub speed_mts: u32,
}

pub fn sample(cached_speed_mts: Option<u32>) -> MemoryReading {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms).is_ok() };
    let mut pi = PERFORMANCE_INFORMATION {
        cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    let pi_ok = unsafe { GetPerformanceInfo(&mut pi, pi.cb).is_ok() };

    let total_bytes = if ok { ms.ullTotalPhys } else { 0 };
    let avail_bytes = if ok { ms.ullAvailPhys } else { 0 };
    let used_bytes = total_bytes.saturating_sub(avail_bytes);
    let page = if pi_ok { pi.PageSize as u64 } else { 4096 };
    let (commit_bytes, commit_limit_bytes, kernel_paged_bytes, kernel_nonpaged_bytes) = if pi_ok {
        (
            pi.CommitTotal as u64 * page,
            pi.CommitLimit as u64 * page,
            pi.KernelPaged as u64 * page,
            pi.KernelNonpaged as u64 * page,
        )
    } else {
        (0, 0, 0, 0)
    };

    MemoryReading {
        total_bytes,
        used_bytes,
        avail_bytes,
        commit_bytes,
        commit_limit_bytes,
        kernel_paged_bytes,
        kernel_nonpaged_bytes,
        speed_mts: cached_speed_mts.unwrap_or_else(smbios_ram_speed_mts),
    }
}

/// Parses SMBIOS Type 17 (Memory Device) tables for configured memory MT/s without a kernel driver.
pub fn smbios_ram_speed_mts() -> u32 {
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size < 16 {
        return 0;
    }
    let mut buf = vec![0u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) };
    if got < 16 {
        return 0;
    }
    let data = &buf[8..got as usize];
    let mut i = 0usize;
    let mut best_speed = 0u32;
    while i + 4 <= data.len() {
        let typ = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        if typ == 17 && len >= 0x17 {
            let size_mb = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            if size_mb != 0 && size_mb != 0xFFFF {
                let speed = u16::from_le_bytes([data[i + 0x15], data[i + 0x16]]) as u32;
                let conf_speed = if len >= 0x22 {
                    u16::from_le_bytes([data[i + 0x20], data[i + 0x21]]) as u32
                } else {
                    0
                };
                best_speed = best_speed.max(conf_speed.max(speed));
            }
        }
        let mut next = i + len;
        while next + 1 < data.len() && !(data[next] == 0 && data[next + 1] == 0) {
            next += 1;
        }
        i = next + 2;
    }
    best_speed
}

/// Safe user-mode working set trim across accessible processes; returns reclaimed bytes.
pub fn trim_working_sets() -> u64 {
    let before = sample(Some(0)).avail_bytes;
    unsafe {
        let mut info: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
        let mut count = 0u32;
        if WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count).is_ok() {
            for p in std::slice::from_raw_parts(info, count as usize) {
                if p.ProcessId > 4 {
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, p.ProcessId) {
                        let _ = EmptyWorkingSet(h);
                        let _ = CloseHandle(h);
                    }
                }
            }
            WTSFreeMemory(info as *mut _);
        }
    }
    let after = sample(Some(0)).avail_bytes;
    after.saturating_sub(before)
}
