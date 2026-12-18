#![allow(clippy::missing_transmute_annotations)]
//! Per-core and aggregate CPU utilization + P-Core / E-Core topology.
//!
//! Uses `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` for
//! per-logical-core idle/kernel/user tick deltas and `GetLogicalProcessorInformationEx`
//! to identify hybrid efficiency classes.

use omnimeter_ipc::shm::{CPU_THROTTLE_POWER_LIMIT, MAX_CORES};
use std::sync::OnceLock;
use windows::core::{s, w};
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationProcessorCore,
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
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

type NtQuerySystemInfoFn =
    unsafe extern "system" fn(u32, *mut core::ffi::c_void, u32, *mut u32) -> NTSTATUS;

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
    pub per_core_mhz: Vec<f32>,
    pub per_core_kind: Vec<u8>,
    pub current_mhz: f32,
    pub max_mhz: f32,
    pub mhz_limit: f32,
    pub throttle_flags: u32,
    pub p_cores: u32,
    pub e_cores: u32,
}

pub struct CpuSampler {
    prev: Vec<SystemProcessorPerformanceInformation>,
    p_cores: u32,
    e_cores: u32,
    per_core_kind: Vec<u8>,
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
    use windows::Win32::System::Threading::{GetActiveProcessorCount, ALL_PROCESSOR_GROUPS};
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

impl CpuSampler {
    pub fn new() -> Self {
        let count = logical_processor_count().max(1) as usize;
        let (p_cores, e_cores, per_core_kind) = detect_core_topology(count);
        let mut perf_query = 0isize;
        let mut perf_counter = 0isize;
        unsafe {
            if PdhOpenQueryW(None, 0, &mut perf_query) == 0 {
                let _ = PdhAddEnglishCounterW(
                    perf_query,
                    w!(r"\Processor Information(*)\% Processor Performance"),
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
            per_core_kind,
            perf_query,
            perf_counter,
        };
        let _ = s.sample();
        s
    }

    fn effective_perf_pcts(&self, logical_count: usize) -> (Option<f32>, Vec<Option<f32>>) {
        if self.perf_query == 0 || self.perf_counter == 0 {
            return (None, Vec::new());
        }
        unsafe {
            if PdhCollectQueryData(self.perf_query) != 0 {
                return (None, Vec::new());
            }
            let mut buf_sz = 0u32;
            let mut item_count = 0u32;
            let _ = PdhGetFormattedCounterArrayW(
                self.perf_counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut item_count,
                None,
            );
            if buf_sz == 0 || item_count == 0 {
                return (None, Vec::new());
            }
            let mut raw = vec![0u8; buf_sz as usize];
            let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let st = PdhGetFormattedCounterArrayW(
                self.perf_counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut item_count,
                Some(items_ptr),
            );
            if st != 0 {
                return (None, Vec::new());
            }
            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut total_pct: Option<f32> = None;
            let mut per_core = vec![None; logical_count.min(MAX_CORES)];
            for item in items {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let pct = item.FmtValue.Anonymous.doubleValue as f32;
                if !pct.is_finite() || pct <= 1.0 || pct >= 1000.0 {
                    continue;
                }
                let name = item.szName.to_string().unwrap_or_default();
                if name.eq_ignore_ascii_case("_Total") || name.ends_with(",_Total") {
                    if total_pct.is_none() {
                        total_pct = Some(pct);
                    }
                } else if let Some(core_idx) = parse_pdh_core_index(&name) {
                    if core_idx < per_core.len() {
                        per_core[core_idx] = Some(pct);
                    }
                }
            }
            (total_pct, per_core)
        }
    }

    pub fn sample(&mut self) -> CpuReading {
        let count = logical_processor_count().max(1) as usize;
        let mut cur = vec![SystemProcessorPerformanceInformation::default(); count];
        let mut ret_len = 0u32;
        let ok = nt_query_system_info().is_some_and(|f| unsafe {
            let bytes =
                (cur.len() * std::mem::size_of::<SystemProcessorPerformanceInformation>()) as u32;
            f(8, cur.as_mut_ptr() as *mut _, bytes, &mut ret_len).is_ok()
        });
        if !ok {
            return CpuReading {
                total_pct: f32::NAN,
                ..Default::default()
            };
        }
        let actual =
            (ret_len as usize) / std::mem::size_of::<SystemProcessorPerformanceInformation>();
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
                    per_core.push(f32::NAN);
                }
            }
        }
        self.prev = cur;

