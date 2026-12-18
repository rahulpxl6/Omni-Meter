//! Live telemetry ring buffer (`Local\OmniMeter.Bus.v15`) shared from the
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
/// Maximum physical displays tracked in live specifications.
pub const MAX_DISPLAYS: usize = 4;
/// Maximum simultaneous desktop app windows streamed for live PC multitasking awareness.
pub const LIVE_WINDOWS_CAP: usize = 12;

const BUS_MAGIC: u32 = 0x4F4D_4231; // "OMB1"
const BUS_VERSION: u32 = 15;

pub const CPU_THROTTLE_POWER_LIMIT: u32 = 1 << 0;
pub const CPU_THROTTLE_THERMAL: u32 = 1 << 1;
pub const CPU_THROTTLE_PROCHOT: u32 = 1 << 2;

pub const VALID_BATTERY_REMAINING: u32 = 1 << 13;
pub const VALID_BATTERY_POWER: u32 = 1 << 12;
pub const VALID_CPU: u32 = 1 << 9;
pub const VALID_MEMORY: u32 = 1 << 10;
pub const VALID_DISK_IO: u32 = 1 << 11;
pub const UNAVAILABLE_INTERFACE: u32 = 1 << 8;
pub const VALID_INTERNET: u32 = 1 << 0;
pub const VALID_PING: u32 = 1 << 1;
pub const VALID_GPU: u32 = 1 << 2;
pub const VALID_BATTERY: u32 = 1 << 3;
pub const VALID_WIFI: u32 = 1 << 4;
pub const VALID_GATEWAY_PING: u32 = 1 << 5;
pub const VALID_BATTERY_HEALTH: u32 = 1 << 6;
pub const VALID_THERMAL: u32 = 1 << 7;
pub const VALID_CPU_TEMP: u32 = 1 << 14;
pub const VALID_CPU_POWER: u32 = 1 << 15;
pub const VALID_BOARD_TEMP: u32 = 1 << 16;
pub const VALID_NVME_TEMP: u32 = 1 << 17;
pub const VALID_GPU_HOTSPOT: u32 = 1 << 18;
pub const VALID_GPU_POWER: u32 = 1 << 19;
pub const VALID_DNS_PING: u32 = 1 << 20;
pub const VALID_SOC_TEMP: u32 = 1 << 21;
pub const VALID_BATTERY_TEMP: u32 = 1 << 22;
/// Set when one or more kernel ETW events were lost during this sampling interval.
pub const FLAG_ETW_INCOMPLETE: u32 = 1 << 23;
pub const NET_FLAG_METERED_OS: u32 = 1 << 0;
pub const NET_FLAG_METERED_RULE: u32 = 1 << 1;
pub const NET_FLAG_WIFI: u32 = 1 << 2;
pub const HOTKEY_PALETTE_UNAVAILABLE: u32 = 1 << 0;
pub const HOTKEY_OSD_UNAVAILABLE: u32 = 1 << 1;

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
    ScreenTime = 8,
    Guide = 9,
}

impl StudioPage {
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "activity" | "apps" => Self::Activity,
            "history" => Self::History,
            "screentime" | "screen_time" | "wellbeing" | "focus" => Self::ScreenTime,
            "diagnostics" | "net" => Self::Diagnostics,
            "hardware" | "health" | "specs" | "system" => Self::Hardware,
            "designer" => Self::Designer,
            "settings" => Self::Settings,
            "guide" | "docs" | "help" | "tour" => Self::Guide,
            _ => Self::Overview,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Activity => "activity",
            Self::History => "history",
            Self::ScreenTime => "screentime",
            Self::Diagnostics => "diagnostics",
            Self::Hardware => "hardware",
            Self::Designer => "designer",
            Self::Settings => "settings",
            Self::Guide => "guide",
        }
    }
}

/// Strictly `#[repr(C)]` POD sample (zero `Option<T>` fields).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TelemetrySample {
    /// Unix epoch milliseconds (wall-clock for timestamps/DB).
    pub timestamp_ms: i64,
    /// Monotonic milliseconds (`GetTickCount64`) for IPC freshness independent of NTP/clock changes.
    pub monotonic_ms: u64,
    pub cpu_timestamp_ms: i64,
    pub memory_timestamp_ms: i64,
    pub gpu_timestamp_ms: i64,
    pub thermal_timestamp_ms: i64,
    pub disk_timestamp_ms: i64,
    pub disk_temperature_timestamp_ms: i64,
    pub probe_timestamp_ms: i64,
    pub probe_attempt: u64,
    pub probe_target_id: u64,
    /// 0 unavailable, 1 AMD driver, 2 LHM, 3 OHM, 4 PawnIO Intel MSR, 5 PawnIO AMD SMU, 6 Intel Power Gadget.
    pub cpu_temperature_source: u32,
    /// 0 unavailable, 1 Windows Energy Meter, 2 AMD driver, 3 PawnIO RAPL, 4 Intel Power Gadget, 5 LHM, 6 OHM.
    pub cpu_power_source: u32,
    /// 0 none/ok, 1 driver missing, 2 PawnIO access denied, 3 PawnIO module missing.
    pub cpu_temp_diag: u32,
    /// 0 committed, 1 pending/retrying, 2 memory buffer full.
    pub storage_status: u32,
    /// Bitmask of `VALID_*` flags.
    pub valid_mask: u32,
    /// 1 when a visible, measured taskbar could not fit the pill group.
    pub pill_dock_no_space: u32,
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
    /// Gateway / primary internet RTT (ms), DNS latency (ms), & jitter (ms).
    pub ping_ms: f32,
    pub gateway_ping_ms: f32,
    pub dns_rtt_ms: f32,
    pub jitter_ms: f32,
    pub packet_loss_pct: f32,
    /// Active foreground DXGI Present FPS, 1% & 0.1% low FPS, stutters, and frametimes (ms) when available.
    pub fps: f32,
    pub frametime_ms: f32,
    pub fps_1pct_low: f32,
    pub frametime_p99_ms: f32,
    pub fps_01pct_low: f32,
    pub fps_stutters: u32,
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
    /// Bitmask of `HOTKEY_*_UNAVAILABLE` flags reported by the background agent.
    pub hotkey_status: u32,
    /// Bitmask of active `CPU_THROTTLE_*` flags reported by the CPU sampler.
    pub cpu_throttle_flags: u32,
    /// Bitmask of active `NET_FLAG_*` flags (OS metered, quota rule metered, Wi-Fi active).
    pub net_flags: u32,
}

pub fn ping_target_id(target: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    target.trim().to_lowercase().hash(&mut hasher);
    hasher.finish()
}

pub fn probe_readings(samples: &[TelemetrySample], target: &str, limit: usize) -> Vec<f32> {
    let target = ping_target_id(target);
    let mut indices = std::collections::HashMap::new();
    let mut result: Vec<f32> = Vec::new();
    for s in samples
        .iter()
        .rev()
        .filter(|s| s.probe_attempt != 0 && s.probe_target_id == target)
    {
        let measured = s.valid_mask & VALID_PING != 0 && s.ping_ms.is_finite() && s.ping_ms >= 0.0;
        if let Some(&index) = indices.get(&s.probe_attempt) {
            // A repeated observation can age out after a successful reply.
            if measured
                && result
                    .get(index)
                    .is_some_and(|rate: &f32| !rate.is_finite())
            {
                result[index] = s.ping_ms;
            }
        } else if result.len() < limit {
            indices.insert(s.probe_attempt, result.len());
            result.push(if measured { s.ping_ms } else { f32::NAN });
        }
    }
    result.reverse();
    result
}

impl TelemetrySample {
    pub fn ping_for_target(&self, target: &str) -> Option<f32> {
        (self.valid_mask & VALID_PING != 0
            && self.probe_attempt != 0
            && self.probe_target_id == ping_target_id(target)
            && self.ping_ms.is_finite()
            && self.ping_ms >= 0.0)
            .then_some(self.ping_ms)
    }

    /// Returns `(last_rtt_ms, missed_attempts_since_reply)` across up to `max_missed` recent probe attempts.
    pub fn recent_ping_for_target(
        samples: &[TelemetrySample],
        target: &str,
        max_missed: usize,
    ) -> Option<(f32, usize)> {
        let tid = ping_target_id(target);
        let mut last_attempt = None;
        let mut missed = 0usize;
        for s in samples
            .iter()
            .rev()
            .filter(|s| s.probe_attempt != 0 && s.probe_target_id == tid)
        {
            if let Some(rtt) = s.ping_for_target(target) {
                return (missed <= max_missed).then_some((rtt, missed));
            }
            if last_attempt != Some(s.probe_attempt) {
                last_attempt = Some(s.probe_attempt);
                missed += 1;
                if missed > max_missed {
                    return None;
                }
            }
        }
        None
    }

    pub fn measured_battery_pct(&self) -> f32 {
        if self.valid_mask & VALID_BATTERY != 0 {
            self.battery_pct
        } else {
            f32::NAN
        }
    }

    pub fn battery_power_text(&self) -> String {
        if self.valid_mask & VALID_BATTERY_POWER == 0 {
            "Power unavailable".into()
        } else if self.battery_watts.abs() < 0.05 {
            "0.0 W".into()
        } else {
            format!("{:+.1} W", self.battery_watts)
        }
    }

    pub fn battery_electrical_text(&self) -> String {
        if self.battery_voltage_v > 0.0 {
            format!(
                "{:.2} V · {}",
                self.battery_voltage_v,
                self.battery_power_text()
            )
        } else {
            self.battery_power_text()
        }
    }

