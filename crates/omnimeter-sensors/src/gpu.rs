#![allow(clippy::missing_transmute_annotations)]
//! Multi-vendor GPU telemetry:
//! * DXGI (`IDXGIAdapter3`) enumerates all NVIDIA, AMD, and Intel hardware adapters + VRAM.
//! * `nvml.dll` (dynamic runtime load) adds NVIDIA temp, util %, fan, clocks, power.
//! * `atiadlxx.dll` (dynamic AMD ADL2 runtime load) adds AMD Radeon / Ryzen APU temps
//!   (GPU edge, hotspot, SoC, CPU package), GPU activity %, power (W), and clocks (MHz).
//! * Universal Windows PDH `\GPU Engine(*)\Utilization Percentage` fallback captures live
//!   GPU engine utilization across AMD, Intel, and NVIDIA when vendor APIs omit it.

use omnimeter_ipc::shm::LiveGpu;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::time::{Duration, Instant};
use windows::core::{w, Interface};
use windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTER_PERFDATA,
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_PHYSICAL_ADAPTER_COUNT,
    D3DKMT_QUERYADAPTERINFO, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_PHYSICALADAPTERCOUNT,
};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct AdlAuxSensors {
    pub cpu_temp_c: Option<f32>,
    pub soc_temp_c: Option<f32>,
    pub package_power_w: Option<f32>,
}

// ---------- NVIDIA NVML ----------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NvmlFanSpeedInfoV1 {
    version: c_uint,
    fan: c_uint,
    speed: c_uint,
}

type NvmlDevice = *mut c_void;
type NvmlInitFn = unsafe extern "C" fn() -> c_int;
type NvmlCountFn = unsafe extern "C" fn(*mut c_uint) -> c_int;
type NvmlHandleByIndexFn = unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_int;
type NvmlGetNameFn = unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> c_int;
type NvmlGetTempFn = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int;
type NvmlGetUtilFn = unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> c_int;
type NvmlGetPowerFn = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int;
type NvmlGetClockFn = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int;
type NvmlGetMemFn = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> c_int;
type NvmlGetFanRpmFn = unsafe extern "C" fn(NvmlDevice, *mut NvmlFanSpeedInfoV1) -> c_int;

struct LibGuard(Option<HMODULE>);
impl Drop for LibGuard {
    fn drop(&mut self) {
        if let Some(lib) = self.0.take() {
            unsafe {
                let _ = FreeLibrary(lib);
            }
        }
    }
}

struct NvmlApi {
    _lib: LibGuard,
    count: NvmlCountFn,
    handle: NvmlHandleByIndexFn,
    name: NvmlGetNameFn,
    temp: NvmlGetTempFn,
    util: NvmlGetUtilFn,
    power: Option<NvmlGetPowerFn>,
    clock: Option<NvmlGetClockFn>,
    mem: Option<NvmlGetMemFn>,
    fan_rpm: Option<NvmlGetFanRpmFn>,
}

impl NvmlApi {
    unsafe fn load() -> Option<Self> {
        let mut lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
        if lib.is_none() {
            if let Some(pf) =
                std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
            {
                let candidate = std::path::PathBuf::from(pf)
                    .join("NVIDIA Corporation")
                    .join("NVSMI")
                    .join("nvml.dll");
                if omnimeter_ipc::trust::is_safe_local_executable(&candidate).is_ok() {
                    lib = LoadLibraryExW(
                        &windows::core::HSTRING::from(candidate.as_os_str()),
                        None,
                        Default::default(),
                    )
                    .ok();
                }
            }
        }
        let lib = lib?;
        let mut guard = LibGuard(Some(lib));
        let init: NvmlInitFn =
            std::mem::transmute(GetProcAddress(lib, windows::core::s!("nvmlInit_v2"))?);
        if init() != 0 {
            return None;
        }
        let api = Self {
            count: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetCount_v2"),
            )?),
            handle: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetHandleByIndex_v2"),
            )?),
            name: std::mem::transmute(GetProcAddress(lib, windows::core::s!("nvmlDeviceGetName"))?),
            temp: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetTemperature"),
            )?),
            util: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetUtilizationRates"),
            )?),
            power: GetProcAddress(lib, windows::core::s!("nvmlDeviceGetPowerUsage"))
                .map(|p| std::mem::transmute(p)),
            clock: GetProcAddress(lib, windows::core::s!("nvmlDeviceGetClockInfo"))
                .map(|p| std::mem::transmute(p)),
            mem: GetProcAddress(lib, windows::core::s!("nvmlDeviceGetMemoryInfo"))
                .map(|p| std::mem::transmute(p)),
            fan_rpm: GetProcAddress(lib, windows::core::s!("nvmlDeviceGetFanSpeedRPM"))
                .map(|p| std::mem::transmute(p)),
            _lib: LibGuard(guard.0.take()),
        };
        Some(api)
    }

    fn query_all(&self) -> Vec<LiveGpu> {
        let mut count = 0u32;
        if unsafe { (self.count)(&mut count) } != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..count.min(4) {
            let mut dev: NvmlDevice = std::ptr::null_mut();
            if unsafe { (self.handle)(i, &mut dev) } != 0 {
                continue;
            }
            let mut name_buf = [0u8; 96];
            let name = if unsafe { (self.name)(dev, name_buf.as_mut_ptr() as *mut c_char, 96) } == 0
            {
                let end = name_buf.iter().position(|&b| b == 0).unwrap_or(96);
                String::from_utf8_lossy(&name_buf[..end]).into_owned()
            } else {
                format!("NVIDIA GPU {i}")
            };
            let mut util = NvmlUtilization::default();
            let util_ok = unsafe { (self.util)(dev, &mut util) } == 0;
            let mut temp = 0u32;
            let temp_ok = unsafe { (self.temp)(dev, 0, &mut temp) } == 0;
            let mut power_mw = 0u32;
            let power_w = self
                .power
                .filter(|f| unsafe { f(dev, &mut power_mw) } == 0)
                .map_or(f32::NAN, |_| power_mw as f32 / 1000.0);
            let mut core_mhz = 0u32;
            let mut mem_mhz = 0u32;
            if let Some(f) = self.clock {
                unsafe {
                    let _ = f(dev, 0, &mut core_mhz);
                    let _ = f(dev, 2, &mut mem_mhz);
                }
            }
            let mut mem = NvmlMemory::default();
            let memory_ok = self.mem.is_some_and(|f| unsafe { f(dev, &mut mem) } == 0)
                && mem.total != 0
                && mem.total != u64::MAX
                && mem.used <= mem.total;
            let mut fan_rpm = 0u32;
            if let Some(f) = self.fan_rpm {
                let mut info = NvmlFanSpeedInfoV1 {
                    version: (std::mem::size_of::<NvmlFanSpeedInfoV1>() as u32) | (1u32 << 24),
                    fan: 0,
                    speed: 0,
                };
                if unsafe { f(dev, &mut info) } == 0 && (1..=15_000).contains(&info.speed) {
                    fan_rpm = info.speed;
                }
            }
            out.push(LiveGpu {
                name,
                util_3d_pct: if util_ok && util.gpu <= 100 {
                    util.gpu as f32
                } else {
                    -1.0
                },
                temp_c: if temp_ok && (1..=150).contains(&temp) {
                    temp as f32
                } else {
                    f32::NAN
                },
                power_w,
                fan_rpm,
                core_mhz,
                mem_mhz,
                vram_used_bytes: if memory_ok { mem.used } else { u64::MAX },
                vram_total_bytes: if memory_ok { mem.total } else { 0 },
                ..Default::default()
            });
        }
        out
    }
}

