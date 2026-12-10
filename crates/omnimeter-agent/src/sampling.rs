//! Decoupled telemetry pipeline:
//! * Fast `omnimeter-sampler` worker (1 Hz): Net, CPU, RAM, ETW App Traffic, per-process Disk I/O.
//! * Async `omnimeter-hw-sensors` worker (~2.5s): DXGI/NVML/ADL2 GPU, ACPI/Drive Thermals, Battery/OEM, Specs.

use super::apps::{self, AppTracker};
use omnimeter_core::config::Config;
use omnimeter_ipc::shm::*;
use omnimeter_sensors::{
    battery_advisor,
    cpu::CpuSampler,
    gpu::{self, GpuSampler},
    memory,
    network::{self, NetReading, NetSampler},
    package_temperature::CpuPackageReader,
    power::PowerSampler,
    probe,
    processes::ProcessIoSampler,
    specs,
    storage::DiskSampler,
    thermal::ThermalSampler,
    wellbeing::{self, DesktopActivitySnapshot, DesktopWindowSample, ForegroundSample},
};
use std::sync::{
    Arc, Mutex, mpsc,
    atomic::{AtomicBool, Ordering},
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
}

#[derive(Clone, Default)]
struct HwSnapshot {
    gpus: Vec<LiveGpu>,
    disks: Vec<LiveDisk>,
    power: omnimeter_sensors::power::PowerReading,
    thermal: omnimeter_sensors::thermal::ThermalReading,
    specs: SystemSpecs,
    oem_charge_limit_pct: u32,
    gpu_at: Option<Instant>,
    disk_at: Option<Instant>,
    disk_temp_at: Option<Instant>,
    package_at: Option<Instant>,
    gpu_timestamp_ms: i64,
    disk_timestamp_ms: i64,
    disk_temp_timestamp_ms: i64,
    package_timestamp_ms: i64,
    package_source: u32,
    package_power_source: u32,
    package_temp_diag: u32,
}

pub(super) struct Sampler {
    requests: mpsc::SyncSender<(Config, bool, bool)>,
    pub frames: mpsc::Receiver<Frame>,
    pub pending: bool,
    pub resync_adapters: bool,
    pub reset_baselines: bool,
}

