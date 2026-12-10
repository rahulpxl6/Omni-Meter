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
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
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

#[derive(Default)]
pub struct AppTraffic {
    pub wan_rates: Option<[f32; 2]>,
    pub wan_bytes: ByteCounters,
    pub live: Vec<LiveApp>,
    pub history: Vec<omnimeter_storage::AppDelta>,
    pub fps_by_pid: HashMap<u32, (f32, f32)>,
}

pub struct AppTracker {
    reader: Option<ServiceReader>,
    next_open: Instant,
    snap: ServiceSnapshot,
    generation: Option<u64>,
    prev: HashMap<(u32, u64, u64), PrevFlow>,
    prev_presents: HashMap<(u32, u64, u64), (u32, Instant)>,
    prev_adapters: HashMap<u64, ByteCounters>,
    prev_sample_ms: Option<i64>,
    live_scope: Option<(Connection, Vec<u64>, bool)>,
    last_live: Vec<LiveApp>,
    last_wan_rates: Option<[f32; 2]>,
    last_fps_by_pid: HashMap<u32, (f32, f32)>,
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
            live_scope: None,
            last_live: Vec::new(),
            last_wan_rates: None,
            last_fps_by_pid: HashMap::new(),
            own_session,
            stale_since: None,
            state: AppsServiceState::Off,
            events_lost: 0,
        }
    }

    pub fn tick(&mut self, conn: &Connection, luids: &[u64], internet_only: bool) -> AppTraffic {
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
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if self.snap.error != 0 {
            self.prev_sample_ms = None;
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if !self.snap.is_fresh() {
            self.state = AppsServiceState::Error;
            self.prev_sample_ms = None;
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
        self.consume_snapshot(conn, luids, internet_only)
    }

    fn consume_snapshot(&mut self, conn: &Connection, luids: &[u64], internet_only: bool) -> AppTraffic {
        let now = Instant::now();
        let same_generation = self.generation == Some(self.snap.generation);
        let same_scope = self.live_scope.as_ref().is_some_and(|(previous, adapters, wan)| {
            previous == conn && adapters == luids && *wan == internet_only
        });
        let updated_ms = self.snap.updated_ms;
        if same_generation && same_scope && self.prev_sample_ms == Some(updated_ms) {
            return AppTraffic {
                wan_rates: self.last_wan_rates,
                live: self.last_live.clone(),
                fps_by_pid: self.last_fps_by_pid.clone(),
                ..AppTraffic::default()
            };
        }
        if !same_generation {
            self.prev.clear();
            self.prev_presents.clear();
            self.prev_adapters.clear();
        }
        self.generation = Some(self.snap.generation);
        let previous_ms = self.prev_sample_ms.replace(updated_ms);
        let same_adapter_selection = self.live_scope.as_ref().is_some_and(|(previous, adapters, _)| {
            previous == conn && adapters == luids
        });
        if !same_scope {
            self.live_scope = Some((conn.clone(), luids.to_vec(), internet_only));
        }
        let elapsed = previous_ms.map_or(0, |previous| updated_ms.saturating_sub(previous));
        let counting = same_generation && same_adapter_selection && (1..=5000).contains(&elapsed);
        // A delayed update within one archive minute still has exact cumulative bytes.
        let same_minute = previous_ms.is_some_and(|ms| ms.div_euclid(60_000) == updated_ms.div_euclid(60_000));
        let archive = counting || (same_generation && same_adapter_selection && elapsed > 0 && same_minute);
        let dt = if counting { elapsed as f64 / 1000.0 } else { 1.0 };

        let include_unresolved = matches!(conn, Connection::All) && !luids.is_empty();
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
        let mut presents_by_pid: HashMap<u32, (u32, u32)> = HashMap::new();
        for f in &self.snap.flows {
            let id = (f.pid, f.created, f.luid);
            let prev_p = self.prev_presents.insert(id, (f.present_count, now));
            if counting && f.pid > 4 {
                if let Some((pp, _)) = prev_p {
                    let dp = f.present_count.saturating_sub(pp);
                    if dp > 0 {
                        let pe = presents_by_pid.entry(f.pid).or_insert((0, 0));
                        pe.0 = pe.0.saturating_add(dp);
                        if f.present_last_us > 0 {
                            pe.1 = f.present_last_us;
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
                    let created_unix_ms = (created_ft / 10_000).saturating_sub(11_644_473_600_000) as i64;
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
            let measured = luids.contains(&f.luid) || (f.luid == 0 && include_unresolved);
            if !ours || !measured || (d_tot.rx == 0 && d_tot.tx == 0) {
                continue;
            }
            let key = resolve_key(f);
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
            if !counting { continue; }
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
            .retain(|_, (_, seen)| seen.elapsed() < Duration::from_secs(600));

        let mut fps_by_pid: HashMap<u32, (f32, f32)> = HashMap::with_capacity(presents_by_pid.len());
        for (pid, (dp, last_us)) in presents_by_pid {
            let fps = (dp as f64 / dt) as f32;
            let ft_ms = if last_us > 0 {
                last_us as f32 / 1000.0
            } else if fps > 0.1 {
                1000.0 / fps
            } else {
                f32::NAN
            };
            fps_by_pid.insert(pid, (fps, ft_ms));
        }

        let mut apps: Vec<LiveApp> = by_pid.into_values().collect();
        apps.sort_by(|a, b| (b.down_bps + b.up_bps).total_cmp(&(a.down_bps + a.up_bps)));
        apps.truncate(omnimeter_ipc::shm::LIVE_APPS_CAP);
        self.last_live.clone_from(&apps);
        self.last_wan_rates = wan_speeds;
        self.last_fps_by_pid.clone_from(&fps_by_pid);
        AppTraffic {
            wan_rates: wan_speeds,
            wan_bytes: ByteCounters {
                rx: wan_rx,
                tx: wan_tx,
            },
            live: apps,
            history,
            fps_by_pid,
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
            app.disk_read_bps = d.read_bps;
            app.disk_write_bps = d.write_bps;
            app.disk_bps = d.read_bps + d.write_bps;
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
                break;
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
                cpu_pct: d.cpu_pct,
                disk_bps: d.read_bps + d.write_bps,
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
            traffic.history[idx].disk_read = traffic.history[idx].disk_read.saturating_add(d.read_bytes);
            traffic.history[idx].disk_write = traffic.history[idx].disk_write.saturating_add(d.write_bytes);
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
        if ok { pmc.WorkingSetSize as u64 } else { 0 }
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
        tracker.snap.adapters.push(AdapterCounters {
            luid: 7,
            internet: ByteCounters { rx: 100, tx: 10 },
        });
        let scope = Connection::Auto;
        assert!(tracker.consume_snapshot(&scope, &[7], true).wan_rates.is_none());

        tracker.snap.updated_ms = 3000;
        tracker.snap.adapters[0].internet.rx = 4100;
        let new = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(new.wan_rates, Some([2000.0, 0.0]));
        assert_eq!(new.wan_bytes.rx, 4000);
        let repeated = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(repeated.wan_rates, new.wan_rates);
        assert_eq!(repeated.wan_bytes.rx, 0);

        tracker.snap.updated_ms = 11000;
        tracker.snap.adapters[0].internet.rx += 8192;
        let delayed = tracker.consume_snapshot(&scope, &[7], true);
        assert_eq!(delayed.wan_bytes.rx, 8192);
        assert!(delayed.wan_rates.is_none());
        assert_eq!(tracker.consume_snapshot(&scope, &[7], true).wan_bytes.rx, 0);
        tracker.snap.updated_ms = 12000;
        tracker.snap.adapters[0].internet.rx += 500;
        assert_eq!(tracker.consume_snapshot(&scope, &[7], false).wan_bytes.rx, 500);

        assert!(tracker.consume_snapshot(&scope, &[8], true).wan_rates.is_none());
        tracker.snap.updated_ms = 4000;
        assert!(tracker.consume_snapshot(&scope, &[], true).wan_rates.is_none());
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
        let to_filetime = |unix_ms: i64| -> u64 { ((unix_ms + 11_644_473_600_000) as u64) * 10_000 };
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
        let scope = Connection::Auto;
        assert!(tracker.consume_snapshot(&scope, &[7], true).live.is_empty());

        tracker.snap.updated_ms = 11_000;
        tracker.snap.flows = vec![
            // Started well before previous_ms (10_000) -> pruned flow, seed baseline only.
            make_flow(301, to_filetime(1_000), 5_000_000_000, r"C:\App\oldproc.exe"),
            // Newly started since previous_ms -> count bytes.
            make_flow(302, to_filetime(10_500), 2048, r"C:\App\newproc.exe"),
        ];
        let out = tracker.consume_snapshot(&scope, &[7], false);
        assert!(out.history.iter().all(|h| !h.key.contains("oldproc") || h.rx == 0));
        assert!(out.history.iter().any(|h| h.key.contains("newproc") && h.rx == 2048));
    }
}