// ---------- AMD ADL2 (`atiadlxx.dll`) ----------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdlSingleSensorData {
    supported: c_int,
    value: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlPmLogDataOutput {
    size: c_int,
    sensors: [AdlSingleSensorData; 256],
}

impl Default for AdlPmLogDataOutput {
    fn default() -> Self {
        Self {
            size: std::mem::size_of::<Self>() as c_int,
            sensors: [AdlSingleSensorData::default(); 256],
        }
    }
}

type AdlMallocCb = unsafe extern "C" fn(c_int) -> *mut c_void;
type Adl2CreateFn = unsafe extern "C" fn(AdlMallocCb, c_int, *mut *mut c_void) -> c_int;
type Adl2DestroyFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type Adl2PmLogFn = unsafe extern "C" fn(*mut c_void, c_int, *mut AdlPmLogDataOutput) -> c_int;
type Adl2OdnTempFn = unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut c_int) -> c_int;

unsafe extern "C" fn adl_malloc(size: c_int) -> *mut c_void {
    let layout = std::alloc::Layout::from_size_align(size.max(1) as usize, 8)
        .unwrap_or_else(|_| std::alloc::Layout::new::<u64>());
    std::alloc::alloc_zeroed(layout) as *mut c_void
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlAdapterInfo {
    size: i32,
    index: i32,
    udid: [c_char; 256],
    bus: i32,
    device: i32,
    function: i32,
    vendor: i32,
    name: [c_char; 256],
    display: [c_char; 256],
    present: i32,
    exists: i32,
    driver_path: [c_char; 256],
    driver_path_ext: [c_char; 256],
    pnp: [c_char; 256],
    os_display_index: i32,
}
type AdlCountFn = unsafe extern "C" fn(*mut c_void, *mut i32) -> i32;
type AdlInfoFn = unsafe extern "C" fn(*mut c_void, *mut AdlAdapterInfo, i32) -> i32;

struct AdlApi {
    _lib: LibGuard,
    ctx: *mut c_void,
    destroy: Adl2DestroyFn,
    pmlog: Option<Adl2PmLogFn>,
    odn_temp: Option<Adl2OdnTempFn>,
    count: AdlCountFn,
    info: AdlInfoFn,
}

impl AdlApi {
    unsafe fn load() -> Option<Self> {
        let lib = LoadLibraryExW(w!("atiadlxx.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let mut guard = LibGuard(Some(lib));
        let create: Adl2CreateFn = std::mem::transmute(GetProcAddress(
            lib,
            windows::core::s!("ADL2_Main_Control_Create"),
        )?);
        let destroy: Adl2DestroyFn = std::mem::transmute(GetProcAddress(
            lib,
            windows::core::s!("ADL2_Main_Control_Destroy"),
        )?);
        let mut ctx: *mut c_void = std::ptr::null_mut();
        if create(adl_malloc, 1, &mut ctx) != 0 || ctx.is_null() {
            return None;
        }
        let count: AdlCountFn =
            match GetProcAddress(lib, windows::core::s!("ADL2_Adapter_NumberOfAdapters_Get")) {
                Some(sym) => std::mem::transmute(sym),
                None => {
                    let _ = destroy(ctx);
                    return None;
                }
            };
        let info: AdlInfoFn =
            match GetProcAddress(lib, windows::core::s!("ADL2_Adapter_AdapterInfo_Get")) {
                Some(sym) => std::mem::transmute(sym),
                None => {
                    let _ = destroy(ctx);
                    return None;
                }
            };
        Some(Self {
            ctx,
            destroy,
            count,
            info,
            pmlog: GetProcAddress(lib, windows::core::s!("ADL2_New_QueryPMLogData_Get"))
                .map(|p| std::mem::transmute(p)),
            odn_temp: GetProcAddress(lib, windows::core::s!("ADL2_OverdriveN_Temperature_Get"))
                .map(|p| std::mem::transmute(p)),
            _lib: LibGuard(guard.0.take()),
        })
    }

    fn query(&self, devices: &[(LiveGpu, String)]) -> (Vec<LiveGpu>, AdlAuxSensors) {
        let mut count = 0;
        if unsafe { (self.count)(self.ctx, &mut count) } != 0 || !(1..=64).contains(&count) {
            return (Vec::new(), AdlAuxSensors::default());
        }
        let mut adapters: Vec<AdlAdapterInfo> = (0..count)
            .map(|_| {
                let mut a: AdlAdapterInfo = unsafe { std::mem::zeroed() };
                a.size = std::mem::size_of::<AdlAdapterInfo>() as i32;
                a
            })
            .collect();
        let bytes = std::mem::size_of_val(adapters.as_slice()) as i32;
        if unsafe { (self.info)(self.ctx, adapters.as_mut_ptr(), bytes) } != 0 {
            return (Vec::new(), AdlAuxSensors::default());
        }
        adapters.retain(|a| a.present != 0 && (a.vendor == 1002 || a.vendor == 0x1002));
        adapters.sort_by_key(|a| (a.bus, a.device, a.function));
        adapters.dedup_by_key(|a| (a.bus, a.device, a.function));
        let adl_entries: Vec<(i32, String)> = adapters
            .iter()
            .map(|a| {
                let end = a.name.iter().position(|&b| b == 0).unwrap_or(a.name.len());
                let name = String::from_utf8_lossy(
                    &a.name[..end].iter().map(|&b| b as u8).collect::<Vec<_>>(),
                )
                .trim()
                .to_string();
                (a.index, name)
            })
            .collect();
        let matching = match_adl_adapters(&adl_entries, devices);
        let mut gpus = Vec::new();
        let mut processor_sources = Vec::new();
        for (index, name) in &matching {
            let (gpu, aux) = self.read_adapter(*index, name);
            if let Some(gpu) = gpu {
                gpus.push(gpu);
            }
            if aux.cpu_temp_c.is_some() || aux.package_power_w.is_some() || aux.soc_temp_c.is_some()
            {
                processor_sources.push(aux);
            }
        }
        // Even if DXGI adapter matching is ambiguous, still read APU/CPU auxiliary telemetry
        // from active unique physical AMD adapters once (e.g., virtual display clones).
        if processor_sources.is_empty() {
            for (index, name) in &adl_entries {
                if matching.iter().any(|(idx, _)| idx == index) {
                    continue;
                }
                let (_, aux) = self.read_adapter(*index, name);
                if aux.cpu_temp_c.is_some()
                    || aux.package_power_w.is_some()
                    || aux.soc_temp_c.is_some()
                {
                    processor_sources.push(aux);
                }
            }
        }
        let aux = processor_sources
            .iter()
            .copied()
            .find(|a| a.cpu_temp_c.is_some())
            .or_else(|| processor_sources.first().copied())
            .unwrap_or_default();
        (gpus, aux)
    }

    fn read_adapter(
        &self,
        adapter_index: i32,
        adapter_name: &str,
    ) -> (Option<LiveGpu>, AdlAuxSensors) {
        let mut gpu = LiveGpu {
            name: adapter_name.to_owned(),
            util_3d_pct: -1.0,
            ..Default::default()
        };
        let mut aux = AdlAuxSensors::default();
        let mut any = false;

        if let Some(pm) = self.pmlog {
            let mut out = AdlPmLogDataOutput::default();
            if unsafe { pm(self.ctx, adapter_index, &mut out) } == 0 {
                any = true;
                let s = |ix: usize| -> Option<i32> {
                    let entry = out.sensors.get(ix)?;
                    (entry.supported != 0).then_some(entry.value)
                };
                if let Some(clk) = s(1) {
                    if clk >= 0 {
                        gpu.core_mhz = clk as u32;
                    }
                }
                if let Some(mclk) = s(2) {
                    if mclk >= 0 {
                        gpu.mem_mhz = mclk as u32;
                    }
                }
                if let Some(t) = s(28).filter(|t| (1..=125).contains(t)).or_else(|| s(8)) {
                    if (1..=125).contains(&t) {
                        gpu.temp_c = t as f32;
                    }
                }
                if let Some(hs) = s(27) {
                    if (1..=130).contains(&hs) {
                        gpu.hotspot_c = hs as f32;
                    }
                }
                if let Some(rpm) = s(14) {
                    if rpm >= 0 {
                        gpu.fan_rpm = rpm as u32;
                    }
                }
                if let Some(act) = s(19).filter(|v| (0..=100).contains(v)) {
                    gpu.util_3d_pct = act as f32;
                }
                if let Some(pw) = s(30).or_else(|| s(23)) {
                    if (0..=600).contains(&pw) {
                        gpu.power_w = pw as f32;
                    }
                }
                if let Some(asic_pw) = s(33) {
                    if (0..=600).contains(&asic_pw) {
                        aux.package_power_w = Some(asic_pw as f32);
                    }
                }
                if let Some(soc_t) = s(29) {
                    if (1..=125).contains(&soc_t) {
                        aux.soc_temp_c = Some(soc_t as f32);
                    }
                }
                if let Some(cpu_t) = s(32) {
                    if (1..=125).contains(&cpu_t) {
                        aux.cpu_temp_c = Some(cpu_t as f32);
                    }
                }
            }
        }

        if !gpu.temp_c.is_finite() || gpu.temp_c <= 0.0 {
            if let Some(odn) = self.odn_temp {
                let mut milli_c = 0i32;
                if unsafe { odn(self.ctx, adapter_index, 1, &mut milli_c) } == 0 {
                    let c = milli_c as f32 / 1000.0;
                    if (1.0..=125.0).contains(&c) {
                        gpu.temp_c = c;
                        any = true;
                    }
                }
            }
        }

        (any.then_some(gpu), aux)
    }
}

fn match_adl_adapters(
    adl_entries: &[(i32, String)],
    devices: &[(LiveGpu, String)],
) -> Vec<(i32, String)> {
    let mut amd_dxgi_names: Vec<String> = devices
        .iter()
        .filter_map(|(g, _)| {
            let trimmed = g.name.trim();
            let low = trimmed.to_ascii_lowercase();
            (low.contains("amd") || low.contains("radeon")).then(|| trimmed.to_string())
        })
        .collect();
    amd_dxgi_names.sort_by_key(|n| n.to_ascii_lowercase());
    amd_dxgi_names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let single_amd_fallback = adl_entries.len() == 1 && amd_dxgi_names.len() == 1;

    adl_entries
        .iter()
        .filter_map(|(index, adl_name)| {
            let adl_same_name_count = adl_entries
                .iter()
                .filter(|(_, other)| other.eq_ignore_ascii_case(adl_name))
                .count();
            if adl_same_name_count != 1 {
                return None;
            }
            if let Some((dxgi_gpu, _)) = devices
                .iter()
                .find(|(g, _)| g.name.trim().eq_ignore_ascii_case(adl_name))
            {
                Some((*index, dxgi_gpu.name.clone()))
            } else if single_amd_fallback {
                Some((*index, amd_dxgi_names[0].clone()))
            } else {
                None
            }
        })
        .collect()
}

impl Drop for AdlApi {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe {
                let _ = (self.destroy)(self.ctx);
            }
            self.ctx = std::ptr::null_mut();
        }
    }
}

// ---------- Universal PDH `\GPU Engine` Utilization ----------

struct PdhGpuUtil {
    query: isize,
    counter: isize,
    ded_mem_counter: isize,
    shared_mem_counter: isize,
}

unsafe fn pdh_read_counter_array(counter: isize) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    if counter == 0 {
        return out;
    }
    let mut buf_sz = 0u32;
    let mut item_count = 0u32;
    let _ =
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut buf_sz, &mut item_count, None);
    if buf_sz == 0 {
        return out;
    }
    let mut raw = vec![0u8; buf_sz as usize];
    for _ in 0..3 {
        let mut sz = raw.len() as u32;
        item_count = 0;
        let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut sz,
            &mut item_count,
            Some(items_ptr),
        );
        if status == 0 {
            for item in std::slice::from_raw_parts(items_ptr, item_count as usize) {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue;
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                let name = item.szName.to_string().unwrap_or_default();
                if !name.is_empty() {
                    out.push((name, val));
                }
            }
            return out;
        }
        if status == 0x8000_07D2 || sz > raw.len() as u32 {
            raw.resize((sz as usize).max(raw.len() * 2), 0);
            continue;
        }
        break;
    }
    out
}

