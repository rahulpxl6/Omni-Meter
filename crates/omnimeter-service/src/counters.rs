//! Service aggregator & per-session shared-table publisher (`Global\OmniMeter.Service.v5.S<session>`).

use omnimeter_ipc::service_table::{
    service_writer_lock_name, session_mapping_name, write_image, AdapterCounters, ByteCounters,
    FlowEntry, ServiceMapping, ServiceTable, ADAPTER_CAPACITY, SERVICE_CAPACITY, SERVICE_MAGIC,
    SERVICE_VERSION,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{fence, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, BOOL, ERROR_BUFFER_OVERFLOW, HLOCAL, INVALID_HANDLE_VALUE, NO_ERROR,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    LookupAccountNameW, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SID_NAME_USE,
};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, PAGE_READWRITE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_SZ,
};
use windows::Win32::System::RemoteDesktop::{
    WTSActive, WTSConnected, WTSDisconnected, WTSDomainName, WTSEnumerateProcessesW,
    WTSEnumerateSessionsW, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
    WTS_CONNECTSTATE_CLASS, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW, WTS_SESSION_INFOW,
};

const KEEP_ENDED: Duration = Duration::from_secs(120);

pub enum RawEvent {
    Net {
        pid: u32,
        bytes: u32,
        received: bool,
        local_len: u8,
        local: [u8; 16],
        remote_len: u8,
        remote: [u8; 16],
    },
    ProcSeen {
        pid: u32,
        created: u64,
        session: u32,
        image: String,
    },
    ProcEnd {
        pid: u32,
        created: u64,
    },
    Present {
        pid: u32,
        swapchain: u64,
        timestamp_us: i64,
    },
}

struct Proc {
    created: u64,
    session: u32,
    image: String,
    ended: Option<Instant>,
}

const PRESENT_RING_CAP: usize = 1024;
const PRESENT_STUTTER_MIN_US: u32 = 25_000;

fn compute_present_percentile_us(
    deltas: &VecDeque<u32>,
    pct_num: usize,
    pct_den: usize,
    fallback_us: u32,
) -> u32 {
    let n = deltas.len().min(PRESENT_RING_CAP);
    if n < 4 {
        return fallback_us;
    }
    let mut buf = [0u32; PRESENT_RING_CAP];
    for (dst, &src) in buf[..n].iter_mut().zip(deltas.iter()) {
        *dst = src;
    }
    buf[..n].sort_unstable();
    let idx = (n * pct_num).div_ceil(pct_den).saturating_sub(1).min(n - 1);
    buf[idx]
}

fn compute_present_median_us(deltas: &VecDeque<u32>) -> u32 {
    let n = deltas.len().min(PRESENT_RING_CAP);
    if n == 0 {
        return 0;
    }
    let mut buf = [0u32; PRESENT_RING_CAP];
    for (dst, &src) in buf[..n].iter_mut().zip(deltas.iter()) {
        *dst = src;
    }
    buf[..n].sort_unstable();
    buf[n / 2]
}

#[derive(Default)]
struct Flow {
    total: ByteCounters,
    internet: ByteCounters,
    present_count: u32,
    present_last_us: u32,
    present_p99_us: u32,
    present_p999_us: u32,
    present_stutters: u32,
    present_deltas: VecDeque<u32>,
    last_present_ts_us: i64,
    last: Option<Instant>,
}

