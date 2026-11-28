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
use windows::core::w;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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

struct NvmlApi {
    count: NvmlCountFn,
    handle: NvmlHandleByIndexFn,
    name: NvmlGetNameFn,
    temp: NvmlGetTempFn,
    util: NvmlGetUtilFn,
    power: Option<NvmlGetPowerFn>,
    clock: Option<NvmlGetClockFn>,
    mem: Option<NvmlGetMemFn>,
}

impl NvmlApi {
    unsafe fn load() -> Option<Self> {
        let lib = LoadLibraryW(w!("nvml.dll")).ok()?;
        let init: NvmlInitFn =
            std::mem::transmute(GetProcAddress(lib, windows::core::s!("nvmlInit_v2"))?);
        if init() != 0 {
            return None;
        }
        Some(Self {
            count: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetCount_v2"),
            )?),
            handle: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetHandleByIndex_v2"),
            )?),
            name: std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetName"),
            )?),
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
        })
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
            let name =
                if unsafe { (self.name)(dev, name_buf.as_mut_ptr() as *mut c_char, 96) } == 0 {
                    let end = name_buf.iter().position(|&b| b == 0).unwrap_or(96);
                    String::from_utf8_lossy(&name_buf[..end]).into_owned()
                } else {
                    format!("NVIDIA GPU {i}")
                };
            let mut util = NvmlUtilization::default();
            let util_ok = unsafe { (self.util)(dev, &mut util) } == 0;
            let mut temp = 0u32;
            let _ = unsafe { (self.temp)(dev, 0, &mut temp) };
            let mut power_mw = 0u32;
            let power_w = self
                .power
                .filter(|f| unsafe { f(dev, &mut power_mw) } == 0)
                .map_or(0.0, |_| power_mw as f32 / 1000.0);
            let mut core_mhz = 0u32;
            let mut mem_mhz = 0u32;
            if let Some(f) = self.clock {
                unsafe {
                    let _ = f(dev, 0, &mut core_mhz);
                    let _ = f(dev, 2, &mut mem_mhz);
                }
            }
            let mut mem = NvmlMemory::default();
            if let Some(f) = self.mem {
                unsafe {
                    let _ = f(dev, &mut mem);
                }
            }
            out.push(LiveGpu {
                name,
                util_3d_pct: if util_ok { util.gpu as f32 } else { -1.0 },
                temp_c: temp as f32,
                power_w,
                fan_rpm: 0,
                core_mhz,
                mem_mhz,
                vram_used_bytes: mem.used,
                vram_total_bytes: mem.total,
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
    let layout = std::alloc::Layout::from_size_align((size as usize).max(1), 8)
        .unwrap_or_else(|_| std::alloc::Layout::new::<u64>());
    std::alloc::alloc_zeroed(layout) as *mut c_void
}

struct AdlApi {
    ctx: *mut c_void,
    destroy: Adl2DestroyFn,
    pmlog: Option<Adl2PmLogFn>,
    odn_temp: Option<Adl2OdnTempFn>,
}

impl AdlApi {
    unsafe fn load() -> Option<Self> {
        let lib = LoadLibraryW(w!("atiadlxx.dll")).ok()?;
        let create: Adl2CreateFn =
            std::mem::transmute(GetProcAddress(lib, windows::core::s!("ADL2_Main_Control_Create"))?);
        let destroy: Adl2DestroyFn =
            std::mem::transmute(GetProcAddress(lib, windows::core::s!("ADL2_Main_Control_Destroy"))?);
        let mut ctx: *mut c_void = std::ptr::null_mut();
        if create(adl_malloc, 1, &mut ctx) != 0 || ctx.is_null() {
            return None;
        }
        Some(Self {
            ctx,
            destroy,
            pmlog: GetProcAddress(lib, windows::core::s!("ADL2_New_QueryPMLogData_Get"))
                .map(|p| std::mem::transmute(p)),
            odn_temp: GetProcAddress(lib, windows::core::s!("ADL2_OverdriveN_Temperature_Get"))
                .map(|p| std::mem::transmute(p)),
        })
    }

    fn query(&self) -> (Option<LiveGpu>, AdlAuxSensors) {
        let mut gpu = LiveGpu { util_3d_pct: -1.0, ..Default::default() };
        let mut aux = AdlAuxSensors::default();
        let mut any = false;

        if let Some(pm) = self.pmlog {
            let mut out = AdlPmLogDataOutput::default();
            if unsafe { pm(self.ctx, 0, &mut out) } == 0 {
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
                if let Some(t) = s(28).or_else(|| s(8)) {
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
                if let Some(act) = s(19) {
                    gpu.util_3d_pct = (act as f32).clamp(0.0, 100.0);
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

        if gpu.temp_c <= 0.0 {
            if let Some(odn) = self.odn_temp {
                let mut milli_c = 0i32;
                if unsafe { odn(self.ctx, 0, 1, &mut milli_c) } == 0 {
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
}

impl PdhGpuUtil {
    fn open() -> Option<Self> {
        let mut query = 0isize;
        let mut counter = 0isize;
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
            let _ = PdhCollectQueryData(query);
        }
        Some(Self { query, counter })
    }

    /// Returns total utilization grouped by adapter LUID string (e.g. `0x0000c556`) and overall peak.
    fn sample_by_luid(&self) -> (HashMap<String, f32>, f32) {
        let mut map: HashMap<String, f32> = HashMap::new();
        let mut max_any = 0.0_f32;
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (map, 0.0);
            }
            let mut buf_sz = 0u32;
            let mut item_count = 0u32;
            let _ = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut item_count,
                None,
            );
            if buf_sz == 0 || item_count == 0 {
                return (map, 0.0);
            }
            let mut raw = vec![0u8; buf_sz as usize];
            let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut item_count,
                Some(items_ptr),
            ) != 0
            {
                return (map, 0.0);
            }
            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            // Sum per (luid, engine) first, then take max across engine types for each LUID.
            let mut eng_sums: HashMap<(String, String), f32> = HashMap::new();
            for item in items {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue as f32;
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                let name = item.szName.to_string().unwrap_or_default();
                let luid = extract_between(&name, "luid_0x00000000_", "_phys_")
                    .unwrap_or_else(|| "default".into())
                    .to_ascii_lowercase();
                let eng = name
                    .rsplit("_eng_")
                    .next()
                    .unwrap_or("0")
                    .to_string();
                *eng_sums.entry((luid, eng)).or_insert(0.0) += val;
            }
            for ((luid, _), sum) in eng_sums {
                let capped = sum.clamp(0.0, 100.0);
                max_any = max_any.max(capped);
                let cur = map.entry(luid).or_insert(0.0);
                *cur = cur.max(capped);
            }
        }
        (map, max_any)
    }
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
    adl: Option<AdlApi>,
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
            nvml: unsafe { NvmlApi::load() },
            adl: unsafe { AdlApi::load() },
            pdh: PdhGpuUtil::open(),
            last_aux: AdlAuxSensors::default(),
        }
    }

    pub fn aux_sensors(&self) -> AdlAuxSensors {
        self.last_aux
    }

    pub fn sample(&mut self) -> Vec<LiveGpu> {
        let mut gpus_with_luid = dxgi_adapters();
        let pdh_map = self.pdh.as_ref().map(|p| p.sample_by_luid());

        if let Some(nvml) = &self.nvml {
            let vendor_gpus = nvml.query_all();
            for n in &vendor_gpus {
                let exact = gpus_with_luid.iter().filter(|(g, _)| g.name.eq_ignore_ascii_case(&n.name)).count();
                let single = vendor_gpus.len() == 1 && gpus_with_luid.iter().filter(|(g,_)| g.name.contains("NVIDIA")).count() == 1;
                if exact > 1 { continue; }
                if let Some((existing, _)) = gpus_with_luid
                    .iter_mut()
                    .find(|(g, _)| g.name.eq_ignore_ascii_case(&n.name) || (single && g.name.contains("NVIDIA")))
                {
                    existing.util_3d_pct = n.util_3d_pct;
                    existing.temp_c = n.temp_c;
                    existing.power_w = n.power_w;
                    existing.fan_rpm = n.fan_rpm;
                    existing.core_mhz = n.core_mhz;
                    existing.mem_mhz = n.mem_mhz;
                    if n.vram_total_bytes > 0 {
                        existing.vram_used_bytes = n.vram_used_bytes;
                    }
                    if n.vram_total_bytes > 0 {
                        existing.vram_total_bytes = n.vram_total_bytes;
                    }
                } else if !gpus_with_luid.iter().any(|(g,_)| g.name.contains("NVIDIA")) {
                    gpus_with_luid.push((n.clone(), String::new()));
                }
            }
        }

        if let Some(adl) = &self.adl {
            let (amd_gpu, aux) = adl.query();
            self.last_aux = aux;
            if let Some(a) = amd_gpu {
                if let Some((existing, _)) = gpus_with_luid.iter_mut().find(|(g, _)| {
                    g.name.contains("AMD") || g.name.contains("Radeon")
                }) {
                    if existing.temp_c <= 0.0 {
                        existing.temp_c = a.temp_c;
                    }
                    if existing.hotspot_c <= 0.0 {
                        existing.hotspot_c = a.hotspot_c;
                    }
                    if existing.core_mhz == 0 {
                        existing.core_mhz = a.core_mhz;
                    }
                    if existing.mem_mhz == 0 {
                        existing.mem_mhz = a.mem_mhz;
                    }
                    if existing.power_w <= 0.0 {
                        existing.power_w = a.power_w;
                    }
                    if existing.util_3d_pct < 0.0 && a.util_3d_pct >= 0.0 {
                        existing.util_3d_pct = a.util_3d_pct;
                    }
                    if existing.fan_rpm == 0 {
                        existing.fan_rpm = a.fan_rpm;
                    }
                }
            }
        }

        if let Some((map, max_any)) = pdh_map {
            let gpu_count = gpus_with_luid.len();
            for (g, luid) in &mut gpus_with_luid {
                if g.util_3d_pct < 0.0 {
                    if let Some(&u) = map.get(luid) {
                        g.util_3d_pct = u;
                    } else if gpu_count == 1 && !map.is_empty() {
                        g.util_3d_pct = max_any;
                    }
                }
            }
        }

        gpus_with_luid.into_iter().map(|(g, _)| g).collect()
    }
}

fn dxgi_adapters() -> Vec<(LiveGpu, String)> {
    let mut out = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return out;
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
        let name = omnimeter_core::sys::from_wide(&desc.Description);
        let luid_hex = format!("0x{:08x}", desc.AdapterLuid.LowPart);
        out.push((
            LiveGpu {
                name,
                util_3d_pct: -1.0,
                vram_used_bytes: u64::MAX,
                vram_total_bytes: desc.DedicatedVideoMemory as u64,
                shared_used_bytes: 0,
                ..Default::default()
            },
            luid_hex,
        ));
    }
    out
}