impl PdhGpuUtil {
    fn open() -> Option<Self> {
        let mut query = 0isize;
        let mut counter = 0isize;
        let mut ded_mem_counter = 0isize;
        let mut shared_mem_counter = 0isize;
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(
                query,
                w!(r"\GPU Engine(*)\Utilization Percentage"),
                0,
                &mut counter,
            ) != 0
            {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhAddEnglishCounterW(
                query,
                w!(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                0,
                &mut ded_mem_counter,
            );
            let _ = PdhAddEnglishCounterW(
                query,
                w!(r"\GPU Adapter Memory(*)\Shared Usage"),
                0,
                &mut shared_mem_counter,
            );
            let _ = PdhCollectQueryData(query);
        }
        Some(Self {
            query,
            counter,
            ded_mem_counter,
            shared_mem_counter,
        })
    }

    /// Returns total utilization & system-wide GPU memory grouped by adapter LUID string.
    fn sample_by_luid(&self) -> HashMap<String, PdhGpuBreakdown> {
        let mut map: HashMap<String, PdhGpuBreakdown> = HashMap::new();
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return map;
            }
            // Sum per (luid, engine) first, then collect max 3D/overall + Copy/Encode/Decode per LUID.
            let mut eng_sums: HashMap<(String, String), f32> = HashMap::new();
            for (name, val) in pdh_read_counter_array(self.counter) {
                let Some(luid) = extract_between(&name, "luid_", "_phys_") else {
                    continue;
                };
                let Some((_, eng)) = name.split_once("_phys_") else {
                    continue;
                };
                let luid = luid.to_ascii_lowercase();
                let eng = eng.to_string();
                *eng_sums.entry((luid, eng)).or_insert(0.0) += val as f32;
            }
            for ((luid, eng), sum) in eng_sums {
                let capped = sum.clamp(0.0, 100.0);
                let cur = map.entry(luid).or_default();
                cur.max_any = cur.max_any.max(capped);
                let eng_kind = eng.rsplit('_').next().unwrap_or("");
                if eng_kind.starts_with("Copy") {
                    cur.copy = cur.copy.max(capped);
                } else if eng_kind.contains("Encode") {
                    cur.encode = cur.encode.max(capped);
                } else if eng_kind.contains("Decode") {
                    cur.decode = cur.decode.max(capped);
                }
            }
            for (name, val) in pdh_read_counter_array(self.ded_mem_counter) {
                let Some(luid) = extract_between(&name, "luid_", "_phys_") else {
                    continue;
                };
                let bytes = val.max(0.0) as u64;
                let cur = map.entry(luid.to_ascii_lowercase()).or_default();
                cur.dedicated_used_bytes = Some(cur.dedicated_used_bytes.unwrap_or(0).max(bytes));
            }
            for (name, val) in pdh_read_counter_array(self.shared_mem_counter) {
                let Some(luid) = extract_between(&name, "luid_", "_phys_") else {
                    continue;
                };
                let bytes = val.max(0.0) as u64;
                let cur = map.entry(luid.to_ascii_lowercase()).or_default();
                cur.shared_used_bytes = Some(cur.shared_used_bytes.unwrap_or(0).max(bytes));
            }
        }
        map
    }
}

