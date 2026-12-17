//! Physical RAM, Commit Charge, Standby Cache, SMBIOS Speed, and Working Set Trimmer.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_FMT_LARGE,
};
use windows::Win32::System::ProcessStatus::{
    EmptyWorkingSet, GetPerformanceInfo, PERFORMANCE_INFORMATION,
};
use windows::Win32::System::RemoteDesktop::{
    WTSEnumerateProcessesW, WTSFreeMemory, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW,
};
use windows::Win32::System::SystemInformation::{
    GetSystemFirmwareTable, GlobalMemoryStatusEx, FIRMWARE_TABLE_PROVIDER, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryReading {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub standby_bytes: u64,
    pub commit_bytes: u64,
    pub commit_limit_bytes: u64,
    pub kernel_paged_bytes: u64,
    pub kernel_nonpaged_bytes: u64,
    pub speed_mts: u32,
    pub pages_per_sec: f32,
    pub page_reads_per_sec: f32,
}

struct StandbyCounters {
    query: isize,
    lists: [isize; 3],
    pages_sec: isize,
    page_reads_sec: isize,
}

impl StandbyCounters {
    fn open() -> Option<Self> {
        let mut counters = Self {
            query: 0,
            lists: [0; 3],
            pages_sec: 0,
            page_reads_sec: 0,
        };
        let paths = [
            windows::core::w!(r"\Memory\Standby Cache Core Bytes"),
            windows::core::w!(r"\Memory\Standby Cache Normal Priority Bytes"),
            windows::core::w!(r"\Memory\Standby Cache Reserve Bytes"),
        ];
        unsafe {
            if PdhOpenQueryW(None, 0, &mut counters.query) != 0 {
                return None;
            }
            for (counter, path) in counters.lists.iter_mut().zip(paths) {
                if PdhAddEnglishCounterW(counters.query, path, 0, counter) != 0 {
                    return None;
                }
            }
            let _ = PdhAddEnglishCounterW(
                counters.query,
                windows::core::w!(r"\Memory\Pages/sec"),
                0,
                &mut counters.pages_sec,
            );
            let _ = PdhAddEnglishCounterW(
                counters.query,
                windows::core::w!(r"\Memory\Page Reads/sec"),
                0,
                &mut counters.page_reads_sec,
            );
            let _ = PdhCollectQueryData(counters.query);
        }
        Some(counters)
    }

    fn sample(&self) -> (Option<u64>, f32, f32) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (None, 0.0, 0.0);
            }
            let standby = self.lists.iter().try_fold(0u64, |total, &counter| {
                let mut value = PDH_FMT_COUNTERVALUE::default();
                if PdhGetFormattedCounterValue(counter, PDH_FMT_LARGE, None, &mut value) != 0
                    || value.CStatus > 1
                {
                    return None;
                }
                total.checked_add(u64::try_from(value.Anonymous.largeValue).ok()?)
            });
            let read_rate = |counter: isize| -> f32 {
                if counter == 0 {
                    return 0.0;
                }
                let mut value = PDH_FMT_COUNTERVALUE::default();
                if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) == 0
                    && value.CStatus <= 1
                {
                    let v = value.Anonymous.doubleValue as f32;
                    if v.is_finite() && v >= 0.0 {
                        return v;
                    }
                }
                0.0
            };
            (
                standby,
                read_rate(self.pages_sec),
                read_rate(self.page_reads_sec),
            )
        }
    }
}