impl Flow {
    fn record_present_delta(&mut self, delta: u32) {
        if delta > 1_000_000 {
            self.present_deltas.clear();
            self.present_last_us = 0;
            self.present_p99_us = 0;
            self.present_p999_us = 0;
            return;
        }
        if delta == 0 {
            return;
        }
        if self.present_deltas.len() >= 8 {
            let median = compute_present_median_us(&self.present_deltas);
            if median > 0 && delta > median.saturating_mul(2).max(PRESENT_STUTTER_MIN_US) {
                self.present_stutters = self.present_stutters.saturating_add(1);
            }
        }
        self.present_last_us = if self.present_last_us == 0 {
            delta
        } else {
            ((self.present_last_us as u64 * 3 + delta as u64) / 4) as u32
        };
        if self.present_deltas.len() >= PRESENT_RING_CAP {
            self.present_deltas.pop_front();
        }
        self.present_deltas.push_back(delta);
        self.present_p99_us =
            compute_present_percentile_us(&self.present_deltas, 99, 100, self.present_last_us);
        self.present_p999_us =
            compute_present_percentile_us(&self.present_deltas, 999, 1000, self.present_p99_us);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Addr {
    V4([u8; 4]),
    V6([u8; 16]),
}

impl Addr {
    fn from_bytes(b: &[u8]) -> Option<Self> {
        match b.len() {
            4 => Some(Addr::V4(b.try_into().ok()?)),
            16 => {
                let bytes: [u8; 16] = b.try_into().ok()?;
                Some(match std::net::Ipv6Addr::from(bytes).to_ipv4_mapped() {
                    Some(ip) => Addr::V4(ip.octets()),
                    None => Addr::V6(bytes),
                })
            }
            _ => None,
        }
    }

    fn is_loopback(&self) -> bool {
        match self {
            Addr::V4(a) => a[0] == 127,
            Addr::V6(a) => std::net::Ipv6Addr::from(*a).is_loopback(),
        }
    }

    fn is_link_scoped(self) -> bool {
        match self {
            Addr::V4([169, 254, ..] | [224, 0, 0, _] | [239, 255, ..] | [255, 255, 255, 255]) => {
                true
            }
            Addr::V4(_) => false,
            Addr::V6(a) => {
                (a[0] == 0xfe && a[1] & 0xc0 == 0x80)
                    || (a[0] == 0xff && matches!(a[1] & 0x0f, 1 | 2))
            }
        }
    }

    /// RFC1918 private LAN, WSL2/Docker virtual switches, and IPv6 ULA (`fc00::/7`).
    /// CGNAT (`100.64.0.0/10`) is NOT unconditionally treated as LAN because cellular/Starlink ISPs use it for WAN.
    fn is_private_lan(self, treat_cgnat_as_lan: bool) -> bool {
        match self {
            Addr::V4([10, ..]) | Addr::V4([192, 168, ..]) => true,
            Addr::V4([172, b, ..]) => (16..=31).contains(&b),
            Addr::V4([100, b, ..]) => treat_cgnat_as_lan && (64..=127).contains(&b),
            Addr::V6(a) => (a[0] & 0xfe) == 0xfc,
            _ => false,
        }
    }

    fn same_subnet(self, peer: Self, prefix: u8) -> bool {
        match (self, peer) {
            (Addr::V4(a), Addr::V4(b)) if (1..=32).contains(&prefix) => {
                (u32::from_be_bytes(a) ^ u32::from_be_bytes(b)) >> (32 - prefix) == 0
            }
            (Addr::V6(a), Addr::V6(b)) if (1..=128).contains(&prefix) => {
                (u128::from_be_bytes(a) ^ u128::from_be_bytes(b)) >> (128 - prefix) == 0
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CidrRule {
    addr: Addr,
    prefix: u8,
}

impl CidrRule {
    fn parse(spec: &str) -> Option<Self> {
        let trimmed = spec.trim();
        let (ip_str, prefix) = match trimmed.split_once('/') {
            Some((ip, p)) => (ip.trim(), Some(p.trim().parse::<u8>().ok()?)),
            None => (trimmed, None),
        };
        let parsed: std::net::IpAddr = ip_str.parse().ok()?;
        match parsed {
            std::net::IpAddr::V4(v4) => {
                let p = prefix.unwrap_or(32);
                (p <= 32).then_some(Self {
                    addr: Addr::V4(v4.octets()),
                    prefix: p,
                })
            }
            std::net::IpAddr::V6(v6) => {
                let p = prefix.unwrap_or(128);
                (p <= 128).then_some(Self {
                    addr: Addr::V6(v6.octets()),
                    prefix: p,
                })
            }
        }
    }

    fn matches(self, peer: Addr) -> bool {
        self.addr.same_subnet(peer, self.prefix)
    }
}

#[derive(Default)]
struct LanPolicy {
    treat_cgnat_as_lan: bool,
    extra_cidrs: Vec<CidrRule>,
    refreshed: Option<Instant>,
}

impl LanPolicy {
    fn refresh_if_due(&mut self) {
        if self
            .refreshed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        self.refreshed = Some(Instant::now());
        self.treat_cgnat_as_lan = false;
        self.extra_cidrs.clear();
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\OmniMeter\\Telemetry"),
                0,
                KEY_READ,
                &mut key,
            )
            .is_err()
            {
                return;
            }
            let mut kind = 0u32;
            let mut val = 0u32;
            let mut sz = 4u32;
            if RegQueryValueExW(
                key,
                w!("TreatCgnatAsLan"),
                None,
                Some(&mut kind as *mut u32 as *mut _),
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
                && kind == REG_DWORD.0
            {
                self.treat_cgnat_as_lan = val != 0;
            }
            let mut kind = 0u32;
            let mut buf = [0u16; 1024];
            let mut sz = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                key,
                w!("LanCidrs"),
                None,
                Some(&mut kind as *mut u32 as *mut _),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
                && kind == REG_SZ.0
            {
                let u16_len = (sz as usize / 2).min(buf.len());
                let raw = String::from_utf16_lossy(
                    &buf[..buf[..u16_len]
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(u16_len)],
                );
                for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                    if let Some(rule) = CidrRule::parse(part) {
                        self.extra_cidrs.push(rule);
                    }
                }
            }
            let _ = RegCloseKey(key);
        }
    }
}

struct Adapters {
    by_addr: HashMap<Addr, u64>,
    subnets: HashMap<u64, Vec<(Addr, u8)>>,
    refreshed: Option<Instant>,
}

impl Adapters {
    fn classify(
        &mut self,
        first: Addr,
        second: Option<Addr>,
        received: bool,
        policy: &LanPolicy,
    ) -> (u64, bool) {
        let find = |map: &HashMap<Addr, u64>| {
            if received {
                second
                    .and_then(|addr| map.get(&addr).map(|&luid| (luid, Some(first))))
                    .or_else(|| map.get(&first).map(|&luid| (luid, second)))
            } else {
                map.get(&first).map(|&luid| (luid, second)).or_else(|| {
                    second
                        .and_then(|addr| map.get(&addr))
                        .map(|&luid| (luid, Some(first)))
                })
            }
        };
        let mut endpoints = find(&self.by_addr);
        if endpoints.is_none()
            && self
                .refreshed
                .is_none_or(|t| t.elapsed() > Duration::from_secs(5))
        {
            self.refresh();
            endpoints = find(&self.by_addr);
        }
        // On inbound Recv where local adapter lookup misses, `first` (`saddr`) is the remote sender.
        let fallback_peer = if received { Some(first) } else { second };
        let (luid, peer) = endpoints.unwrap_or((0, fallback_peer));
        let lan = peer.is_some_and(|peer| {
            peer.is_link_scoped()
                || peer.is_private_lan(policy.treat_cgnat_as_lan)
                || policy.extra_cidrs.iter().any(|r| r.matches(peer))
                || self.by_addr.contains_key(&peer)
                || self
                    .subnets
                    .get(&luid)
                    .is_some_and(|subs| subs.iter().any(|&(a, p)| a.same_subnet(peer, p)))
        });
        (luid, lan)
    }

    fn refresh(&mut self) {
        self.refreshed = Some(Instant::now());
        let mut size: u32 = 32 * 1024;
        for _ in 0..4 {
            let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
            let flags = GAA_FLAG_SKIP_ANYCAST
                | GAA_FLAG_SKIP_MULTICAST
                | GAA_FLAG_SKIP_DNS_SERVER
                | GAA_FLAG_SKIP_FRIENDLY_NAME;
            let ret = unsafe {
                GetAdaptersAddresses(
                    AF_UNSPEC.0 as u32,
                    flags,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                )
            };
            if ret == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if ret != NO_ERROR.0 {
                return;
            }
            self.by_addr.clear();
            self.subnets.clear();
            let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !p.is_null() {
                let a = unsafe { &*p };
                let luid = unsafe { a.Luid.Value };
                let mut u = a.FirstUnicastAddress;
                while !u.is_null() {
                    let ua = unsafe { &*u };
                    let sa = ua.Address.lpSockaddr;
                    if !sa.is_null() {
                        let family = unsafe { (*sa).sa_family };
                        let addr = if family == AF_INET {
                            let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                            Some(Addr::V4(unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes()))
                        } else if family == AF_INET6 {
                            let sin6 = unsafe { &*(sa as *const SOCKADDR_IN6) };
                            Addr::from_bytes(&unsafe { sin6.sin6_addr.u.Byte })
                        } else {
                            None
                        };
                        if let Some(addr) = addr {
                            let prefix = if family == AF_INET6 && matches!(addr, Addr::V4(_)) {
                                ua.OnLinkPrefixLength.saturating_sub(96)
                            } else {
                                ua.OnLinkPrefixLength
                            };
                            self.by_addr.insert(addr, luid);
                            if prefix > 0 {
                                self.subnets.entry(luid).or_default().push((addr, prefix));
                            }
                        }
                    }
                    u = ua.Next;
                }
                p = a.Next;
            }
            return;
        }
    }
}

pub struct Counters {
    procs: HashMap<u32, Proc>,
    flows: HashMap<(u32, u64, u64), Flow>,
    adapter_internet: HashMap<u64, ByteCounters>,
    adapters: Adapters,
    lan_policy: LanPolicy,
    names_checked: Option<Instant>,
    sweep_checked: Option<Instant>,
    isolated: bool,
}

impl Default for Counters {
    fn default() -> Self {
        Self::new()
    }
}

impl Counters {
    pub fn new() -> Self {
        let mut policy = LanPolicy::default();
        policy.refresh_if_due();
        let mut c = Self {
            procs: HashMap::new(),
            flows: HashMap::new(),
            adapter_internet: HashMap::new(),
            adapters: Adapters {
                by_addr: HashMap::new(),
                subnets: HashMap::new(),
                refreshed: None,
            },
            lan_policy: policy,
            names_checked: None,
            sweep_checked: None,
            isolated: false,
        };
        c.adapters.refresh();
        c
    }

    pub fn new_isolated() -> Self {
        Self {
            procs: HashMap::new(),
            flows: HashMap::new(),
            adapter_internet: HashMap::new(),
            adapters: Adapters {
                by_addr: HashMap::new(),
                subnets: HashMap::new(),
                refreshed: Some(Instant::now()),
            },
            lan_policy: LanPolicy {
                treat_cgnat_as_lan: false,
                extra_cidrs: Vec::new(),
                refreshed: Some(Instant::now()),
            },
            names_checked: None,
            sweep_checked: None,
            isolated: true,
        }
    }

    pub fn register_ipv4_adapter(&mut self, addr: [u8; 4], prefix_len: u8, luid: u64) {
        let addr = Addr::V4(addr);
        self.adapters.by_addr.insert(addr, luid);
        self.adapters
            .subnets
            .entry(luid)
            .or_default()
            .push((addr, prefix_len.min(32)));
        self.adapters.refreshed = Some(Instant::now());
    }

    pub fn set_lan_policy(&mut self, treat_cgnat_as_lan: bool, extra_cidrs: &[&str]) {
        self.lan_policy.treat_cgnat_as_lan = treat_cgnat_as_lan;
        self.lan_policy.extra_cidrs = extra_cidrs
            .iter()
            .filter_map(|raw| CidrRule::parse(raw))
            .collect();
        self.lan_policy.refreshed = Some(Instant::now());
    }

    pub fn apply(&mut self, ev: RawEvent) {
        match ev {
            RawEvent::ProcSeen {
                pid,
                created,
                session,
                image,
            } => {
                self.procs.insert(
                    pid,
                    Proc {
                        created,
                        session,
                        image,
                        ended: None,
                    },
                );
                if created != 0 {
                    let orphan_keys: Vec<_> = self
                        .flows
                        .keys()
                        .copied()
                        .filter(|&(fp, fc, _)| fp == pid && fc == 0)
                        .collect();
                    for (_, _, luid) in orphan_keys {
                        if let Some(orphan) = self.flows.remove(&(pid, 0, luid)) {
                            let target = self.flows.entry((pid, created, luid)).or_default();
                            target.total.rx += orphan.total.rx;
                            target.total.tx += orphan.total.tx;
                            target.internet.rx += orphan.internet.rx;
                            target.internet.tx += orphan.internet.tx;
                            target.present_count =
                                target.present_count.saturating_add(orphan.present_count);
                            target.present_stutters = target
                                .present_stutters
                                .saturating_add(orphan.present_stutters);
                            for d in orphan.present_deltas {
                                if target.present_deltas.len() >= PRESENT_RING_CAP {
                                    target.present_deltas.pop_front();
                                }
                                target.present_deltas.push_back(d);
                            }
                            if orphan.present_last_us > 0 {
                                target.present_last_us = orphan.present_last_us;
                            }
                            target.present_p99_us = compute_present_percentile_us(
                                &target.present_deltas,
                                99,
                                100,
                                target.present_last_us.max(orphan.present_p99_us),
                            );
                            target.present_p999_us = compute_present_percentile_us(
                                &target.present_deltas,
                                999,
                                1000,
                                target.present_p99_us.max(orphan.present_p999_us),
                            );
                            target.last_present_ts_us =
                                target.last_present_ts_us.max(orphan.last_present_ts_us);
                            target.last = match (target.last, orphan.last) {
                                (Some(a), Some(b)) => Some(a.max(b)),
                                (a, b) => a.or(b),
                            };
                        }
                    }
                }
            }
            RawEvent::ProcEnd { pid, created } => {
                if let Some(p) = self.procs.get_mut(&pid) {
                    if created == 0 || p.created == 0 || p.created == created {
                        p.ended = Some(Instant::now());
                    }
                }
            }
            RawEvent::Present {
                pid,
                swapchain,
                timestamp_us,
            } => {
                if !self.procs.contains_key(&pid) {
                    self.learn_names(pid);
                }
                let created = self.procs.get(&pid).map_or(0, |p| p.created);
                let flow_luid = swapchain | (1u64 << 63);
                let f = self.flows.entry((pid, created, flow_luid)).or_default();
                f.present_count = f.present_count.saturating_add(1);
                if f.last_present_ts_us > 0 && timestamp_us > f.last_present_ts_us {
                    let delta = (timestamp_us - f.last_present_ts_us).min(2_000_000) as u32;
                    f.record_present_delta(delta);
                }
                f.last_present_ts_us = timestamp_us;
                f.last = Some(Instant::now());
            }
            RawEvent::Net {
                pid,
                bytes,
                received,
                local_len,
                local,
                remote_len,
                remote,
            } => {
                let (Some(l), r) = (
                    Addr::from_bytes(&local[..local_len as usize]),
                    Addr::from_bytes(&remote[..remote_len as usize]),
                ) else {
                    return;
                };
                if l.is_loopback() || r.is_some_and(|x| x.is_loopback()) {
                    return;
                }
                let (luid, is_lan) = self.adapters.classify(l, r, received, &self.lan_policy);
                if !self.procs.contains_key(&pid) {
                    self.learn_names(pid);
                }
                let created = self.procs.get(&pid).map_or(0, |p| p.created);
                let f = self.flows.entry((pid, created, luid)).or_default();
                f.total.record(bytes, received);
                if !is_lan {
                    f.internet.record(bytes, received);
                    self.adapter_internet
                        .entry(luid)
                        .or_default()
                        .record(bytes, received);
                }
                f.last = Some(Instant::now());
            }
        }
    }

    fn learn_names(&mut self, pid: u32) {
        let _ = pid;
        if self
            .names_checked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.names_checked = Some(Instant::now());
        unsafe {
            let mut info: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
            let mut count = 0u32;
            if WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count)
                .is_ok()
            {
                if !info.is_null() && count > 0 {
                    for p in std::slice::from_raw_parts(info, count as usize) {
                        self.procs.entry(p.ProcessId).or_insert_with(|| Proc {
                            created: 0,
                            session: p.SessionId,
                            image: p.pProcessName.to_string().unwrap_or_default(),
                            ended: None,
                        });
                    }
                }
                if !info.is_null() {
                    WTSFreeMemory(info as *mut _);
                }
            }
        }
    }

    fn sweep_dead_procs(&mut self) {
        if self.isolated
            || self
                .sweep_checked
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return;
        }
        self.sweep_checked = Some(Instant::now());
        unsafe {
            let mut info: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
            let mut count = 0u32;
            if WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count)
                .is_ok()
            {
                if !info.is_null() && count > 0 {
                    let mut live_pids = HashSet::with_capacity(count as usize);
                    for p in std::slice::from_raw_parts(info, count as usize) {
                        live_pids.insert(p.ProcessId);
                        self.procs.entry(p.ProcessId).or_insert_with(|| Proc {
                            created: 0,
                            session: p.SessionId,
                            image: p.pProcessName.to_string().unwrap_or_default(),
                            ended: None,
                        });
                    }
                    let now = Instant::now();
                    for (&pid, proc_) in &mut self.procs {
                        if pid > 4 && !live_pids.contains(&pid) && proc_.ended.is_none() {
                            proc_.ended = Some(now);
                        }
                    }
                }
                if !info.is_null() {
                    WTSFreeMemory(info as *mut _);
                }
            }
        }
    }

    pub fn publish(&mut self, out: &mut Publisher, health: &crate::etw::Shared) {
        self.publish_with_clock(
            out,
            health,
            chrono::Utc::now().timestamp_millis(),
            omnimeter_ipc::monotonic_ms(),
        );
    }

    pub fn publish_with_clock(
        &mut self,
        out: &mut Publisher,
        health: &crate::etw::Shared,
        updated_ms: i64,
        monotonic_ms: u64,
    ) {
        self.sweep_dead_procs();
        let procs = &self.procs;
        let current = |pid: &u32, created: &u64| {
            procs.get(pid).is_some_and(|p| {
                p.created == *created && p.ended.is_none_or(|t| t.elapsed() < KEEP_ENDED)
            })
        };
        self.flows.retain(|(pid, created, _), f| {
            current(pid, created) || f.last.is_some_and(|t| t.elapsed() < KEEP_ENDED)
        });
        self.procs
            .retain(|_, p| p.ended.is_none_or(|t| t.elapsed() < KEEP_ENDED));
        if !self.isolated {
            if self
                .adapters
                .refreshed
                .is_none_or(|t| t.elapsed() > Duration::from_secs(30))
            {
                self.adapters.refresh();
            }
            self.lan_policy.refresh_if_due();
        }

        // Prune removed physical adapter buckets once empty; retain unknown-adapter bucket `0`
        // so non-zero `luid == 0` flows stay reconciled with per-app internet totals.
        let active_luids: HashSet<u64> = self.adapters.by_addr.values().copied().collect();
        self.adapter_internet
            .retain(|luid, _| active_luids.contains(luid) || *luid == 0);

        let mut adapter_list: Vec<(u64, ByteCounters)> = self
            .adapter_internet
            .iter()
            .map(|(&l, &c)| (l, c))
            .collect();
        let total_adapters = adapter_list.len();
        if adapter_list.len() > ADAPTER_CAPACITY {
            adapter_list.sort_by_key(|&(_, c)| std::cmp::Reverse(c.rx.saturating_add(c.tx)));
            adapter_list.truncate(ADAPTER_CAPACITY);
        }
        let truncated_adapters = total_adapters.saturating_sub(adapter_list.len()) as u32;

        // Materialize enriched FlowEntry rows once, then publish strictly session-filtered views.
        let mut all_entries: Vec<(u32, Option<Instant>, FlowEntry)> =
            Vec::with_capacity(self.flows.len());
        for ((pid, created, luid), f) in &self.flows {
            let proc_ = self.procs.get(pid).filter(|p| p.created == *created);
            let mut e = FlowEntry {
                pid: *pid,
                created: *created,
                luid: *luid,
                total: f.total,
                internet: f.internet,
                present_count: f.present_count,
                present_last_us: f.present_last_us,
                present_p99_us: f.present_p99_us,
                present_p999_us: f.present_p999_us,
                present_stutters: f.present_stutters,
                ..Default::default()
            };
            match proc_ {
                Some(p) => {
                    e.session = p.session;
                    write_image(&mut e.image, &p.image);
                }
                None if *pid == 4 || *pid == 0 => {
                    e.session = 0;
                    write_image(&mut e.image, "System");
                }
                None => {}
            }
            all_entries.push((e.session, f.last, e));
        }

        let Some(_guard) = out.lock.acquire() else {
            return;
        };
        if out.sync_sessions {
            Publisher::sync_sessions_fields(
                &mut out.mappings,
                &mut out.sessions_checked,
                out.generation,
            );
        }
        // `generation` marks a service publisher lifetime (restart boundary) so AppTracker
        // resets flow baselines only when the service restarts — never increment per publish.
        let generation = out.generation;
        let error = u32::from(!health.active.load(Ordering::Acquire));
        let err_str = health.error();
        let events_lost = health.latest_lost.load(Ordering::Relaxed);
        let counted = health.counted.load(Ordering::Relaxed);

        for (&session_id, smap) in &out.mappings {
            let mut session_flows: Vec<(Option<Instant>, FlowEntry)> = all_entries
                .iter()
                .filter(|(s, _, e)| *s == session_id || *s == 0 || e.pid <= 4)
                .map(|&(_, last, e)| (last, e))
                .collect();
            let total_session_flows = session_flows.len();
            if session_flows.len() > SERVICE_CAPACITY {
                session_flows.sort_by_key(|entry| std::cmp::Reverse(entry.0));
                session_flows.truncate(SERVICE_CAPACITY);
            }
            let truncated_flows = total_session_flows.saturating_sub(session_flows.len()) as u32;

            let table = unsafe { &mut *smap.mapping.ptr::<ServiceTable>() };
            table.header.seq.fetch_add(1, Ordering::AcqRel);
            fence(Ordering::Release);
            for (dst, (_, src)) in table.flows[..session_flows.len()]
                .iter_mut()
                .zip(session_flows.iter())
            {
                *dst = *src;
            }
            let ac = adapter_list.len();
            for (slot, &(luid, internet)) in table.adapters[..ac].iter_mut().zip(&adapter_list) {
                *slot = AdapterCounters { luid, internet };
            }
            table.header.magic = SERVICE_MAGIC;
            table.header.version = SERVICE_VERSION;
            table.header.generation = generation;
            table.header.error = error;
            omnimeter_ipc::set_wide(&mut table.header.error_text, &err_str);
            table.header.events_lost = events_lost;
            table.header.counted = counted;
            table.header.flow_count = session_flows.len() as u32;
            table.header.adapter_count = ac as u32;
            table.header.truncated_flows = truncated_flows;
            table.header.truncated_adapters = truncated_adapters;
            table.header.updated_ms = updated_ms;
            table.header.monotonic_ms = monotonic_ms;
            fence(Ordering::Release);
            table.header.seq.fetch_add(1, Ordering::AcqRel);
        }
    }
}

struct SessionTableMapping {
    user_sid: String,
    mapping: ServiceMapping,
}

pub struct Publisher {
    mappings: HashMap<u32, SessionTableMapping>,
    lock: omnimeter_ipc::locking::SharedLock,
    generation: u64,
    sessions_checked: Option<Instant>,
    sync_sessions: bool,
}

unsafe impl Send for Publisher {}

fn lookup_sid_string_for_account(account: &str) -> Option<String> {
    let waccount = HSTRING::from(account);
    let mut sid_size = 0u32;
    let mut dom_size = 0u32;
    let mut use_kind = SID_NAME_USE::default();
    unsafe {
        let _ = LookupAccountNameW(
            PCWSTR::null(),
            &waccount,
            windows::Win32::Security::PSID::default(),
            &mut sid_size,
            PWSTR::null(),
            &mut dom_size,
            &mut use_kind,
        );
    }
    if sid_size == 0 {
        return None;
    }
    let mut sid_buf = vec![0u8; sid_size as usize];
    let mut dom_buf = vec![0u16; dom_size.max(1) as usize];
    unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            &waccount,
            windows::Win32::Security::PSID(sid_buf.as_mut_ptr().cast()),
            &mut sid_size,
            PWSTR(dom_buf.as_mut_ptr()),
            &mut dom_size,
            &mut use_kind,
        )
        .ok()?;
    }
    let mut wide = PWSTR::null();
    unsafe {
        ConvertSidToStringSidW(
            windows::Win32::Security::PSID(sid_buf.as_mut_ptr().cast()),
            &mut wide,
        )
        .ok()?;
    }
    if wide.0.is_null() {
        return None;
    }
    let sid = unsafe { wide.to_string().ok() };
    unsafe {
        let _ = LocalFree(HLOCAL(wide.0.cast()));
    }
    sid
}

