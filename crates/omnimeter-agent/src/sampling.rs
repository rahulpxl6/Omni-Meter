//! Decoupled telemetry pipeline:
//! * Fast `omnimeter-sampler` worker (1 Hz): Net, CPU, RAM, ETW App Traffic, per-process Disk I/O.
//! * Async `omnimeter-hw-sensors` worker (~2.5s): DXGI/NVML/ADL2 GPU, ACPI/Drive Thermals, Battery/OEM, Specs.

use super::apps::{self, AppTracker};
use omnimeter_core::config::{Config, OperatingMode};
use omnimeter_ipc::shm::*;
use omnimeter_sensors::{
    battery_advisor,
    cpu::CpuSampler,
    gpu::{self, GpuSampler},
    memory,
    network::{self, NetReading, NetSampler},
    package_temperature::{CpuPackageReader, LhmGpuReading, LhmGpuVendor},
    power::PowerSampler,
    probe,
    processes::ProcessIoSampler,
    specs,
    storage::DiskSampler,
    thermal::ThermalSampler,
    wellbeing::{self, DesktopActivitySnapshot, DesktopWindowSample, ForegroundSample},
};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, PostMessageW},
};

pub(super) struct Frame {
    pub sample: TelemetrySample,
    pub net: NetReading,
    pub traffic: apps::AppTraffic,
    pub cores: Vec<f32>,
    pub core_mhzs: Vec<f32>,
    pub core_kinds: Vec<u8>,
    pub displays: Vec<LiveDisplay>,
    pub system_fan_rpm: u32,
    pub system_fan_label: String,
    pub gpus: Vec<LiveGpu>,
    pub disks: Vec<LiveDisk>,
    pub specs: SystemSpecs,
    pub memory: memory::MemoryReading,
    pub probe: probe::ProbeStatus,
    pub state: AppsServiceState,
    pub lost: u64,
    pub label: (String, String),
    pub oem_charge_limit_pct: u32,
    pub desktop: DesktopActivitySnapshot,
    pub hw_idle_secs: u32,
    pub network_key: String,
    pub os_metered: bool,
    pub network_is_wifi: bool,
}

#[derive(Clone, Default)]
struct HwSnapshot {
    gpus: Vec<LiveGpu>,
    disks: Vec<LiveDisk>,
    displays: Vec<LiveDisplay>,
    power: omnimeter_sensors::power::PowerReading,
    thermal: omnimeter_sensors::thermal::ThermalReading,
    specs: SystemSpecs,
    oem_charge_limit_pct: u32,
    system_fan_rpm: u32,
    system_fan_label: String,
    gpu_at: Option<Instant>,
    disk_at: Option<Instant>,
    disk_temp_at: Option<Instant>,
    package_at: Option<Instant>,
    power_at: Option<Instant>,
    gpu_timestamp_ms: i64,
    disk_timestamp_ms: i64,
    disk_temp_timestamp_ms: i64,
    package_timestamp_ms: i64,
    package_source: u32,
    package_power_source: u32,
    package_temp_diag: u32,
}

pub(super) struct SamplingControl {
    pub throttled: Arc<AtomicBool>,
    pub hw_policy: Arc<AtomicU8>,
    pub probe_mode: Arc<AtomicU8>,
    pub session_locked: Arc<AtomicBool>,
}

pub(super) struct Sampler {
    requests: mpsc::SyncSender<(Config, bool, bool)>,
    pub frames: mpsc::Receiver<Frame>,
    pub pending: bool,
    pub resync_adapters: bool,
    pub reset_baselines: bool,
}