#[derive(Clone, Copy, Default)]
struct PdhGpuBreakdown {
    max_any: f32,
    copy: f32,
    encode: f32,
    decode: f32,
    dedicated_used_bytes: Option<u64>,
    shared_used_bytes: Option<u64>,
}

impl Drop for PdhGpuUtil {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

fn extract_between(haystack: &str, start: &str, end: &str) -> Option<String> {
    let s = haystack.find(start)? + start.len();
    let rest = &haystack[s..];
    let e = rest.find(end)?;
    Some(rest[..e].to_string())
}

pub struct GpuSampler {
    nvml: Option<NvmlApi>,
    nvml_checked_at: Option<Instant>,
    adl: Option<AdlApi>,
    adl_checked_at: Option<Instant>,
    pdh: Option<PdhGpuUtil>,
    last_aux: AdlAuxSensors,
}

impl Default for GpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuSampler {
    pub fn new() -> Self {
        Self {
            nvml: None,
            nvml_checked_at: None,
            adl: None,
            adl_checked_at: None,
            pdh: PdhGpuUtil::open(),
            last_aux: AdlAuxSensors::default(),
        }
    }

    pub fn aux_sensors(&self) -> AdlAuxSensors {
        self.last_aux
    }

    pub fn sample(&mut self) -> Vec<LiveGpu> {
        self.sample_with_policy(false)
    }

