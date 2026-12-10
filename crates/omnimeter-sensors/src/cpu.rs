#![allow(clippy::missing_transmute_annotations)]
//! Per-core and aggregate CPU utilization + P-Core / E-Core topology.
//!
//! Uses `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` for
//! per-logical-core idle/kernel/user tick deltas and `GetLogicalProcessorInformationEx`
//! to identify hybrid efficiency classes.

use std::sync::OnceLock;
use windows::core::{s, w};
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
};
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemProcessorPerformanceInformation {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

type NtQuerySystemInfoFn = unsafe extern "system" fn(u32, *mut core::ffi::c_void, u32, *mut u32) -> NTSTATUS;

fn nt_query_system_info() -> Option<NtQuerySystemInfoFn> {
    static FN: OnceLock<Option<NtQuerySystemInfoFn>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let lib = LoadLibraryW(w!("ntdll.dll")).ok()?;
        let p = GetProcAddress(lib, s!("NtQuerySystemInformation"))?;
        Some(std::mem::transmute(p))
    })
}

#[derive(Clone, Debug, Default)]
pub struct CpuReading {
    pub total_pct: f32,
    pub per_core_pct: Vec<f32>,
    pub current_mhz: f32,
    pub max_mhz: f32,
    pub p_cores: u32,
    pub e_cores: u32,
}

pub struct CpuSampler {
    prev: Vec<SystemProcessorPerformanceInformation>,
    p_cores: u32,
    e_cores: u32,
    perf_query: isize,
    perf_counter: isize,
}

impl Default for CpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CpuSampler {
    fn drop(&mut self) {
        if self.perf_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.perf_query);
            }
        }
    }
}