fn spawn_hw_worker(hw_policy: Arc<AtomicU8>) -> (Arc<Mutex<HwSnapshot>>, mpsc::SyncSender<()>) {
    let shared = Arc::new(Mutex::new(HwSnapshot::default()));
    let state = Arc::clone(&shared);
    let (wake_tx, wake_rx) = mpsc::sync_channel::<()>(1);
    let _ = std::thread::Builder::new()
        .name("omnimeter-hw-sensors".into())
        .spawn(move || {
            let mut gpu = GpuSampler::new();
            let mut disk = DiskSampler::new();
            let mut power = PowerSampler::new();
            let mut thermal = ThermalSampler::new();
            let package_reader = CpuPackageReader::new();
            let mut sys_specs = specs::collect_static_specs(&power.sample());
            let mut sys_displays = specs::collect_displays();
            let mut tick = 0u64;
            let mut last_disk_temp_ts = 0i64;
            let mut last_disk_temp_at: Option<Instant> = None;

            loop {
                tick += 1;
                let bits = hw_policy.load(Ordering::Acquire);
                let mode = OperatingMode::from_u8(bits & 0b11);
                let on_dc = (bits & 0x04) != 0;
                let user_idle = (bits & 0x08) != 0;
                let throttled = (bits & 0x10) != 0;
                let prefer_low_power = mode == OperatingMode::Eco
                    || (mode == OperatingMode::Balanced && (on_dc || user_idle || throttled));
                let mut gpus = gpu.sample_with_policy(prefer_low_power);
                let gpu_at = Instant::now();
                let gpu_ts = chrono::Utc::now().timestamp_millis();
                let lhm_gpus = package_reader.latest_gpu_sensors();
                merge_lhm_gpu_fallbacks(&mut gpus, &lhm_gpus, prefer_low_power);
                let disks = disk.sample();
                let disk_at = Some(Instant::now());
                let disk_ts = chrono::Utc::now().timestamp_millis();
                if disk.temperature_timestamp_ms > 0
                    && disk.temperature_timestamp_ms != last_disk_temp_ts
                {
                    last_disk_temp_ts = disk.temperature_timestamp_ms;
                    last_disk_temp_at = Some(Instant::now());
                } else if last_disk_temp_at.is_none()
                    && disks.iter().any(|d| d.temp_c.is_finite() && d.temp_c > 0.0)
                {
                    last_disk_temp_at = Some(Instant::now());
                }
                let pwr = power.sample();
                let power_at = Instant::now();
                let mut therm = thermal.sample(&gpu.aux_sensors(), &disks);
                let thermal_at = Instant::now();
                let thermal_ts = chrono::Utc::now().timestamp_millis();

                let mut pkg_ts = if therm.cpu_temp_source == 1 || therm.cpu_power_source == 2 {
                    gpu_ts.min(thermal_ts)
                } else {
                    thermal_ts
                };
                let mut pkg_at = if therm.cpu_temp_source != 0 || therm.cpu_power_source != 0 {
                    Some(
                        if therm.cpu_temp_source == 1 || therm.cpu_power_source == 2 {
                            gpu_at
                        } else {
                            thermal_at
                        },
                    )
                } else {
                    None
                };
                let mut pkg_src = therm.cpu_temp_source;
                let mut pkg_diag = therm.cpu_temp_diag;
                if pkg_src == 0 {
                    if let Some((temp, observed, src)) = package_reader.latest_with_source() {
                        therm.cpu_temp_c = temp;
                        if temp >= 95.0 {
                            therm.cpu_throttle_flags |= CPU_THROTTLE_THERMAL;
                        }
                        let age_ms =
                            (chrono::Utc::now().timestamp_millis() - observed).max(0) as u64;
                        pkg_ts = observed;
                        pkg_at = Instant::now().checked_sub(Duration::from_millis(age_ms));
                        pkg_src = src;
                        pkg_diag = 0;
                    }
                }
                if !therm.board_temp_c.is_finite() {
                    if let Some(board_c) = package_reader.latest_board_temp_c() {
                        therm.board_temp_c = board_c;
                    }
                }
                let mut pwr_src = therm.cpu_power_source;
                if pwr_src == 0 {
                    if let Some((watts, observed, src)) = package_reader.latest_power_with_source()
                    {
                        therm.cpu_power_w = watts;
                        pwr_src = src;
                        if pkg_src == 0 {
                            let age_ms =
                                (chrono::Utc::now().timestamp_millis() - observed).max(0) as u64;
                            pkg_ts = observed;
                            pkg_at = Instant::now().checked_sub(Duration::from_millis(age_ms));
                        }
                    }
                }

                if tick.is_multiple_of(2) {
                    specs::refresh_dynamic_specs(&mut sys_specs, &pwr);
                    sys_displays = specs::collect_displays();
                }
                sys_specs.acpi_zone = thermal.acpi_zone_name().unwrap_or_default();
                let (system_fan_rpm, system_fan_label) = package_reader
                    .latest_fan_with_label()
                    .unwrap_or((0, String::new()));
                let oem_cap =
                    battery_advisor::cached_oem_charge_limit_pct(&sys_specs.system_manufacturer);

                if let Ok(mut out) = state.lock() {
                    *out = HwSnapshot {
                        gpus,
                        disks,
                        displays: sys_displays.clone(),
                        power: pwr,
                        thermal: therm,
                        specs: sys_specs.clone(),
                        oem_charge_limit_pct: oem_cap,
                        system_fan_rpm,
                        system_fan_label,
                        gpu_at: Some(gpu_at),
                        disk_at,
                        disk_temp_at: last_disk_temp_at,
                        package_at: pkg_at,
                        power_at: Some(power_at),
                        gpu_timestamp_ms: gpu_ts,
                        disk_timestamp_ms: disk_ts,
                        disk_temp_timestamp_ms: disk.temperature_timestamp_ms,
                        package_timestamp_ms: pkg_ts,
                        package_source: pkg_src,
                        package_power_source: pwr_src,
                        package_temp_diag: pkg_diag,
                    };
                }

                let bits = hw_policy.load(Ordering::Acquire);
                let mode = OperatingMode::from_u8(bits & 0b11);
                let on_dc = (bits & 0x04) != 0;
                let user_idle = (bits & 0x08) != 0;
                let throttled = (bits & 0x10) != 0;
                let sleep_ms = match mode {
                    OperatingMode::Diagnostic => {
                        if throttled {
                            2500
                        } else {
                            1000
                        }
                    }
                    OperatingMode::Performance => {
                        if throttled {
                            3500
                        } else {
                            1500
                        }
                    }
                    OperatingMode::Eco => {
                        if throttled || on_dc || user_idle {
                            8000
                        } else {
                            3500
                        }
                    }
                    OperatingMode::Balanced => {
                        if throttled {
                            7000
                        } else if on_dc && user_idle {
                            5000
                        } else {
                            2200
                        }
                    }
                };
                match wake_rx.recv_timeout(Duration::from_millis(sleep_ms)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    (shared, wake_tx)
}

impl Sampler {
    pub fn new(
        hwnd: HWND,
        probe_state: Arc<Mutex<probe::ProbeStatus>>,
        gateway_state: Arc<Mutex<String>>,
        ctrl: SamplingControl,
        demo: bool,
    ) -> Self {
        let window = hwnd.0 as isize;
        let (requests, queue) = mpsc::sync_channel::<(Config, bool, bool)>(1);
        let (output, frames) = mpsc::sync_channel(1);
        let SamplingControl {
            throttled,
            hw_policy,
            probe_mode,
            session_locked,
        } = ctrl;
        if let Err(error) = std::thread::Builder::new()
            .name("omnimeter-sampler".into())
            .spawn(move || {
                let mut net = NetSampler::new();
                let mut cpu = CpuSampler::new();
                let mut apps = AppTracker::new();
                let mut disk_io = ProcessIoSampler::default();
                let ram_speed = memory::sample(None).speed_mts;
                let (hw_shared, wake_hw) = spawn_hw_worker(Arc::clone(&hw_policy));
                let mut tick = 0u64;
                let mut last_net_key = String::new();
                let mut last_os_metered = false;

                while let Ok((cfg, resync_adapters, reset_baselines)) = queue.recv() {
                    tick += 1;
                    let hw_idle_secs = wellbeing::user_idle_secs();
                    let user_idle = hw_idle_secs >= 60;
                    let thr = throttled.load(Ordering::Acquire);
                    let on_dc = hw_shared
                        .lock()
                        .map(|g| g.power.has_battery && !g.power.ac_online)
                        .unwrap_or(false);
                    let mode = cfg.operating_mode;
                    let policy_bits = (mode.as_u8() & 0b11)
                        | (u8::from(on_dc) << 2)
                        | (u8::from(user_idle) << 3)
                        | (u8::from(thr) << 4);
                    hw_policy.store(policy_bits, Ordering::Release);
                    let eff_probe_mode = if mode == OperatingMode::Balanced && (thr || (on_dc && user_idle)) {
                        OperatingMode::Eco.as_u8()
                    } else {
                        mode.as_u8()
                    };
                    probe_mode.store(eff_probe_mode, Ordering::Release);
                    if reset_baselines {
                        net.reset_baselines();
                        net.force_refresh();
                        apps.reset_baselines();
                        cpu = CpuSampler::new();
                        disk_io = ProcessIoSampler::default();
                        let _ = wake_hw.try_send(());
                    } else if resync_adapters {
                        net.force_refresh();
                        let _ = wake_hw.try_send(());
                    }

                    let net_r = if demo {
                        crate::scene::demo_reading(tick)
                    } else {
                        net.sample(&cfg.connection)
                    };
                    let gw_ip = if cfg.ping_gateway {
                        net.active()
                            .iter()
                            .flat_map(|a| a.gateways.iter())
                            .find(|g| g.parse::<std::net::Ipv4Addr>().is_ok())
                            .or_else(|| net.active().iter().flat_map(|a| a.gateways.iter()).next())
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    if let Ok(mut g) = gateway_state.lock() {
                        if *g != gw_ip {
                            *g = gw_ip;
                        }
                    }
                    let mut cpu_r = cpu.sample();
                    let cpu_at = Instant::now();
                    let cpu_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    let mut mem_r = memory::sample(Some(ram_speed));
                    let memory_at = Instant::now();
                    let memory_timestamp_ms = chrono::Utc::now().timestamp_millis();

                    let probe = probe_state.lock().map(|g| g.clone()).unwrap_or_default();
                    let label = network::selection_label(&cfg.connection, &net.active());
                    let network_key = if !probe.wifi_ssid.trim().is_empty() {
                        probe.wifi_ssid.trim().to_owned()
                    } else {
                        label.0.clone()
                    };
                    let network_is_wifi = !probe.wifi_ssid.trim().is_empty()
                        || net
                            .active()
                            .iter()
                            .any(|a| a.kind == network::AdapterKind::WiFi);
                    if tick == 1
                        || tick.is_multiple_of(10)
                        || resync_adapters
                        || reset_baselines
                        || network_key != last_net_key
                    {
                        last_os_metered = !demo && network::is_connection_metered();
                        last_net_key.clone_from(&network_key);
                    }
                    let rule_metered = cfg
                        .limits
                        .active_network_quota(&probe.wifi_ssid, &label.0)
                        .is_some_and(|r| r.metered);
                    let os_metered = last_os_metered;
                    let any_metered = os_metered || rule_metered;
                    probe_mode.store(
                        eff_probe_mode
                            | if any_metered {
                                probe::POLICY_METERED_BIT
                            } else {
                                0
                            },
                        Ordering::Release,
                    );
                    let mut traffic = if demo {
                        apps::AppTraffic::default()
                    } else {
                        apps.tick_with_vpn(
                            &cfg.connection,
                            net.active_luids(),
                            &net.vpn_tunnel_luids(),
                            cfg.exclude_lan_from_live_speeds,
                        )
                    };
                    if !demo {
                        let deltas = disk_io.sample_deltas();
                        apps::merge_disk_io(&mut traffic, &deltas);
                    }

                    let mut hw = hw_shared.lock().map(|g| g.clone()).unwrap_or_default();
                    let now = chrono::Utc::now().timestamp_millis();
                    let slow_hw = mode == OperatingMode::Eco
                        || thr
                        || (mode == OperatingMode::Balanced && on_dc && user_idle);
                    let hw_stale = Duration::from_secs(if slow_hw { 20 } else { 12 });
                    if cpu_at.elapsed() > Duration::from_millis(4500) {
                        cpu_r.total_pct = f32::NAN;
                        cpu_r.per_core_pct.clear();
                        cpu_r.per_core_mhz.clear();
                    }
                    if memory_at.elapsed() > Duration::from_millis(4500) {
                        mem_r.used_bytes = 0;
                        mem_r.total_bytes = 0;
                    }
                    if hw.gpu_at.is_some_and(|at| at.elapsed() > hw_stale) {
                        for g in &mut hw.gpus {
                            g.util_3d_pct = -1.0;
                            g.temp_c = f32::NAN;
                            g.hotspot_c = f32::NAN;
                            g.power_w = f32::NAN;
                            g.vram_used_bytes = u64::MAX;
                        }
                        hw.thermal.soc_temp_c = f32::NAN;
                        if hw.package_source == 1 {
                            hw.thermal.cpu_temp_c = f32::NAN;
                            hw.package_source = 0;
                        }
                        if hw.package_power_source == 2 {
                            hw.thermal.cpu_power_w = f32::NAN;
                            hw.package_power_source = 0;
                        }
                    }
                    if hw.package_at.is_some_and(|at| at.elapsed() > hw_stale) {
                        hw.thermal.cpu_temp_c = f32::NAN;
                        hw.thermal.cpu_power_w = f32::NAN;
                        hw.package_source = 0;
                        hw.package_power_source = 0;
                    }
                    if hw.disk_temp_at.is_some_and(|at| at.elapsed() > Duration::from_secs(28)) {
                        for d in &mut hw.disks {
                            d.temp_c = f32::NAN;
                        }
                        hw.thermal.nvme_max_temp_c = f32::NAN;
                    }
                    if hw.disk_at.is_some_and(|at| at.elapsed() > hw_stale) {
                        for d in &mut hw.disks {
                            d.read_bps = f32::NAN;
                            d.write_bps = f32::NAN;
                            d.active_pct = f32::NAN;
                            d.latency_ms = f32::NAN;
                        }
                    }
                    if hw.power_at.is_some_and(|at| at.elapsed() > hw_stale) {
                        hw.power.remaining_valid = false;
                        hw.power.watts_valid = false;
                        hw.power.watts = f32::NAN;
                        hw.power.life_secs = None;
                        hw.power.temp_c = f32::NAN;
                        hw.power.voltage_v = f32::NAN;
                        hw.power.percent = f32::NAN;
                        hw.power.health_pct = 0.0;
                    }

                    let wan_opt = traffic.wan_rates;
                    let fps_metrics = if demo {
                        apps::FpsMetrics {
                            fps: 118.4,
                            frametime_ms: 8.4,
                            fps_1pct_low: 96.2,
                            fps_01pct_low: 74.8,
                            frametime_p99_ms: 10.4,
                            stutters: 0,
                        }
                    } else {
                        let fg_pid = unsafe {
                            let fg = GetForegroundWindow();
                            let mut pid = 0u32;
                            if !fg.is_invalid() {
                                GetWindowThreadProcessId(fg, Some(&mut pid));
                            }
                            pid
                        };
                        traffic
                            .fps_by_pid
                            .get(&fg_pid)
                            .copied()
                            .unwrap_or_default()
                    };
                    let selected_gpu = gpu::select_gpu(&hw.gpus, &cfg.preferred_gpu)
                        .map(|(_, g)| g.clone())
                        .unwrap_or_default();
                    let discharge_w = if hw.power.has_battery
                        && !hw.power.ac_online
                        && hw.power.watts_valid
                        && hw.power.watts < -0.5
                    {
                        -hw.power.watts
                    } else {
                        0.0
                    };
                    apps::estimate_app_battery_share_mw(&mut traffic.live, discharge_w);

                    let any_disk_io = hw
                        .disks
                        .iter()
                        .any(|d| d.read_bps.is_finite() && d.write_bps.is_finite());
                    let target_trimmed = cfg.ping_target.trim();
                    let probe_ttl = if eff_probe_mode == OperatingMode::Eco.as_u8() { 14 } else { 6 };
                    let probe_fresh =
                        probe.completed.is_some_and(|at| at.elapsed() < Duration::from_secs(probe_ttl));

                    let mut valid_mask = 0u32;
                    if cpu_r.total_pct.is_finite() {
                        valid_mask |= VALID_CPU;
                    }
                    if mem_r.total_bytes > 0 {
                        valid_mask |= VALID_MEMORY;
                    }
                    if any_disk_io {
                        valid_mask |= VALID_DISK_IO;
                    }
                    if !net_r.measured {
                        valid_mask |= UNAVAILABLE_INTERFACE;
                    }
                    if wan_opt.is_some() {
                        valid_mask |= VALID_INTERNET;
                    }
                    if probe.replied && probe.target == target_trimmed && probe_fresh {
                        valid_mask |= VALID_PING;
                    }
                    if cfg.ping_gateway
                        && !probe.gateway_ip.is_empty()
                        && probe.gateway_rtt_ms.is_finite()
                        && probe_fresh
                    {
                        valid_mask |= VALID_GATEWAY_PING;
                    }
                    if probe.dns_rtt_ms.is_finite() && probe.dns_rtt_ms >= 0.0 && probe_fresh {
                        valid_mask |= VALID_DNS_PING;
                    }
                    if selected_gpu.util_3d_pct >= 0.0 {
                        valid_mask |= VALID_GPU;
                    }
                    if hw.power.has_battery {
                        valid_mask |= VALID_BATTERY;
                        if hw.power.remaining_valid {
                            valid_mask |= VALID_BATTERY_REMAINING;
                        }
                        if hw.power.watts_valid && hw.power.watts.is_finite() {
                            valid_mask |= VALID_BATTERY_POWER;
                        }
                        if hw.power.design_mwh > 0 && hw.power.full_mwh > 0 {
                            valid_mask |= VALID_BATTERY_HEALTH;
                        }
                        if hw.power.temp_c.is_finite() && hw.power.temp_c > 0.0 {
                            valid_mask |= VALID_BATTERY_TEMP;
                        }
                    }
                    if !probe.wifi_ssid.is_empty() {
                        valid_mask |= VALID_WIFI;
                    }
                    if hw.thermal.cpu_temp_c.is_finite() && hw.thermal.cpu_temp_c > 0.0 {
                        valid_mask |= VALID_CPU_TEMP;
                    }
                    if hw.thermal.cpu_power_w.is_finite() && hw.thermal.cpu_power_w > 0.0 {
                        valid_mask |= VALID_CPU_POWER;
                    }
                    if hw.thermal.board_temp_c.is_finite() && hw.thermal.board_temp_c > 0.0 {
                        valid_mask |= VALID_BOARD_TEMP;
                    }
                    if hw.thermal.soc_temp_c.is_finite() && hw.thermal.soc_temp_c > 0.0 {
                        valid_mask |= VALID_SOC_TEMP;
                    }
                    if hw.thermal.nvme_max_temp_c.is_finite() && hw.thermal.nvme_max_temp_c > 0.0
                    {
                        valid_mask |= VALID_NVME_TEMP;
                    }
                    if selected_gpu.hotspot_c.is_finite() && selected_gpu.hotspot_c > 0.0 {
                        valid_mask |= VALID_GPU_HOTSPOT;
                    }
                    if selected_gpu.power_w.is_finite() && selected_gpu.power_w > 0.0 {
                        valid_mask |= VALID_GPU_POWER;
                    }
                    if !demo && traffic.etw_incomplete {
                        valid_mask |= FLAG_ETW_INCOMPLETE;
                    }
                    if (valid_mask
                        & (VALID_CPU_TEMP
                            | VALID_CPU_POWER
                            | VALID_BOARD_TEMP
                            | VALID_NVME_TEMP
                            | VALID_GPU_HOTSPOT
                            | VALID_GPU_POWER
                            | VALID_SOC_TEMP))
                        != 0
                    {
                        valid_mask |= VALID_THERMAL;
                    }

                    let (disk_read_bps, disk_write_bps) = if valid_mask & VALID_DISK_IO != 0 {
                        (
                            hw.disks
                                .iter()
                                .filter(|d| d.read_bps.is_finite())
                                .map(|d| d.read_bps)
                                .sum(),
                            hw.disks
                                .iter()
                                .filter(|d| d.write_bps.is_finite())
                                .map(|d| d.write_bps)
                                .sum(),
                        )
                    } else {
                        (f32::NAN, f32::NAN)
                    };
                    let sample = TelemetrySample {
                        timestamp_ms: now,
                        monotonic_ms: omnimeter_ipc::monotonic_ms(),
                        cpu_timestamp_ms: if cpu_r.total_pct.is_finite() { cpu_timestamp_ms } else { 0 },
                        memory_timestamp_ms: if mem_r.total_bytes > 0 { memory_timestamp_ms } else { 0 },
                        gpu_timestamp_ms: if !hw.gpus.is_empty() && selected_gpu.util_3d_pct >= 0.0 {
                            hw.gpu_timestamp_ms
                        } else {
                            0
                        },
                        thermal_timestamp_ms: if valid_mask & VALID_THERMAL != 0 {
                            hw.package_timestamp_ms
                        } else {
                            0
                        },
                        disk_timestamp_ms: if any_disk_io { hw.disk_timestamp_ms } else { 0 },
                        disk_temperature_timestamp_ms: hw.disk_temp_timestamp_ms,
                        probe_timestamp_ms: probe.timestamp_ms,
                        probe_attempt: probe.attempt,
                        probe_target_id: ping_target_id(&probe.target),
                        cpu_temperature_source: hw.package_source,
                        cpu_power_source: hw.package_power_source,
                        cpu_temp_diag: hw.package_temp_diag,
                        storage_status: 0,
                        valid_mask,
                        pill_dock_no_space: 0,
                        net_down_bps: net_r.down_bps as f32,
                        net_up_bps: net_r.up_bps as f32,
                        wan_down_bps: wan_opt.map_or(f32::NAN, |x| x[0]),
                        wan_up_bps: wan_opt.map_or(f32::NAN, |x| x[1]),
                        cpu_pct: cpu_r.total_pct,
                        cpu_mhz: cpu_r.current_mhz,
                        cpu_temp_c: if hw.thermal.cpu_temp_c.is_finite() && hw.thermal.cpu_temp_c > 0.0
                        {
                            hw.thermal.cpu_temp_c
                        } else {
                            f32::NAN
                        },
                        cpu_power_w: if hw.thermal.cpu_power_w.is_finite()
                            && hw.thermal.cpu_power_w > 0.0
                        {
                            hw.thermal.cpu_power_w
                        } else {
                            f32::NAN
                        },
                        soc_temp_c: if hw.thermal.soc_temp_c.is_finite() && hw.thermal.soc_temp_c > 0.0
                        {
                            hw.thermal.soc_temp_c
                        } else {
                            f32::NAN
                        },
                        board_temp_c: if hw.thermal.board_temp_c.is_finite()
                            && hw.thermal.board_temp_c > 0.0
                        {
                            hw.thermal.board_temp_c
                        } else {
                            f32::NAN
                        },
                        nvme_max_temp_c: if hw.thermal.nvme_max_temp_c.is_finite()
                            && hw.thermal.nvme_max_temp_c > 0.0
                        {
                            hw.thermal.nvme_max_temp_c
                        } else {
                            f32::NAN
                        },
                        gpu_hotspot_c: if selected_gpu.hotspot_c.is_finite()
                            && selected_gpu.hotspot_c > 0.0
                        {
                            selected_gpu.hotspot_c
                        } else {
                            f32::NAN
                        },
                        ram_used_bytes: mem_r.used_bytes,
                        ram_total_bytes: mem_r.total_bytes,
                        gpu_pct: selected_gpu.util_3d_pct,
                        gpu_temp_c: if selected_gpu.temp_c.is_finite() && selected_gpu.temp_c > 0.0
                        {
                            selected_gpu.temp_c
                        } else {
                            f32::NAN
                        },
                        gpu_power_w: if selected_gpu.power_w.is_finite() && selected_gpu.power_w > 0.0
                        {
                            selected_gpu.power_w
                        } else {
                            f32::NAN
                        },
                        gpu_core_mhz: selected_gpu.core_mhz,
                        vram_used_bytes: selected_gpu.vram_used_bytes,
                        vram_total_bytes: selected_gpu.vram_total_bytes,
                        disk_read_bps,
                        disk_write_bps,
                        ping_ms: if valid_mask & VALID_PING != 0 {
                            probe.rtt_ms
                        } else {
                            f32::NAN
                        },
                        gateway_ping_ms: if valid_mask & VALID_GATEWAY_PING != 0 {
                            probe.gateway_rtt_ms
                        } else {
                            f32::NAN
                        },
                        dns_rtt_ms: if valid_mask & VALID_DNS_PING != 0 {
                            probe.dns_rtt_ms
                        } else {
                            f32::NAN
                        },
                        jitter_ms: if valid_mask & VALID_PING != 0 {
                            probe.jitter_ms
                        } else {
                            f32::NAN
                        },
                        packet_loss_pct: if valid_mask & VALID_PING != 0 {
                            probe.loss_pct
                        } else {
                            f32::NAN
                        },
                        fps: fps_metrics.fps,
                        frametime_ms: fps_metrics.frametime_ms,
                        fps_1pct_low: fps_metrics.fps_1pct_low,
                        frametime_p99_ms: fps_metrics.frametime_p99_ms,
                        fps_01pct_low: fps_metrics.fps_01pct_low,
                        fps_stutters: fps_metrics.stutters,
                        battery_pct: hw.power.percent,
                        battery_watts: if valid_mask & VALID_BATTERY_POWER != 0 {
                            hw.power.watts
                        } else {
                            f32::NAN
                        },
                        battery_health_pct: hw.power.health_pct,
                        battery_temp_c: if valid_mask & VALID_BATTERY_TEMP != 0 {
                            hw.power.temp_c
                        } else {
                            f32::NAN
                        },
                        battery_voltage_v: if hw.power.has_battery
                            && hw.power.voltage_v.is_finite()
                            && hw.power.voltage_v > 0.0
                        {
                            hw.power.voltage_v
                        } else {
                            f32::NAN
                        },
                        battery_cycles: hw.power.cycle_count,
                        battery_design_mwh: hw.power.design_mwh,
                        battery_full_mwh: hw.power.full_mwh,
                        battery_remaining_mwh: hw.power.remaining_mwh,
                        battery_life_secs: hw.power.life_secs.unwrap_or(u32::MAX),
                        battery_ac_online: u32::from(hw.power.ac_online),
                        battery_charging: u32::from(hw.power.charging),
                        hotkey_status: 0,
                        cpu_throttle_flags: cpu_r.throttle_flags | hw.thermal.cpu_throttle_flags,
                        net_flags: (if os_metered { NET_FLAG_METERED_OS } else { 0 })
                            | (if rule_metered { NET_FLAG_METERED_RULE } else { 0 })
                            | (if network_is_wifi { NET_FLAG_WIFI } else { 0 }),
                    };
                    let desktop = if demo {
                        let fg = ForegroundSample {
                            app_key: r"c:\program files\brave\brave.exe".into(),
                            app_name: "Brave".into(),
                            app_file: r"C:\Program Files\Brave\brave.exe".into(),
                            context: "GitHub".into(),
                            virtual_desktop: 1,
                            is_remote_session: false,
                            ..Default::default()
                        };
                        DesktopActivitySnapshot {
                            windows: vec![
                                DesktopWindowSample {
                                    app_key: fg.app_key.clone(),
                                    app_name: fg.app_name.clone(),
                                    app_file: fg.app_file.clone(),
                                    context: fg.context.clone(),
                                    is_foreground: true,
                                    virtual_desktop: 1,
                                    ..Default::default()
                                },
                                DesktopWindowSample {
                                    app_key: r"c:\users\dev\appdata\local\programs\microsoft vs code\code.exe".into(),
                                    app_name: "VS Code".into(),
                                    app_file: r"C:\Users\dev\AppData\Local\Programs\Microsoft VS Code\Code.exe".into(),
                                    context: "omnimeter".into(),
                                    is_visible_split: true,
                                    virtual_desktop: 1,
                                    ..Default::default()
                                },
                            ],
                            foreground: fg,
                            active_virtual_desktop: 1,
                            is_remote_session: false,
                        }
                    } else if !cfg.privacy_pause
                        && cfg.wellbeing.enabled
                        && !cfg.wellbeing.paused
                        && !session_locked.load(Ordering::Acquire)
                    {
                        wellbeing::sample_desktop_snapshot_with_opts(
                            cfg.wellbeing.track_window_context,
                            cfg.wellbeing.count_media_while_idle,
                            cfg.wellbeing.ignore_os_shell_overlays,
                            cfg.wellbeing.suppress_private_browsing,
                            cfg.wellbeing.domain_only_browser_tracking,
                        )
                    } else {
                        DesktopActivitySnapshot::default()
                    };
                    let frame = Frame {
                        sample,
                        net: net_r,
                        traffic,
                        cores: cpu_r.per_core_pct,
                        core_mhzs: cpu_r.per_core_mhz,
                        core_kinds: cpu_r.per_core_kind,
                        displays: hw.displays,
                        system_fan_rpm: hw.system_fan_rpm,
                        system_fan_label: hw.system_fan_label,
                        gpus: hw.gpus,
                        disks: hw.disks,
                        specs: hw.specs,
                        memory: mem_r,
                        probe,
                        state: apps.state,
                        lost: apps.events_lost,
                        label,
                        oem_charge_limit_pct: hw.oem_charge_limit_pct,
                        desktop,
                        hw_idle_secs,
                        network_key,
                        os_metered,
                        network_is_wifi,
                    };
                    if output.send(frame).is_err() {
                        break;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(window as *mut _),
                            super::WM_APP_SAMPLE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            })
        {
            omnimeter_core::sys::log(&format!("Failed to start telemetry worker: {error}"));
        }
        Self {
            requests,
            frames,
            pending: false,
            resync_adapters: false,
            reset_baselines: false,
        }
    }

    pub fn drain_latest(&mut self) -> Option<Frame> {
        let mut latest = None;
        while let Ok(frame) = self.frames.try_recv() {
            latest = Some(frame);
        }
        if latest.is_some() {
            self.pending = false;
        }
        latest
    }

    pub fn request(&mut self, cfg: &Config) {
        if !self.pending
            && self
                .requests
                .try_send((cfg.clone(), self.resync_adapters, self.reset_baselines))
                .is_ok()
        {
            self.pending = true;
            self.resync_adapters = false;
            self.reset_baselines = false;
        }
    }
}

fn lhm_vendor_for_gpu_name(name: &str) -> Option<LhmGpuVendor> {
    let low = name.to_ascii_lowercase();
    if low.contains("intel") || low.contains("uhd") || low.contains("iris") || low.contains("arc") {
        Some(LhmGpuVendor::Intel)
    } else if low.contains("nvidia")
        || low.contains("geforce")
        || low.contains("quadro")
        || low.contains("rtx")
        || low.contains("gtx")
    {
        Some(LhmGpuVendor::Nvidia)
    } else if low.contains("amd") || low.contains("radeon") {
        Some(LhmGpuVendor::Amd)
    } else {
        None
    }
}

/// Fills missing native GPU fields (for example Intel Arc/iGPU clocks & temps or driverless hosts)
/// using cached LibreHardwareMonitor/OpenHardwareMonitor WMI metrics without waking sleeping dGPUs.
fn merge_lhm_gpu_fallbacks(
    gpus: &mut [LiveGpu],
    lhm_gpus: &[LhmGpuReading],
    prefer_low_power: bool,
) {
    if lhm_gpus.is_empty() || gpus.is_empty() {
        return;
    }
    let multi_gpu = gpus.len() > 1;
    let mut used = vec![false; lhm_gpus.len()];
    for g in gpus.iter_mut() {
        if prefer_low_power && multi_gpu && g.vram_used_bytes == u64::MAX && g.util_3d_pct <= 0.25 {
            continue;
        }
        let target_vendor = lhm_vendor_for_gpu_name(&g.name);
        let found_idx = if let Some(v) = target_vendor {
            lhm_gpus
                .iter()
                .enumerate()
                .find(|(idx, l)| !used[*idx] && l.vendor == Some(v))
                .map(|(idx, _)| idx)
                .or_else(|| {
                    lhm_gpus
                        .iter()
                        .enumerate()
                        .find(|(_, l)| l.vendor == Some(v))
                        .map(|(idx, _)| idx)
                })
        } else {
            None
        };
        let Some(idx) = found_idx else {
            continue;
        };
        used[idx] = true;
        let l = &lhm_gpus[idx];
        if !g.temp_c.is_finite() || g.temp_c <= 0.0 {
            if let Some(t) = l.temp_c {
                g.temp_c = t;
            }
        }
        if !g.hotspot_c.is_finite() || g.hotspot_c <= 0.0 {
            if let Some(hs) = l.hotspot_c {
                g.hotspot_c = hs;
            }
        }
        if !g.power_w.is_finite() {
            if let Some(pw) = l.power_w {
                g.power_w = pw;
            }
        }
        if g.core_mhz == 0 && l.core_mhz > 0 {
            g.core_mhz = l.core_mhz;
        }
        if g.mem_mhz == 0 && l.mem_mhz > 0 {
            g.mem_mhz = l.mem_mhz;
        }
        if g.fan_rpm == 0 && l.fan_rpm > 0 {
            g.fan_rpm = l.fan_rpm;
        }
        if g.util_3d_pct < 0.0 {
            if let Some(u) = l.util_3d_pct {
                g.util_3d_pct = u;
            }
        }
    }
}

#[cfg(test)]
mod lhm_gpu_merge_tests {
    use super::*;

    #[test]
    fn fills_missing_intel_gpu_metrics_without_overwriting_native_values_or_waking_dgpu() {
        let mut gpus = vec![
            LiveGpu {
                name: "Intel(R) Iris(R) Xe Graphics".into(),
                util_3d_pct: 14.0,
                temp_c: f32::NAN,
                power_w: f32::NAN,
                vram_used_bytes: 512 * 1024 * 1024,
                ..Default::default()
            },
            LiveGpu {
                name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(),
                util_3d_pct: -1.0,
                temp_c: f32::NAN,
                vram_used_bytes: u64::MAX,
                ..Default::default()
            },
        ];
        let lhm = vec![
            LhmGpuReading {
                vendor: Some(LhmGpuVendor::Intel),
                temp_c: Some(54.0),
                hotspot_c: None,
                power_w: Some(11.4),
                core_mhz: 1150,
                mem_mhz: 0,
                fan_rpm: 0,
                util_3d_pct: Some(25.0),
            },
            LhmGpuReading {
                vendor: Some(LhmGpuVendor::Nvidia),
                temp_c: Some(46.0),
                ..Default::default()
            },
        ];

        merge_lhm_gpu_fallbacks(&mut gpus, &lhm, true);

        // Native 14.0% PDH load preserved; missing Intel temp/watts/core clock filled cleanly.
        assert_eq!(gpus[0].util_3d_pct, 14.0);
        assert_eq!(gpus[0].temp_c, 54.0);
        assert_eq!(gpus[0].power_w, 11.4);
        assert_eq!(gpus[0].core_mhz, 1150);
        // Sleeping hybrid dGPU (prefer_low_power + unknown VRAM + idle) stays sleeping.
        assert!(gpus[1].temp_c.is_nan());
    }
}
