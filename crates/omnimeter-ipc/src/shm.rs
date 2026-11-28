//! Live telemetry ring buffer (`Local\OmniMeter.Bus.v1`) shared from the
//! background agent to `omnimeter-studio`.

use crate::{get_wide, instance_suffix, set_wide};
use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};

/// One hour of 1-second samples (3,600 entries).
pub const RING_CAP: usize = 3600;
/// Maximum live active apps streamed per tick.
pub const LIVE_APPS_CAP: usize = 64;
/// Maximum GPUs tracked in live telemetry.
pub const MAX_GPUS: usize = 4;
/// Maximum physical drives tracked in live telemetry.
pub const MAX_DISKS: usize = 8;
/// Maximum per-core CPU percentages stored inline.
pub const MAX_CORES: usize = 128;

const BUS_MAGIC: u32 = 0x4F4D_4231; // "OMB1"
const BUS_VERSION: u32 = 2;

pub const UNAVAILABLE_INTERFACE: u32 = 1 << 8;
pub const VALID_INTERNET: u32 = 1 << 0;
pub const VALID_PING: u32 = 1 << 1;
pub const VALID_GPU: u32 = 1 << 2;
pub const VALID_BATTERY: u32 = 1 << 3;
pub const VALID_WIFI: u32 = 1 << 4;
pub const VALID_PAWNIO_TEMPS: u32 = 1 << 5;
pub const VALID_BATTERY_HEALTH: u32 = 1 << 6;
pub const VALID_THERMAL: u32 = 1 << 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum AppsServiceState {
    #[default]
    Off = 0,
    Counting = 1,
    Error = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum StudioPage {
    #[default]
    Overview = 1,
    Activity = 2,
    History = 3,
    Diagnostics = 4,
    Designer = 5,
    Settings = 6,
    Hardware = 7,
}

impl StudioPage {
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "activity" | "apps" => Self::Activity,
            "history" => Self::History,
            "diagnostics" | "net" => Self::Diagnostics,
            "hardware" | "health" | "specs" | "system" => Self::Hardware,
            "designer" => Self::Designer,
            "settings" => Self::Settings,
            _ => Self::Overview,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Activity => "activity",
            Self::History => "history",
            Self::Diagnostics => "diagnostics",
            Self::Hardware => "hardware",
            Self::Designer => "designer",
            Self::Settings => "settings",
        }
    }
}

/// Strictly `#[repr(C)]` POD sample (zero `Option<T>` fields).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TelemetrySample {
    /// Unix epoch milliseconds.
    pub timestamp_ms: i64,
    /// Bitmask of `VALID_*` flags.
    pub valid_mask: u32,
    pub _pad: u32,
    /// Adapter L2 download & upload (bytes/sec).
    pub net_down_bps: f32,
    pub net_up_bps: f32,
    /// ETW L4 internet-only download & upload (bytes/sec, valid if `VALID_INTERNET`).
    pub wan_down_bps: f32,
    pub wan_up_bps: f32,
    /// Aggregate CPU utilization (%) and effective clock (MHz).
    pub cpu_pct: f32,
    pub cpu_mhz: f32,
    /// CPU package temperature (°C) and power (Watts), if available.
    pub cpu_temp_c: f32,
    pub cpu_power_w: f32,
    /// SoC / Uncore, Board/ACPI TZ, and max NVMe temperatures (°C).
    pub soc_temp_c: f32,
    pub board_temp_c: f32,
    pub nvme_max_temp_c: f32,
    pub gpu_hotspot_c: f32,
    /// RAM used (bytes) and total physical RAM (bytes).
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    /// Primary GPU utilization (%), temperature (°C), power (W), clock (MHz), VRAM used/total (bytes).
    pub gpu_pct: f32,
    pub gpu_temp_c: f32,
    pub gpu_power_w: f32,
    pub gpu_core_mhz: u32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    /// Total physical disk read/write throughput (bytes/sec).
    pub disk_read_bps: f32,
    pub disk_write_bps: f32,
    /// Gateway / primary internet RTT (ms) & jitter (ms).
    pub ping_ms: f32,
    pub jitter_ms: f32,
    pub packet_loss_pct: f32,
    /// Battery charge % (0..=100), signed power rate (Watts, negative = discharging),
    /// hardware health % (Full/Design * 100), temperature (°C), voltage (V), cycles & capacities.
    pub battery_pct: f32,
    pub battery_watts: f32,
    pub battery_health_pct: f32,
    pub battery_temp_c: f32,
    pub battery_voltage_v: f32,
    pub battery_cycles: u32,
    pub battery_design_mwh: u32,
    pub battery_full_mwh: u32,
    pub battery_remaining_mwh: u32,
    pub battery_life_secs: u32,
    pub battery_ac_online: u32,
    pub battery_charging: u32,
}

