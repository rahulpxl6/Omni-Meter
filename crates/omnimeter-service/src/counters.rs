//! Service aggregator & shared-table publisher (`Global\OmniMeter.Service.v1`).

use omnimeter_ipc::service_table::{
    write_image, AdapterCounters, ByteCounters, FlowEntry, ServiceMapping, ServiceTable,
    ADAPTER_CAPACITY, SERVICE_CAPACITY, SERVICE_MAGIC, SERVICE_MAPPING, SERVICE_VERSION,
};
use std::collections::HashMap;
use std::sync::atomic::{fence, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{LocalFree, BOOL, ERROR_BUFFER_OVERFLOW, HLOCAL, INVALID_HANDLE_VALUE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, PAGE_READWRITE};
use windows::Win32::System::RemoteDesktop::{
    WTSEnumerateProcessesW, WTSFreeMemory, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW,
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
        timestamp_us: i64,
    },
}

struct Proc {
    created: u64,
    session: u32,
    image: String,
    ended: Option<Instant>,
}

#[derive(Default)]
struct Flow {
    total: ByteCounters,
    internet: ByteCounters,
    present_count: u32,
    present_last_us: u32,
    last_present_ts_us: i64,
    last: Option<Instant>,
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
            Addr::V4([169, 254, ..] | [224, 0, 0, _] | [239, 255, ..] | [255, 255, 255, 255]) => true,
            Addr::V4(_) => false,
            Addr::V6(a) => (a[0] == 0xfe && a[1] & 0xc0 == 0x80) || (a[0] == 0xff && matches!(a[1] & 0x0f, 1 | 2)),
        }
    }

    /// Private RFC1918, WSL2/Docker virtual switches, mesh/CGNAT (`100.64/10`), and IPv6 ULA (`fc00::/7`).
    fn is_private_lan(self) -> bool {
        match self {
            Addr::V4([10, ..]) | Addr::V4([192, 168, ..]) => true,
            Addr::V4([172, b, ..]) => (16..=31).contains(&b),
            Addr::V4([100, b, ..]) => (64..=127).contains(&b),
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

struct Adapters {
    by_addr: HashMap<Addr, u64>,
    subnets: HashMap<u64, Vec<(Addr, u8)>>,
    refreshed: Option<Instant>,
}

impl Adapters {
    fn classify(&mut self, first: Addr, second: Option<Addr>) -> (u64, bool) {
        let find = |map: &HashMap<Addr, u64>| {
            map.get(&first)
                .map(|&luid| (luid, second))
                .or_else(|| second.and_then(|addr| map.get(&addr)).map(|&luid| (luid, Some(first))))
        };
        let mut endpoints = find(&self.by_addr);
        if endpoints.is_none() && self.refreshed.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.refresh();
            endpoints = find(&self.by_addr);
        }
        let (luid, peer) = endpoints.unwrap_or((0, second));
        let lan = peer.is_some_and(|peer| {
            peer.is_link_scoped()
                || peer.is_private_lan()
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
                            self.subnets.entry(luid).or_default().push((addr, prefix));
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
    names_checked: Option<Instant>,
}

impl Counters {
    pub fn new() -> Self {
        let mut c = Self {
            procs: HashMap::new(),
            flows: HashMap::new(),
            adapter_internet: HashMap::new(),
            adapters: Adapters {
                by_addr: HashMap::new(),
                subnets: HashMap::new(),
                refreshed: None,
            },
            names_checked: None,
        };
        c.adapters.refresh();
        c
    }

    pub fn apply(&mut self, ev: RawEvent) {
        match ev {
            RawEvent::ProcSeen { pid, created, session, image } => {
                self.procs.insert(pid, Proc { created, session, image, ended: None });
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
                            target.present_count = target.present_count.saturating_add(orphan.present_count);
                            if orphan.present_last_us > 0 {
                                target.present_last_us = orphan.present_last_us;
                            }
                            target.last_present_ts_us = target.last_present_ts_us.max(orphan.last_present_ts_us);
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
            RawEvent::Present { pid, timestamp_us } => {
                if !self.procs.contains_key(&pid) {
                    self.learn_names(pid);
                }
                let created = self.procs.get(&pid).map_or(0, |p| p.created);
                let luid = self
                    .flows
                    .keys()
                    .find(|&&(fp, fc, _)| fp == pid && fc == created)
                    .map_or(0, |&(_, _, luid)| luid);
                let f = self.flows.entry((pid, created, luid)).or_default();
                f.present_count = f.present_count.saturating_add(1);
                if f.last_present_ts_us > 0 && timestamp_us > f.last_present_ts_us {
                    let delta = (timestamp_us - f.last_present_ts_us).min(2_000_000) as u32;
                    if delta > 0 {
                        f.present_last_us = if f.present_last_us == 0 {
                            delta
                        } else {
                            ((f.present_last_us as u64 * 3 + delta as u64) / 4) as u32
                        };
                    }
                }
                f.last_present_ts_us = timestamp_us;
                f.last = Some(Instant::now());
            }
            RawEvent::Net { pid, bytes, received, local_len, local, remote_len, remote } => {
                let (Some(l), r) = (
                    Addr::from_bytes(&local[..local_len as usize]),
                    Addr::from_bytes(&remote[..remote_len as usize]),
                ) else {
                    return;
                };
                if l.is_loopback() || r.is_some_and(|x| x.is_loopback()) {
                    return;
                }
                let (luid, is_lan) = self.adapters.classify(l, r);
                if !self.procs.contains_key(&pid) {
                    self.learn_names(pid);
                }
                let created = self.procs.get(&pid).map_or(0, |p| p.created);
                let f = self.flows.entry((pid, created, luid)).or_default();
                f.total.record(bytes, received);
                if !is_lan {
                    f.internet.record(bytes, received);
                    self.adapter_internet.entry(luid).or_default().record(bytes, received);
                }
                f.last = Some(Instant::now());
            }
        }
    }

    fn learn_names(&mut self, pid: u32) {
        if self.names_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            self.procs.entry(pid).or_insert(Proc {
                created: 0,
                session: u32::MAX,
                image: String::new(),
                ended: None,
            });
            return;
        }
        self.names_checked = Some(Instant::now());
        unsafe {
            let mut info: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
            let mut count = 0u32;
            if WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count).is_ok() {
                for p in std::slice::from_raw_parts(info, count as usize) {
                    self.procs.entry(p.ProcessId).or_insert_with(|| Proc {
                        created: 0,
                        session: p.SessionId,
                        image: p.pProcessName.to_string().unwrap_or_default(),
                        ended: None,
                    });
                }
                WTSFreeMemory(info as *mut _);
            }
        }
    }

    pub fn publish(&mut self, out: &mut Publisher, health: &crate::etw::Shared) {
        let procs = &self.procs;
        let current = |pid: &u32, created: &u64| {
            procs.get(pid)
                .is_some_and(|p| p.created == *created && p.ended.is_none_or(|t| t.elapsed() < KEEP_ENDED))
        };
        self.flows.retain(|(pid, created, _), f| {
            current(pid, created) || f.last.is_some_and(|t| t.elapsed() < KEEP_ENDED)
        });
        self.procs.retain(|_, p| p.ended.is_none_or(|t| t.elapsed() < KEEP_ENDED));
        if self.adapters.refreshed.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
            self.adapters.refresh();
        }

        let mut flows: Vec<(&(u32, u64, u64), &Flow)> = self.flows.iter().collect();
        if flows.len() > SERVICE_CAPACITY {
            flows.sort_by_key(|entry| std::cmp::Reverse(entry.1.last));
            flows.truncate(SERVICE_CAPACITY);
        }

        let Some(_guard) = out.lock.acquire() else { return; };
        let table = unsafe { &mut *out.mapping.ptr::<ServiceTable>() };
        table.header.seq.fetch_add(1, Ordering::AcqRel);
        fence(Ordering::Release);
        for (i, ((pid, created, luid), f)) in flows.iter().enumerate() {
            let proc_ = self.procs.get(pid).filter(|p| p.created == *created);
            let e = &mut table.flows[i];
            *e = FlowEntry {
                pid: *pid,
                created: *created,
                luid: *luid,
                total: f.total,
                internet: f.internet,
                present_count: f.present_count,
                present_last_us: f.present_last_us,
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
        }
        let ac = self.adapter_internet.len().min(ADAPTER_CAPACITY);
        for (slot, (&luid, &internet)) in table.adapters[..ac].iter_mut().zip(&self.adapter_internet) {
            *slot = AdapterCounters { luid, internet };
        }
        table.header.error = u32::from(!health.active.load(Ordering::Acquire));
        omnimeter_ipc::set_wide(&mut table.header.error_text, &health.error());
        table.header.events_lost = health.latest_lost.load(Ordering::Relaxed);
        table.header.counted = health.counted.load(Ordering::Relaxed);
        table.header.flow_count = flows.len() as u32;
        table.header.adapter_count = ac as u32;
        table.header.updated_ms = chrono::Utc::now().timestamp_millis();
        fence(Ordering::Release);
        table.header.seq.fetch_add(1, Ordering::AcqRel);
    }
}

pub struct Publisher {
    mapping: ServiceMapping,
    lock: omnimeter_ipc::locking::SharedLock,
}

unsafe impl Send for Publisher {}

impl Publisher {
    pub fn create() -> Result<Self, String> {
        let lock = omnimeter_ipc::locking::SharedLock::new("Global\\OmniMeter.Service.v2.lock").ok_or("Could not open telemetry lock")?;
        let guard = lock.acquire().ok_or("Telemetry lock timed out")?;
        let sddl = w!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)(A;;GR;;;AU)");
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &mut sd, None)
                .map_err(|e| format!("SDDL failed: {e}"))?;
            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: BOOL(0),
            };
            let size = std::mem::size_of::<ServiceTable>();
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa), PAGE_READWRITE, 0, size as u32, SERVICE_MAPPING);
            let _ = LocalFree(HLOCAL(sd.0));
            let handle = handle.map_err(|e| format!("shared table failed: {e}"))?;
            let mapping = ServiceMapping::map(handle, FILE_MAP_ALL_ACCESS, size)
                .ok_or_else(|| "mapping view failed".to_owned())?;
            drop(guard);
            let p = Self { mapping, lock };
            let lock = &p.lock;
            let _guard = lock.acquire().ok_or("Telemetry lock timed out")?;
            let t = &mut *p.mapping.ptr::<ServiceTable>();
            let h = &mut t.header;
            let writing = h.seq.fetch_or(1, Ordering::AcqRel) | 1;
            fence(Ordering::Release);
            h.version = SERVICE_VERSION;
            h.generation = chrono::Utc::now().timestamp_millis() as u64;
            h.flow_count = 0;
            h.adapter_count = 0;
            h.updated_ms = 0;
            h.events_lost = 0;
            h.error = 0;
            h.counted = 0;
            h.error_text[0] = 0;
            h.magic = SERVICE_MAGIC;
            h.seq.store(writing.wrapping_add(1), Ordering::Release);
            drop(_guard);
            Ok(p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_private_wsl_cgnat_and_ula_as_lan() {
        let mut adapters = Adapters {
            by_addr: HashMap::new(),
            subnets: HashMap::new(),
            refreshed: Some(Instant::now()),
        };
        let local = Addr::V4([192, 168, 1, 50]);
        adapters.by_addr.insert(local, 7);
        adapters.subnets.insert(7, vec![(local, 24)]);

        assert!(adapters.classify(local, Some(Addr::V4([192, 168, 2, 10]))).1);
        assert!(adapters.classify(local, Some(Addr::V4([172, 24, 0, 1]))).1);
        assert!(adapters.classify(local, Some(Addr::V4([100, 100, 1, 5]))).1);
        assert!(adapters.classify(local, Some(Addr::V6([0xfd, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]))).1);
        assert!(!adapters.classify(local, Some(Addr::V4([1, 1, 1, 1]))).1);
        assert!(!adapters.classify(local, Some(Addr::V6([0x26, 0x06, 0x47, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11]))).1);
    }
}