impl Drop for StandbyCounters {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

thread_local! {
    static STANDBY: Option<StandbyCounters> = StandbyCounters::open();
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
    let (standby_opt, pages_per_sec, page_reads_per_sec) = STANDBY
        .with(|counters| counters.as_ref().map(StandbyCounters::sample))
        .unwrap_or((None, 0.0, 0.0));

    MemoryReading {
        total_bytes,
        used_bytes,
        avail_bytes,
        standby_bytes: standby_opt.unwrap_or_default(),
        commit_bytes,
        commit_limit_bytes,
        kernel_paged_bytes,
        kernel_nonpaged_bytes,
        speed_mts: cached_speed_mts.unwrap_or_else(smbios_ram_speed_mts),
        pages_per_sec,
        page_reads_per_sec,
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
    if got < 16 || got > size {
        return 0;
    }
    parse_smbios_ram_speed_mts(&buf[8..got as usize])
}

/// Extracts effective memory bus speed (MT/s) from raw SMBIOS structures, returning the lowest
/// non-zero configured clock when populated DIMMs run at mixed speeds.
fn parse_smbios_ram_speed_mts(data: &[u8]) -> u32 {
    let mut i = 0usize;
    let mut effective_speed: Option<u32> = None;
    while i + 4 <= data.len() {
        let typ = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        if typ == 17 && len >= 0x17 {
            let size_mb = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            if size_mb != 0 && size_mb != 0xFFFF {
                let configured = configured_speed(&data[i..i + len]);
                if configured > 0 {
                    effective_speed =
                        Some(effective_speed.map_or(configured, |cur| cur.min(configured)));
                }
            }
        }
        let mut next = i + len;
        while next + 1 < data.len() && !(data[next] == 0 && data[next + 1] == 0) {
            next += 1;
        }
        i = next + 2;
    }
    effective_speed.unwrap_or(0)
}

fn configured_speed(device: &[u8]) -> u32 {
    let Some(bytes) = device.get(0x20..0x22) else {
        return 0;
    };
    match u16::from_le_bytes([bytes[0], bytes[1]]) {
        u16::MAX => device
            .get(0x58..0x5c)
            .map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) & 0x7fff_ffff)
            .unwrap_or(0),
        speed => u32::from(speed),
    }
}

/// Safe user-mode working set trim across accessible processes; returns reclaimed bytes.
pub fn trim_working_sets() -> u64 {
    let before = sample(Some(0)).avail_bytes;
    unsafe {
        let mut info: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
        let mut count = 0u32;
        if WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count).is_ok() {
            if !info.is_null() && count > 0 {
                for p in std::slice::from_raw_parts(info, count as usize) {
                    if p.ProcessId > 4 {
                        if let Ok(h) = OpenProcess(
                            PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                            false,
                            p.ProcessId,
                        ) {
                            let _ = EmptyWorkingSet(h);
                            let _ = CloseHandle(h);
                        }
                    }
                }
            }
            if !info.is_null() {
                WTSFreeMemory(info as *mut _);
            }
        }
    }
    let after = sample(Some(0)).avail_bytes;
    after.saturating_sub(before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_speed_respects_downclock_and_extended_field() {
        let mut module = [0u8; 0x5c];
        module[0x15..0x17].copy_from_slice(&6400u16.to_le_bytes());
        assert_eq!(configured_speed(&module), 0);
        module[0x20..0x22].copy_from_slice(&4800u16.to_le_bytes());
        assert_eq!(configured_speed(&module), 4800);
        module[0x20..0x22].copy_from_slice(&u16::MAX.to_le_bytes());
        module[0x58..0x5c].copy_from_slice(&72000u32.to_le_bytes());
        assert_eq!(configured_speed(&module), 72000);
        assert_eq!(configured_speed(&module[..0x22]), 0);
    }

    #[test]
    fn sample_reports_consistent_physical_and_standby_bounds() {
        let r = sample(Some(0));
        assert!(r.total_bytes > 0);
        assert_eq!(r.used_bytes + r.avail_bytes, r.total_bytes);
        assert!(r.standby_bytes <= r.total_bytes);
        assert!(r.commit_limit_bytes >= r.total_bytes || r.commit_limit_bytes > 0);
    }

    #[test]
    fn mixed_dimm_speeds_pick_lowest_populated_clock() {
        let make_dimm = |size_mb: u16, cfg_mts: u16| -> Vec<u8> {
            let mut rec = vec![0u8; 0x22 + 2];
            rec[0] = 17;
            rec[1] = 0x22;
            rec[0x0C..0x0E].copy_from_slice(&size_mb.to_le_bytes());
            rec[0x20..0x22].copy_from_slice(&cfg_mts.to_le_bytes());
            rec
        };
        let mut table = Vec::new();
        table.extend(make_dimm(16_384, 5600));
        table.extend(make_dimm(16_384, 4800));
        table.extend(make_dimm(0, 0)); // empty slot ignored
        assert_eq!(parse_smbios_ram_speed_mts(&table), 4800);
    }
}