fn spawn_hw_worker(throttled: Arc<AtomicBool>) -> (Arc<Mutex<HwSnapshot>>, mpsc::SyncSender<()>) {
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
            let mut tick = 0u64;
            let mut last_disk_temp_ts = 0i64;
            let mut last_disk_temp_at: Option<Instant> = None;

            loop {
                tick += 1;
                let gpus = gpu.sample();
                let gpu_at = Instant::now();
                let gpu_ts = chrono::Utc::now().timestamp_millis();
                let disks = disk.sample();
                let disk_at = Some(Instant::now());
                let disk_ts = chrono::Utc::now().timestamp_millis();
                if disk.temperature_timestamp_ms > 0 && disk.temperature_timestamp_ms != last_disk_temp_ts {
                    last_disk_temp_ts = disk.temperature_timestamp_ms;
                    last_disk_temp_at = Some(Instant::now());
                } else if last_disk_temp_at.is_none() && disks.iter().any(|d| d.temp_c > 0.0) {
                    last_disk_temp_at = Some(Instant::now());
                }
                let pwr = power.sample();
                let mut therm = thermal.sample(&gpu.aux_sensors(), &disks);
                let thermal_at = Instant::now();
                let thermal_ts = chrono::Utc::now().timestamp_millis();

                let mut pkg_ts = if therm.cpu_temp_source == 1 || therm.cpu_power_source == 2 {
                    gpu_ts.min(thermal_ts)
                } else {
                    thermal_ts
                };
                let mut pkg_at = if therm.cpu_temp_source != 0 || therm.cpu_power_source != 0 {
                    Some(if therm.cpu_temp_source == 1 || therm.cpu_power_source == 2 {
                        gpu_at
                    } else {
                        thermal_at
                    })
                } else {
                    None
                };
                let mut pkg_src = therm.cpu_temp_source;
                let mut pkg_diag = therm.cpu_temp_diag;
                if pkg_src == 0 {
                    if let Some((temp, observed, src)) = package_reader.latest_with_source() {
                        therm.cpu_temp_c = temp;
                        pkg_ts = observed;
                        pkg_at = Some(Instant::now());
                        pkg_src = src;
                        pkg_diag = 0;
                    }
                }
                let mut pwr_src = therm.cpu_power_source;
                if pwr_src == 0 {
                    if let Some((watts, observed, src)) = package_reader.latest_power_with_source() {
                        therm.cpu_power_w = watts;
                        pwr_src = src;
                        if pkg_src == 0 {
                            pkg_ts = observed;
                            pkg_at = Some(Instant::now());
                        }
                    }
                }

                if tick.is_multiple_of(2) {
                    specs::refresh_dynamic_specs(&mut sys_specs, &pwr);
                }
                sys_specs.acpi_zone = thermal.acpi_zone_name().unwrap_or_default();
                let oem_cap = battery_advisor::cached_oem_charge_limit_pct(&sys_specs.system_manufacturer);

                if let Ok(mut out) = state.lock() {
                    *out = HwSnapshot {
                        gpus,
                        disks,
                        power: pwr,
                        thermal: therm,
                        specs: sys_specs.clone(),
                        oem_charge_limit_pct: oem_cap,
                        gpu_at: Some(gpu_at),
                        disk_at,
                        disk_temp_at: last_disk_temp_at,
                        package_at: pkg_at,
                        gpu_timestamp_ms: gpu_ts,
                        disk_timestamp_ms: disk_ts,
                        disk_temp_timestamp_ms: disk.temperature_timestamp_ms,
                        package_timestamp_ms: pkg_ts,
                        package_source: pkg_src,
                        package_power_source: pwr_src,
                        package_temp_diag: pkg_diag,
                    };
                }

                let sleep_ms = if throttled.load(Ordering::Relaxed) { 6500 } else { 2200 };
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
        throttled: Arc<AtomicBool>,
        session_locked: Arc<AtomicBool>,
        demo: bool,
    ) -> Self {
        let window = hwnd.0 as isize;
        let (requests, queue) = mpsc::sync_channel::<(Config, bool, bool)>(1);
        let (output, frames) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("omnimeter-sampler".into())
            .spawn(move || {
                let mut net = NetSampler::new();
                let mut cpu = CpuSampler::new();
                let mut apps = AppTracker::new();
                let mut disk_io = ProcessIoSampler::default();
                let ram_speed = memory::sample(None).speed_mts;
                let (hw_shared, wake_hw) = spawn_hw_worker(Arc::clone(&throttled));
                let mut tick = 0u64;

                while let Ok((cfg, resync_adapters, reset_baselines)) = queue.recv() {
                    tick += 1;
                    if reset_baselines {
                        net.reset_baselines();
                        net.force_refresh();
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
                    let mut traffic = if demo {
                        apps::AppTraffic::default()
                    } else {
                        apps.tick(
                            &cfg.connection,
                            net.active_luids(),
                            cfg.exclude_lan_from_live_speeds,
                        )
                    };
                    if !demo {
                        let deltas = disk_io.sample_deltas();
                        apps::merge_disk_io(&mut traffic, &deltas);
                    }

                    let mut hw = hw_shared.lock().map(|g| g.clone()).unwrap_or_default();
                    let now = chrono::Utc::now().timestamp_millis();
                    if cpu_at.elapsed() > Duration::from_millis(4500) {
                        cpu_r.total_pct = f32::NAN;
                        cpu_r.per_core_pct.clear();
                    }
                    if memory_at.elapsed() > Duration::from_millis(4500) {
                        mem_r.used_bytes = 0;
                        mem_r.total_bytes = 0;
                    }
                    if hw.gpu_at.is_some_and(|at| at.elapsed() > Duration::from_secs(12)) {
                        for g in &mut hw.gpus {
                            g.util_3d_pct = -1.0;
                            g.temp_c = 0.0;
                            g.hotspot_c = 0.0;
                            g.power_w = 0.0;
                            g.vram_used_bytes = u64::MAX;
                        }
                        hw.thermal.soc_temp_c = 0.0;
                        if hw.package_source == 1 {
                            hw.thermal.cpu_temp_c = 0.0;
                            hw.package_source = 0;
                        }
                        if hw.package_power_source == 2 {
                            hw.thermal.cpu_power_w = 0.0;
                            hw.package_power_source = 0;
                        }
                    }
                    if hw.package_at.is_some_and(|at| at.elapsed() > Duration::from_secs(12)) {
                        hw.thermal.cpu_temp_c = 0.0;
                        hw.thermal.cpu_power_w = 0.0;
                        hw.package_source = 0;
                        hw.package_power_source = 0;
                    }
                    if hw.disk_temp_at.is_some_and(|at| at.elapsed() > Duration::from_secs(20)) {
                        for d in &mut hw.disks {
                            d.temp_c = 0.0;
                        }
                        hw.thermal.nvme_max_temp_c = 0.0;
                    }
                    if hw.disk_at.is_some_and(|at| at.elapsed() > Duration::from_secs(12)) {
                        for d in &mut hw.disks {
                            d.read_bps = f32::NAN;
                            d.write_bps = f32::NAN;
                        }
                    }

                    let wan_opt = traffic.wan_rates;
                    let (fps, frametime_ms) = if demo {
                        (118.4, 8.4)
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
                            .unwrap_or((f32::NAN, f32::NAN))
                    };
                    let selected_gpu = gpu::select_gpu(&hw.gpus, &cfg.preferred_gpu)
                        .map(|(_, g)| g.clone())
                        .unwrap_or_default();

                    let any_disk_io = hw
                        .disks
                        .iter()
                        .any(|d| d.read_bps.is_finite() && d.write_bps.is_finite());
                    let target_trimmed = cfg.ping_target.trim();
                    let probe_fresh =
                        probe.completed.is_some_and(|at| at.elapsed() < Duration::from_secs(6));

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
                    if selected_gpu.util_3d_pct >= 0.0 {
                        valid_mask |= VALID_GPU;
                    }
                    if hw.power.remaining_valid {
                        valid_mask |= VALID_BATTERY_REMAINING;
                    }
                    if hw.power.watts_valid {
                        valid_mask |= VALID_BATTERY_POWER;
                    }
                    if hw.power.has_battery {
                        valid_mask |= VALID_BATTERY;
                    }
                    if hw.power.design_mwh > 0 && hw.power.full_mwh > 0 {
                        valid_mask |= VALID_BATTERY_HEALTH;
                    }
                    if !probe.wifi_ssid.is_empty() {
                        valid_mask |= VALID_WIFI;
                    }
                    if hw.thermal.cpu_temp_c > 0.0
                        || hw.thermal.cpu_power_w > 0.0
                        || hw.thermal.board_temp_c > 0.0
                        || hw.thermal.nvme_max_temp_c > 0.0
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
                        wan_down_bps: wan_opt.map_or(0.0, |x| x[0]),
                        wan_up_bps: wan_opt.map_or(0.0, |x| x[1]),
                        cpu_pct: cpu_r.total_pct,
                        cpu_mhz: cpu_r.current_mhz,
                        cpu_temp_c: hw.thermal.cpu_temp_c,
                        cpu_power_w: hw.thermal.cpu_power_w,
                        soc_temp_c: hw.thermal.soc_temp_c,
                        board_temp_c: hw.thermal.board_temp_c,
                        nvme_max_temp_c: hw.thermal.nvme_max_temp_c,
                        gpu_hotspot_c: selected_gpu.hotspot_c,
                        ram_used_bytes: mem_r.used_bytes,
                        ram_total_bytes: mem_r.total_bytes,
                        gpu_pct: selected_gpu.util_3d_pct.max(0.0),
                        gpu_temp_c: selected_gpu.temp_c,
                        gpu_power_w: selected_gpu.power_w,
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
                        jitter_ms: probe.jitter_ms,
                        packet_loss_pct: probe.loss_pct,
                        fps,
                        frametime_ms,
                        battery_pct: hw.power.percent,
                        battery_watts: hw.power.watts,
                        battery_health_pct: hw.power.health_pct,
                        battery_temp_c: hw.power.temp_c,
                        battery_voltage_v: hw.power.voltage_v,
                        battery_cycles: hw.power.cycle_count,
                        battery_design_mwh: hw.power.design_mwh,
                        battery_full_mwh: hw.power.full_mwh,
                        battery_remaining_mwh: hw.power.remaining_mwh,
                        battery_life_secs: hw.power.life_secs.unwrap_or(u32::MAX),
                        battery_ac_online: u32::from(hw.power.ac_online),
                        battery_charging: u32::from(hw.power.charging),
                        hotkey_status: 0,
                    };
                    let label = network::selection_label(&cfg.connection, &net.active());
                    let desktop = if demo {
                        let fg = ForegroundSample {
                            app_key: r"c:\program files\brave\brave.exe".into(),
                            app_name: "Brave".into(),
                            app_file: r"C:\Program Files\Brave\brave.exe".into(),
                            context: "GitHub".into(),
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
                                    ..Default::default()
                                },
                                DesktopWindowSample {
                                    app_key: r"c:\users\dev\appdata\local\programs\microsoft vs code\code.exe".into(),
                                    app_name: "VS Code".into(),
                                    app_file: r"C:\Users\dev\AppData\Local\Programs\Microsoft VS Code\Code.exe".into(),
                                    context: "omnimeter".into(),
                                    is_visible_split: true,
                                    ..Default::default()
                                },
                            ],
                            foreground: fg,
                        }
                    } else if cfg.wellbeing.enabled && !cfg.wellbeing.paused && !session_locked.load(Ordering::Acquire) {
                        wellbeing::sample_desktop_snapshot(
                            cfg.wellbeing.track_window_context,
                            cfg.wellbeing.count_media_while_idle,
                            cfg.wellbeing.ignore_os_shell_overlays,
                        )
                    } else {
                        DesktopActivitySnapshot::default()
                    };
                    let frame = Frame {
                        sample,
                        net: net_r,
                        traffic,
                        cores: cpu_r.per_core_pct,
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
            .expect("start telemetry worker");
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