    /// Samples GPUs while honoring `prefer_low_power` (Battery DC / Eco mode) to avoid waking
    /// sleeping discrete GPUs (RTD3 / D3cold) via NVML or `D3DKMTQueryAdapterInfo` when PDH shows idle.
    pub fn sample_with_policy(&mut self, prefer_low_power: bool) -> Vec<LiveGpu> {
        // Sample OS-cached PDH GPU counters first (zero hardware wake on asleep discrete GPUs).
        let pdh_map = self.pdh.as_ref().map(|p| p.sample_by_luid());
        let (mut gpus_with_luid, vendors) =
            dxgi_adapters_with_policy(pdh_map.as_ref(), prefer_low_power);

        // Apply system-wide PDH adapter memory before vendor API overrides (never use process-local DXGI alone when PDH is available).
        if let Some(ref map) = pdh_map {
            for (g, luid) in &mut gpus_with_luid {
                if let Some(u) = map.get(luid) {
                    if let Some(ded) = u.dedicated_used_bytes {
                        g.vram_used_bytes = if g.vram_total_bytes > 0 {
                            ded.min(g.vram_total_bytes)
                        } else {
                            ded
                        };
                    }
                    if let Some(shared) = u.shared_used_bytes {
                        g.shared_used_bytes = shared;
                    }
                }
            }
        }

        let no_dxgi_inventory = gpus_with_luid.is_empty();
        let multi_gpu = gpus_with_luid.len() > 1;
        let nv_idle_on_hybrid = prefer_low_power
            && multi_gpu
            && pdh_map.as_ref().is_some_and(|map| {
                gpus_with_luid
                    .iter()
                    .zip(&vendors)
                    .filter(|(_, v)| **v == 0x10de)
                    .all(|((_, luid), _)| map.get(luid).is_none_or(|u| u.max_any <= 0.25))
            });
        if (vendors.contains(&0x10de) || no_dxgi_inventory)
            && !nv_idle_on_hybrid
            && self.nvml.is_none()
            && self
                .nvml_checked_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.nvml_checked_at = Some(Instant::now());
            self.nvml = unsafe { NvmlApi::load() };
        }
        if let Some(nvml) = (!nv_idle_on_hybrid && (vendors.contains(&0x10de) || no_dxgi_inventory))
            .then_some(self.nvml.as_ref())
            .flatten()
        {
            let vendor_gpus = nvml.query_all();
            let nvidia_dxgi_count = vendors.iter().filter(|&&v| v == 0x10de).count();
            for n in &vendor_gpus {
                let exact = gpus_with_luid
                    .iter()
                    .filter(|(g, _)| g.name.eq_ignore_ascii_case(&n.name))
                    .count();
                let unique_vendor_name = vendor_gpus
                    .iter()
                    .filter(|g| g.name.eq_ignore_ascii_case(&n.name))
                    .count()
                    == 1;
                let single_nv_fallback =
                    exact == 0 && vendor_gpus.len() == 1 && nvidia_dxgi_count == 1;
                if exact > 1 || !unique_vendor_name {
                    continue;
                }
                let matched = if exact == 1 {
                    gpus_with_luid
                        .iter_mut()
                        .find(|(g, _)| g.name.eq_ignore_ascii_case(&n.name))
                } else if single_nv_fallback {
                    gpus_with_luid
                        .iter_mut()
                        .zip(vendors.iter())
                        .find(|(_, &v)| v == 0x10de)
                        .map(|(pair, _)| pair)
                } else {
                    None
                };
                if let Some((existing, _)) = matched {
                    existing.util_3d_pct = n.util_3d_pct;
                    if n.temp_c.is_finite() && n.temp_c > 0.0 {
                        existing.temp_c = n.temp_c;
                    }
                    if n.power_w.is_finite() && n.power_w >= 0.0 {
                        existing.power_w = n.power_w;
                    }
                    if n.fan_rpm > 0 {
                        existing.fan_rpm = n.fan_rpm;
                    }
                    if n.core_mhz > 0 {
                        existing.core_mhz = n.core_mhz;
                    }
                    if n.mem_mhz > 0 {
                        existing.mem_mhz = n.mem_mhz;
                    }
                    if n.vram_total_bytes > 0 {
                        existing.vram_used_bytes = n.vram_used_bytes;
                        existing.vram_total_bytes = n.vram_total_bytes;
                    }
                } else if no_dxgi_inventory {
                    gpus_with_luid.push((n.clone(), String::new()));
                }
            }
        }