impl TelemetrySample {
    pub fn net_speeds(&self, exclude_lan: bool) -> Option<[f32; 2]> {
        if exclude_lan {
            ((self.valid_mask & VALID_INTERNET) != 0).then_some([self.wan_down_bps, self.wan_up_bps])
        } else {
            (self.valid_mask & UNAVAILABLE_INTERFACE == 0).then_some([self.net_down_bps, self.net_up_bps])
        }
    }

    pub fn display_net_speeds(&self, exclude_lan: bool) -> [f32; 2] {
        self.net_speeds(exclude_lan).unwrap_or([f32::NAN; 2])
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PodAppMetric {
    pub key: [u16; 260],
    pub pid: u32,
    pub _pad: u32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub cpu_pct: f32,
    pub ram_bytes: u64,
    pub gpu_pct: f32,
    pub disk_bps: f32,
}

impl Default for PodAppMetric {
    fn default() -> Self {
        Self {
            key: [0; 260],
            pid: 0,
            _pad: 0,
            down_bps: 0.0,
            up_bps: 0.0,
            cpu_pct: 0.0,
            ram_bytes: 0,
            gpu_pct: 0.0,
            disk_bps: 0.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PodGpuInfo {
    pub name: [u16; 96],
    pub util_3d_pct: f32,
    pub util_copy_pct: f32,
    pub util_encode_pct: f32,
    pub util_decode_pct: f32,
    pub temp_c: f32,
    pub hotspot_c: f32,
    pub power_w: f32,
    pub fan_rpm: u32,
    pub core_mhz: u32,
    pub mem_mhz: u32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub shared_used_bytes: u64,
}

impl Default for PodGpuInfo {
    fn default() -> Self {
        Self {
            name: [0; 96],
            util_3d_pct: 0.0,
            util_copy_pct: 0.0,
            util_encode_pct: 0.0,
            util_decode_pct: 0.0,
            temp_c: 0.0,
            hotspot_c: 0.0,
            power_w: 0.0,
            fan_rpm: 0,
            core_mhz: 0,
            mem_mhz: 0,
            vram_used_bytes: 0,
            vram_total_bytes: 0,
            shared_used_bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PodDiskInfo {
    pub model: [u16; 64],
    pub mount: [u16; 16],
    pub read_bps: f32,
    pub write_bps: f32,
    pub active_pct: f32,
    pub latency_ms: f32,
    pub temp_c: f32,
    pub wear_pct: f32,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

impl Default for PodDiskInfo {
    fn default() -> Self {
        Self {
            model: [0; 64],
            mount: [0; 16],
            read_bps: 0.0,
            write_bps: 0.0,
            active_pct: 0.0,
            latency_ms: 0.0,
            temp_c: 0.0,
            wear_pct: 0.0,
            free_bytes: 0,
            total_bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PodSystemSpecs {
    pub cpu_brand: [u16; 96],
    pub system_manufacturer: [u16; 64],
    pub system_model: [u16; 64],
    pub baseboard: [u16; 64],
    pub bios_version: [u16; 48],
    pub os_version: [u16; 64],
    pub ram_summary: [u16; 64],
    pub battery_name: [u16; 64],
    pub power_plan: [u16; 48],
    pub cpu_phys_cores: u32,
    pub cpu_threads: u32,
    pub cpu_p_cores: u32,
    pub cpu_e_cores: u32,
    pub l1_cache_kb: u32,
    pub l2_cache_kb: u32,
    pub l3_cache_kb: u32,
    pub cpu_base_mhz: u32,
    pub uptime_secs: u64,
}

impl Default for PodSystemSpecs {
    fn default() -> Self {
        Self {
            cpu_brand: [0; 96],
            system_manufacturer: [0; 64],
            system_model: [0; 64],
            baseboard: [0; 64],
            bios_version: [0; 48],
            os_version: [0; 64],
            ram_summary: [0; 64],
            battery_name: [0; 64],
            power_plan: [0; 48],
            cpu_phys_cores: 0,
            cpu_threads: 0,
            cpu_p_cores: 0,
            cpu_e_cores: 0,
            l1_cache_kb: 0,
            l2_cache_kb: 0,
            l3_cache_kb: 0,
            cpu_base_mhz: 0,
            uptime_secs: 0,
        }
    }
}

#[repr(C)]
struct LiveBusLayout {
    magic: u32,
    version: u32,
    seq: AtomicU32,
    generation: AtomicU64,
    head: AtomicU64,
    today_rx: u64,
    today_tx: u64,
    month_rx: u64,
    month_tx: u64,
    apps_state: u32,
    apps_exclude_lan: u32,
    shutting_down: u32,
    apps_count: u32,
    gpu_count: u32,
    disk_count: u32,
    core_count: u32,
    ram_standby_bytes: u64,
    ram_commit_bytes: u64,
    ram_commit_limit_bytes: u64,
    ram_speed_mts: u32,
    wifi_rssi_dbm: i32,
    wifi_link_mbps: u32,
    etw_events_lost: u64,
    iface_name: [u16; 64],
    iface_desc: [u16; 128],
    wifi_ssid: [u16; 64],
    specs: PodSystemSpecs,
    core_pcts: [f32; MAX_CORES],
    gpus: [PodGpuInfo; MAX_GPUS],
    disks: [PodDiskInfo; MAX_DISKS],
    apps: [PodAppMetric; LIVE_APPS_CAP],
    samples: [TelemetrySample; RING_CAP],
}

#[derive(Clone, Debug, Default)]
pub struct SystemSpecs {
    pub cpu_brand: String,
    pub system_manufacturer: String,
    pub system_model: String,
    pub baseboard: String,
    pub bios_version: String,
    pub os_version: String,
    pub ram_summary: String,
    pub battery_name: String,
    pub power_plan: String,
    pub cpu_phys_cores: u32,
    pub cpu_threads: u32,
    pub cpu_p_cores: u32,
    pub cpu_e_cores: u32,
    pub l1_cache_kb: u32,
    pub l2_cache_kb: u32,
    pub l3_cache_kb: u32,
    pub cpu_base_mhz: u32,
    pub uptime_secs: u64,
}

#[derive(Clone, Debug, Default)]
pub struct LiveApp {
    pub key: String,
    pub pid: u32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub cpu_pct: f32,
    pub ram_bytes: u64,
    pub gpu_pct: f32,
    pub disk_bps: f32,
}

#[derive(Clone, Debug, Default)]
pub struct LiveGpu {
    pub name: String,
    pub util_3d_pct: f32,
    pub util_copy_pct: f32,
    pub util_encode_pct: f32,
    pub util_decode_pct: f32,
    pub temp_c: f32,
    pub hotspot_c: f32,
    pub power_w: f32,
    pub fan_rpm: u32,
    pub core_mhz: u32,
    pub mem_mhz: u32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub shared_used_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct LiveDisk {
    pub model: String,
    pub mount: String,
    pub read_bps: f32,
    pub write_bps: f32,
    pub active_pct: f32,
    pub latency_ms: f32,
    pub temp_c: f32,
    pub wear_pct: f32,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct BusSnapshot {
    pub generation: u64,
    pub head: u64,
    pub today_rx: u64,
    pub today_tx: u64,
    pub month_rx: u64,
    pub month_tx: u64,
    pub iface_name: String,
    pub iface_desc: String,
    pub wifi_ssid: String,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
    pub apps_state: AppsServiceState,
    pub apps_exclude_lan: bool,
    pub shutting_down: bool,
    pub etw_events_lost: u64,
    pub ram_standby_bytes: u64,
    pub ram_commit_bytes: u64,
    pub ram_commit_limit_bytes: u64,
    pub ram_speed_mts: u32,
    pub specs: SystemSpecs,
    pub core_pcts: Vec<f32>,
    pub gpus: Vec<LiveGpu>,
    pub disks: Vec<LiveDisk>,
    pub apps: Vec<LiveApp>,
    pub samples: Vec<TelemetrySample>,
}

impl BusSnapshot {
    pub fn latest(&self) -> Option<TelemetrySample> {
        self.samples.last().copied()
    }

    pub fn is_fresh(&self) -> bool {
        self.latest()
            .is_some_and(|s| (0..4500).contains(&chrono::Utc::now().timestamp_millis().saturating_sub(s.timestamp_ms)))
    }
}

pub struct PublishPayload<'a> {
    pub sample: TelemetrySample,
    pub today_rx: u64,
    pub today_tx: u64,
    pub month_rx: u64,
    pub month_tx: u64,
    pub iface_name: &'a str,
    pub iface_desc: &'a str,
    pub wifi_ssid: &'a str,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
    pub apps_state: AppsServiceState,
    pub apps_exclude_lan: bool,
    pub etw_events_lost: u64,
    pub ram_standby_bytes: u64,
    pub ram_commit_bytes: u64,
    pub ram_commit_limit_bytes: u64,
    pub ram_speed_mts: u32,
    pub specs: &'a SystemSpecs,
    pub core_pcts: &'a [f32],
    pub gpus: &'a [LiveGpu],
    pub disks: &'a [LiveDisk],
    pub apps: &'a [LiveApp],
}

fn mapping_name() -> HSTRING {
    HSTRING::from(format!("Local\\OmniMeter.Bus.v1{}", instance_suffix()))
}

struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Mapping {
    unsafe fn create(name: &HSTRING, size: usize) -> Option<Self> {
        let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size as u32, name).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size);
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(Self { handle, view })
    }

    unsafe fn open_read(name: &HSTRING, size: usize) -> Option<Self> {
        let handle = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, size);
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(Self { handle, view })
    }

    fn ptr(&self) -> *mut LiveBusLayout {
        self.view.Value.cast()
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

pub struct BusWriter {
    map: Mapping,
}

unsafe impl Send for BusWriter {}

impl BusWriter {
    pub fn create() -> Option<Self> {
        Self::create_named(&mapping_name())
    }

    pub fn create_named(name: &HSTRING) -> Option<Self> {
        let size = std::mem::size_of::<LiveBusLayout>();
        let map = unsafe { Mapping::create(name, size)? };
        unsafe {
            let bus = &mut *map.ptr();
            // Recover safely even if a previous agent died mid-write with an odd seq.
            let writing = bus.seq.fetch_or(1, Ordering::AcqRel) | 1;
            fence(Ordering::Release);
            bus.magic = BUS_MAGIC;
            bus.version = BUS_VERSION;
            bus.generation.store(chrono::Utc::now().timestamp_millis() as u64, Ordering::Release);
            bus.head.store(0, Ordering::Release);
            bus.shutting_down = 0;
            bus.apps_count = 0;
            bus.gpu_count = 0;
            bus.disk_count = 0;
            bus.core_count = 0;
            bus.seq.store(writing.wrapping_add(1), Ordering::Release);
        }
        Some(Self { map })
    }

    pub fn publish(&mut self, p: &PublishPayload<'_>) {
        let bus = unsafe { &mut *self.map.ptr() };
        bus.seq.fetch_add(1, Ordering::AcqRel);
        fence(Ordering::Release);

        let cur_head = bus.head.load(Ordering::Relaxed);
        let slot = (cur_head % RING_CAP as u64) as usize;
        bus.samples[slot] = p.sample;
        bus.head.store(cur_head + 1, Ordering::Release);

        bus.today_rx = p.today_rx;
        bus.today_tx = p.today_tx;
        bus.month_rx = p.month_rx;
        bus.month_tx = p.month_tx;
        bus.apps_state = p.apps_state as u32;
        bus.apps_exclude_lan = u32::from(p.apps_exclude_lan);
        bus.etw_events_lost = p.etw_events_lost;
        bus.ram_standby_bytes = p.ram_standby_bytes;
        bus.ram_commit_bytes = p.ram_commit_bytes;
        bus.ram_commit_limit_bytes = p.ram_commit_limit_bytes;
        bus.ram_speed_mts = p.ram_speed_mts;
        bus.wifi_rssi_dbm = p.wifi_rssi_dbm;
        bus.wifi_link_mbps = p.wifi_link_mbps;

        set_wide(&mut bus.iface_name, p.iface_name);
        set_wide(&mut bus.iface_desc, p.iface_desc);
        set_wide(&mut bus.wifi_ssid, p.wifi_ssid);

        set_wide(&mut bus.specs.cpu_brand, &p.specs.cpu_brand);
        set_wide(&mut bus.specs.system_manufacturer, &p.specs.system_manufacturer);
        set_wide(&mut bus.specs.system_model, &p.specs.system_model);
        set_wide(&mut bus.specs.baseboard, &p.specs.baseboard);
        set_wide(&mut bus.specs.bios_version, &p.specs.bios_version);
        set_wide(&mut bus.specs.os_version, &p.specs.os_version);
        set_wide(&mut bus.specs.ram_summary, &p.specs.ram_summary);
        set_wide(&mut bus.specs.battery_name, &p.specs.battery_name);
        set_wide(&mut bus.specs.power_plan, &p.specs.power_plan);
        bus.specs.cpu_phys_cores = p.specs.cpu_phys_cores;
        bus.specs.cpu_threads = p.specs.cpu_threads;
        bus.specs.cpu_p_cores = p.specs.cpu_p_cores;
        bus.specs.cpu_e_cores = p.specs.cpu_e_cores;
        bus.specs.l1_cache_kb = p.specs.l1_cache_kb;
        bus.specs.l2_cache_kb = p.specs.l2_cache_kb;
        bus.specs.l3_cache_kb = p.specs.l3_cache_kb;
        bus.specs.cpu_base_mhz = p.specs.cpu_base_mhz;
        bus.specs.uptime_secs = p.specs.uptime_secs;

        let nc = p.core_pcts.len().min(MAX_CORES);
        bus.core_pcts[..nc].copy_from_slice(&p.core_pcts[..nc]);
        bus.core_count = nc as u32;

        let ng = p.gpus.len().min(MAX_GPUS);
        for (dst, src) in bus.gpus[..ng].iter_mut().zip(&p.gpus[..ng]) {
            set_wide(&mut dst.name, &src.name);
            dst.util_3d_pct = src.util_3d_pct;
            dst.util_copy_pct = src.util_copy_pct;
            dst.util_encode_pct = src.util_encode_pct;
            dst.util_decode_pct = src.util_decode_pct;
            dst.temp_c = src.temp_c;
            dst.hotspot_c = src.hotspot_c;
            dst.power_w = src.power_w;
            dst.fan_rpm = src.fan_rpm;
            dst.core_mhz = src.core_mhz;
            dst.mem_mhz = src.mem_mhz;
            dst.vram_used_bytes = src.vram_used_bytes;
            dst.vram_total_bytes = src.vram_total_bytes;
            dst.shared_used_bytes = src.shared_used_bytes;
        }
        bus.gpu_count = ng as u32;

        let nd = p.disks.len().min(MAX_DISKS);
        for (dst, src) in bus.disks[..nd].iter_mut().zip(&p.disks[..nd]) {
            set_wide(&mut dst.model, &src.model);
            set_wide(&mut dst.mount, &src.mount);
            dst.read_bps = src.read_bps;
            dst.write_bps = src.write_bps;
            dst.active_pct = src.active_pct;
            dst.latency_ms = src.latency_ms;
            dst.temp_c = src.temp_c;
            dst.wear_pct = src.wear_pct;
            dst.free_bytes = src.free_bytes;
            dst.total_bytes = src.total_bytes;
        }
        bus.disk_count = nd as u32;

        let na = p.apps.len().min(LIVE_APPS_CAP);
        for (dst, src) in bus.apps[..na].iter_mut().zip(&p.apps[..na]) {
            set_wide(&mut dst.key, &src.key);
            dst.pid = src.pid;
            dst.down_bps = src.down_bps;
            dst.up_bps = src.up_bps;
            dst.cpu_pct = src.cpu_pct;
            dst.ram_bytes = src.ram_bytes;
            dst.gpu_pct = src.gpu_pct;
            dst.disk_bps = src.disk_bps;
        }
        bus.apps_count = na as u32;

        fence(Ordering::Release);
        bus.seq.fetch_add(1, Ordering::AcqRel);
    }

    pub fn signal_shutdown(&mut self) {
        let bus = unsafe { &mut *self.map.ptr() };
        unsafe {
            std::ptr::write_volatile(&mut bus.shutting_down, 1);
        }
        fence(Ordering::Release);
    }
}

pub struct BusReader {
    map: Mapping,
}

unsafe impl Send for BusReader {}

impl BusReader {
    pub fn is_shutting_down(&self) -> bool {
        let bus = unsafe { &*self.map.ptr() };
        unsafe { std::ptr::read_volatile(&bus.shutting_down) != 0 }
    }
    pub fn open() -> Option<Self> {
        Self::open_named(&mapping_name())
    }

    pub fn open_named(name: &HSTRING) -> Option<Self> {
        let size = std::mem::size_of::<LiveBusLayout>();
        let map = unsafe { Mapping::open_read(name, size)? };
        unsafe {
            let bus = &*map.ptr();
            if std::ptr::read_volatile(&bus.magic) != BUS_MAGIC || std::ptr::read_volatile(&bus.version) != BUS_VERSION {
                return None;
            }
        }
        Some(Self { map })
    }

    /// Reads a snapshot ONLY if `(generation, head)` advanced beyond `last_cursor`.
    /// Returns `Ok(None)` when unchanged, eliminating 60–144 FPS ring-copy churn.
    #[allow(clippy::result_unit_err)]
    pub fn read_if_changed(&self, last_cursor: Option<(u64, u64)>, out: &mut BusSnapshot) -> Result<bool, ()> {
        let bus = unsafe { &*self.map.ptr() };
        for _ in 0..64 {
            let s1 = bus.seq.load(Ordering::Acquire);
            if s1 % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            fence(Ordering::Acquire);
            let generation = bus.generation.load(Ordering::Acquire);
            let head = bus.head.load(Ordering::Acquire);
            if last_cursor == Some((generation, head)) {
                return Ok(false);
            }
            unsafe {
                let n = head.min(RING_CAP as u64) as usize;
                out.samples.clear();
                out.samples.reserve(n);
                let start = head - n as u64;
                for i in start..head {
                    let slot = (i % RING_CAP as u64) as usize;
                    out.samples.push(std::ptr::read_volatile(&bus.samples[slot]));
                }
                out.generation = generation;
                out.head = head;
                out.today_rx = std::ptr::read_volatile(&bus.today_rx);
                out.today_tx = std::ptr::read_volatile(&bus.today_tx);
                out.month_rx = std::ptr::read_volatile(&bus.month_rx);
                out.month_tx = std::ptr::read_volatile(&bus.month_tx);
                out.iface_name = get_wide(&std::ptr::read_volatile(&bus.iface_name));
                out.iface_desc = get_wide(&std::ptr::read_volatile(&bus.iface_desc));
                out.wifi_ssid = get_wide(&std::ptr::read_volatile(&bus.wifi_ssid));
                out.wifi_rssi_dbm = std::ptr::read_volatile(&bus.wifi_rssi_dbm);
                out.wifi_link_mbps = std::ptr::read_volatile(&bus.wifi_link_mbps);
                out.apps_state = match std::ptr::read_volatile(&bus.apps_state) {
                    1 => AppsServiceState::Counting,
                    2 => AppsServiceState::Error,
                    _ => AppsServiceState::Off,
                };
                out.apps_exclude_lan = std::ptr::read_volatile(&bus.apps_exclude_lan) != 0;
                out.shutting_down = std::ptr::read_volatile(&bus.shutting_down) != 0;
                out.etw_events_lost = std::ptr::read_volatile(&bus.etw_events_lost);
                out.ram_standby_bytes = std::ptr::read_volatile(&bus.ram_standby_bytes);
                out.ram_commit_bytes = std::ptr::read_volatile(&bus.ram_commit_bytes);
                out.ram_commit_limit_bytes = std::ptr::read_volatile(&bus.ram_commit_limit_bytes);
                out.ram_speed_mts = std::ptr::read_volatile(&bus.ram_speed_mts);
                let sp = std::ptr::read_volatile(&bus.specs);
                out.specs = SystemSpecs {
                    cpu_brand: get_wide(&sp.cpu_brand),
                    system_manufacturer: get_wide(&sp.system_manufacturer),
                    system_model: get_wide(&sp.system_model),
                    baseboard: get_wide(&sp.baseboard),
                    bios_version: get_wide(&sp.bios_version),
                    os_version: get_wide(&sp.os_version),
                    ram_summary: get_wide(&sp.ram_summary),
                    battery_name: get_wide(&sp.battery_name),
                    power_plan: get_wide(&sp.power_plan),
                    cpu_phys_cores: sp.cpu_phys_cores,
                    cpu_threads: sp.cpu_threads,
                    cpu_p_cores: sp.cpu_p_cores,
                    cpu_e_cores: sp.cpu_e_cores,
                    l1_cache_kb: sp.l1_cache_kb,
                    l2_cache_kb: sp.l2_cache_kb,
                    l3_cache_kb: sp.l3_cache_kb,
                    cpu_base_mhz: sp.cpu_base_mhz,
                    uptime_secs: sp.uptime_secs,
                };

                let nc = (std::ptr::read_volatile(&bus.core_count) as usize).min(MAX_CORES);
                out.core_pcts.clear();
                for core_ptr in bus.core_pcts.iter().take(nc) {
                    out.core_pcts.push(std::ptr::read_volatile(core_ptr));
                }

                let ng = (std::ptr::read_volatile(&bus.gpu_count) as usize).min(MAX_GPUS);
                out.gpus.clear();
                for gpu_ptr in bus.gpus.iter().take(ng) {
                    let g = std::ptr::read_volatile(gpu_ptr);
                    out.gpus.push(LiveGpu {
                        name: get_wide(&g.name),
                        util_3d_pct: g.util_3d_pct,
                        util_copy_pct: g.util_copy_pct,
                        util_encode_pct: g.util_encode_pct,
                        util_decode_pct: g.util_decode_pct,
                        temp_c: g.temp_c,
                        hotspot_c: g.hotspot_c,
                        power_w: g.power_w,
                        fan_rpm: g.fan_rpm,
                        core_mhz: g.core_mhz,
                        mem_mhz: g.mem_mhz,
                        vram_used_bytes: g.vram_used_bytes,
                        vram_total_bytes: g.vram_total_bytes,
                        shared_used_bytes: g.shared_used_bytes,
                    });
                }

                let nd = (std::ptr::read_volatile(&bus.disk_count) as usize).min(MAX_DISKS);
                out.disks.clear();
                for disk_ptr in bus.disks.iter().take(nd) {
                    let d = std::ptr::read_volatile(disk_ptr);
                    out.disks.push(LiveDisk {
                        model: get_wide(&d.model),
                        mount: get_wide(&d.mount),
                        read_bps: d.read_bps,
                        write_bps: d.write_bps,
                        active_pct: d.active_pct,
                        latency_ms: d.latency_ms,
                        temp_c: d.temp_c,
                        wear_pct: d.wear_pct,
                        free_bytes: d.free_bytes,
                        total_bytes: d.total_bytes,
                    });
                }

                let na = (std::ptr::read_volatile(&bus.apps_count) as usize).min(LIVE_APPS_CAP);
                out.apps.clear();
                for app_ptr in bus.apps.iter().take(na) {
                    let a = std::ptr::read_volatile(app_ptr);
                    out.apps.push(LiveApp {
                        key: get_wide(&a.key),
                        pid: a.pid,
                        down_bps: a.down_bps,
                        up_bps: a.up_bps,
                        cpu_pct: a.cpu_pct,
                        ram_bytes: a.ram_bytes,
                        gpu_pct: a.gpu_pct,
                        disk_bps: a.disk_bps,
                    });
                }
            }
            fence(Ordering::Acquire);
            if bus.seq.load(Ordering::Acquire) == s1 {
                return Ok(true);
            }
        }
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_round_trip_and_dirty_skip() {
        let name = HSTRING::from(format!("Local\\OmniMeter.Bus.Test.{}", std::process::id()));
        let mut writer = BusWriter::create_named(&name).expect("create writer");
        let reader = BusReader::open_named(&name).expect("open reader");

        let sample = TelemetrySample {
            timestamp_ms: 123_456,
            valid_mask: VALID_INTERNET | VALID_PING,
            net_down_bps: 1024.0,
            net_up_bps: 512.0,
            wan_down_bps: 900.0,
            wan_up_bps: 400.0,
            cpu_pct: 37.5,
            ping_ms: 12.4,
            ..Default::default()
        };
        let specs = SystemSpecs {
            cpu_brand: "AMD Ryzen 5 5600H".into(),
            ..Default::default()
        };
        let payload = PublishPayload {
            sample,
            today_rx: 5000,
            today_tx: 1000,
            month_rx: 50_000,
            month_tx: 10_000,
            iface_name: "Ethernet",
            iface_desc: "Intel I225-V",
            wifi_ssid: "",
            wifi_rssi_dbm: 0,
            wifi_link_mbps: 2500,
            apps_state: AppsServiceState::Counting,
            apps_exclude_lan: true,
            etw_events_lost: 0,
            ram_standby_bytes: 2_000_000_000,
            ram_commit_bytes: 8_000_000_000,
            ram_commit_limit_bytes: 32_000_000_000,
            ram_speed_mts: 6000,
            specs: &specs,
            core_pcts: &[10.0, 65.0],
            gpus: &[LiveGpu {
                name: "RTX 4080".into(),
                util_3d_pct: 42.0,
                temp_c: 58.0,
                ..Default::default()
            }],
            disks: &[LiveDisk {
                model: "Samsung 990 PRO".into(),
                mount: "C:".into(),
                temp_c: 41.0,
                ..Default::default()
            }],
            apps: &[LiveApp {
                key: "firefox.exe".into(),
                pid: 4242,
                down_bps: 900.0,
                ..Default::default()
            }],
        };

        writer.publish(&payload);
        let mut snap = BusSnapshot::default();
        assert_eq!(reader.read_if_changed(None, &mut snap), Ok(true));
        assert_eq!(snap.samples.len(), 1);
        assert_eq!(snap.samples[0].display_net_speeds(true), [900.0, 400.0]);
        assert_eq!(snap.gpus[0].name, "RTX 4080");
        assert_eq!(snap.disks[0].mount, "C:");
        assert_eq!(snap.apps[0].pid, 4242);

        // Unchanged cursor returns Ok(false) without copying.
        assert_eq!(reader.read_if_changed(Some((snap.generation, snap.head)), &mut snap), Ok(false));
    }
}