fn wts_query_string(
    session_id: u32,
    info_class: windows::Win32::System::RemoteDesktop::WTS_INFO_CLASS,
) -> Option<String> {
    let mut ptr: PWSTR = PWSTR::null();
    let mut bytes = 0u32;
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session_id,
            info_class,
            &mut ptr,
            &mut bytes,
        )
    }
    .is_ok();
    if !ok || ptr.0.is_null() {
        return None;
    }
    let s = unsafe { ptr.to_string().ok() };
    unsafe {
        WTSFreeMemory(ptr.0.cast());
    }
    s
}

fn active_user_sessions() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut ptr: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    if unsafe { WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut ptr, &mut count) }
        .is_err()
        || ptr.is_null()
    {
        return out;
    }
    let sessions = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    for s in sessions {
        let state: WTS_CONNECTSTATE_CLASS = s.State;
        if state != WTSActive && state != WTSConnected && state != WTSDisconnected {
            continue;
        }
        let user = wts_query_string(s.SessionId, WTSUserName).unwrap_or_default();
        if user.trim().is_empty() {
            continue;
        }
        let domain = wts_query_string(s.SessionId, WTSDomainName).unwrap_or_default();
        let qualified = if domain.trim().is_empty() {
            user
        } else {
            format!("{domain}\\{user}")
        };
        if let Some(sid) = lookup_sid_string_for_account(&qualified) {
            out.insert(s.SessionId, sid);
        }
    }
    unsafe {
        WTSFreeMemory(ptr.cast());
    }
    out
}