        self.last_aux = AdlAuxSensors::default();
        // Skip waking an idle discrete Radeon GPU on Intel+AMD or dual-AMD (APU+dGPU) hybrid laptops.
        let min_vram = gpus_with_luid
            .iter()
            .map(|(g, _)| g.vram_total_bytes)
            .min()
            .unwrap_or(0);
        let has_discrete_amd = gpus_with_luid.iter().zip(&vendors).any(|((g, _), v)| {
            *v == 0x1002 && is_discrete_candidate(*v, g.vram_total_bytes, multi_gpu, min_vram)
        });
        let amd_dgpu_idle_on_hybrid = prefer_low_power
            && multi_gpu
            && (vendors.contains(&0x8086) || has_discrete_amd)
            && pdh_map.as_ref().is_some_and(|map| {
                gpus_with_luid
                    .iter()
                    .zip(&vendors)
                    .filter(|((g, _), v)| {
                        **v == 0x1002
                            && (vendors.contains(&0x8086)
                                || is_discrete_candidate(
                                    **v,
                                    g.vram_total_bytes,
                                    multi_gpu,
                                    min_vram,
                                ))
                    })
                    .all(|((_, luid), _)| map.get(luid).is_none_or(|u| u.max_any <= 0.25))
            });
        if vendors.contains(&0x1002)
            && !amd_dgpu_idle_on_hybrid
            && self.adl.is_none()
            && self
                .adl_checked_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.adl_checked_at = Some(Instant::now());
            self.adl = unsafe { AdlApi::load() };
        }
        if let Some(adl) = (!amd_dgpu_idle_on_hybrid && vendors.contains(&0x1002))
            .then_some(self.adl.as_ref())
            .flatten()
        {
            let (amd_gpu, aux) = adl.query(&gpus_with_luid);
            self.last_aux = aux;
            for a in amd_gpu {
                for (existing, _) in gpus_with_luid
                    .iter_mut()
                    .filter(|(g, _)| g.name.trim().eq_ignore_ascii_case(a.name.trim()))
                {
                    if a.temp_c.is_finite() && a.temp_c > 0.0 {
                        existing.temp_c = a.temp_c;
                    }
                    if (!existing.hotspot_c.is_finite() || existing.hotspot_c <= 0.0)
                        && a.hotspot_c.is_finite()
                        && a.hotspot_c > 0.0
                    {
                        existing.hotspot_c = a.hotspot_c;
                    }
                    if existing.core_mhz == 0 {
                        existing.core_mhz = a.core_mhz;
                    }
                    if a.mem_mhz > 0 {
                        existing.mem_mhz = a.mem_mhz;
                    }
                    if (!existing.power_w.is_finite() || existing.power_w <= 0.0)
                        && a.power_w.is_finite()
                        && a.power_w >= 0.0
                    {
                        existing.power_w = a.power_w;
                    }
                    if existing.util_3d_pct < 0.0 && a.util_3d_pct >= 0.0 {
                        existing.util_3d_pct = a.util_3d_pct;
                    }
                    if a.fan_rpm > 0 {
                        existing.fan_rpm = a.fan_rpm;
                    }
                }
            }
        }

        if let Some(map) = pdh_map {
            for (g, luid) in &mut gpus_with_luid {
                if let Some(&u) = map.get(luid) {
                    if g.util_3d_pct < 0.0 {
                        g.util_3d_pct = u.max_any;
                    }
                    g.util_copy_pct = u.copy;
                    g.util_encode_pct = u.encode;
                    g.util_decode_pct = u.decode;
                }
            }
        }

        gpus_with_luid.into_iter().map(|(g, _)| g).collect()
    }
}

fn valid_used_vram(gpu: &LiveGpu) -> u64 {
    if gpu.vram_used_bytes == u64::MAX {
        0
    } else {
        gpu.vram_used_bytes
    }
}

/// Picks the preferred or most active discrete GPU instead of blindly taking iGPU `#0`
/// or a Virtual Display Driver LUID clone with tied total VRAM.
pub fn select_gpu<'a>(gpus: &'a [LiveGpu], preferred_name: &str) -> Option<(usize, &'a LiveGpu)> {
    if gpus.is_empty() {
        return None;
    }
    let pref = preferred_name.trim();
    if !pref.is_empty() {
        if let Some(found) = gpus
            .iter()
            .enumerate()
            .filter(|(_, g)| g.name.eq_ignore_ascii_case(pref))
            .max_by(|(ia, ga), (ib, gb)| {
                ga.util_3d_pct
                    .total_cmp(&gb.util_3d_pct)
                    .then_with(|| valid_used_vram(ga).cmp(&valid_used_vram(gb)))
                    .then_with(|| ib.cmp(ia))
            })
        {
            return Some(found);
        }
    }
    if let Some(active) = gpus
        .iter()
        .enumerate()
        .filter(|(_, g)| g.util_3d_pct >= 2.0)
        .max_by(|(ia, ga), (ib, gb)| {
            ga.util_3d_pct
                .total_cmp(&gb.util_3d_pct)
                .then_with(|| valid_used_vram(ga).cmp(&valid_used_vram(gb)))
                .then_with(|| ib.cmp(ia))
        })
    {
        return Some(active);
    }
    gpus.iter().enumerate().max_by(|(ia, ga), (ib, gb)| {
        ga.vram_total_bytes
            .cmp(&gb.vram_total_bytes)
            .then_with(|| valid_used_vram(ga).cmp(&valid_used_vram(gb)))
            .then_with(|| ib.cmp(ia))
    })
}