    pub fn memory_valid(&self) -> bool {
        self.valid_mask & VALID_MEMORY != 0
    }
    pub fn memory_used_gib(&self) -> f32 {
        self.memory_used_gb(false)
    }
    pub fn memory_used_gb(&self, decimal_gb: bool) -> f32 {
        if self.memory_valid() {
            let div = if decimal_gb {
                1_000_000_000.0
            } else {
                1_073_741_824.0
            };
            (self.ram_used_bytes as f64 / div) as f32
        } else {
            f32::NAN
        }
    }
    pub fn memory_percent(&self) -> f32 {
        if self.memory_valid() && self.ram_total_bytes > 0 {
            100.0 * self.ram_used_bytes as f32 / self.ram_total_bytes as f32
        } else {
            f32::NAN
        }
    }
    pub fn cpu_temperature_label(&self) -> &'static str {
        match self.cpu_temperature_source {
            1 => "AMD CPU sensor",
            2 => "LibreHardwareMonitor CPU sensor",
            3 => "OpenHardwareMonitor CPU sensor",
            4 => "PawnIO Intel MSR",
            5 => "PawnIO AMD SMU",
            6 => "Intel Power Gadget",
            _ => "CPU sensor unavailable",
        }
    }

    pub fn cpu_power_label(&self) -> &'static str {
        match self.cpu_power_source {
            1 => "Windows Energy Meter",
            2 => "AMD CPU driver",
            3 => "PawnIO RAPL MSR",
            4 => "Intel Power Gadget",
            5 => "LibreHardwareMonitor CPU sensor",
            6 => "OpenHardwareMonitor CPU sensor",
            _ => "CPU power unavailable",
        }
    }

    pub fn cpu_temperature_diagnostic(&self) -> &'static str {
        if (self.valid_mask & (VALID_CPU_TEMP | VALID_THERMAL)) != 0
            && self.cpu_temp_c.is_finite()
            && self.cpu_temp_c > 0.0
        {
            return self.cpu_temperature_label();
        }
        match self.cpu_temp_diag {
            1 => "Blocked by Windows without PawnIO, Intel Power Gadget, or LHM",
            2 => "PawnIO installed, but access to \\\\.\\PawnIO was denied",
            3 => "PawnIO opened, but signed CPU module (.bin) was not found",
            _ => "CPU sensor unavailable",
        }
    }

    pub fn cpu_throttle_summary(&self) -> Option<String> {
        if self.cpu_throttle_flags == 0 {
            return None;
        }
        let mut parts = Vec::new();
        if (self.cpu_throttle_flags & CPU_THROTTLE_THERMAL) != 0 {
            parts.push("Thermal");
        }
        if (self.cpu_throttle_flags & CPU_THROTTLE_PROCHOT) != 0 {
            parts.push("PROCHOT");
        }
        if (self.cpu_throttle_flags & CPU_THROTTLE_POWER_LIMIT) != 0 {
            parts.push("Power Cap");
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
    pub fn sensor_age(&self, observed: i64) -> String {
        if observed <= 0 {
            "Unavailable".into()
        } else {
            let ref_ms = if self.monotonic_ms > 0 {
                let delta = crate::monotonic_ms()
                    .saturating_sub(self.monotonic_ms)
                    .min(i64::MAX as u64) as i64;
                self.timestamp_ms.saturating_add(delta)
            } else {
                chrono::Utc::now().timestamp_millis().max(self.timestamp_ms)
            };
            format!(
                "{:.1}s ago",
                ref_ms.saturating_sub(observed).max(0) as f64 / 1000.0
            )
        }
    }
    pub fn net_speeds(&self, exclude_lan: bool) -> Option<[f32; 2]> {
        if exclude_lan {
            ((self.valid_mask & VALID_INTERNET) != 0)
                .then_some([self.wan_down_bps, self.wan_up_bps])
        } else {
            (self.valid_mask & UNAVAILABLE_INTERFACE == 0)
                .then_some([self.net_down_bps, self.net_up_bps])
        }
    }

    pub fn display_net_speeds(&self, exclude_lan: bool) -> [f32; 2] {
        self.net_speeds(exclude_lan).unwrap_or([f32::NAN; 2])
    }
}

#[cfg(test)]
mod thermal_label_tests {
    use super::*;

    #[test]
    fn maps_cpu_temperature_power_and_diagnostic_codes() {
        let mut s = TelemetrySample::default();
        assert_eq!(s.cpu_temperature_label(), "CPU sensor unavailable");
        assert_eq!(s.cpu_power_label(), "CPU power unavailable");
        assert_eq!(s.cpu_temperature_diagnostic(), "CPU sensor unavailable");

        s.cpu_temp_diag = 1;
        assert!(s.cpu_temperature_diagnostic().contains("PawnIO"));
        s.cpu_temp_diag = 2;
        assert!(s.cpu_temperature_diagnostic().contains("denied"));
        s.cpu_temp_diag = 3;
        assert!(s.cpu_temperature_diagnostic().contains(".bin"));

        s.cpu_temperature_source = 4;
        s.cpu_temp_c = 62.0;
        s.cpu_power_source = 1;
        assert_eq!(s.cpu_temperature_label(), "PawnIO Intel MSR");
        // Without VALID_CPU_TEMP | VALID_THERMAL in valid_mask, diagnostic must still report unavailable.
        assert!(s.cpu_temperature_diagnostic().contains(".bin"));
        s.valid_mask |= VALID_CPU_TEMP;
        assert_eq!(s.cpu_temperature_diagnostic(), "PawnIO Intel MSR");
        assert_eq!(s.cpu_power_label(), "Windows Energy Meter");

        s.cpu_temperature_source = 5;
        s.cpu_power_source = 5;
        assert_eq!(s.cpu_temperature_label(), "PawnIO AMD SMU");
        assert_eq!(s.cpu_power_label(), "LibreHardwareMonitor CPU sensor");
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
    pub hard_faults_per_sec: f32,
    pub ram_bytes: u64,
    pub pagefile_bytes: u64,
    pub gpu_pct: f32,
    pub disk_bps: f32,
    pub disk_read_bps: f32,
    pub disk_write_bps: f32,
    pub est_battery_mw: f32,
    pub _pad_tail: u32,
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
            hard_faults_per_sec: 0.0,
            ram_bytes: 0,
            pagefile_bytes: 0,
            gpu_pct: 0.0,
            disk_bps: 0.0,
            disk_read_bps: 0.0,
            disk_write_bps: 0.0,
            est_battery_mw: 0.0,
            _pad_tail: 0,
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
    pub bus_type: [u16; 16],
    pub read_bps: f32,
    pub write_bps: f32,
    pub active_pct: f32,
    pub latency_ms: f32,
    pub temp_c: f32,
    pub wear_pct: f32,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub physical_index: u32,
    pub _pad: u32,
    pub smart_written_bytes: u64,
    pub smart_media_errors: u32,
    pub smart_unsafe_shutdowns: u32,
    pub smart_critical_warning: u8,
    pub smart_valid: u8,
    pub smart_hours_valid: u8,
    pub _pad_smart: u8,
    pub smart_power_on_hours: u32,
}

impl Default for PodDiskInfo {
    fn default() -> Self {
        Self {
            model: [0; 64],
            mount: [0; 16],
            bus_type: [0; 16],
            read_bps: 0.0,
            write_bps: 0.0,
            active_pct: 0.0,
            latency_ms: 0.0,
            temp_c: 0.0,
            wear_pct: 0.0,
            free_bytes: 0,
            total_bytes: 0,
            physical_index: u32::MAX,
            _pad: 0,
            smart_written_bytes: 0,
            smart_media_errors: 0,
            smart_unsafe_shutdowns: 0,
            smart_critical_warning: 0,
            smart_valid: 0,
            smart_hours_valid: 0,
            _pad_smart: 0,
            smart_power_on_hours: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PodDisplayInfo {
    pub name: [u16; 64],
    pub width_px: u32,
    pub height_px: u32,
    pub refresh_millihz: u32,
    pub bpc: u8,
    pub hdr_supported: u8,
    pub hdr_enabled: u8,
    pub is_primary: u8,
}

impl Default for PodDisplayInfo {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl PodDisplayInfo {
    fn zeroed() -> Self {
        Self {
            name: [0; 64],
            width_px: 0,
            height_px: 0,
            refresh_millihz: 0,
            bpc: 0,
            hdr_supported: 0,
            hdr_enabled: 0,
            is_primary: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ChassisKind {
    #[default]
    Unknown = 0,
    Desktop = 1,
    Laptop = 2,
    Tablet = 3,
}

impl ChassisKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Desktop,
            2 => Self::Laptop,
            3 => Self::Tablet,
            _ => Self::Unknown,
        }
    }

    pub fn is_desktop(self) -> bool {
        matches!(self, Self::Desktop)
    }

    pub fn is_portable(self) -> bool {
        matches!(self, Self::Laptop | Self::Tablet)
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
    pub acpi_zone: [u16; 64],
    pub chassis_label: [u16; 32],
    pub chassis_kind: u8,
    pub _pad_chassis: [u8; 7],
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
            acpi_zone: [0; 64],
            chassis_label: [0; 32],
            chassis_kind: 0,
            _pad_chassis: [0; 7],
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AppActivityState {
    #[default]
    Foreground = 0,
    VisibleSplit = 1,
    BgAudio = 2,
    BgWorking = 3,
    Minimized = 4,
    BgOpen = 5,
}

impl AppActivityState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Foreground,
            1 => Self::VisibleSplit,
            2 => Self::BgAudio,
            3 => Self::BgWorking,
            4 => Self::Minimized,
            _ => Self::BgOpen,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Foreground => "Focused",
            Self::VisibleSplit => "Visible Split",
            Self::BgAudio => "Playing Audio",
            Self::BgWorking => "Working in BG",
            Self::Minimized => "Minimized",
            Self::BgOpen => "Behind Window",
        }
    }

    pub fn is_bg_work(self) -> bool {
        matches!(self, Self::BgAudio | Self::BgWorking)
    }

    pub fn is_visible_on_screen(self) -> bool {
        matches!(self, Self::Foreground | Self::VisibleSplit)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PodLiveWindowApp {
    app_key: [u16; 260],
    app_name: [u16; 48],
    context: [u16; 64],
    state: u8,
    audio_active: u8,
    virtual_desktop: u8,
    _pad: u8,
    cpu_pct: f32,
    net_bps: f32,
    session_secs: u32,
}

impl Default for PodLiveWindowApp {
    fn default() -> Self {
        Self {
            app_key: [0; 260],
            app_name: [0; 48],
            context: [0; 64],
            state: 0,
            audio_active: 0,
            virtual_desktop: 0,
            _pad: 0,
            cpu_pct: 0.0,
            net_bps: 0.0,
            session_secs: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PodScreenTime {
    today_secs: u64,
    battery_secs: u64,
    longest_streak_secs: u64,
    visible_secs: u64,
    bg_work_secs: u64,
    remote_secs: u64,
    switches: u32,
    current_session_secs: u32,
    focus_active: u32,
    focus_remaining_secs: u32,
    focus_total_secs: u32,
    focus_sessions_today: u32,
    tracking_paused: u32,
    eye_break_in_secs: u32,
    minimized_active_count: u32,
    bg_working_count: u32,
    live_windows_count: u32,
    active_virtual_desktop: u32,
    is_remote_session: u32,
    _pad_tail: u32,
    active_day: [u16; 16],
    fg_app_key: [u16; 260],
    fg_app_name: [u16; 64],
    fg_context: [u16; 96],
    runtime_fg_app_key: [u16; 260],
    runtime_fg_app_name: [u16; 64],
    live_windows: [PodLiveWindowApp; LIVE_WINDOWS_CAP],
}

impl Default for PodScreenTime {
    fn default() -> Self {
        Self {
            today_secs: 0,
            battery_secs: 0,
            longest_streak_secs: 0,
            visible_secs: 0,
            bg_work_secs: 0,
            remote_secs: 0,
            switches: 0,
            current_session_secs: 0,
            focus_active: 0,
            focus_remaining_secs: 0,
            focus_total_secs: 0,
            focus_sessions_today: 0,
            tracking_paused: 0,
            eye_break_in_secs: 0,
            minimized_active_count: 0,
            bg_working_count: 0,
            live_windows_count: 0,
            active_virtual_desktop: 0,
            is_remote_session: 0,
            _pad_tail: 0,
            active_day: [0; 16],
            fg_app_key: [0; 260],
            fg_app_name: [0; 64],
            fg_context: [0; 96],
            runtime_fg_app_key: [0; 260],
            runtime_fg_app_name: [0; 64],
            live_windows: [PodLiveWindowApp::default(); LIVE_WINDOWS_CAP],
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
    net_today_rx: u64,
    net_today_tx: u64,
    net_month_rx: u64,
    net_month_tx: u64,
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
    ram_kernel_paged_bytes: u64,
    ram_kernel_nonpaged_bytes: u64,
    ram_speed_mts: u32,
    ram_pages_per_sec: f32,
    ram_page_reads_per_sec: f32,
    system_fan_rpm: u32,
    display_count: u32,
    wifi_rssi_dbm: i32,
    wifi_link_mbps: u32,
    wifi_tx_mbps: u32,
    pub wifi_channel: u16,
    wifi_band_ghz: u8,
    operating_mode: u8,
    alert_active_count: u32,
    oem_charge_limit_pct: u32,
    etw_events_lost: u64,
    truncated_apps: u32,
    truncated_windows: u32,
    truncated_cores: u32,
    truncated_gpus: u32,
    truncated_disks: u32,
    truncated_flows: u32,
    truncated_adapters: u32,
    network_metered: u32,
    iface_name: [u16; 64],
    iface_desc: [u16; 128],
    network_key: [u16; 64],
    wifi_ssid: [u16; 64],
    wifi_phy: [u16; 16],
    gateway_ip: [u16; 48],
    system_fan_label: [u16; 32],
    specs: PodSystemSpecs,
    screen: PodScreenTime,
    core_pcts: [f32; MAX_CORES],
    core_mhzs: [f32; MAX_CORES],
    core_kinds: [u8; MAX_CORES],
    displays: [PodDisplayInfo; MAX_DISPLAYS],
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
    pub acpi_zone: String,
    pub chassis_label: String,
    pub chassis_kind: ChassisKind,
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

impl SystemSpecs {
    pub fn form_factor_label(&self, has_battery: bool) -> &str {
        if !self.chassis_label.is_empty() {
            &self.chassis_label
        } else if has_battery {
            "Laptop / Portable"
        } else if self.chassis_kind.is_desktop() {
            "Desktop PC"
        } else {
            "Windows PC"
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LiveApp {
    pub key: String,
    pub pid: u32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub cpu_pct: f32,
    pub hard_faults_per_sec: f32,
    pub ram_bytes: u64,
    pub pagefile_bytes: u64,
    pub gpu_pct: f32,
    pub disk_bps: f32,
    pub disk_read_bps: f32,
    pub disk_write_bps: f32,
    /// Heuristic relative battery draw share (mW) modeled from CPU/GPU/IO while discharging.
    pub est_battery_mw: f32,
}

#[derive(Clone, Debug)]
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

impl Default for LiveGpu {
    fn default() -> Self {
        Self {
            name: String::new(),
            util_3d_pct: -1.0,
            util_copy_pct: -1.0,
            util_encode_pct: -1.0,
            util_decode_pct: -1.0,
            temp_c: f32::NAN,
            hotspot_c: f32::NAN,
            power_w: f32::NAN,
            fan_rpm: 0,
            core_mhz: 0,
            mem_mhz: 0,
            vram_used_bytes: u64::MAX,
            vram_total_bytes: 0,
            shared_used_bytes: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LiveDisk {
    pub model: String,
    pub mount: String,
    pub bus_type: String,
    pub read_bps: f32,
    pub write_bps: f32,
    pub active_pct: f32,
    pub latency_ms: f32,
    pub temp_c: f32,
    pub wear_pct: f32,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub physical_index: u32,
    pub smart_written_bytes: u64,
    pub smart_media_errors: u32,
    pub smart_unsafe_shutdowns: u32,
    pub smart_critical_warning: u8,
    pub smart_valid: bool,
    pub smart_power_on_hours: Option<u32>,
}

impl Default for LiveDisk {
    fn default() -> Self {
        Self {
            model: String::new(),
            mount: String::new(),
            bus_type: String::new(),
            read_bps: f32::NAN,
            write_bps: f32::NAN,
            active_pct: f32::NAN,
            latency_ms: f32::NAN,
            temp_c: f32::NAN,
            wear_pct: f32::NAN,
            free_bytes: 0,
            total_bytes: 0,
            physical_index: u32::MAX,
            smart_written_bytes: 0,
            smart_media_errors: 0,
            smart_unsafe_shutdowns: 0,
            smart_critical_warning: 0,
            smart_valid: false,
            smart_power_on_hours: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveDisplay {
    pub name: String,
    pub width_px: u32,
    pub height_px: u32,
    pub refresh_millihz: u32,
    pub bpc: u8,
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    pub is_primary: bool,
}

impl LiveDisplay {
    pub fn refresh_hz_label(&self) -> String {
        if self.refresh_millihz == 0 {
            return "—".into();
        }
        let hz = self.refresh_millihz as f64 / 1000.0;
        if (hz.round() - hz).abs() < 0.08 {
            format!("{:.0} Hz", hz.round())
        } else {
            format!("{hz:.2} Hz")
        }
    }

    pub fn hdr_label(&self) -> &'static str {
        if self.hdr_enabled {
            "HDR On"
        } else if self.hdr_supported {
            "HDR Supported (SDR)"
        } else {
            "SDR"
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LiveWindowApp {
    pub app_key: String,
    pub app_name: String,
    pub context: String,
    pub state: AppActivityState,
    pub audio_active: bool,
    pub virtual_desktop: u8,
    pub cpu_pct: f32,
    pub net_bps: f32,
    pub session_secs: u32,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenTimeSnapshot {
    pub today_secs: u64,
    pub battery_secs: u64,
    pub longest_streak_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub current_session_secs: u32,
    pub focus_active: bool,
    pub focus_remaining_secs: u32,
    pub focus_total_secs: u32,
    pub focus_sessions_today: u32,
    pub tracking_paused: bool,
    pub eye_break_in_secs: u32,
    pub minimized_active_count: u32,
    pub bg_working_count: u32,
    pub active_virtual_desktop: u8,
    pub is_remote_session: bool,
    pub active_day: String,
    pub fg_app_key: String,
    pub fg_app_name: String,
    pub fg_context: String,
    /// Ephemeral active foreground app for per-app Pill & OSD rules even under Privacy Pause (cleared when locked/excluded).
    pub runtime_fg_app_key: String,
    pub runtime_fg_app_name: String,
    pub live_windows: Vec<LiveWindowApp>,
}

#[derive(Clone, Debug, Default)]
pub struct BusSnapshot {
    pub generation: u64,
    pub head: u64,
    pub today_rx: u64,
    pub today_tx: u64,
    pub month_rx: u64,
    pub month_tx: u64,
    pub net_today_rx: u64,
    pub net_today_tx: u64,
    pub net_month_rx: u64,
    pub net_month_tx: u64,
    pub network_key: String,
    pub network_metered: bool,
    pub iface_name: String,
    pub iface_desc: String,
    pub wifi_ssid: String,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
    pub wifi_tx_mbps: u32,
    pub wifi_channel: u16,
    pub wifi_band_ghz: u8,
    pub wifi_phy: String,
    pub gateway_ip: String,
    pub alert_active_count: u32,
    pub oem_charge_limit_pct: u32,
    pub apps_state: AppsServiceState,
    pub apps_exclude_lan: bool,
    pub operating_mode: u8,
    pub shutting_down: bool,
    pub etw_events_lost: u64,
    pub truncated_apps: u32,
    pub truncated_windows: u32,
    pub truncated_cores: u32,
    pub truncated_gpus: u32,
    pub truncated_disks: u32,
    pub truncated_flows: u32,
    pub truncated_adapters: u32,
    pub ram_standby_bytes: u64,
    pub ram_commit_bytes: u64,
    pub ram_commit_limit_bytes: u64,
    pub ram_kernel_paged_bytes: u64,
    pub ram_kernel_nonpaged_bytes: u64,
    pub ram_speed_mts: u32,
    pub ram_pages_per_sec: f32,
    pub ram_page_reads_per_sec: f32,
    pub system_fan_rpm: u32,
    pub system_fan_label: String,
    pub specs: SystemSpecs,
    pub screen: ScreenTimeSnapshot,
    pub core_pcts: Vec<f32>,
    pub core_mhzs: Vec<f32>,
    pub core_kinds: Vec<u8>,
    pub displays: Vec<LiveDisplay>,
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
        self.latest().is_some_and(|s| {
            s.monotonic_ms > 0 && crate::monotonic_ms().saturating_sub(s.monotonic_ms) < 4500
        })
    }

    pub fn has_battery(&self) -> bool {
        self.latest()
            .is_some_and(|s| (s.valid_mask & VALID_BATTERY) != 0)
    }

    /// True when the system should present a Direct-AC Desktop experience rather
    /// than portable battery health / charge thresholds.
    pub fn is_desktop_ac_with(&self, fallback_chassis: ChassisKind) -> bool {
        if self.has_battery() {
            return false;
        }
        let eff = if self.specs.chassis_kind != ChassisKind::Unknown {
            self.specs.chassis_kind
        } else {
            fallback_chassis
        };
        if eff.is_desktop() {
            return true;
        }
        eff == ChassisKind::Unknown && self.is_fresh()
    }

    pub fn is_desktop_ac_pc(&self) -> bool {
        self.is_desktop_ac_with(ChassisKind::Unknown)
    }
}

pub struct PublishPayload<'a> {
    pub sample: TelemetrySample,
    pub today_rx: u64,
    pub today_tx: u64,
    pub month_rx: u64,
    pub month_tx: u64,
    pub net_today_rx: u64,
    pub net_today_tx: u64,
    pub net_month_rx: u64,
    pub net_month_tx: u64,
    pub network_key: &'a str,
    pub network_metered: bool,
    pub iface_name: &'a str,
    pub iface_desc: &'a str,
    pub wifi_ssid: &'a str,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
    pub wifi_tx_mbps: u32,
    pub wifi_channel: u16,
    pub wifi_band_ghz: u8,
    pub wifi_phy: &'a str,
    pub gateway_ip: &'a str,
    pub alert_active_count: u32,
    pub oem_charge_limit_pct: u32,
    pub apps_state: AppsServiceState,
    pub apps_exclude_lan: bool,
    pub operating_mode: u8,
    pub etw_events_lost: u64,
    pub truncated_apps: u32,
    pub truncated_windows: u32,
    pub truncated_flows: u32,
    pub truncated_adapters: u32,
    pub ram_standby_bytes: u64,
    pub ram_commit_bytes: u64,
    pub ram_commit_limit_bytes: u64,
    pub ram_kernel_paged_bytes: u64,
    pub ram_kernel_nonpaged_bytes: u64,
    pub ram_speed_mts: u32,
    pub ram_pages_per_sec: f32,
    pub ram_page_reads_per_sec: f32,
    pub system_fan_rpm: u32,
    pub system_fan_label: &'a str,
    pub specs: &'a SystemSpecs,
    pub screen: &'a ScreenTimeSnapshot,
    pub core_pcts: &'a [f32],
    pub core_mhzs: &'a [f32],
    pub core_kinds: &'a [u8],
    pub displays: &'a [LiveDisplay],
    pub gpus: &'a [LiveGpu],
    pub disks: &'a [LiveDisk],
    pub apps: &'a [LiveApp],
}

fn mapping_name() -> HSTRING {
    HSTRING::from(format!("Local\\OmniMeter.Bus.v15{}", instance_suffix()))
}

struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Mapping {
    unsafe fn create(name: &HSTRING, size: usize) -> Option<Self> {
        let sec = crate::locking::current_user_sddl();
        let sa_ptr = sec.as_ref().map(|s| &s.attrs as *const _);
        let handle = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            sa_ptr,
            PAGE_READWRITE,
            0,
            size as u32,
            name,
        )
        .ok()?;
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
    lock: crate::locking::SharedLock,
}

unsafe impl Send for BusWriter {}

impl BusWriter {
    pub fn create() -> Option<Self> {
        Self::create_named(&mapping_name())
    }

    pub fn create_named(name: &HSTRING) -> Option<Self> {
        let lock = crate::locking::SharedLock::new(&format!("{}.lock", name))?;
        let guard = lock.acquire()?;
        let size = std::mem::size_of::<LiveBusLayout>();
        let map = unsafe { Mapping::create(name, size)? };
        unsafe {
            let bus = &mut *map.ptr();
            // Recover safely even if a previous agent died mid-write with an odd seq.
            let writing = bus.seq.fetch_or(1, Ordering::AcqRel) | 1;
            fence(Ordering::Release);
            bus.magic = BUS_MAGIC;
            bus.version = BUS_VERSION;
            let prev_gen = bus.generation.load(Ordering::Acquire);
            let now_gen = chrono::Utc::now().timestamp_millis() as u64;
            bus.generation.store(
                prev_gen.saturating_add(1).max(now_gen).max(1),
                Ordering::Release,
            );
            bus.head.store(0, Ordering::Release);
            bus.today_rx = 0;
            bus.today_tx = 0;
            bus.month_rx = 0;
            bus.month_tx = 0;
            bus.net_today_rx = 0;
            bus.net_today_tx = 0;
            bus.net_month_rx = 0;
            bus.net_month_tx = 0;
            bus.network_metered = 0;
            bus.network_key.fill(0);
            bus.apps_state = 0;
            bus.apps_exclude_lan = 0;
            bus.shutting_down = 0;
            bus.apps_count = 0;
            bus.gpu_count = 0;
            bus.disk_count = 0;
            bus.core_count = 0;
            bus.operating_mode = 0;
            bus.truncated_apps = 0;
            bus.truncated_windows = 0;
            bus.truncated_cores = 0;
            bus.truncated_gpus = 0;
            bus.truncated_disks = 0;
            bus.truncated_flows = 0;
            bus.truncated_adapters = 0;
            bus.ram_standby_bytes = 0;
            bus.ram_commit_bytes = 0;
            bus.ram_commit_limit_bytes = 0;
            bus.ram_kernel_paged_bytes = 0;
            bus.ram_kernel_nonpaged_bytes = 0;
            bus.ram_speed_mts = 0;
            bus.ram_pages_per_sec = 0.0;
            bus.ram_page_reads_per_sec = 0.0;
            bus.system_fan_rpm = 0;
            bus.display_count = 0;
            bus.wifi_rssi_dbm = 0;
            bus.wifi_link_mbps = 0;
            bus.wifi_tx_mbps = 0;
            bus.wifi_channel = 0;
            bus.wifi_band_ghz = 0;
            bus.alert_active_count = 0;
            bus.oem_charge_limit_pct = 0;
            bus.etw_events_lost = 0;
            bus.iface_name.fill(0);
            bus.iface_desc.fill(0);
            bus.wifi_ssid.fill(0);
            bus.wifi_phy.fill(0);
            bus.gateway_ip.fill(0);
            bus.system_fan_label.fill(0);
            bus.core_mhzs.fill(0.0);
            bus.core_kinds.fill(0);
            bus.displays.fill(PodDisplayInfo::zeroed());
            bus.specs = PodSystemSpecs::default();
            bus.screen = PodScreenTime::default();
            bus.seq.store(writing.wrapping_add(1), Ordering::Release);
        }
        drop(guard);
        Some(Self { map, lock })
    }

    pub fn publish(&mut self, p: &PublishPayload<'_>) {
        let Some(_guard) = self.lock.acquire() else {
            return;
        };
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
        bus.net_today_rx = p.net_today_rx;
        bus.net_today_tx = p.net_today_tx;
        bus.net_month_rx = p.net_month_rx;
        bus.net_month_tx = p.net_month_tx;
        bus.network_metered = u32::from(p.network_metered);
        set_wide(&mut bus.network_key, p.network_key);
        bus.apps_state = p.apps_state as u32;
        bus.apps_exclude_lan = u32::from(p.apps_exclude_lan);
        bus.etw_events_lost = p.etw_events_lost;
        bus.ram_standby_bytes = p.ram_standby_bytes;
        bus.ram_commit_bytes = p.ram_commit_bytes;
        bus.ram_commit_limit_bytes = p.ram_commit_limit_bytes;
        bus.ram_kernel_paged_bytes = p.ram_kernel_paged_bytes;
        bus.ram_kernel_nonpaged_bytes = p.ram_kernel_nonpaged_bytes;
        bus.ram_speed_mts = p.ram_speed_mts;
        bus.ram_pages_per_sec = p.ram_pages_per_sec;
        bus.ram_page_reads_per_sec = p.ram_page_reads_per_sec;
        bus.system_fan_rpm = p.system_fan_rpm;
        set_wide(&mut bus.system_fan_label, p.system_fan_label);
        bus.wifi_rssi_dbm = p.wifi_rssi_dbm;
        bus.wifi_link_mbps = p.wifi_link_mbps;
        bus.wifi_tx_mbps = p.wifi_tx_mbps;
        bus.wifi_channel = p.wifi_channel;
        bus.wifi_band_ghz = p.wifi_band_ghz;
        bus.operating_mode = p.operating_mode;
        bus.alert_active_count = p.alert_active_count;
        bus.oem_charge_limit_pct = p.oem_charge_limit_pct;
        bus.truncated_apps = p.truncated_apps;
        bus.truncated_windows = p.truncated_windows;
        bus.truncated_cores = p.core_pcts.len().saturating_sub(MAX_CORES) as u32;
        bus.truncated_gpus = p.gpus.len().saturating_sub(MAX_GPUS) as u32;
        bus.truncated_disks = p.disks.len().saturating_sub(MAX_DISKS) as u32;
        bus.truncated_flows = p.truncated_flows;
        bus.truncated_adapters = p.truncated_adapters;

        set_wide(&mut bus.iface_name, p.iface_name);
        set_wide(&mut bus.iface_desc, p.iface_desc);
        set_wide(&mut bus.wifi_ssid, p.wifi_ssid);
        set_wide(&mut bus.wifi_phy, p.wifi_phy);
        set_wide(&mut bus.gateway_ip, p.gateway_ip);

        set_wide(&mut bus.specs.cpu_brand, &p.specs.cpu_brand);
        set_wide(
            &mut bus.specs.system_manufacturer,
            &p.specs.system_manufacturer,
        );
        set_wide(&mut bus.specs.system_model, &p.specs.system_model);
        set_wide(&mut bus.specs.baseboard, &p.specs.baseboard);
        set_wide(&mut bus.specs.bios_version, &p.specs.bios_version);
        set_wide(&mut bus.specs.os_version, &p.specs.os_version);
        set_wide(&mut bus.specs.ram_summary, &p.specs.ram_summary);
        set_wide(&mut bus.specs.battery_name, &p.specs.battery_name);
        set_wide(&mut bus.specs.power_plan, &p.specs.power_plan);
        set_wide(&mut bus.specs.acpi_zone, &p.specs.acpi_zone);
        set_wide(&mut bus.specs.chassis_label, &p.specs.chassis_label);
        bus.specs.chassis_kind = p.specs.chassis_kind as u8;
        bus.specs.cpu_phys_cores = p.specs.cpu_phys_cores;
        bus.specs.cpu_threads = p.specs.cpu_threads;
        bus.specs.cpu_p_cores = p.specs.cpu_p_cores;
        bus.specs.cpu_e_cores = p.specs.cpu_e_cores;
        bus.specs.l1_cache_kb = p.specs.l1_cache_kb;
        bus.specs.l2_cache_kb = p.specs.l2_cache_kb;
        bus.specs.l3_cache_kb = p.specs.l3_cache_kb;
        bus.specs.cpu_base_mhz = p.specs.cpu_base_mhz;
        bus.specs.uptime_secs = p.specs.uptime_secs;

        bus.screen.today_secs = p.screen.today_secs;
        bus.screen.battery_secs = p.screen.battery_secs;
        bus.screen.longest_streak_secs = p.screen.longest_streak_secs;
        bus.screen.visible_secs = p.screen.visible_secs;
        bus.screen.bg_work_secs = p.screen.bg_work_secs;
        bus.screen.remote_secs = p.screen.remote_secs;
        bus.screen.switches = p.screen.switches;
        bus.screen.current_session_secs = p.screen.current_session_secs;
        bus.screen.focus_active = u32::from(p.screen.focus_active);
        bus.screen.focus_remaining_secs = p.screen.focus_remaining_secs;
        bus.screen.focus_total_secs = p.screen.focus_total_secs;
        bus.screen.focus_sessions_today = p.screen.focus_sessions_today;
        bus.screen.tracking_paused = u32::from(p.screen.tracking_paused);
        bus.screen.eye_break_in_secs = p.screen.eye_break_in_secs;
        bus.screen.minimized_active_count = p.screen.minimized_active_count;
        bus.screen.bg_working_count = p.screen.bg_working_count;
        bus.screen.active_virtual_desktop = u32::from(p.screen.active_virtual_desktop);
        bus.screen.is_remote_session = u32::from(p.screen.is_remote_session);
        set_wide(&mut bus.screen.active_day, &p.screen.active_day);
        set_wide(&mut bus.screen.fg_app_key, &p.screen.fg_app_key);
        set_wide(&mut bus.screen.fg_app_name, &p.screen.fg_app_name);
        set_wide(&mut bus.screen.fg_context, &p.screen.fg_context);
        set_wide(
            &mut bus.screen.runtime_fg_app_key,
            &p.screen.runtime_fg_app_key,
        );
        set_wide(
            &mut bus.screen.runtime_fg_app_name,
            &p.screen.runtime_fg_app_name,
        );
        let nwin = p.screen.live_windows.len().min(LIVE_WINDOWS_CAP);
        for (dst, src) in bus.screen.live_windows[..nwin]
            .iter_mut()
            .zip(&p.screen.live_windows[..nwin])
        {
            set_wide(&mut dst.app_key, &src.app_key);
            set_wide(&mut dst.app_name, &src.app_name);
            set_wide(&mut dst.context, &src.context);
            dst.state = src.state as u8;
            dst.audio_active = u8::from(src.audio_active);
            dst.virtual_desktop = src.virtual_desktop;
            dst.cpu_pct = src.cpu_pct;
            dst.net_bps = src.net_bps;
            dst.session_secs = src.session_secs;
        }
        bus.screen.live_windows_count = nwin as u32;

        let nc = p.core_pcts.len().min(MAX_CORES);
        bus.core_pcts[..nc].copy_from_slice(&p.core_pcts[..nc]);
        let nm = p.core_mhzs.len().min(nc);
        bus.core_mhzs[..nm].copy_from_slice(&p.core_mhzs[..nm]);
        bus.core_mhzs[nm..nc].fill(0.0);
        let nk = p.core_kinds.len().min(nc);
        bus.core_kinds[..nk].copy_from_slice(&p.core_kinds[..nk]);
        bus.core_kinds[nk..nc].fill(0);
        bus.core_count = nc as u32;

        let ndisp = p.displays.len().min(MAX_DISPLAYS);
        for (dst, src) in bus.displays[..ndisp].iter_mut().zip(&p.displays[..ndisp]) {
            set_wide(&mut dst.name, &src.name);
            dst.width_px = src.width_px;
            dst.height_px = src.height_px;
            dst.refresh_millihz = src.refresh_millihz;
            dst.bpc = src.bpc;
            dst.hdr_supported = u8::from(src.hdr_supported);
            dst.hdr_enabled = u8::from(src.hdr_enabled);
            dst.is_primary = u8::from(src.is_primary);
        }
        bus.display_count = ndisp as u32;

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
            set_wide(&mut dst.bus_type, &src.bus_type);
            dst.read_bps = src.read_bps;
            dst.write_bps = src.write_bps;
            dst.active_pct = src.active_pct;
            dst.latency_ms = src.latency_ms;
            dst.temp_c = src.temp_c;
            dst.wear_pct = src.wear_pct;
            dst.free_bytes = src.free_bytes;
            dst.total_bytes = src.total_bytes;
            dst.physical_index = src.physical_index;
            dst.smart_written_bytes = src.smart_written_bytes;
            dst.smart_media_errors = src.smart_media_errors;
            dst.smart_unsafe_shutdowns = src.smart_unsafe_shutdowns;
            dst.smart_critical_warning = src.smart_critical_warning;
            dst.smart_valid = u8::from(src.smart_valid);
            dst.smart_hours_valid = u8::from(src.smart_power_on_hours.is_some());
            dst.smart_power_on_hours = src.smart_power_on_hours.unwrap_or(0);
        }
        bus.disk_count = nd as u32;

        let na = p.apps.len().min(LIVE_APPS_CAP);
        for (dst, src) in bus.apps[..na].iter_mut().zip(&p.apps[..na]) {
            set_wide(&mut dst.key, &src.key);
            dst.pid = src.pid;
            dst.down_bps = src.down_bps;
            dst.up_bps = src.up_bps;
            dst.cpu_pct = src.cpu_pct;
            dst.hard_faults_per_sec = src.hard_faults_per_sec;
            dst.ram_bytes = src.ram_bytes;
            dst.pagefile_bytes = src.pagefile_bytes;
            dst.gpu_pct = src.gpu_pct;
            dst.disk_bps = src.disk_bps;
            dst.disk_read_bps = src.disk_read_bps;
            dst.disk_write_bps = src.disk_write_bps;
            dst.est_battery_mw = src.est_battery_mw;
        }
        bus.apps_count = na as u32;

        fence(Ordering::Release);
        bus.seq.fetch_add(1, Ordering::AcqRel);
    }

    pub fn signal_shutdown(&mut self) {
        let Some(_guard) = self.lock.acquire() else {
            return;
        };
        let bus = unsafe { &mut *self.map.ptr() };
        bus.seq.fetch_add(1, Ordering::AcqRel);
        fence(Ordering::Release);
        unsafe {
            std::ptr::write_volatile(&mut bus.shutting_down, 1);
        }
        fence(Ordering::Release);
        bus.seq.fetch_add(1, Ordering::AcqRel);
    }
}

pub struct BusReader {
    map: Mapping,
    scratch: std::sync::Mutex<BusSnapshot>,
}

// SAFETY: BusReader holds an immutable FILE_MAP_READ view accessed via volatile seqlock reads and a Mutex-guarded scratch buffer.
unsafe impl Send for BusReader {}
unsafe impl Sync for BusReader {}

impl BusReader {
    pub fn is_shutting_down(&self) -> bool {
        let bus = self.map.ptr();
        fence(Ordering::Acquire);
        unsafe { std::ptr::read_volatile(std::ptr::addr_of!((*bus).shutting_down)) != 0 }
    }
    pub fn open() -> Option<Self> {
        Self::open_named(&mapping_name())
    }

    pub fn open_named(name: &HSTRING) -> Option<Self> {
        let size = std::mem::size_of::<LiveBusLayout>();
        let map = unsafe { Mapping::open_read(name, size)? };
        unsafe {
            let bus = map.ptr();
            let seq = &*std::ptr::addr_of!((*bus).seq);
            for _ in 0..32 {
                let s1 = seq.load(Ordering::Acquire);
                if s1 % 2 == 1 {
                    std::thread::yield_now();
                    continue;
                }
                fence(Ordering::Acquire);
                let magic = std::ptr::read_volatile(std::ptr::addr_of!((*bus).magic));
                let version = std::ptr::read_volatile(std::ptr::addr_of!((*bus).version));
                fence(Ordering::Acquire);
                if seq.load(Ordering::Acquire) == s1 {
                    if magic == 0 && version == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        continue;
                    }
                    if magic != BUS_MAGIC || version != BUS_VERSION {
                        return None;
                    }
                    return Some(Self {
                        map,
                        scratch: std::sync::Mutex::new(BusSnapshot::default()),
                    });
                }
            }
            None
        }
    }

    /// Reads a snapshot ONLY if `(generation, head)` advanced beyond `last_cursor`.
    /// Returns `Ok(false)` when unchanged, eliminating 60–144 FPS ring-copy churn.
    #[allow(clippy::result_unit_err)]
    pub fn read_if_changed(
        &self,
        last_cursor: Option<(u64, u64)>,
        out: &mut BusSnapshot,
    ) -> Result<bool, ()> {
        self.read_tail_if_changed(last_cursor, RING_CAP, out)
    }

    /// Reads header telemetry plus at most `max_samples` trailing samples when `(generation, head)` changed.
    #[allow(clippy::result_unit_err)]
    pub fn read_tail_if_changed(
        &self,
        last_cursor: Option<(u64, u64)>,
        max_samples: usize,
        out: &mut BusSnapshot,
    ) -> Result<bool, ()> {
        let mut candidate = self.scratch.lock().map_err(|_| ())?;
        let bus = unsafe { &*self.map.ptr() };
        for _ in 0..64 {
            let s1 = bus.seq.load(Ordering::Acquire);
            if s1 % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            fence(Ordering::Acquire);
            let magic = unsafe { std::ptr::read_volatile(&bus.magic) };
            let version = unsafe { std::ptr::read_volatile(&bus.version) };
            if magic != BUS_MAGIC || version != BUS_VERSION {
                return Err(());
            }
            let generation = bus.generation.load(Ordering::Acquire);
            let head = bus.head.load(Ordering::Acquire);
            if last_cursor == Some((generation, head)) {
                return Ok(false);
            }
            unsafe {
                let n = head.min(RING_CAP as u64).min(max_samples as u64) as usize;
                candidate.samples.clear();
                candidate.samples.reserve(n);
                let start = head - n as u64;
                for i in start..head {
                    let slot = (i % RING_CAP as u64) as usize;
                    candidate
                        .samples
                        .push(std::ptr::read_volatile(&bus.samples[slot]));
                }
                candidate.generation = generation;
                candidate.head = head;
                candidate.today_rx = std::ptr::read_volatile(&bus.today_rx);
                candidate.today_tx = std::ptr::read_volatile(&bus.today_tx);
                candidate.month_rx = std::ptr::read_volatile(&bus.month_rx);
                candidate.month_tx = std::ptr::read_volatile(&bus.month_tx);
                candidate.net_today_rx = std::ptr::read_volatile(&bus.net_today_rx);
                candidate.net_today_tx = std::ptr::read_volatile(&bus.net_today_tx);
                candidate.net_month_rx = std::ptr::read_volatile(&bus.net_month_rx);
                candidate.net_month_tx = std::ptr::read_volatile(&bus.net_month_tx);
                candidate.network_metered = std::ptr::read_volatile(&bus.network_metered) != 0;
                candidate.network_key = get_wide(&std::ptr::read_volatile(&bus.network_key));
                candidate.iface_name = get_wide(&std::ptr::read_volatile(&bus.iface_name));
                candidate.iface_desc = get_wide(&std::ptr::read_volatile(&bus.iface_desc));
                candidate.wifi_ssid = get_wide(&std::ptr::read_volatile(&bus.wifi_ssid));
                candidate.wifi_rssi_dbm = std::ptr::read_volatile(&bus.wifi_rssi_dbm);
                candidate.wifi_link_mbps = std::ptr::read_volatile(&bus.wifi_link_mbps);
                candidate.wifi_tx_mbps = std::ptr::read_volatile(&bus.wifi_tx_mbps);
                candidate.wifi_channel = std::ptr::read_volatile(&bus.wifi_channel);
                candidate.wifi_band_ghz = std::ptr::read_volatile(&bus.wifi_band_ghz);
                candidate.operating_mode = std::ptr::read_volatile(&bus.operating_mode);
                candidate.wifi_phy = get_wide(&std::ptr::read_volatile(&bus.wifi_phy));
                candidate.gateway_ip = get_wide(&std::ptr::read_volatile(&bus.gateway_ip));
                candidate.alert_active_count = std::ptr::read_volatile(&bus.alert_active_count);
                candidate.oem_charge_limit_pct = std::ptr::read_volatile(&bus.oem_charge_limit_pct);
                candidate.apps_state = match std::ptr::read_volatile(&bus.apps_state) {
                    1 => AppsServiceState::Counting,
                    2 => AppsServiceState::Error,
                    _ => AppsServiceState::Off,
                };
                candidate.apps_exclude_lan = std::ptr::read_volatile(&bus.apps_exclude_lan) != 0;
                candidate.shutting_down = std::ptr::read_volatile(&bus.shutting_down) != 0;
                candidate.etw_events_lost = std::ptr::read_volatile(&bus.etw_events_lost);
                candidate.truncated_apps = std::ptr::read_volatile(&bus.truncated_apps);
                candidate.truncated_windows = std::ptr::read_volatile(&bus.truncated_windows);
                candidate.truncated_cores = std::ptr::read_volatile(&bus.truncated_cores);
                candidate.truncated_gpus = std::ptr::read_volatile(&bus.truncated_gpus);
                candidate.truncated_disks = std::ptr::read_volatile(&bus.truncated_disks);
                candidate.truncated_flows = std::ptr::read_volatile(&bus.truncated_flows);
                candidate.truncated_adapters = std::ptr::read_volatile(&bus.truncated_adapters);
                candidate.ram_standby_bytes = std::ptr::read_volatile(&bus.ram_standby_bytes);
                candidate.ram_commit_bytes = std::ptr::read_volatile(&bus.ram_commit_bytes);
                candidate.ram_commit_limit_bytes =
                    std::ptr::read_volatile(&bus.ram_commit_limit_bytes);
                candidate.ram_kernel_paged_bytes =
                    std::ptr::read_volatile(&bus.ram_kernel_paged_bytes);
                candidate.ram_kernel_nonpaged_bytes =
                    std::ptr::read_volatile(&bus.ram_kernel_nonpaged_bytes);
                candidate.ram_speed_mts = std::ptr::read_volatile(&bus.ram_speed_mts);
                candidate.ram_pages_per_sec = std::ptr::read_volatile(&bus.ram_pages_per_sec);
                candidate.ram_page_reads_per_sec =
                    std::ptr::read_volatile(&bus.ram_page_reads_per_sec);
                candidate.system_fan_rpm = std::ptr::read_volatile(&bus.system_fan_rpm);
                candidate.system_fan_label =
                    get_wide(&std::ptr::read_volatile(&bus.system_fan_label));
                let sp = std::ptr::read_volatile(&bus.specs);
                candidate.specs = SystemSpecs {
                    cpu_brand: get_wide(&sp.cpu_brand),
                    system_manufacturer: get_wide(&sp.system_manufacturer),
                    system_model: get_wide(&sp.system_model),
                    baseboard: get_wide(&sp.baseboard),
                    bios_version: get_wide(&sp.bios_version),
                    os_version: get_wide(&sp.os_version),
                    ram_summary: get_wide(&sp.ram_summary),
                    battery_name: get_wide(&sp.battery_name),
                    power_plan: get_wide(&sp.power_plan),
                    acpi_zone: get_wide(&sp.acpi_zone),
                    chassis_label: get_wide(&sp.chassis_label),
                    chassis_kind: ChassisKind::from_u8(sp.chassis_kind),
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
                let sc = std::ptr::read_volatile(&bus.screen);
                let nwin = (sc.live_windows_count as usize).min(LIVE_WINDOWS_CAP);
                let mut live_windows = Vec::with_capacity(nwin);
                for win in &sc.live_windows[..nwin] {
                    live_windows.push(LiveWindowApp {
                        app_key: get_wide(&win.app_key),
                        app_name: get_wide(&win.app_name),
                        context: get_wide(&win.context),
                        state: AppActivityState::from_u8(win.state),
                        audio_active: win.audio_active != 0,
                        virtual_desktop: win.virtual_desktop,
                        cpu_pct: win.cpu_pct,
                        net_bps: win.net_bps,
                        session_secs: win.session_secs,
                    });
                }
                candidate.screen = ScreenTimeSnapshot {
                    today_secs: sc.today_secs,
                    battery_secs: sc.battery_secs,
                    longest_streak_secs: sc.longest_streak_secs,
                    visible_secs: sc.visible_secs,
                    bg_work_secs: sc.bg_work_secs,
                    remote_secs: sc.remote_secs,
                    switches: sc.switches,
                    current_session_secs: sc.current_session_secs,
                    focus_active: sc.focus_active != 0,
                    focus_remaining_secs: sc.focus_remaining_secs,
                    focus_total_secs: sc.focus_total_secs,
                    focus_sessions_today: sc.focus_sessions_today,
                    tracking_paused: sc.tracking_paused != 0,
                    eye_break_in_secs: sc.eye_break_in_secs,
                    minimized_active_count: sc.minimized_active_count,
                    bg_working_count: sc.bg_working_count,
                    active_virtual_desktop: sc.active_virtual_desktop.min(255) as u8,
                    is_remote_session: sc.is_remote_session != 0,
                    active_day: get_wide(&sc.active_day),
                    fg_app_key: get_wide(&sc.fg_app_key),
                    fg_app_name: get_wide(&sc.fg_app_name),
                    fg_context: get_wide(&sc.fg_context),
                    runtime_fg_app_key: get_wide(&sc.runtime_fg_app_key),
                    runtime_fg_app_name: get_wide(&sc.runtime_fg_app_name),
                    live_windows,
                };

                let nc = (std::ptr::read_volatile(&bus.core_count) as usize).min(MAX_CORES);
                candidate.core_pcts.clear();
                for core_ptr in bus.core_pcts.iter().take(nc) {
                    candidate.core_pcts.push(std::ptr::read_volatile(core_ptr));
                }
                candidate.core_mhzs.clear();
                for mhz_ptr in bus.core_mhzs.iter().take(nc) {
                    candidate.core_mhzs.push(std::ptr::read_volatile(mhz_ptr));
                }
                candidate.core_kinds.clear();
                for kind_ptr in bus.core_kinds.iter().take(nc) {
                    candidate.core_kinds.push(std::ptr::read_volatile(kind_ptr));
                }

                let ndisp =
                    (std::ptr::read_volatile(&bus.display_count) as usize).min(MAX_DISPLAYS);
                candidate.displays.clear();
                for dp_ptr in bus.displays.iter().take(ndisp) {
                    let dp = std::ptr::read_volatile(dp_ptr);
                    candidate.displays.push(LiveDisplay {
                        name: get_wide(&dp.name),
                        width_px: dp.width_px,
                        height_px: dp.height_px,
                        refresh_millihz: dp.refresh_millihz,
                        bpc: dp.bpc,
                        hdr_supported: dp.hdr_supported != 0,
                        hdr_enabled: dp.hdr_enabled != 0,
                        is_primary: dp.is_primary != 0,
                    });
                }

                let ng = (std::ptr::read_volatile(&bus.gpu_count) as usize).min(MAX_GPUS);
                candidate.gpus.clear();
                for gpu_ptr in bus.gpus.iter().take(ng) {
                    let g = std::ptr::read_volatile(gpu_ptr);
                    candidate.gpus.push(LiveGpu {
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
                candidate.disks.clear();
                for disk_ptr in bus.disks.iter().take(nd) {
                    let d = std::ptr::read_volatile(disk_ptr);
                    candidate.disks.push(LiveDisk {
                        model: get_wide(&d.model),
                        mount: get_wide(&d.mount),
                        bus_type: get_wide(&d.bus_type),
                        read_bps: d.read_bps,
                        write_bps: d.write_bps,
                        active_pct: d.active_pct,
                        latency_ms: d.latency_ms,
                        temp_c: d.temp_c,
                        wear_pct: d.wear_pct,
                        free_bytes: d.free_bytes,
                        total_bytes: d.total_bytes,
                        physical_index: d.physical_index,
                        smart_written_bytes: d.smart_written_bytes,
                        smart_media_errors: d.smart_media_errors,
                        smart_unsafe_shutdowns: d.smart_unsafe_shutdowns,
                        smart_critical_warning: d.smart_critical_warning,
                        smart_valid: d.smart_valid != 0,
                        smart_power_on_hours: (d.smart_hours_valid != 0)
                            .then_some(d.smart_power_on_hours),
                    });
                }

                let na = (std::ptr::read_volatile(&bus.apps_count) as usize).min(LIVE_APPS_CAP);
                candidate.apps.clear();
                for app_ptr in bus.apps.iter().take(na) {
                    let a = std::ptr::read_volatile(app_ptr);
                    candidate.apps.push(LiveApp {
                        key: get_wide(&a.key),
                        pid: a.pid,
                        down_bps: a.down_bps,
                        up_bps: a.up_bps,
                        cpu_pct: a.cpu_pct,
                        hard_faults_per_sec: a.hard_faults_per_sec,
                        ram_bytes: a.ram_bytes,
                        pagefile_bytes: a.pagefile_bytes,
                        gpu_pct: a.gpu_pct,
                        disk_bps: a.disk_bps,
                        disk_read_bps: a.disk_read_bps,
                        disk_write_bps: a.disk_write_bps,
                        est_battery_mw: a.est_battery_mw,
                    });
                }
            }
            fence(Ordering::Acquire);
            if bus.seq.load(Ordering::Acquire) == s1 {
                std::mem::swap(out, &mut *candidate);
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
    fn stale_copies_do_not_erase_ping_replies_or_move_them_to_another_target() {
        let reply = TelemetrySample {
            probe_attempt: 1,
            probe_target_id: ping_target_id("127.0.0.1"),
            valid_mask: VALID_PING,
            ping_ms: 12.0,
            ..Default::default()
        };
        let stale = TelemetrySample {
            valid_mask: 0,
            ..reply
        };
        assert_eq!(probe_readings(&[reply, stale], "127.0.0.1", 1), vec![12.0]);
        assert_eq!(reply.ping_for_target("1.1.1.1"), None);
        assert_eq!(reply.ping_for_target("127.0.0.1"), Some(12.0));
    }

    #[test]
    fn bus_round_trip_and_dirty_skip() {
        let name = HSTRING::from(format!("Local\\OmniMeter.Bus.Test.{}", std::process::id()));
        let mut writer = BusWriter::create_named(&name).expect("create writer");
        let reader = BusReader::open_named(&name).expect("open reader");

        let sample = TelemetrySample {
            timestamp_ms: 123_456,
            monotonic_ms: crate::monotonic_ms(),
            valid_mask: VALID_INTERNET | VALID_PING,
            net_down_bps: 1024.0,
            net_up_bps: 512.0,
            wan_down_bps: 900.0,
            wan_up_bps: 400.0,
            cpu_pct: 37.5,
            ping_ms: 12.4,
            fps: 118.0,
            frametime_ms: 8.4,
            fps_1pct_low: 92.5,
            frametime_p99_ms: 10.8,
            fps_01pct_low: 74.0,
            fps_stutters: 3,
            ..Default::default()
        };
        let specs = SystemSpecs {
            cpu_brand: "AMD Ryzen 5 5600H".into(),
            chassis_kind: ChassisKind::Desktop,
            chassis_label: "Desktop Tower".into(),
            ..Default::default()
        };
        let screen = ScreenTimeSnapshot {
            today_secs: 3725,
            battery_secs: 1200,
            remote_secs: 300,
            switches: 18,
            active_virtual_desktop: 2,
            is_remote_session: true,
            active_day: "2026-12-11".into(),
            fg_app_key: r"c:\program files\brave\brave.exe".into(),
            fg_app_name: "Brave".into(),
            fg_context: "GitHub".into(),
            runtime_fg_app_key: r"c:\program files\brave\brave.exe".into(),
            runtime_fg_app_name: "Brave".into(),
            focus_active: true,
            focus_remaining_secs: 900,
            live_windows: vec![LiveWindowApp {
                app_key: r"c:\program files\brave\brave.exe".into(),
                app_name: "Brave".into(),
                context: "GitHub".into(),
                state: AppActivityState::Foreground,
                audio_active: false,
                virtual_desktop: 2,
                cpu_pct: 4.5,
                net_bps: 1200.0,
                session_secs: 600,
            }],
            ..Default::default()
        };
        let payload = PublishPayload {
            sample,
            today_rx: 5000,
            today_tx: 1000,
            month_rx: 50_000,
            month_tx: 10_000,
            net_today_rx: 4000,
            net_today_tx: 800,
            net_month_rx: 40_000,
            net_month_tx: 8_000,
            network_key: "HomeWiFi",
            network_metered: true,
            iface_name: "Ethernet",
            iface_desc: "Intel I225-V",
            wifi_ssid: "",
            wifi_rssi_dbm: 0,
            wifi_link_mbps: 2500,
            wifi_tx_mbps: 0,
            wifi_channel: 0,
            wifi_band_ghz: 0,
            wifi_phy: "",
            gateway_ip: "",
            alert_active_count: 0,
            oem_charge_limit_pct: 80,
            apps_state: AppsServiceState::Counting,
            apps_exclude_lan: true,
            operating_mode: 1,
            etw_events_lost: 0,
            truncated_apps: 3,
            truncated_windows: 1,
            truncated_flows: 5,
            truncated_adapters: 2,
            ram_standby_bytes: 2_000_000_000,
            ram_commit_bytes: 8_000_000_000,
            ram_commit_limit_bytes: 32_000_000_000,
            ram_kernel_paged_bytes: 620_000_000,
            ram_kernel_nonpaged_bytes: 290_000_000,
            ram_speed_mts: 6000,
            ram_pages_per_sec: 120.0,
            ram_page_reads_per_sec: 3.5,
            system_fan_rpm: 1450,
            system_fan_label: "Chassis Fan #1",
            specs: &specs,
            screen: &screen,
            core_pcts: &[10.0, 65.0],
            core_mhzs: &[3400.0, 4200.0],
            core_kinds: &[2, 2],
            displays: &[LiveDisplay {
                name: "Primary Panel".into(),
                width_px: 2560,
                height_px: 1440,
                refresh_millihz: 144_000,
                bpc: 10,
                hdr_supported: true,
                hdr_enabled: true,
                is_primary: true,
            }],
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
                physical_index: 0,
                ..Default::default()
            }],
            apps: &[LiveApp {
                key: "firefox.exe".into(),
                pid: 4242,
                down_bps: 900.0,
                disk_bps: 300.0,
                disk_read_bps: 200.0,
                disk_write_bps: 100.0,
                ..Default::default()
            }],
        };

        writer.publish(&payload);
        let mut snap = BusSnapshot::default();
        assert_eq!(reader.read_if_changed(None, &mut snap), Ok(true));
        assert_eq!(snap.samples.len(), 1);
        assert_eq!(snap.samples[0].display_net_speeds(true), [900.0, 400.0]);
        assert_eq!(snap.samples[0].fps_1pct_low, 92.5);
        assert_eq!(snap.samples[0].frametime_p99_ms, 10.8);
        assert_eq!(snap.samples[0].fps_01pct_low, 74.0);
        assert_eq!(snap.samples[0].fps_stutters, 3);
        assert_eq!(snap.ram_kernel_paged_bytes, 620_000_000);
        assert_eq!(snap.ram_kernel_nonpaged_bytes, 290_000_000);
        assert_eq!(snap.screen.runtime_fg_app_name, "Brave");
        assert!(snap.is_fresh());
        assert_eq!(snap.operating_mode, 1);
        assert_eq!(snap.truncated_apps, 3);
        assert_eq!(snap.truncated_windows, 1);
        assert_eq!(snap.truncated_flows, 5);
        assert_eq!(snap.truncated_adapters, 2);
        assert_eq!(snap.oem_charge_limit_pct, 80);
        assert_eq!(snap.screen.today_secs, 3725);
        assert_eq!(snap.screen.remote_secs, 300);
        assert_eq!(snap.screen.active_virtual_desktop, 2);
        assert!(snap.screen.is_remote_session);
        assert_eq!(snap.screen.active_day, "2026-12-11");
        assert_eq!(snap.screen.live_windows.len(), 1);
        assert_eq!(snap.screen.live_windows[0].virtual_desktop, 2);
        assert_eq!(snap.screen.fg_context, "GitHub");
        assert!(snap.screen.focus_active);
        assert_eq!(snap.gpus[0].name, "RTX 4080");
        assert_eq!(snap.core_mhzs, vec![3400.0, 4200.0]);
        assert_eq!(snap.core_kinds, vec![2, 2]);
        assert_eq!(snap.displays.len(), 1);
        assert_eq!(snap.displays[0].refresh_hz_label(), "144 Hz");
        assert_eq!(snap.system_fan_rpm, 1450);
        assert_eq!(snap.disks[0].mount, "C:");
        assert_eq!(snap.disks[0].physical_index, 0);
        assert_eq!(snap.apps[0].pid, 4242);
        assert_eq!(snap.apps[0].disk_read_bps, 200.0);
        assert_eq!(snap.apps[0].disk_write_bps, 100.0);
        assert_eq!(snap.specs.chassis_kind, ChassisKind::Desktop);
        assert_eq!(snap.specs.chassis_label, "Desktop Tower");
        assert!(snap.is_desktop_ac_pc());
        assert!(!snap.has_battery());

        // Unchanged cursor returns Ok(false) without copying.
        assert_eq!(
            reader.read_if_changed(Some((snap.generation, snap.head)), &mut snap),
            Ok(false)
        );
    }
    #[test]
    fn ping_statistics_use_distinct_attempts_for_the_selected_target() {
        let a = TelemetrySample {
            probe_attempt: 1,
            probe_target_id: ping_target_id("a"),
            ping_ms: 10.,
            valid_mask: VALID_PING,
            ..Default::default()
        };
        let b = TelemetrySample {
            probe_attempt: 2,
            ping_ms: 30.,
            ..a
        };
        let other = TelemetrySample {
            probe_attempt: 3,
            probe_target_id: ping_target_id("b"),
            ping_ms: 999.,
            ..a
        };
        assert_eq!(probe_readings(&[a, a, b, other], "a", 60), vec![10., 30.]);
        let miss1 = TelemetrySample {
            probe_attempt: 4,
            valid_mask: 0,
            ..a
        };
        let miss2 = TelemetrySample {
            probe_attempt: 5,
            valid_mask: 0,
            ..a
        };
        let miss3 = TelemetrySample {
            probe_attempt: 6,
            valid_mask: 0,
            ..a
        };
        assert_eq!(
            TelemetrySample::recent_ping_for_target(&[a, b, miss1], "a", 2),
            Some((30., 1))
        );
        assert_eq!(
            TelemetrySample::recent_ping_for_target(&[a, b, miss1, miss2, miss3], "a", 2),
            None
        );
    }

    #[test]
    fn missing_memory_has_no_numeric_percentage() {
        let sample = TelemetrySample::default();
        assert!(sample.memory_percent().is_nan());
        assert!(sample.memory_used_gib().is_nan());
    }

    #[test]
    fn failed_snapshot_read_preserves_the_previous_snapshot() {
        let name = HSTRING::from(format!(
            "Local\\OmniMeter.Snapshot.Test.{}",
            std::process::id()
        ));
        let writer = BusWriter::create_named(&name).unwrap();
        let reader = BusReader::open_named(&name).unwrap();
        let _guard = writer.lock.acquire().unwrap();
        // Simulate an active seqlock write transaction (`seq` odd).
        unsafe {
            (*writer.map.ptr()).seq.fetch_or(1, Ordering::AcqRel);
        }
        let r = &reader;
        std::thread::scope(|scope| {
            scope
                .spawn(move || {
                    let mut snapshot = BusSnapshot {
                        today_rx: 12345,
                        ..Default::default()
                    };
                    assert!(r.read_if_changed(None, &mut snapshot).is_err());
                    assert_eq!(snapshot.today_rx, 12345);
                })
                .join()
                .unwrap();
        });
        unsafe {
            (*writer.map.ptr()).seq.fetch_add(1, Ordering::AcqRel);
        }
        let mut ok_snap = BusSnapshot::default();
        assert_eq!(reader.read_if_changed(None, &mut ok_snap), Ok(true));
    }

    #[test]
    fn chassis_adaptation_distinguishes_desktop_laptop_and_ups_systems() {
        // Offline Desktop detected locally -> desktop AC mode even before agent ticks.
        let snap_offline = BusSnapshot::default();
        assert!(snap_offline.is_desktop_ac_with(ChassisKind::Desktop));
        assert!(!snap_offline.is_desktop_ac_with(ChassisKind::Laptop));
        assert!(!snap_offline.is_desktop_ac_with(ChassisKind::Unknown));

        // Desktop with an attached UPS battery (`VALID_BATTERY`) keeps battery telemetry active.
        let mut snap_ups = BusSnapshot::default();
        snap_ups.specs.chassis_kind = ChassisKind::Desktop;
        snap_ups.samples.push(TelemetrySample {
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
            monotonic_ms: crate::monotonic_ms(),
            valid_mask: VALID_BATTERY,
            battery_pct: 100.0,
            ..Default::default()
        });
        assert!(snap_ups.has_battery());
        assert!(!snap_ups.is_desktop_ac_with(ChassisKind::Desktop));

        // Live custom motherboard (`Unknown` SMBIOS) with no battery (`VALID_BATTERY == 0`) adapts to Desktop AC.
        let mut snap_custom_desktop = BusSnapshot::default();
        snap_custom_desktop.samples.push(TelemetrySample {
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
            monotonic_ms: crate::monotonic_ms(),
            valid_mask: VALID_CPU,
            ..Default::default()
        });
        assert!(snap_custom_desktop.is_desktop_ac_with(ChassisKind::Unknown));

        // Live Laptop whose battery is temporarily removed (`ChassisKind::Laptop`, !has_battery) stays non-desktop.
        snap_custom_desktop.specs.chassis_kind = ChassisKind::Laptop;
        assert!(!snap_custom_desktop.is_desktop_ac_with(ChassisKind::Laptop));
    }

    #[test]
    fn sensor_age_tracks_monotonic_progression_despite_wall_clock() {
        let now_mono = crate::monotonic_ms();
        let sample = TelemetrySample {
            timestamp_ms: 1_700_000_000_000,
            monotonic_ms: now_mono.saturating_sub(2_400),
            ..Default::default()
        };
        let age = sample.sensor_age(1_700_000_000_000);
        assert!(
            age.starts_with("2.") && age.ends_with("s ago"),
            "unexpected monotonic sensor age: {age}"
        );
        assert_eq!(sample.sensor_age(0), "Unavailable");
    }
}