fn create_session_mapping(
    session_id: u32,
    user_sid: &str,
    generation: u64,
) -> Result<ServiceMapping, String> {
    let sddl = HSTRING::from(format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)(A;;GR;;;{user_sid})"
    ));
    let mapping_name = session_mapping_name(session_id);
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("SDDL failed: {e}"))?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: BOOL(0),
        };
        let size = std::mem::size_of::<ServiceTable>();
        let handle = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            Some(&sa),
            PAGE_READWRITE,
            0,
            size as u32,
            &mapping_name,
        );
        let _ = LocalFree(HLOCAL(sd.0));
        let handle = handle.map_err(|e| format!("shared table failed: {e}"))?;
        let mapping = ServiceMapping::map(handle, FILE_MAP_ALL_ACCESS, size)
            .ok_or_else(|| "mapping view failed".to_owned())?;
        let t = &mut *mapping.ptr::<ServiceTable>();
        let h = &mut t.header;
        let writing = h.seq.fetch_or(1, Ordering::AcqRel) | 1;
        fence(Ordering::Release);
        h.magic = SERVICE_MAGIC;
        h.version = SERVICE_VERSION;
        h.generation = generation.max(1);
        h.flow_count = 0;
        h.adapter_count = 0;
        h.truncated_flows = 0;
        h.truncated_adapters = 0;
        h.updated_ms = 0;
        h.monotonic_ms = 0;
        h.events_lost = 0;
        h.error = 0;
        h.counted = 0;
        h.error_text[0] = 0;
        h.seq.store(writing.wrapping_add(1), Ordering::Release);
        Ok(mapping)
    }
}