fn read_windows_gpu_sensors(luid: windows::Win32::Foundation::LUID, gpu: &mut LiveGpu) {
    let mut adapter = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: luid,
        ..Default::default()
    };
    unsafe {
        if !D3DKMTOpenAdapterFromLuid(&mut adapter).is_ok() {
            return;
        }
        let mut count = D3DKMT_PHYSICAL_ADAPTER_COUNT::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: adapter.hAdapter,
            Type: KMTQAITYPE_PHYSICALADAPTERCOUNT,
            pPrivateDriverData: std::ptr::from_mut(&mut count).cast(),
            PrivateDriverDataSize: std::mem::size_of_val(&count) as u32,
        };
        if D3DKMTQueryAdapterInfo(&mut query).is_ok() && count.Count == 1 {
            let mut data = D3DKMT_ADAPTER_PERFDATA::default();
            query.Type = KMTQAITYPE_ADAPTERPERFDATA;
            query.pPrivateDriverData = std::ptr::from_mut(&mut data).cast();
            query.PrivateDriverDataSize = std::mem::size_of_val(&data) as u32;
            if D3DKMTQueryAdapterInfo(&mut query).is_ok() {
                apply_windows_performance(gpu, &data);
            }
        }
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: adapter.hAdapter,
        });
    }
}

fn apply_windows_performance(gpu: &mut LiveGpu, data: &D3DKMT_ADAPTER_PERFDATA) {
    if (1..=1500).contains(&data.Temperature) {
        gpu.temp_c = data.Temperature as f32 / 10.0;
    }
    if data.FanRPM != u32::MAX {
        gpu.fan_rpm = data.FanRPM;
    }
    if data.MemoryFrequency != u64::MAX {
        gpu.mem_mhz = u32::try_from(data.MemoryFrequency / 1_000_000).unwrap_or(0);
    }
    // WDDM Power is a percentage of a driver-defined limit, not watts.
}

#[cfg(test)]
#[test]
fn select_gpu_prefers_named_or_active_discrete_gpu() {
    let igpu = LiveGpu {
        name: "Intel UHD".into(),
        util_3d_pct: 1.0,
        vram_total_bytes: 128 * 1024 * 1024,
        ..Default::default()
    };
    let dgpu = LiveGpu {
        name: "RTX 4070".into(),
        util_3d_pct: 0.0,
        vram_total_bytes: 8 * 1024 * 1024 * 1024,
        ..Default::default()
    };
    let gpus = [igpu, dgpu];
    assert_eq!(select_gpu(&gpus, "").map(|(i, _)| i), Some(1));
    assert_eq!(select_gpu(&gpus, "Intel UHD").map(|(i, _)| i), Some(0));

    // Virtual Display Driver duplicate DXGI LUID: prefer higher active VRAM usage & lowest index.
    let vdd_clones = [
        LiveGpu {
            name: "AMD Radeon(TM) Graphics".into(),
            util_3d_pct: 1.0,
            vram_used_bytes: 402 * 1024 * 1024,
            vram_total_bytes: 512 * 1024 * 1024,
            ..Default::default()
        },
        LiveGpu {
            name: "AMD Radeon(TM) Graphics".into(),
            util_3d_pct: 1.0,
            vram_used_bytes: 10 * 1024 * 1024,
            vram_total_bytes: 512 * 1024 * 1024,
            ..Default::default()
        },
    ];
    assert_eq!(select_gpu(&vdd_clones, "").map(|(i, _)| i), Some(0));
    assert_eq!(
        select_gpu(&vdd_clones, "AMD Radeon(TM) Graphics").map(|(i, _)| i),
        Some(0)
    );
}

#[cfg(test)]
#[test]
fn rtd3_guard_skips_idle_discrete_gpu_hardware_probes() {
    let mut pdh = HashMap::new();
    pdh.insert(
        "0x00000000_0x00001002".into(),
        PdhGpuBreakdown {
            max_any: 0.0,
            ..Default::default()
        },
    );
    assert!(!should_probe_dgpu_hardware(
        0x10de,
        8 * 1024 * 1024 * 1024,
        512 * 1024 * 1024,
        "0x00000000_0x00001002",
        true,
        true,
        Some(&pdh)
    ));
    // When low power is off or PDH shows real work, probe proceeds.
    assert!(should_probe_dgpu_hardware(
        0x10de,
        8 * 1024 * 1024 * 1024,
        512 * 1024 * 1024,
        "0x00000000_0x00001002",
        true,
        false,
        Some(&pdh)
    ));
    pdh.get_mut("0x00000000_0x00001002").unwrap().max_any = 12.0;
    assert!(should_probe_dgpu_hardware(
        0x10de,
        8 * 1024 * 1024 * 1024,
        512 * 1024 * 1024,
        "0x00000000_0x00001002",
        true,
        true,
        Some(&pdh)
    ));

    // Dual-AMD (Ryzen APU 512 MiB + Radeon RX dGPU 8 GiB): iGPU stays probed; idle dGPU sleeps under low-power policy.
    pdh.insert(
        "0x00000000_0x00002001".into(),
        PdhGpuBreakdown {
            max_any: 0.05,
            ..Default::default()
        },
    );
    pdh.insert(
        "0x00000000_0x00002002".into(),
        PdhGpuBreakdown {
            max_any: 0.05,
            ..Default::default()
        },
    );
    assert!(should_probe_dgpu_hardware(
        0x1002,
        512 * 1024 * 1024,
        512 * 1024 * 1024,
        "0x00000000_0x00002001",
        true,
        true,
        Some(&pdh)
    ));
    assert!(!should_probe_dgpu_hardware(
        0x1002,
        8 * 1024 * 1024 * 1024,
        512 * 1024 * 1024,
        "0x00000000_0x00002002",
        true,
        true,
        Some(&pdh)
    ));
}

#[cfg(test)]
#[test]
fn windows_adapter_metrics_keep_the_reported_units() {
    let mut gpu = LiveGpu::default();
    let data = D3DKMT_ADAPTER_PERFDATA {
        Temperature: 527,
        FanRPM: 1700,
        MemoryFrequency: 1_200_000_000,
        Power: 650,
        ..Default::default()
    };
    apply_windows_performance(&mut gpu, &data);
    assert_eq!((gpu.temp_c, gpu.mem_mhz, gpu.fan_rpm), (52.7, 1200, 1700));
    assert!(gpu.power_w.is_nan());
}