        let total_pct = if sum_total > 0 {
            ((sum_busy as f64 / sum_total as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            f32::NAN
        };
        let core_clocks = query_cpu_clocks(actual.max(1));
        let mut current_mhz = core_clocks.avg_cur_mhz;
        let max_mhz = core_clocks.max_mhz;
        let mhz_limit = core_clocks.min_limit_mhz;
        let (perf_total_pct, perf_cores) = self.effective_perf_pcts(actual.max(1));
        if let Some(perf_pct) = perf_total_pct {
            let base = if max_mhz > 0.0 { max_mhz } else { current_mhz };
            if base > 0.0 {
                current_mhz = base * (perf_pct / 100.0);
            }
        }

        let n_out = per_core.len();
        let mut per_core_mhz = Vec::with_capacity(n_out);
        for idx in 0..n_out {
            let (raw_cur, raw_max) = core_clocks
                .per_core
                .get(idx)
                .copied()
                .unwrap_or((current_mhz, max_mhz));
            let base = if raw_max > 0.0 { raw_max } else { max_mhz };
            let mhz = if let Some(Some(pct)) = perf_cores.get(idx).copied() {
                if base > 0.0 {
                    base * (pct / 100.0)
                } else {
                    raw_cur
                }
            } else if let Some(pct) = perf_total_pct {
                if base > 0.0 {
                    base * (pct / 100.0)
                } else {
                    raw_cur
                }
            } else {
                raw_cur
            };
            per_core_mhz.push(if mhz.is_finite() && mhz > 0.0 {
                mhz
            } else {
                f32::NAN
            });
        }

        let mut throttle_flags = 0u32;
        if max_mhz > 0.0 && mhz_limit > 0.0 && mhz_limit + 50.0 < max_mhz {
            throttle_flags |= CPU_THROTTLE_POWER_LIMIT;
        }

        CpuReading {
            total_pct,
            per_core_pct: per_core,
            per_core_mhz,
            per_core_kind: self.per_core_kind.iter().copied().take(n_out).collect(),
            current_mhz,
            max_mhz,
            mhz_limit,
            throttle_flags,
            p_cores: self.p_cores,
            e_cores: self.e_cores,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct CoreClockSummary {
    avg_cur_mhz: f32,
    max_mhz: f32,
    min_limit_mhz: f32,
    per_core: Vec<(f32, f32)>,
}

fn query_cpu_clocks(logical_count: usize) -> CoreClockSummary {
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
        return CoreClockSummary::default();
    }
    let active: Vec<_> = info
        .iter()
        .filter(|i| i.max_mhz > 0 || i.current_mhz > 0)
        .collect();
    if active.is_empty() {
        return CoreClockSummary::default();
    }
    let avg_cur_mhz =
        active.iter().map(|i| i.current_mhz as f32).sum::<f32>() / active.len() as f32;
    let max_mhz = active.iter().map(|i| i.max_mhz).max().unwrap_or(0) as f32;
    let min_limit_mhz = active
        .iter()
        .filter(|i| i.mhz_limit > 0)
        .map(|i| i.mhz_limit)
        .min()
        .unwrap_or(0) as f32;
    let mut per_core = vec![(avg_cur_mhz, max_mhz); logical_count];
    for item in active {
        let idx = item.number as usize;
        if idx < per_core.len() {
            per_core[idx] = (item.current_mhz as f32, item.max_mhz as f32);
        }
    }
    CoreClockSummary {
        avg_cur_mhz,
        max_mhz,
        min_limit_mhz,
        per_core,
    }
}

fn parse_pdh_core_index(instance: &str) -> Option<usize> {
    let trimmed = instance.trim();
    if let Some((grp_s, idx_s)) = trimmed.split_once(',') {
        let grp: usize = grp_s.trim().parse().ok()?;
        let idx: usize = idx_s.trim().parse().ok()?;
        return grp.checked_mul(64)?.checked_add(idx);
    }
    trimmed.parse().ok()
}

fn detect_core_topology(logical_count: usize) -> (u32, u32, Vec<u8>) {
    let mut len = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
    }
    if len == 0 {
        return (0, 0, Vec::new());
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut len,
        )
        .is_ok()
    };
    if !ok {
        return (0, 0, Vec::new());
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(buf.as_ptr() as *const u8, (len as usize).min(buf.len() * 8))
    };
    let anon_off = std::mem::offset_of!(SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, Anonymous);
    let min_proc_sz = anon_off
        + std::mem::offset_of!(
            windows::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP,
            GroupMask
        )
        + std::mem::size_of::<windows::Win32::System::SystemInformation::GROUP_AFFINITY>();
    let mut core_entries: Vec<(u8, u16, usize)> = Vec::new();
    let mut offset = 0usize;
    while offset + 8 <= bytes.len() {
        let size =
            u32::from_ne_bytes(bytes[offset + 4..offset + 8].try_into().unwrap_or([0; 4])) as usize;
        if size < 8 || offset.checked_add(size).is_none_or(|end| end > bytes.len()) {
            break;
        }
        if size >= min_proc_sz {
            let eff = bytes[offset
                + anon_off
                + std::mem::offset_of!(
                    windows::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP,
                    EfficiencyClass
                )];
            let grp_off = offset
                + anon_off
                + std::mem::offset_of!(
                    windows::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP,
                    GroupMask
                );
            let ga = unsafe {
                std::ptr::read_unaligned(bytes.as_ptr().add(grp_off)
                    as *const windows::Win32::System::SystemInformation::GROUP_AFFINITY)
            };
            core_entries.push((eff, ga.Group, ga.Mask));
        }
        offset += size;
    }
    assign_core_kinds(logical_count, &core_entries)
}

fn assign_core_kinds(logical_count: usize, cores: &[(u8, u16, usize)]) -> (u32, u32, Vec<u8>) {
    let max_class = cores.iter().map(|c| c.0).max().unwrap_or(0);
    let min_class = cores.iter().map(|c| c.0).min().unwrap_or(0);
    let n = logical_count.min(MAX_CORES);
    let mut kinds = vec![0u8; n];
    if max_class == min_class {
        return (cores.len() as u32, 0, kinds);
    }
    let p = cores.iter().filter(|c| c.0 == max_class).count() as u32;
    let e = cores.len() as u32 - p;
    for &(eff, grp, mask) in cores {
        let tag = if eff == max_class { 2u8 } else { 1u8 };
        let base = (grp as usize).saturating_mul(64);
        for bit in 0..usize::BITS as usize {
            if (mask & (1usize << bit)) != 0 {
                let idx = base + bit;
                if idx < kinds.len() {
                    kinds[idx] = tag;
                }
            }
        }
    }
    (p, e, kinds)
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
    use super::{assign_core_kinds, core_usage_delta, parse_pdh_core_index};

    #[test]
    fn zero_or_negative_raw_delta_reports_none_never_hundred_pct() {
        assert_eq!(core_usage_delta(100, 200, 50, 100, 200, 50), None);
        assert_eq!(core_usage_delta(100, 200, 50, 100, 195, 52), None);
        let (_, _, pct) = core_usage_delta(100, 200, 50, 150, 300, 50).unwrap();
        assert!((pct - 50.0).abs() < 0.01);
    }

    #[test]
    fn parses_pdh_processor_instances_and_assigns_hybrid_pe_tags() {
        assert_eq!(parse_pdh_core_index("0,0"), Some(0));
        assert_eq!(parse_pdh_core_index("0,11"), Some(11));
        assert_eq!(parse_pdh_core_index("1,2"), Some(66));
        assert_eq!(parse_pdh_core_index("0,_Total"), None);

        let (p, e, kinds) = assign_core_kinds(
            6,
            &[
                (1, 0, 0b00_0011),
                (1, 0, 0b00_1100),
                (0, 0, 0b01_0000),
                (0, 0, 0b10_0000),
            ],
        );
        assert_eq!((p, e), (2, 2));
        assert_eq!(kinds, vec![2, 2, 2, 2, 1, 1]);
    }
}
