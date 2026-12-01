//! Translates `omnimeter-service.exe` shared flow snapshots into live per-app
//! deltas (fixing SpeedMeter's `luid == 0` specific-adapter leak) plus per-process
//! CPU/RAM aggregation.

use omnimeter_core::config::Connection;
use omnimeter_ipc::get_wide;
use omnimeter_ipc::service_table::{ByteCounters, FlowEntry, ServiceReader, ServiceSnapshot};
use omnimeter_ipc::shm::{AppsServiceState, LiveApp};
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
}

pub struct AppTracker {
    reader: Option<ServiceReader>,
    next_open: Instant,
    snap: ServiceSnapshot,
    generation: Option<u64>,
    prev: HashMap<(u32, u64, u64), PrevFlow>,
    prev_adapters: HashMap<u64, ByteCounters>,
    prev_sample_ms: Option<i64>,
    live_scope: Option<(Connection, Vec<u64>, bool)>,
    last_live: Vec<LiveApp>,
    last_wan_rates: Option<[f32; 2]>,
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
            prev_adapters: HashMap::new(),
            prev_sample_ms: None,
            live_scope: None,
            last_live: Vec::new(),
            last_wan_rates: None,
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
                ..AppTraffic::default()
            };
        }
        if !same_generation {
            self.prev.clear();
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
            let prior = self
                .prev_adapters
                .insert(a.luid, a.internet)
                .unwrap_or_default();
            if archive && (luids.contains(&a.luid) || (a.luid == 0 && include_unresolved)) {
                let d = a.internet.since(prior);
                wan_rx += d.rx;
                wan_tx += d.tx;
            }
        }
        let wan_speeds = (counting && !luids.is_empty())
            .then_some([(wan_rx as f64 / dt) as f32, (wan_tx as f64 / dt) as f32]);

        let mut by_pid: HashMap<u32, LiveApp> = HashMap::new();
        let mut history = Vec::new();
        for f in &self.snap.flows {
            let id = (f.pid, f.created, f.luid);
            let prior = self.prev.insert(
                id,
                PrevFlow {
                    total: f.total,
                    internet: f.internet,
                    seen: now,
                },
            );
            let d_tot = if archive {
                f.total
                    .since(prior.as_ref().map_or(ByteCounters::default(), |p| p.total))
            } else {
                ByteCounters::default()
            };
            let d_net = if archive {
                f.internet.since(
                    prior
                        .as_ref()
                        .map_or(ByteCounters::default(), |p| p.internet),
                )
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

        let mut apps: Vec<LiveApp> = by_pid.into_values().collect();
        apps.sort_by(|a, b| (b.down_bps + b.up_bps).total_cmp(&(a.down_bps + a.up_bps)));
        apps.truncate(omnimeter_ipc::shm::LIVE_APPS_CAP);
        self.last_live.clone_from(&apps);
        self.last_wan_rates = wan_speeds;
        AppTraffic {
            wan_rates: wan_speeds,
            wan_bytes: ByteCounters {
                rx: wan_rx,
                tx: wan_tx,
            },
            live: apps,
            history,
        }
    }
}

fn resolve_key(f: &FlowEntry) -> String {
    if f.pid == 0 || f.pid == 4 {
        return "system".into();
    }
    let img = get_wide(&f.image);
    if !img.is_empty() {
        return img.to_lowercase();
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
            if ok {
                return String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            }
        }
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
}