impl Publisher {
    pub fn create() -> Result<Self, String> {
        let lock = omnimeter_ipc::locking::SharedLock::new_writer_only(&service_writer_lock_name())
            .ok_or("Could not open writer telemetry lock")?;
        let mut mappings = HashMap::new();
        let mut sessions_checked = None;
        let generation = ((u64::from(std::process::id()) << 44)
            ^ (chrono::Utc::now().timestamp_millis().max(1) as u64))
            .max(1);
        {
            let _guard = lock.acquire().ok_or("Telemetry lock timed out")?;
            Self::sync_sessions_fields(&mut mappings, &mut sessions_checked, generation);
        }
        Ok(Self {
            mappings,
            lock,
            generation,
            sessions_checked,
            sync_sessions: true,
        })
    }

    pub fn create_local_for_test(
        mapping_name: &str,
        lock_name: &str,
        session_id: u32,
        generation: u64,
    ) -> Result<Self, String> {
        let lock = omnimeter_ipc::locking::SharedLock::new(lock_name)
            .ok_or("Could not open local test writer telemetry lock")?;
        let gen = generation.max(1);
        let size = std::mem::size_of::<ServiceTable>();
        let wide_name = HSTRING::from(mapping_name);
        let mapping = unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                &wide_name,
            )
            .map_err(|e| format!("local test shared table failed: {e}"))?;
            let mapping = ServiceMapping::map(handle, FILE_MAP_ALL_ACCESS, size)
                .ok_or_else(|| "local test mapping view failed".to_owned())?;
            let t = &mut *mapping.ptr::<ServiceTable>();
            let h = &mut t.header;
            let writing = h.seq.fetch_or(1, Ordering::AcqRel) | 1;
            fence(Ordering::Release);
            h.magic = SERVICE_MAGIC;
            h.version = SERVICE_VERSION;
            h.generation = gen;
            h.flow_count = 0;
            h.adapter_count = 0;
            h.truncated_flows = 0;
            h.truncated_adapters = 0;
            h.updated_ms = 0;
            h.monotonic_ms = 0;
            h.events_lost = 0;
            h.error = 0;
            h.counted = 0;
            h.error_text[0] = 0;
            h.seq.store(writing.wrapping_add(1), Ordering::Release);
            mapping
        };
        let mut mappings = HashMap::new();
        mappings.insert(
            session_id,
            SessionTableMapping {
                user_sid: String::new(),
                mapping,
            },
        );
        Ok(Self {
            mappings,
            lock,
            generation: gen,
            sessions_checked: Some(Instant::now()),
            sync_sessions: false,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn sync_sessions_fields(
        mappings: &mut HashMap<u32, SessionTableMapping>,
        sessions_checked: &mut Option<Instant>,
        generation: u64,
    ) {
        if sessions_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        *sessions_checked = Some(Instant::now());
        let active = active_user_sessions();
        mappings.retain(|sid, entry| active.get(sid).is_some_and(|u| u == &entry.user_sid));
        for (session_id, user_sid) in active {
            if let std::collections::hash_map::Entry::Vacant(e) = mappings.entry(session_id) {
                if let Ok(mapping) = create_session_mapping(session_id, &user_sid, generation) {
                    e.insert(SessionTableMapping { user_sid, mapping });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_private_wsl_ula_and_optional_cgnat() {
        let mut adapters = Adapters {
            by_addr: HashMap::new(),
            subnets: HashMap::new(),
            refreshed: Some(Instant::now()),
        };
        let local = Addr::V4([192, 168, 1, 50]);
        adapters.by_addr.insert(local, 7);
        adapters.subnets.insert(7, vec![(local, 24)]);

        let default_policy = LanPolicy::default();
        assert!(
            adapters
                .classify(
                    local,
                    Some(Addr::V4([192, 168, 2, 10])),
                    false,
                    &default_policy
                )
                .1
        );
        assert!(
            adapters
                .classify(
                    local,
                    Some(Addr::V4([172, 24, 0, 1])),
                    false,
                    &default_policy
                )
                .1
        );
        // CGNAT 100.64.0.0/10 is WAN by default (ISP/Starlink/LTE), LAN when explicitly opted in.
        assert!(
            !adapters
                .classify(
                    local,
                    Some(Addr::V4([100, 100, 1, 5])),
                    false,
                    &default_policy
                )
                .1
        );
        let cgnat_policy = LanPolicy {
            treat_cgnat_as_lan: true,
            ..Default::default()
        };
        assert!(
            adapters
                .classify(
                    local,
                    Some(Addr::V4([100, 100, 1, 5])),
                    false,
                    &cgnat_policy
                )
                .1
        );
        assert!(
            adapters
                .classify(
                    local,
                    Some(Addr::V6([
                        0xfd, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1
                    ])),
                    false,
                    &default_policy
                )
                .1
        );
        assert!(
            !adapters
                .classify(local, Some(Addr::V4([1, 1, 1, 1])), false, &default_policy)
                .1
        );
        assert!(
            !adapters
                .classify(
                    local,
                    Some(Addr::V6([
                        0x26, 0x06, 0x47, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11
                    ])),
                    false,
                    &default_policy
                )
                .1
        );
    }

    #[test]
    fn recv_unknown_adapter_uses_source_address_as_peer() {
        let mut adapters = Adapters {
            by_addr: HashMap::new(),
            subnets: HashMap::new(),
            refreshed: Some(Instant::now()),
        };
        let policy = LanPolicy::default();
        // Simulated inbound packet where adapter list doesn't contain local addr yet:
        // `first` = public source (WAN 1.1.1.1), `second` = local LAN dest (192.168.1.50).
        let (_luid, is_lan) = adapters.classify(
            Addr::V4([1, 1, 1, 1]),
            Some(Addr::V4([192, 168, 1, 50])),
            true,
            &policy,
        );
        assert!(!is_lan);

        // Custom CIDR rule matches even without CGNAT flag.
        let mut custom = LanPolicy::default();
        custom
            .extra_cidrs
            .push(CidrRule::parse("100.64.0.0/10").unwrap());
        let (_luid2, is_custom_lan) = adapters.classify(
            Addr::V4([100, 100, 1, 5]),
            Some(Addr::V4([192, 168, 1, 50])),
            true,
            &custom,
        );
        assert!(is_custom_lan);
    }

    #[test]
    fn present_events_compute_p99_and_stutters() {
        let mut agg = Counters::new();
        agg.apply(RawEvent::ProcSeen {
            pid: 9001,
            created: 123,
            session: 1,
            image: "game.exe".into(),
        });
        let mut ts = 1_000_000i64;
        // 30 steady 16.0 ms frames (~62.5 FPS) followed by one 42.0 ms stutter spike.
        for _ in 0..31 {
            agg.apply(RawEvent::Present {
                pid: 9001,
                swapchain: 0,
                timestamp_us: ts,
            });
            ts += 16_000;
        }
        agg.apply(RawEvent::Present {
            pid: 9001,
            swapchain: 0,
            timestamp_us: ts - 16_000 + 42_000,
        });
        let f = agg.flows.get(&(9001, 123, 1u64 << 63)).unwrap();
        assert_eq!(f.present_count, 32);
        assert_eq!(f.present_stutters, 1);
        assert_eq!(f.present_p99_us, 42_000);
        assert_eq!(f.present_p999_us, 42_000);

        // Second independent swap-chain on the same PID does not interleave with swapchain 0.
        agg.apply(RawEvent::Present {
            pid: 9001,
            swapchain: 0xAA00,
            timestamp_us: 1_000_000,
        });
        agg.apply(RawEvent::Present {
            pid: 9001,
            swapchain: 0xAA00,
            timestamp_us: 1_008_000,
        });
        assert_eq!(
            agg.flows
                .get(&(9001, 123, 0xAA00 | (1u64 << 63)))
                .unwrap()
                .present_last_us,
            8_000
        );
    }

    #[test]
    fn present_ring_distinguishes_p99_and_p999_over_1000_frames() {
        let mut agg = Counters::new_isolated();
        agg.apply(RawEvent::ProcSeen {
            pid: 9002,
            created: 55,
            session: 1,
            image: "bench.exe".into(),
        });
        let mut ts = 10_000_000i64;
        for i in 0..1001 {
            agg.apply(RawEvent::Present {
                pid: 9002,
                swapchain: 0,
                timestamp_us: ts,
            });
            // Deltas 0..990 = 10ms, 990..998 (8 frames) = 28ms, 998..1000 (2 frames = top 0.2%) = 60ms.
            ts += match i {
                990..=997 => 28_000,
                998..=999 => 60_000,
                _ => 10_000,
            };
        }
        let f = agg.flows.get(&(9002, 55, 1u64 << 63)).unwrap();
        assert_eq!(f.present_p99_us, 10_000);
        assert_eq!(f.present_p999_us, 60_000);
    }

    #[test]
    fn publisher_keeps_generation_constant_across_publishes() {
        let mut out = Publisher {
            mappings: HashMap::new(),
            lock: omnimeter_ipc::locking::SharedLock::new(&format!(
                "Local\\OmniMeter.SvcTestLock.{}",
                std::process::id()
            ))
            .expect("test lock"),
            generation: 4242,
            sessions_checked: Some(Instant::now()),
            sync_sessions: false,
        };
        let mut counters = Counters::new_isolated();
        let (tx, _rx) = std::sync::mpsc::sync_channel(4);
        let shared = crate::etw::Shared::new(tx);
        counters.publish(&mut out, &shared);
        assert_eq!(out.generation, 4242);
        counters.publish(&mut out, &shared);
        assert_eq!(out.generation, 4242);
    }
}
