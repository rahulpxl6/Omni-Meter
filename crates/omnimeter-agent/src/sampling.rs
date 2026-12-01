//! All hardware providers live on one worker. At most one request is outstanding.
use super::apps::{self, AppTracker};
use omnimeter_core::config::Config;
use omnimeter_ipc::shm::*;
use omnimeter_sensors::{
    cpu::CpuSampler,
    gpu::GpuSampler,
    memory,
    network::{self, NetReading, NetSampler},
    pawnio,
    power::PowerSampler,
    probe, specs,
    storage::DiskSampler,
    thermal::ThermalSampler,
};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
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
}

pub(super) struct Sampler {
    requests: mpsc::SyncSender<(Config, bool)>,
    pub frames: mpsc::Receiver<Frame>,
    pub pending: bool,
    pub refresh: bool,
}

impl Sampler {
    pub fn new(hwnd: HWND, probe_state: Arc<Mutex<probe::ProbeStatus>>, demo: bool) -> Self {
        let window = hwnd.0 as isize;
        let (requests, queue) = mpsc::sync_channel::<(Config, bool)>(1);
        let (output, frames) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("omnimeter-sampler".into())
            .spawn(move || {
                let mut net = NetSampler::new();
                let mut cpu = CpuSampler::new();
                let mut gpu = GpuSampler::new();
                let mut disk = DiskSampler::new();
                let mut power = PowerSampler::new();
                let thermal = ThermalSampler::new();
                let ram_speed = memory::sample(None).speed_mts;
                let mut specs = specs::collect_static_specs(&power.sample());
                let mut apps = AppTracker::new();
                let mut gpus = Vec::new();
                let mut tick = 0u64;
                let mut gpu_timestamp_ms = 0;
                let mut package_reader = None;
                while let Ok((cfg, refresh)) = queue.recv() {
                    tick += 1;
                    if refresh {
                        net.force_refresh();
                    }
                    let net_r = if demo {
                        super::demo_reading(tick)
                    } else {
                        net.sample(&cfg.connection)
                    };
                    let mut cpu_r = cpu.sample();
                    let cpu_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    let mut mem_r = memory::sample(Some(ram_speed));
                    let memory_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    if tick % 2 == 1 || gpus.is_empty() {
                        gpus = gpu.sample();
                        gpu_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    }
                    let mut disks = disk.sample();
                    let disk_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    let pwr_r = power.sample();
                    let hw_r = pawnio::HardwareSensors::default();
                    let mut therm_r = thermal.sample(&gpu.aux_sensors(), &hw_r, &disks);
                    let thermal_timestamp_ms = chrono::Utc::now().timestamp_millis();
                    if tick.is_multiple_of(5) {
                        specs::refresh_dynamic_specs(&mut specs, &pwr_r);
                    }
                    let probe = probe_state.lock().map(|g| g.clone()).unwrap_or_default();
                    let traffic = if demo {
                        apps::AppTraffic::default()
                    } else {
                        apps.tick(
                            &cfg.connection,
                            net.active_luids(),
                            cfg.exclude_lan_from_live_speeds,
                        )
                    };

                    let now = chrono::Utc::now().timestamp_millis();
                    if now - cpu_timestamp_ms > 4500 {
                        cpu_r.total_pct = f32::NAN;
                        cpu_r.per_core_pct.clear();
                    }
                    if now - memory_timestamp_ms > 4500 {
                        mem_r.used_bytes = 0;
                        mem_r.total_bytes = 0;
                    }
                    if now - gpu_timestamp_ms > 4500 {
                        for g in &mut gpus {
                            g.util_3d_pct = -1.0;
                            g.temp_c = 0.0;
                            g.hotspot_c = 0.0;
                            g.power_w = 0.0;
                            g.vram_used_bytes = u64::MAX;
                        }
                        therm_r.cpu_temp_c = 0.0;
                        therm_r.cpu_power_w = 0.0;
                        therm_r.soc_temp_c = 0.0;
                    }
                    let mut package_timestamp = gpu_timestamp_ms.min(thermal_timestamp_ms);
                    let mut package_source = u32::from(therm_r.cpu_temp_c > 0.0);
                    if package_source == 0 {
                        let reader = package_reader.get_or_insert_with(omnimeter_sensors::package_temperature::CpuPackageReader::new);
                        if let Some((temp, observed, src)) = reader.latest_with_source() {
                            therm_r.cpu_temp_c = temp;
                            package_timestamp = observed;
                            package_source = src;
                        }
                    }
                    if now - disk.temperature_timestamp_ms > 15000 {
                        for d in &mut disks {
                            d.temp_c = 0.0;
                        }
                        therm_r.nvme_max_temp_c = 0.0;
                    }
                    if now - disk_timestamp_ms > 4500 {
                        for d in &mut disks {
                            d.read_bps = f32::NAN;
                            d.write_bps = f32::NAN;
                        }
                    }
                    let wan_opt = traffic.wan_rates;
                    let mut valid_mask = 0u32;
                    if cpu_r.total_pct.is_finite() {
                        valid_mask |= VALID_CPU;
                    }
                    if mem_r.total_bytes > 0 {
                        valid_mask |= VALID_MEMORY;
                    }
                    if !disks.is_empty()
                        && disks
                            .iter()
                            .all(|d| d.read_bps.is_finite() && d.write_bps.is_finite())
                    {
                        valid_mask |= VALID_DISK_IO;
                    }
                    if !net_r.measured {
                        valid_mask |= UNAVAILABLE_INTERFACE;
                    }
                    if wan_opt.is_some() {
                        valid_mask |= VALID_INTERNET;
                    }
                    if probe.replied
                        && probe.target == cfg.ping_target
                        && probe
                            .completed
                            .is_some_and(|at| at.elapsed() < Duration::from_secs(5))
                    {
                        valid_mask |= VALID_PING;
                    }
                    if gpus.first().is_some_and(|g| g.util_3d_pct >= 0.0) {
                        valid_mask |= VALID_GPU;
                    }
                    if pwr_r.remaining_valid { valid_mask |= VALID_BATTERY_REMAINING; }
                    if pwr_r.watts_valid { valid_mask |= VALID_BATTERY_POWER; }
                    if pwr_r.has_battery {
                        valid_mask |= VALID_BATTERY;
                    }
                    if pwr_r.design_mwh > 0 && pwr_r.full_mwh > 0 {
                        valid_mask |= VALID_BATTERY_HEALTH;
                    }
                    if !probe.wifi_ssid.is_empty() {
                        valid_mask |= VALID_WIFI;
                    }
                    if hw_r.cpu_package_temp_c.is_some() {
                        valid_mask |= VALID_PAWNIO_TEMPS;
                    }
                    if therm_r.cpu_temp_c > 0.0
                        || therm_r.board_temp_c > 0.0
                        || therm_r.nvme_max_temp_c > 0.0
                    {
                        valid_mask |= VALID_THERMAL;
                    }

                    let gpu0 = gpus.first().cloned().unwrap_or_default();
                    let disk_read_bps: f32 = if valid_mask & VALID_DISK_IO != 0 {
                        disks.iter().map(|d| d.read_bps).sum()
                    } else {
                        f32::NAN
                    };
                    let disk_write_bps: f32 = if valid_mask & VALID_DISK_IO != 0 {
                        disks.iter().map(|d| d.write_bps).sum()
                    } else {
                        f32::NAN
                    };
                    let sample = TelemetrySample {
                        timestamp_ms: chrono::Utc::now().timestamp_millis(),
                        cpu_timestamp_ms: if cpu_r.total_pct.is_finite() {
                            cpu_timestamp_ms
                        } else {
                            0
                        },
                        memory_timestamp_ms: if mem_r.total_bytes > 0 {
                            memory_timestamp_ms
                        } else {
                            0
                        },
                        gpu_timestamp_ms,
                        thermal_timestamp_ms: package_timestamp,
                        disk_timestamp_ms,
                        disk_temperature_timestamp_ms: disk.temperature_timestamp_ms,
                        probe_timestamp_ms: probe.timestamp_ms,
                        probe_attempt: probe.attempt,
                        probe_target_id: ping_target_id(&probe.target),
                        cpu_temperature_source: package_source,
                        storage_status: 0,
                        valid_mask,
                        pill_dock_no_space: 0,
                        net_down_bps: net_r.down_bps as f32,
                        net_up_bps: net_r.up_bps as f32,
                        wan_down_bps: wan_opt.map_or(0.0, |x| x[0]),
                        wan_up_bps: wan_opt.map_or(0.0, |x| x[1]),
                        cpu_pct: cpu_r.total_pct,
                        cpu_mhz: cpu_r.current_mhz,
                        cpu_temp_c: therm_r.cpu_temp_c,
                        cpu_power_w: therm_r.cpu_power_w,
                        soc_temp_c: therm_r.soc_temp_c,
                        board_temp_c: therm_r.board_temp_c,
                        nvme_max_temp_c: therm_r.nvme_max_temp_c,
                        gpu_hotspot_c: gpu0.hotspot_c,
                        ram_used_bytes: mem_r.used_bytes,
                        ram_total_bytes: mem_r.total_bytes,
                        gpu_pct: gpu0.util_3d_pct.max(0.0),
                        gpu_temp_c: gpu0.temp_c,
                        gpu_power_w: gpu0.power_w,
                        gpu_core_mhz: gpu0.core_mhz,
                        vram_used_bytes: gpu0.vram_used_bytes,
                        vram_total_bytes: gpu0.vram_total_bytes,
                        disk_read_bps,
                        disk_write_bps,
                        ping_ms: if valid_mask & VALID_PING != 0 {
                            probe.rtt_ms
                        } else {
                            0.0
                        },
                        jitter_ms: probe.jitter_ms,
                        packet_loss_pct: probe.loss_pct,
                        battery_pct: pwr_r.percent,
                        battery_watts: pwr_r.watts,
                        battery_health_pct: pwr_r.health_pct,
                        battery_temp_c: pwr_r.temp_c,
                        battery_voltage_v: pwr_r.voltage_v,
                        battery_cycles: pwr_r.cycle_count,
                        battery_design_mwh: pwr_r.design_mwh,
                        battery_full_mwh: pwr_r.full_mwh,
                        battery_remaining_mwh: pwr_r.remaining_mwh,
                        battery_life_secs: pwr_r.life_secs.unwrap_or(u32::MAX),
                        battery_ac_online: u32::from(pwr_r.ac_online),
                        battery_charging: u32::from(pwr_r.charging),
                    };
                    let label = network::selection_label(&cfg.connection, &net.active());
                    let frame = Frame {
                        sample,
                        net: net_r,
                        traffic,
                        cores: cpu_r.per_core_pct,
                        gpus: gpus.clone(),
                        disks,
                        specs: specs.clone(),
                        memory: mem_r,
                        probe,
                        state: apps.state,
                        lost: apps.events_lost,
                        label,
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
            refresh: false,
        }
    }

    pub fn request(&mut self, cfg: &Config) {
        if !self.pending && self.requests.try_send((cfg.clone(), self.refresh)).is_ok() {
            self.pending = true;
            self.refresh = false;
        }
    }
}
