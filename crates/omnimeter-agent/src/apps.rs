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
    prev_sample: Option<Instant>,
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
            prev_sample: None,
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
            self.prev_sample = None;
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if self.snap.error != 0 {
            self.prev_sample = None;
            self.state = AppsServiceState::Error;
            return AppTraffic::default();
        }
        if !self.snap.is_fresh() {
            self.state = AppsServiceState::Error;
            self.prev_sample = None;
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

        let now = Instant::now();
        let counting = self.generation == Some(self.snap.generation) && self.prev_sample.is_some();
        if self.generation.is_some_and(|g| g != self.snap.generation) {
            self.prev.clear();
            self.prev_adapters.clear();
        }
        self.generation = Some(self.snap.generation);
        let dt = self
            .prev_sample
            .replace(now)
            .map_or(1.0, |p| now.duration_since(p).as_secs_f64())
            .max(0.05);

        let include_unresolved = matches!(conn, Connection::All) && !luids.is_empty();
        let mut wan_rx = 0u64;
        let mut wan_tx = 0u64;
        for a in &self.snap.adapters {
            let prior = self
                .prev_adapters
                .insert(a.luid, a.internet)
                .unwrap_or_default();
            if counting && (luids.contains(&a.luid) || (a.luid == 0 && include_unresolved)) {
                let d = a.internet.since(prior);
                wan_rx += d.rx;
                wan_tx += d.tx;
            }
        }
        let wan_speeds =
            counting.then_some([(wan_rx as f64 / dt) as f32, (wan_tx as f64 / dt) as f32]);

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
            let d_tot = if counting {
                f.total
                    .since(prior.as_ref().map_or(ByteCounters::default(), |p| p.total))
            } else {
                ByteCounters::default()
            };
            let d_net = if counting {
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