pub(crate) fn logical_processor_count() -> u32 {
    use windows::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

impl CpuSampler {
    pub fn new() -> Self {
        let (p_cores, e_cores) = detect_core_topology();
        let mut perf_query = 0isize;
        let mut perf_counter = 0isize;
        unsafe {
            if PdhOpenQueryW(None, 0, &mut perf_query) == 0 {
                let _ = PdhAddEnglishCounterW(
                    perf_query,
                    w!(r"\Processor Information(_Total)\% Processor Performance"),
                    0,
                    &mut perf_counter,
                );
                let _ = PdhCollectQueryData(perf_query);
            }
        }
        let mut s = Self {
            prev: Vec::new(),
            p_cores,
            e_cores,
            perf_query,
            perf_counter,
        };
        let _ = s.sample();
        s
    }

    fn effective_perf_pct(&self) -> Option<f32> {
        if self.perf_query == 0 || self.perf_counter == 0 {
            return None;
        }
        unsafe {
            if PdhCollectQueryData(self.perf_query) != 0 {
                return None;
            }
            let mut val = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(self.perf_counter, PDH_FMT_DOUBLE, None, &mut val) != 0
                || val.CStatus > 1
            {
                return None;
            }
            let pct = val.Anonymous.doubleValue as f32;
            (pct.is_finite() && pct > 1.0 && pct < 1000.0).then_some(pct)
        }
    }

    pub fn sample(&mut self) -> CpuReading {
        let count = logical_processor_count().max(1) as usize;
        let mut cur = vec![SystemProcessorPerformanceInformation::default(); count];
        let mut ret_len = 0u32;
        let ok = nt_query_system_info().is_some_and(|f| unsafe {
            let bytes = (cur.len() * std::mem::size_of::<SystemProcessorPerformanceInformation>()) as u32;
            f(8, cur.as_mut_ptr() as *mut _, bytes, &mut ret_len).is_ok()
        });
        if !ok {
            return CpuReading { total_pct: f32::NAN, ..Default::default() };
        }
        let actual = (ret_len as usize) / std::mem::size_of::<SystemProcessorPerformanceInformation>();
        cur.truncate(actual);

        let mut per_core = Vec::with_capacity(cur.len());
        let mut sum_busy = 0i64;
        let mut sum_total = 0i64;
        if self.prev.len() == cur.len() {
            for (p, c) in self.prev.iter().zip(&cur) {
                if let Some((busy, total, pct)) = core_usage_delta(
                    p.idle_time,
                    p.kernel_time,
                    p.user_time,
                    c.idle_time,
                    c.kernel_time,
                    c.user_time,
                ) {
                    sum_busy += busy;
                    sum_total += total;
                    per_core.push(pct);
                } else {
                    per_core.push(0.0);
                }
            }
        }
        self.prev = cur;

        let total_pct = if sum_total > 0 {
            ((sum_busy as f64 / sum_total as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            f32::NAN
        };
        let (mut current_mhz, max_mhz) = query_cpu_clocks(actual.max(1));
        if let Some(perf_pct) = self.effective_perf_pct() {
            let base = if max_mhz > 0.0 { max_mhz } else { current_mhz };
            if base > 0.0 {
                current_mhz = base * (perf_pct / 100.0);
            }
        }

        CpuReading {
            total_pct,
            per_core_pct: per_core,
            current_mhz,
            max_mhz,
            p_cores: self.p_cores,
            e_cores: self.e_cores,
        }
    }
}

fn query_cpu_clocks(logical_count: usize) -> (f32, f32) {
    let mut info = vec![ProcessorPowerInformation::default(); logical_count];
    let bytes = (info.len() * std::mem::size_of::<ProcessorPowerInformation>()) as u32;
    let st = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(info.as_mut_ptr() as *mut _),
            bytes,
        )
    };
    if !st.is_ok() || info.is_empty() {
        return (0.0, 0.0);
    }
    let avg_cur = info.iter().map(|i| i.current_mhz as f32).sum::<f32>() / info.len() as f32;
    let max_mhz = info.iter().map(|i| i.max_mhz).max().unwrap_or(0) as f32;
    (avg_cur, max_mhz)
}

fn detect_core_topology() -> (u32, u32) {
    let mut len = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
    }
    if len == 0 {
        return (0, 0);
    }
    let mut buf = vec![0u8; len as usize];
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut len,
        )
        .is_ok()
    };
    if !ok {
        return (0, 0);
    }
    let mut classes = Vec::new();
    let mut offset = 0usize;
    while offset + std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() <= len as usize {
        let entry = unsafe { &*(buf.as_ptr().add(offset) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX) };
        if entry.Size == 0 {
            break;
        }
        unsafe {
            classes.push(entry.Anonymous.Processor.EfficiencyClass);
        }
        offset += entry.Size as usize;
    }
    let max_class = classes.iter().copied().max().unwrap_or(0);
    let min_class = classes.iter().copied().min().unwrap_or(0);
    if max_class == min_class {
        (classes.len() as u32, 0)
    } else {
        let p = classes.iter().filter(|&&c| c == max_class).count() as u32;
        let e = classes.len() as u32 - p;
        (p, e)
    }
}

fn core_usage_delta(
    prev_idle: i64,
    prev_kernel: i64,
    prev_user: i64,
    cur_idle: i64,
    cur_kernel: i64,
    cur_user: i64,
) -> Option<(i64, i64, f32)> {
    let raw_total = (cur_kernel - prev_kernel) + (cur_user - prev_user);
    if raw_total <= 0 {
        return None;
    }
    let d_idle = (cur_idle - prev_idle).max(0);
    // kernel_time includes idle_time on Windows.
    let d_kernel = (cur_kernel - prev_kernel).max(0);
    let d_user = (cur_user - prev_user).max(0);
    let total = d_kernel + d_user;
    if total <= 0 {
        return None;
    }
    let busy = (total - d_idle).max(0);
    let pct = ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
    Some((busy, total, pct))
}

#[cfg(test)]
mod tests {
    use super::core_usage_delta;

    #[test]
    fn zero_or_negative_raw_delta_reports_none_never_hundred_pct() {
        assert_eq!(core_usage_delta(100, 200, 50, 100, 200, 50), None);
        assert_eq!(core_usage_delta(100, 200, 50, 100, 195, 52), None);
        let (_, _, pct) = core_usage_delta(100, 200, 50, 150, 300, 50).unwrap();
        assert!((pct - 50.0).abs() < 0.01);
    }
}
