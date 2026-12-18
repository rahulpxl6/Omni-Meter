//! Translates `omnimeter-service.exe` shared flow snapshots into live per-app
//! deltas (fixing SpeedMeter's `luid == 0` specific-adapter leak) plus per-process
//! CPU/RAM aggregation.

use omnimeter_core::config::Connection;
use omnimeter_ipc::get_wide;
use omnimeter_ipc::service_table::{ByteCounters, FlowEntry, ServiceReader, ServiceSnapshot};
use omnimeter_ipc::shm::{AppsServiceState, LiveApp};
use omnimeter_sensors::processes::ProcessIoDelta;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

struct PrevFlow {
    total: ByteCounters,
    internet: ByteCounters,
    seen: Instant,
}

impl Default for PrevFlow {
    fn default() -> Self {
        Self {
            total: ByteCounters::default(),
            internet: ByteCounters::default(),
            seen: Instant::now(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FpsMetrics {
    pub fps: f32,
    pub frametime_ms: f32,
    pub fps_1pct_low: f32,
    pub fps_01pct_low: f32,
    pub frametime_p99_ms: f32,
    pub stutters: u32,
}

impl Default for FpsMetrics {
    fn default() -> Self {
        Self {
            fps: f32::NAN,
            frametime_ms: f32::NAN,
            fps_1pct_low: f32::NAN,
            fps_01pct_low: f32::NAN,
            frametime_p99_ms: f32::NAN,
            stutters: 0,
        }
    }
}

#[derive(Default)]
pub struct AppTraffic {
    pub wan_rates: Option<[f32; 2]>,
    pub wan_bytes: ByteCounters,
    pub live: Vec<LiveApp>,
    pub history: Vec<omnimeter_storage::AppDelta>,
    pub fps_by_pid: HashMap<u32, FpsMetrics>,
    pub truncated_apps: u32,
    pub truncated_flows: u32,
    pub truncated_adapters: u32,
    pub etw_incomplete: bool,
    pub etw_events_lost_delta: u64,
}

pub struct AppTracker {
    reader: Option<ServiceReader>,
    next_open: Instant,
    snap: ServiceSnapshot,
    generation: Option<u64>,
    prev: HashMap<(u32, u64, u64), PrevFlow>,
    prev_presents: HashMap<(u32, u64, u64), (u32, u32, Instant)>,
    prev_adapters: HashMap<u64, ByteCounters>,
    prev_sample_ms: Option<u64>,
    prev_updated_ms: Option<i64>,
    prev_events_lost: u64,
    live_scope: Option<(Connection, Vec<u64>, bool)>,
    last_live: Vec<LiveApp>,
    last_wan_rates: Option<[f32; 2]>,
    last_fps_by_pid: HashMap<u32, FpsMetrics>,
    last_truncated_apps: u32,
    last_truncated_flows: u32,
    last_truncated_adapters: u32,
    own_session: u32,
    stale_since: Option<Instant>,
    pub state: AppsServiceState,
    pub events_lost: u64,
}

impl Default for AppTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AppTracker {
    pub fn new() -> Self {
        let mut own_session = u32::MAX;
        unsafe {
            let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session);
        }
        Self {
            reader: None,
            next_open: Instant::now(),
            snap: ServiceSnapshot::default(),
            generation: None,
            prev: HashMap::new(),
            prev_presents: HashMap::new(),
            prev_adapters: HashMap::new(),
            prev_sample_ms: None,
            prev_updated_ms: None,
            prev_events_lost: 0,
            live_scope: None,
            last_live: Vec::new(),
            last_wan_rates: None,
            last_fps_by_pid: HashMap::new(),
            last_truncated_apps: 0,
            last_truncated_flows: 0,
            last_truncated_adapters: 0,
            own_session,
            stale_since: None,
            state: AppsServiceState::Off,
            events_lost: 0,
        }
    }

    pub fn new_with_reader(reader: ServiceReader, own_session: u32) -> Self {
        let mut tracker = Self::new();
        tracker.reader = Some(reader);
        tracker.own_session = own_session;
        tracker
    }

    pub fn replace_reader(&mut self, reader: ServiceReader) {
        self.reader = Some(reader);
        self.stale_since = None;
    }

    /// Clears rate/delta baselines after system sleep/wake so resume ticks never emit stale rates.
    pub fn reset_baselines(&mut self) {
        self.prev.clear();
        self.prev_presents.clear();
        self.prev_adapters.clear();
        self.prev_sample_ms = None;
        self.prev_updated_ms = None;
        self.prev_events_lost = self.snap.events_lost;
        self.last_wan_rates = None;
        self.last_live.clear();
        self.last_fps_by_pid.clear();
    }

    pub fn tick_with_vpn(
        &mut self,
        conn: &Connection,
        luids: &[u64],
        vpn_luids: &[u64],
        internet_only: bool,
    ) -> AppTraffic {
        if self.reader.is_none() && Instant::now() >= self.next_open {
            self.next_open = Instant::now() + Duration::from_secs(4);
            self.reader = ServiceReader::open();
        }
        let Some(reader) = self.reader.as_ref() else {
            self.state = AppsServiceState::Off;
            return AppTraffic::default();
        };
        if !reader.read(&mut self.snap) {
            self.prev_sample_ms = None;
            self.prev_updated_ms = None;
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if self.snap.error != 0 {
            self.prev_sample_ms = None;
            self.prev_updated_ms = None;
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if !self.snap.is_fresh() {
            self.state = AppsServiceState::Error;
            self.prev_sample_ms = None;
            self.prev_updated_ms = None;
            let since = *self.stale_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(10) {
                self.reader = None;
                self.state = AppsServiceState::Off;
            }
            return AppTraffic::default();
        }
        self.stale_since = None;
        self.state = AppsServiceState::Counting;
        self.events_lost = self.snap.events_lost;
        self.consume_snapshot_with_vpn(conn, luids, vpn_luids, internet_only)
    }

    #[cfg(test)]
    fn consume_snapshot(
        &mut self,
        conn: &Connection,
        luids: &[u64],
        internet_only: bool,
    ) -> AppTraffic {
        self.consume_snapshot_with_vpn(conn, luids, &[], internet_only)
    }

    fn consume_snapshot_with_vpn(
        &mut self,
        conn: &Connection,
        luids: &[u64],
        vpn_luids: &[u64],
        internet_only: bool,
    ) -> AppTraffic {
        let now = Instant::now();
        let same_generation = self.generation == Some(self.snap.generation);
        let same_scope = self
            .live_scope
            .as_ref()
            .is_some_and(|(previous, adapters, wan)| {
                previous == conn && adapters == luids && *wan == internet_only
            });
        let updated_ms = self.snap.updated_ms;
        let mono_ms = if self.snap.monotonic_ms > 0 {
            self.snap.monotonic_ms
        } else {
            updated_ms.max(0) as u64
        };
        if same_generation && same_scope && self.prev_sample_ms == Some(mono_ms) {
            return AppTraffic {
                wan_rates: self.last_wan_rates,
                live: self.last_live.clone(),
                fps_by_pid: self.last_fps_by_pid.clone(),
                truncated_apps: self.last_truncated_apps,
                truncated_flows: self.last_truncated_flows,
                truncated_adapters: self.last_truncated_adapters,
                ..AppTraffic::default()
            };
        }
        if !same_generation {
            self.prev.clear();
            self.prev_presents.clear();
            self.prev_adapters.clear();
            self.prev_events_lost = self.snap.events_lost;
        }
        self.generation = Some(self.snap.generation);
        let previous_mono = self.prev_sample_ms.replace(mono_ms);
        let previous_ms = self.prev_updated_ms.replace(updated_ms);
        let etw_events_lost_delta = if previous_mono.is_some() {
            self.snap.events_lost.saturating_sub(self.prev_events_lost)
        } else {
            0
        };
        self.prev_events_lost = self.snap.events_lost;
        let same_adapter_selection = self
            .live_scope
            .as_ref()
            .is_some_and(|(previous, adapters, _)| previous == conn && adapters == luids);
        if !same_scope {
            self.live_scope = Some((conn.clone(), luids.to_vec(), internet_only));
        }
        let elapsed = previous_mono.map_or(0, |previous| mono_ms.saturating_sub(previous));
        // Suppress live rate calculation if wall clock jumped >15s while GetTickCount64 stayed <=5s
        // (for instance standby/hibernate resume or VM pause) so cumulative sleep bytes don't spike speeds.
        let wall_jumped = previous_ms.is_some_and(|pm| updated_ms.saturating_sub(pm) > 15_000);
        let counting = same_generation
            && same_adapter_selection
            && (1..=5000).contains(&elapsed)
            && !wall_jumped;
        // A delayed update within one archive minute still has exact cumulative bytes.
        let same_minute =
            previous_ms.is_some_and(|ms| ms.div_euclid(60_000) == updated_ms.div_euclid(60_000));
        let archive =
            counting || (same_generation && same_adapter_selection && elapsed > 0 && same_minute);
        let dt = if counting {
            elapsed as f64 / 1000.0
        } else {
            1.0
        };

        let include_unresolved = matches!(conn, Connection::All) && !luids.is_empty();
        // When `Connection::All` monitors physical NICs while an active VPN tunnel also exposes
        // inner flows, prefer per-app inner flows on `vpn_luids` and suppress duplicate outer
        // encrypted carrier flows of VPN daemons on physical NICs so traffic is neither attributed
        // to the VPN service nor double-counted.
        let dedup_vpn_inner = !vpn_luids.is_empty()
            && matches!(conn, Connection::All)
            && self.snap.flows.iter().any(|f| {
                vpn_luids.contains(&f.luid)
                    && self
                        .prev
                        .get(&(f.pid, f.created, f.luid))
                        .is_some_and(|p| f.total.rx > p.total.rx || f.total.tx > p.total.tx)
            });
        let mut wan_rx = 0u64;
        let mut wan_tx = 0u64;
        for a in &self.snap.adapters {
            if let Some(prior) = self.prev_adapters.insert(a.luid, a.internet) {
                if archive && (luids.contains(&a.luid) || (a.luid == 0 && include_unresolved)) {
                    let d = a.internet.since(prior);
                    wan_rx += d.rx;
                    wan_tx += d.tx;
                }
            }
        }
        let wan_speeds = (counting && !luids.is_empty())
            .then_some([(wan_rx as f64 / dt) as f32, (wan_tx as f64 / dt) as f32]);

        let mut by_pid: HashMap<u32, LiveApp> = HashMap::new();
        let mut history = Vec::new();
        let mut presents_by_pid: HashMap<u32, (u32, u32, u32, u32, u32)> = HashMap::new();
        for f in &self.snap.flows {
            let id = (f.pid, f.created, f.luid);
            let prev_p = self
                .prev_presents
                .insert(id, (f.present_count, f.present_stutters, now));
            if counting && f.pid > 4 {
                if let Some((pp, ps, _)) = prev_p {
                    let dp = f.present_count.saturating_sub(pp);
                    let d_stut = f.present_stutters.saturating_sub(ps);
                    if dp > 0 {
                        let pe = presents_by_pid.entry(f.pid).or_insert((0, 0, 0, 0, 0));
                        // Track the primary/busiest active swapchain per PID so secondary overlay/tooltip swapchains never double FPS or stutters.
                        if dp >= pe.0 {
                            pe.0 = dp;
                            pe.1 = f.present_last_us;
                            pe.2 = f.present_p99_us;
                            pe.3 = f.present_p999_us;
                            pe.4 = d_stut;
                        }
                    }
                }
            }
            let prior = self.prev.insert(
                id,
                PrevFlow {
                    total: f.total,
                    internet: f.internet,
                    seen: now,
                },
            );
            // If an existing process's flow appears mid-generation (e.g. after 600s pruning or on a newly activated adapter),
            // only count from zero if the process itself started near/after `previous_ms`; otherwise seed baseline silently.
            let newly_started_process = match (previous_ms, f.created) {
                (_, 0) | (None, _) => true,
                (Some(prev_ms), created_ft) => {
                    let created_unix_ms =
                        (created_ft / 10_000).saturating_sub(11_644_473_600_000) as i64;
                    created_unix_ms.saturating_add(3_000) >= prev_ms
                }
            };
            let d_tot = if archive {
                match prior.as_ref() {
                    Some(p) => f.total.since(p.total),
                    None if newly_started_process => f.total,
                    None => ByteCounters::default(),
                }
            } else {
                ByteCounters::default()
            };
            let d_net = if archive {
                match prior.as_ref() {
                    Some(p) => f.internet.since(p.internet),
                    None if newly_started_process => f.internet,
                    None => ByteCounters::default(),
                }
            } else {
                ByteCounters::default()
            };
            let ours = f.session == self.own_session || f.session == 0 || f.session == u32::MAX;
            // Fixed: unresolved luid == 0 only included in Connection::All mode.
            let on_vpn_inner = dedup_vpn_inner && vpn_luids.contains(&f.luid);
            let measured =
                luids.contains(&f.luid) || on_vpn_inner || (f.luid == 0 && include_unresolved);
            if !ours || !measured || (d_tot.rx == 0 && d_tot.tx == 0) {
                continue;
            }
            let key = resolve_key(f);
            if dedup_vpn_inner && !on_vpn_inner && is_vpn_tunnel_exe(&key) {
                continue;
            }
            history.push(omnimeter_storage::AppDelta {
                name: std::path::Path::new(&key)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                file: key.clone(),
                key: key.clone(),
                rx: d_tot.rx,
                tx: d_tot.tx,
                wan_rx: d_net.rx,
                wan_tx: d_net.tx,
                ..Default::default()
            });
            if !counting {
                continue;
            }
            let entry = by_pid.entry(f.pid).or_insert_with(|| LiveApp {
                key,
                pid: f.pid,
                ram_bytes: process_ram_bytes(f.pid),
                ..Default::default()
            });
            let live = if internet_only { d_net } else { d_tot };
            entry.down_bps += (live.rx as f64 / dt) as f32;
            entry.up_bps += (live.tx as f64 / dt) as f32;
        }
        self.prev
            .retain(|_, v| v.seen.elapsed() < Duration::from_secs(600));
        self.prev_presents
            .retain(|_, (_, _, seen)| seen.elapsed() < Duration::from_secs(600));

        let mut fps_by_pid: HashMap<u32, FpsMetrics> =
            HashMap::with_capacity(presents_by_pid.len());
        for (pid, (dp, last_us, p99_us, p999_us, stutters)) in presents_by_pid {
            let fps = (dp as f64 / dt) as f32;
            let frametime_ms = if last_us > 0 {
                last_us as f32 / 1000.0
            } else if fps > 0.1 {
                1000.0 / fps
            } else {
                f32::NAN
            };
            let frametime_p99_ms = if p99_us > 0 {
                p99_us as f32 / 1000.0
            } else {
                f32::NAN
            };
            let fps_low_from_us = |us: u32| -> f32 {
                if us > 0 {
                    let raw = 1_000_000.0 / us as f32;
                    if fps.is_finite() && fps > 0.1 {
                        raw.min(fps)
                    } else {
                        raw
                    }
                } else {
                    f32::NAN
                }
            };
            let fps_1pct_low = fps_low_from_us(p99_us);
            let fps_01pct_low = fps_low_from_us(p999_us);
            fps_by_pid.insert(
                pid,
                FpsMetrics {
                    fps,
                    frametime_ms,
                    fps_1pct_low,
                    fps_01pct_low,
                    frametime_p99_ms,
                    stutters,
                },
            );
        }

        let mut apps: Vec<LiveApp> = by_pid.into_values().collect();
        let truncated_apps = apps.len().saturating_sub(omnimeter_ipc::shm::LIVE_APPS_CAP) as u32;
        apps.sort_by(|a, b| (b.down_bps + b.up_bps).total_cmp(&(a.down_bps + a.up_bps)));
        apps.truncate(omnimeter_ipc::shm::LIVE_APPS_CAP);
        self.last_live.clone_from(&apps);
        self.last_wan_rates = wan_speeds;
        self.last_fps_by_pid.clone_from(&fps_by_pid);
        self.last_truncated_apps = truncated_apps;
        self.last_truncated_flows = self.snap.truncated_flows;
        self.last_truncated_adapters = self.snap.truncated_adapters;
        AppTraffic {
            wan_rates: wan_speeds,
            wan_bytes: ByteCounters {
                rx: wan_rx,
                tx: wan_tx,
            },
            live: apps,
            history,
            fps_by_pid,
            truncated_apps,
            truncated_flows: self.snap.truncated_flows,
            truncated_adapters: self.snap.truncated_adapters,
            etw_incomplete: etw_events_lost_delta > 0,
            etw_events_lost_delta,
        }
    }
}

/// Merges per-process Disk Read/Write deltas into live SHM rows & 1-minute TSDB deltas.
pub fn merge_disk_io(traffic: &mut AppTraffic, io_deltas: &[ProcessIoDelta]) {
    if io_deltas.is_empty() {
        return;
    }
    let mut by_pid: HashMap<u32, &ProcessIoDelta> = HashMap::with_capacity(io_deltas.len());
    for d in io_deltas {
        by_pid.insert(d.pid, d);
    }

    for app in &mut traffic.live {
        if let Some(d) = by_pid.remove(&app.pid) {
            let rd = if d.read_bps.is_finite() {
                d.read_bps.max(0.0)
            } else {
                0.0
            };
            let wr = if d.write_bps.is_finite() {
                d.write_bps.max(0.0)
            } else {
                0.0
            };
            app.disk_read_bps = d.read_bps;
            app.disk_write_bps = d.write_bps;
            app.disk_bps = if d.read_bps.is_finite() || d.write_bps.is_finite() {
                rd + wr
            } else {
                f32::NAN
            };
            app.hard_faults_per_sec = d.hard_faults_per_sec;
            app.pagefile_bytes = d.pagefile_bytes;
            if d.cpu_pct.is_finite() {
                app.cpu_pct = d.cpu_pct;
            }
            if d.ram_bytes > 0 {
                app.ram_bytes = d.ram_bytes;
            }
        }
    }

    // Append active disk/CPU-heavy processes when live slots still remain.
    if traffic.live.len() < omnimeter_ipc::shm::LIVE_APPS_CAP {
        let mut extras: Vec<&ProcessIoDelta> = by_pid.into_values().collect();
        extras.sort_by(|a, b| {
            (b.read_bps + b.write_bps)
                .total_cmp(&(a.read_bps + a.write_bps))
                .then_with(|| b.cpu_pct.total_cmp(&a.cpu_pct))
        });
        for d in extras {
            if traffic.live.len() >= omnimeter_ipc::shm::LIVE_APPS_CAP {
                traffic.truncated_apps = traffic.truncated_apps.saturating_add(1);
                continue;
            }
            let key = if !d.path.is_empty() {
                omnimeter_core::sys::canonical_app_key(&d.path)
            } else {
                d.name.to_lowercase()
            };
            traffic.live.push(LiveApp {
                key,
                pid: d.pid,
                ram_bytes: d.ram_bytes,
                pagefile_bytes: d.pagefile_bytes,
                hard_faults_per_sec: d.hard_faults_per_sec,
                cpu_pct: d.cpu_pct,
                disk_bps: if d.read_bps.is_finite() || d.write_bps.is_finite() {
                    (if d.read_bps.is_finite() {
                        d.read_bps.max(0.0)
                    } else {
                        0.0
                    }) + (if d.write_bps.is_finite() {
                        d.write_bps.max(0.0)
                    } else {
                        0.0
                    })
                } else {
                    f32::NAN
                },
                disk_read_bps: d.read_bps,
                disk_write_bps: d.write_bps,
                ..Default::default()
            });
        }
    }

    let mut hist_idx: HashMap<String, usize> = HashMap::with_capacity(traffic.history.len());
    for (idx, h) in traffic.history.iter().enumerate() {
        hist_idx.insert(h.key.clone(), idx);
    }
    for d in io_deltas {
        if d.read_bytes == 0 && d.write_bytes == 0 {
            continue;
        }
        let key = if !d.path.is_empty() {
            omnimeter_core::sys::canonical_app_key(&d.path)
        } else if !d.name.is_empty() {
            d.name.to_lowercase()
        } else {
            format!("pid:{}", d.pid)
        };
        if let Some(&idx) = hist_idx.get(&key) {
            traffic.history[idx].disk_read =
                traffic.history[idx].disk_read.saturating_add(d.read_bytes);
            traffic.history[idx].disk_write = traffic.history[idx]
                .disk_write
                .saturating_add(d.write_bytes);
        } else {
            let name = std::path::Path::new(&key)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let file = if d.path.is_empty() {
                d.name.clone()
            } else {
                omnimeter_core::sys::dos_device_path(&d.path).unwrap_or_else(|| d.path.clone())
            };
            let next_idx = traffic.history.len();
            traffic.history.push(omnimeter_storage::AppDelta {
                key: key.clone(),
                name,
                file,
                disk_read: d.read_bytes,
                disk_write: d.write_bytes,
                ..Default::default()
            });
            hist_idx.insert(key, next_idx);
        }
    }
}

/// Estimates relative per-application battery share (mW) when discharging on battery from
/// live CPU, GPU, and I/O activity weights. Explicitly a software heuristic, never direct hardware telemetry.
pub fn estimate_app_battery_share_mw(live: &mut [LiveApp], discharge_watts: f32) {
    if !discharge_watts.is_finite() || discharge_watts <= 0.5 || live.is_empty() {
        for app in live {
            app.est_battery_mw = 0.0;
        }
        return;
    }
    let weights: Vec<f32> = live
        .iter()
        .map(|a| {
            let cpu = if a.cpu_pct.is_finite() {
                a.cpu_pct.max(0.0)
            } else {
                0.0
            };
            let gpu = if a.gpu_pct.is_finite() {
                a.gpu_pct.max(0.0)
            } else {
                0.0
            };
            let io_mb_s = ((a.disk_bps + a.down_bps + a.up_bps).max(0.0) / 1_000_000.0).min(10.0);
            cpu + gpu * 1.35 + io_mb_s * 0.75
        })
        .collect();
    // Include baseline platform/display floor (30 weight units) so an app at 5% CPU
    // does not claim 100% of total laptop battery drain.
    let denom = weights.iter().sum::<f32>().max(30.0);
    let total_mw = discharge_watts * 1000.0;
    for (app, w) in live.iter_mut().zip(weights) {
        app.est_battery_mw = if w > 0.05 {
            total_mw * (w / denom)
        } else {
            0.0
        };
    }
}

/// Identifies known VPN tunnel / overlay carrier executables whose encrypted UDP/TCP
/// outer traffic on physical NICs duplicates the inner per-app flows routed through `VpnTunnel`.
pub fn is_vpn_tunnel_exe(key_or_path: &str) -> bool {
    let exe = std::path::Path::new(key_or_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(key_or_path)
        .to_ascii_lowercase();
    matches!(
        exe.as_str(),
        "wireguard.exe"
            | "wg.exe"
            | "tailscaled.exe"
            | "tailscale-ipn.exe"
            | "openvpn.exe"
            | "openvpn-gui.exe"
            | "warp-svc.exe"
            | "mullvad-daemon.exe"
            | "protonvpnservice.exe"
            | "nordvpn-service.exe"
            | "expressvpnd.exe"
            | "v2ray.exe"
            | "xray.exe"
            | "sing-box.exe"
            | "clash.exe"
    )
}

fn resolve_key(f: &FlowEntry) -> String {
    if f.pid == 0 || f.pid == 4 {
        return "system".into();
    }
    let img = get_wide(&f.image);
    let canon = omnimeter_core::sys::canonical_app_key(&img);
    if !canon.is_empty() && !canon.starts_with(r"\device\") {
        return canon;
    }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, f.pid) {
            let mut buf = [0u16; MAX_PATH as usize * 2];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(h);
            if ok && len > 0 {
                return String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            }
        }
    }
    if !canon.is_empty() {
        return canon;
    }
    format!("pid:{}", f.pid)
}

fn process_ram_bytes(pid: u32) -> u64 {
    if pid <= 4 {
        return 0;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0;
        };
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
        let ok = GetProcessMemoryInfo(
            h,
            &mut pmc as *mut _ as *mut _,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok {
            pmc.WorkingSetSize as u64
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnimeter_ipc::service_table::AdapterCounters;

    #[test]
    fn rates_use_capture_interval_and_duplicate_reads_do_not_add_bytes() {
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 1;
        tracker.snap.updated_ms = 1000;
        tracker.snap.monotonic_ms = 1000;
        tracker.snap.adapters.push(AdapterCounters {
            luid: 7,
            internet: ByteCounters { rx: 100, tx: 10 },
        });
        let scope = Connection::Auto;
        assert!(tracker
            .consume_snapshot(&scope, &[7], true)
            .wan_rates
            .is_none());

        tracker.snap.updated_ms = 3000;
        tracker.snap.monotonic_ms = 3000;
        tracker.snap.adapters[0].internet.rx = 4100;
        let new = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(new.wan_rates, Some([2000.0, 0.0]));
        assert_eq!(new.wan_bytes.rx, 4000);
        let repeated = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(repeated.wan_rates, new.wan_rates);
        assert_eq!(repeated.wan_bytes.rx, 0);

        tracker.snap.updated_ms = 11000;
        tracker.snap.monotonic_ms = 11000;
        tracker.snap.adapters[0].internet.rx += 8192;
        let delayed = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(delayed.wan_bytes.rx, 8192);
        assert!(delayed.wan_rates.is_none());
        assert_eq!(tracker.consume_snapshot(&scope, &[7], true).wan_bytes.rx, 0);
        // Simulate NTP backward wall-clock step while monotonic clock advances by 1000ms.
        tracker.snap.updated_ms = 9000;
        tracker.snap.monotonic_ms = 12000;
        tracker.snap.adapters[0].internet.rx += 500;
        let ntp_back = tracker.consume_snapshot(&scope, &[7], false);
        assert_eq!(ntp_back.wan_bytes.rx, 500);
        assert!(ntp_back.wan_rates.is_some());

        assert!(tracker
            .consume_snapshot(&scope, &[8], true)
            .wan_rates
            .is_none());
        tracker.snap.monotonic_ms = 4000;
        assert!(tracker
            .consume_snapshot(&scope, &[], true)
            .wan_rates
            .is_none());
    }

    #[test]
    fn merges_per_process_disk_io_into_live_and_history() {
        let mut traffic = AppTraffic {
            live: vec![LiveApp {
                key: r"c:\app\browser.exe".into(),
                pid: 101,
                down_bps: 1024.0,
                ..Default::default()
            }],
            history: vec![omnimeter_storage::AppDelta {
                key: r"c:\app\browser.exe".into(),
                name: "browser.exe".into(),
                file: r"c:\app\browser.exe".into(),
                rx: 500,
                ..Default::default()
            }],
            ..Default::default()
        };
        let deltas = [
            ProcessIoDelta {
                pid: 101,
                name: "browser.exe".into(),
                path: r"C:\App\browser.exe".into(),
                ram_bytes: 10_000,
                read_bytes: 2048,
                write_bytes: 1024,
                read_bps: 2048.0,
                write_bps: 1024.0,
                ..Default::default()
            },
            ProcessIoDelta {
                pid: 202,
                name: "indexer.exe".into(),
                path: r"C:\App\indexer.exe".into(),
                ram_bytes: 5_000,
                read_bytes: 0,
                write_bytes: 4096,
                read_bps: 0.0,
                write_bps: 4096.0,
                ..Default::default()
            },
        ];
        merge_disk_io(&mut traffic, &deltas);
        assert_eq!(traffic.live[0].disk_read_bps, 2048.0);
        assert_eq!(traffic.live[0].disk_write_bps, 1024.0);
        assert_eq!(traffic.live[1].pid, 202);
        assert_eq!(traffic.history[0].disk_read, 2048);
        assert_eq!(traffic.history[1].disk_write, 4096);
    }

    #[test]
    fn pruned_flow_of_long_running_process_seeds_baseline_without_spike() {
        let to_filetime =
            |unix_ms: i64| -> u64 { ((unix_ms + 11_644_473_600_000) as u64) * 10_000 };
        let make_flow = |pid, created, rx, path| {
            let mut image = [0u16; 260];
            omnimeter_ipc::set_wide(&mut image, path);
            FlowEntry {
                pid,
                created,
                luid: 7,
                total: ByteCounters { rx, tx: 0 },
                internet: ByteCounters { rx, tx: 0 },
                image,
                ..Default::default()
            }
        };
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 1;
        tracker.snap.updated_ms = 10_000;
        tracker.snap.monotonic_ms = 10_000;
        let scope = Connection::Auto;
        assert!(tracker.consume_snapshot(&scope, &[7], true).live.is_empty());

        tracker.snap.updated_ms = 11_000;
        tracker.snap.monotonic_ms = 11_000;
        tracker.snap.flows = vec![
            // Started well before previous_ms (10_000) -> pruned flow, seed baseline only.
            make_flow(
                301,
                to_filetime(1_000),
                5_000_000_000,
                r"C:\App\oldproc.exe",
            ),
            // Newly started since previous_ms -> count bytes.
            make_flow(302, to_filetime(10_500), 2048, r"C:\App\newproc.exe"),
        ];
        let out = tracker.consume_snapshot(&scope, &[7], false);
        assert!(out
            .history
            .iter()
            .all(|h| !h.key.contains("oldproc") || h.rx == 0));
        assert!(out
            .history
            .iter()
            .any(|h| h.key.contains("newproc") && h.rx == 2048));
    }

    #[test]
    fn etw_incomplete_tracks_interval_drops_and_reset_baselines_clears_deltas() {
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 7;
        tracker.snap.updated_ms = 20_000;
        tracker.snap.monotonic_ms = 20_000;
        tracker.snap.events_lost = 5;
        let first = tracker.consume_snapshot(&Connection::Auto, &[1], false);
        assert!(!first.etw_incomplete);
        assert_eq!(first.etw_events_lost_delta, 0);

        tracker.snap.updated_ms = 21_000;
        tracker.snap.monotonic_ms = 21_000;
        tracker.snap.events_lost = 9;
        let second = tracker.consume_snapshot(&Connection::Auto, &[1], false);
        assert!(second.etw_incomplete);
        assert_eq!(second.etw_events_lost_delta, 4);

        tracker.reset_baselines();
        tracker.snap.updated_ms = 22_000;
        tracker.snap.monotonic_ms = 22_000;
        let after_reset = tracker.consume_snapshot(&Connection::Auto, &[1], false);
        assert!(!after_reset.etw_incomplete);
        assert!(after_reset.live.is_empty());
    }

    #[test]
    fn connection_all_deduplicates_vpn_tunnel_carrier_and_keeps_inner_app() {
        let make_flow = |pid, luid, rx, path| {
            let mut image = [0u16; 260];
            omnimeter_ipc::set_wide(&mut image, path);
            FlowEntry {
                pid,
                created: 100,
                luid,
                total: ByteCounters { rx, tx: 0 },
                internet: ByteCounters { rx, tx: 0 },
                image,
                ..Default::default()
            }
        };
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 1;
        tracker.snap.updated_ms = 10_000;
        tracker.snap.monotonic_ms = 10_000;
        tracker.snap.flows = vec![
            make_flow(10, 1, 1000, r"C:\Program Files\WireGuard\wireguard.exe"),
            make_flow(20, 99, 1000, r"C:\Apps\brave.exe"),
        ];
        let scope = Connection::All;
        assert!(tracker
            .consume_snapshot_with_vpn(&scope, &[1], &[99], true)
            .history
            .is_empty());

        tracker.snap.updated_ms = 11_000;
        tracker.snap.monotonic_ms = 11_000;
        tracker.snap.flows = vec![
            make_flow(10, 1, 11_000, r"C:\Program Files\WireGuard\wireguard.exe"),
            make_flow(20, 99, 11_000, r"C:\Apps\brave.exe"),
        ];
        let out = tracker.consume_snapshot_with_vpn(&scope, &[1], &[99], true);
        assert!(out
            .history
            .iter()
            .any(|h| h.key.contains("brave") && h.rx == 10_000));
        assert!(out.history.iter().all(|h| !h.key.contains("wireguard")));
    }

    #[test]
    fn battery_share_heuristic_allocates_mw_only_when_discharging() {
        let mut apps = vec![LiveApp {
            key: "c.exe".into(),
            cpu_pct: 20.0,
            ..Default::default()
        }];
        estimate_app_battery_share_mw(&mut apps, 0.0);
        assert_eq!(apps[0].est_battery_mw, 0.0);

        estimate_app_battery_share_mw(&mut apps, 15.0);
        // 20 / 30 * 15000 = 10000 mW
        assert!((apps[0].est_battery_mw - 10_000.0).abs() < 1.0);
    }

    #[test]
    fn etw_present_metrics_compute_fps_and_1pct_low() {
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 1;
        tracker.snap.updated_ms = 10_000;
        tracker.snap.monotonic_ms = 10_000;
        tracker.snap.flows = vec![FlowEntry {
            pid: 555,
            session: tracker.own_session,
            created: 100,
            luid: 1,
            present_count: 100,
            present_last_us: 10_000,
            present_p99_us: 20_000,
            present_p999_us: 40_000,
            present_stutters: 1,
            ..Default::default()
        }];
        let scope = Connection::All;
        assert!(tracker
            .consume_snapshot(&scope, &[1], false)
            .fps_by_pid
            .is_empty());

        tracker.snap.updated_ms = 11_000;
        tracker.snap.monotonic_ms = 11_000;
        tracker.snap.flows[0].present_count = 160;
        let out = tracker.consume_snapshot(&scope, &[1], false);
        let m = out.fps_by_pid.get(&555).expect("fps metrics");
        assert!((m.fps - 60.0).abs() < 0.1);
        assert!((m.frametime_ms - 10.0).abs() < 0.01);
        assert!((m.frametime_p99_ms - 20.0).abs() < 0.01);
        assert!((m.fps_1pct_low - 50.0).abs() < 0.1);
        assert!((m.fps_01pct_low - 25.0).abs() < 0.1);
        assert_eq!(m.stutters, 0);

        tracker.snap.updated_ms = 12_000;
        tracker.snap.monotonic_ms = 12_000;
        tracker.snap.flows[0].present_count = 220;
        tracker.snap.flows[0].present_stutters = 2;
        let out2 = tracker.consume_snapshot(&scope, &[1], false);
        let m2 = out2.fps_by_pid.get(&555).expect("fps metrics tick 2");
        assert_eq!(m2.stutters, 1);
    }

    #[test]
    fn constant_generation_accumulates_app_history_and_restart_resets_baseline() {
        let mut tracker = AppTracker::new();
        tracker.snap.generation = 9833;
        tracker.snap.updated_ms = 10_000;
        tracker.snap.monotonic_ms = 10_000;
        tracker
            .snap
            .adapters
            .push(omnimeter_ipc::service_table::AdapterCounters {
                luid: 7,
                internet: ByteCounters { rx: 1_000, tx: 200 },
            });
        tracker.snap.flows = vec![FlowEntry {
            pid: 4242,
            session: tracker.own_session,
            created: 100,
            luid: 7,
            total: ByteCounters {
                rx: 500_000,
                tx: 50_000,
            },
            internet: ByteCounters {
                rx: 450_000,
                tx: 40_000,
            },
            ..Default::default()
        }];
        omnimeter_ipc::service_table::write_image(
            &mut tracker.snap.flows[0].image,
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        );

        let scope = Connection::All;
        // Tick 1 seeds baselines while `same_generation` is initially false.
        let t1 = tracker.consume_snapshot(&scope, &[7], false);
        assert!(t1.history.is_empty());

        // Tick 2 with the same publisher generation records exact app + WAN deltas.
        tracker.snap.updated_ms = 11_000;
        tracker.snap.monotonic_ms = 11_000;
        tracker.snap.adapters[0].internet = ByteCounters {
            rx: 121_000,
            tx: 12_200,
        };
        tracker.snap.flows[0].total = ByteCounters {
            rx: 620_000,
            tx: 62_000,
        };
        tracker.snap.flows[0].internet = ByteCounters {
            rx: 560_000,
            tx: 51_000,
        };
        let t2 = tracker.consume_snapshot(&scope, &[7], false);
        assert_eq!(t2.wan_bytes.rx, 120_000);
        assert_eq!(t2.wan_bytes.tx, 12_000);
        assert_eq!(t2.history.len(), 1);
        assert_eq!(t2.history[0].rx, 120_000);
        assert_eq!(t2.history[0].tx, 12_000);
        assert_eq!(t2.history[0].wan_rx, 110_000);
        assert_eq!(t2.history[0].wan_tx, 11_000);
        assert!(t2.wan_rates.is_some());

        // Simulated service restart (generation change) resets cleanly without re-counting old totals.
        tracker.snap.generation = 9834;
        tracker.snap.updated_ms = 12_000;
        tracker.snap.monotonic_ms = 12_000;
        tracker.snap.adapters[0].internet = ByteCounters { rx: 5_000, tx: 500 };
        tracker.snap.flows[0].total = ByteCounters { rx: 5_000, tx: 500 };
        tracker.snap.flows[0].internet = ByteCounters { rx: 5_000, tx: 500 };
        let restart = tracker.consume_snapshot(&scope, &[7], false);
        assert!(restart.history.is_empty());
        assert_eq!(restart.wan_bytes.rx, 0);
    }

    #[test]
    fn sleep_wall_jump_suppresses_spike_rates() {
        let mut tracker = AppTracker::new();
        tracker.own_session = 1;
        let scope = Connection::All;

        tracker.snap = ServiceSnapshot {
            version: omnimeter_ipc::service_table::SERVICE_VERSION,
            generation: 55,
            updated_ms: 965_000,
            monotonic_ms: 10_000,
            adapters: vec![AdapterCounters {
                luid: 7,
                internet: ByteCounters { rx: 1000, tx: 100 },
            }],
            flows: vec![FlowEntry {
                pid: 400,
                created: 10,
                session: 1,
                luid: 7,
                total: ByteCounters { rx: 1000, tx: 100 },
                internet: ByteCounters { rx: 1000, tx: 100 },
                ..Default::default()
            }],
            ..Default::default()
        };
        omnimeter_ipc::service_table::write_image(
            &mut tracker.snap.flows[0].image,
            r"C:\Apps\sync.exe",
        );

        let t0 = tracker.consume_snapshot(&scope, &[7], false);
        assert!(t0.wan_rates.is_none());

        // Suppose system slept 45s inside the same minute (960_000..1_020_000) while GetTickCount64 advanced 1000ms.
        tracker.snap.updated_ms = 1_010_000;
        tracker.snap.monotonic_ms = 11_000;
        tracker.snap.adapters[0].internet.rx = 501_000;
        tracker.snap.flows[0].total.rx = 501_000;
        tracker.snap.flows[0].internet.rx = 501_000;

        let t1 = tracker.consume_snapshot(&scope, &[7], false);
        assert!(t1.wan_rates.is_none());
        assert!(t1.live.is_empty());
        // Within the same minute, cumulative bytes still archive cleanly without inflating 1s speed.
        assert_eq!(t1.wan_bytes.rx, 500_000);
        assert_eq!(t1.history.len(), 1);
        assert_eq!(t1.history[0].wan_rx, 500_000);

        // Across a multi-minute suspend (120s forward jump), suppress both live speeds and backlog archive.
        tracker.snap.updated_ms = 1_130_000;
        tracker.snap.monotonic_ms = 12_000;
        tracker.snap.adapters[0].internet.rx = 901_000;
        tracker.snap.flows[0].total.rx = 901_000;
        tracker.snap.flows[0].internet.rx = 901_000;
        let t2 = tracker.consume_snapshot(&scope, &[7], false);
        assert!(t2.wan_rates.is_none());
        assert_eq!(t2.wan_bytes.rx, 0);
        assert!(t2.history.is_empty());
    }
}