#[cfg(test)]
#[test]
fn adl_matching_handles_virtual_display_duplicate_dxgi_luids() {
    let adl = vec![(0, "AMD Radeon(TM) Graphics".to_string())];
    let dxgi = vec![
        (
            LiveGpu {
                name: "AMD Radeon(TM) Graphics".into(),
                ..Default::default()
            },
            "0x00000000_0x0000c268".into(),
        ),
        (
            LiveGpu {
                name: "AMD Radeon(TM) Graphics".into(),
                ..Default::default()
            },
            "0x00000000_0x00013a30".into(),
        ),
    ];
    assert_eq!(
        match_adl_adapters(&adl, &dxgi),
        vec![(0, "AMD Radeon(TM) Graphics".to_string())]
    );

    // Slight naming difference with duplicate virtual display DXGI LUIDs still falls back cleanly.
    let adl_variant = vec![(2, "AMD Radeon Graphics".to_string())];
    assert_eq!(
        match_adl_adapters(&adl_variant, &dxgi),
        vec![(2, "AMD Radeon(TM) Graphics".to_string())]
    );

    // Two distinct physical AMD GPUs with identical names stay unmatched to avoid cross-attribution.
    let dual_identical_physical = vec![
        (0, "AMD Radeon(TM) Graphics".to_string()),
        (4, "AMD Radeon(TM) Graphics".to_string()),
    ];
    assert!(match_adl_adapters(&dual_identical_physical, &dxgi).is_empty());
}

#[cfg(test)]
#[test]
#[ignore = "samples the available Windows display drivers"]
fn compare_windows_and_selected_gpu_sensors() {
    let (native, vendors) = dxgi_adapters();
    let mut sampler = GpuSampler::new();
    let selected = sampler.sample();
    for ((gpu, luid), vendor) in native.iter().zip(vendors) {
        let measured = selected
            .iter()
            .find(|g| g.name == gpu.name)
            .expect("enumerated GPU");
        println!(
            "vendor={vendor:04x} luid={luid} {} Windows={}C selected={}C memory-clock={}MHz",
            gpu.name, gpu.temp_c, measured.temp_c, measured.mem_mhz
        );
        assert!(!measured.temp_c.is_finite() || (0.0..=150.0).contains(&measured.temp_c));
    }
    println!("CPU driver reading: {:?}", sampler.aux_sensors().cpu_temp_c);
}

#[cfg(test)]
fn dxgi_adapters() -> (Vec<(LiveGpu, String)>, Vec<u32>) {
    dxgi_adapters_with_policy(None, false)
}

fn is_discrete_candidate(
    vendor: u32,
    vram_bytes: u64,
    multi_gpu: bool,
    min_vram_bytes: u64,
) -> bool {
    if !multi_gpu {
        return false;
    }
    if vendor == 0x10de {
        return true;
    }
    if vendor == 0x1002 {
        return vram_bytes >= 2 * 1024 * 1024 * 1024
            && vram_bytes > min_vram_bytes.saturating_mul(2);
    }
    false
}

fn should_probe_dgpu_hardware(
    vendor: u32,
    vram_bytes: u64,
    min_vram_bytes: u64,
    luid_hex: &str,
    multi_gpu: bool,
    prefer_low_power: bool,
    pdh_map: Option<&HashMap<String, PdhGpuBreakdown>>,
) -> bool {
    if !(prefer_low_power && is_discrete_candidate(vendor, vram_bytes, multi_gpu, min_vram_bytes)) {
        return true;
    }
    pdh_map.is_none_or(|map| map.get(luid_hex).is_some_and(|u| u.max_any > 0.25))
}

fn dxgi_adapters_with_policy(
    pdh_map: Option<&HashMap<String, PdhGpuBreakdown>>,
    prefer_low_power: bool,
) -> (Vec<(LiveGpu, String)>, Vec<u32>) {
    let mut raw = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return (Vec::new(), Vec::new());
    };
    let mut i = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
        i += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        raw.push((adapter, desc));
    }
    let multi_gpu = raw.len() > 1;
    let min_vram_bytes = raw
        .iter()
        .map(|(_, d)| d.DedicatedVideoMemory as u64)
        .min()
        .unwrap_or(0);
    let mut vendors = Vec::with_capacity(raw.len());
    let mut out = Vec::with_capacity(raw.len());
    for (adapter, desc) in raw {
        vendors.push(desc.VendorId);
        let name = omnimeter_core::sys::from_wide(&desc.Description);
        let luid_hex = format!(
            "0x{:08x}_0x{:08x}",
            desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
        );
        let vram_bytes = desc.DedicatedVideoMemory as u64;
        let probe_hw = should_probe_dgpu_hardware(
            desc.VendorId,
            vram_bytes,
            min_vram_bytes,
            &luid_hex,
            multi_gpu,
            prefer_low_power,
            pdh_map,
        );
        let (vram_used, shared_used) = if probe_hw {
            query_dxgi_vram(&adapter)
        } else {
            (u64::MAX, 0)
        };
        let mut gpu = LiveGpu {
            name,
            util_3d_pct: -1.0,
            vram_used_bytes: vram_used,
            vram_total_bytes: desc.DedicatedVideoMemory as u64,
            shared_used_bytes: shared_used,
            ..Default::default()
        };
        if probe_hw {
            read_windows_gpu_sensors(desc.AdapterLuid, &mut gpu);
        }
        out.push((gpu, luid_hex));
    }
    (out, vendors)
}

fn query_dxgi_vram(adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> (u64, u64) {
    let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() else {
        return (u64::MAX, 0);
    };
    let mut local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    let local_used = if unsafe {
        adapter3
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local)
            .is_ok()
    } {
        local.CurrentUsage
    } else {
        u64::MAX
    };
    let mut non_local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    let shared_used = if unsafe {
        adapter3
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut non_local)
            .is_ok()
    } {
        non_local.CurrentUsage
    } else {
        u64::MAX
    };
    (local_used, shared_used)
}
