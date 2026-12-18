//! Network adapter discovery and byte counters.
//!
//! Improvements over SpeedMeter:
//! * Supports `IF_TYPE_TUNNEL` (131) so modern VPNs work in Auto and Adapter modes.
//! * Dual IPv4 (1.1.1.1) + IPv6 (2606:4700:4700::1111) best-route detection.
//! * Retains prior adapter counters across Auto adapter transitions so switching
//!   Wi-Fi <-> Ethernet never drops a tick to 0 KB/s.

use omnimeter_core::config::Connection;
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetBestInterfaceEx, GetIfEntry2, GAA_FLAG_INCLUDE_GATEWAYS,
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
};
use windows::Win32::Networking::NetworkListManager::{
    INetworkConnectionCost, INetworkCostManager, INetworkListManager, NetworkListManager,
    NLM_CONNECTION_COST_APPROACHINGDATALIMIT, NLM_CONNECTION_COST_FIXED,
    NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING, NLM_CONNECTION_COST_VARIABLE,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_OPER_STATUS_UP: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    Ethernet,
    WiFi,
    VpnTunnel,
    Virtual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub id: String,
    pub luid: u64,
    pub if_index: u32,
    pub ipv6_if_index: u32,
    pub name: String,
    pub description: String,
    pub kind: AdapterKind,
    pub up: bool,
    pub ipv4: Option<String>,
    pub gateways: Vec<String>,
    pub dns_servers: Vec<String>,
    pub link_speed: u64,
}

fn looks_virtual(desc: &str) -> bool {
    let d = desc.to_ascii_lowercase();
    [
        "hyper-v",
        "virtual",
        "vmware",
        "virtualbox",
        "tap-windows",
        "wintun",
        "wireguard",
        "openvpn",
        "vpn",
        "tailscale",
        "loopback",
        "wan miniport",
    ]
    .iter()
    .any(|k| d.contains(k))
}

/// Pure helper checking whether a `NLM_CONNECTION_COST` bitmask indicates a metered network.
pub fn is_cost_metered(cost: u32) -> bool {
    let metered_bits = (NLM_CONNECTION_COST_FIXED.0
        | NLM_CONNECTION_COST_VARIABLE.0
        | NLM_CONNECTION_COST_OVERDATALIMIT.0
        | NLM_CONNECTION_COST_ROAMING.0
        | NLM_CONNECTION_COST_APPROACHINGDATALIMIT.0) as u32;
    (cost & metered_bits) != 0
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Queries Windows `INetworkListManager` / `INetworkCostManager` to detect if the active
/// internet connection is marked Metered by Windows or is over/approaching its carrier data plan.
pub fn is_connection_metered() -> bool {
    let _com = ComGuard::init();
    let Ok(mgr) = (unsafe {
        CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL)
    }) else {
        return false;
    };
    if let Ok(cost_mgr) = mgr.cast::<INetworkCostManager>() {
        let mut cost = 0u32;
        if unsafe { cost_mgr.GetCost(&mut cost, std::ptr::null()) }.is_ok() && is_cost_metered(cost)
        {
            return true;
        }
    }
    let Ok(conns) = (unsafe { mgr.GetNetworkConnections() }) else {
        return false;
    };
    loop {
        let mut batch = [None];
        let mut fetched = 0u32;
        if unsafe { conns.Next(&mut batch, Some(&mut fetched)) }.is_err() || fetched == 0 {
            break;
        }
        let Some(conn) = batch[0].take() else { break };
        if unsafe { conn.IsConnectedToInternet() }.is_ok_and(|v| v.as_bool()) {
            if let Ok(cost_iface) = conn.cast::<INetworkConnectionCost>() {
                if let Ok(cost) = unsafe { cost_iface.GetCost() } {
                    if is_cost_metered(cost) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Filters NDIS unknown/unconnected sentinel link speeds (such as `u64::MAX`) and inactive links.
pub fn normalized_link_speed(up: bool, rx_bps: u64, tx_bps: u64) -> u64 {
    if !up {
        return 0;
    }
    let valid = |bps: u64| {
        if bps > 0 && bps < 1_000_000_000_000_000 {
            bps
        } else {
            0
        }
    };
    valid(rx_bps).max(valid(tx_bps))
}

pub fn list_adapters() -> Vec<Adapter> {
    let mut size: u32 = 32 * 1024;
    for _ in 0..4 {
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
        let ret = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };
        if ret == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if ret != NO_ERROR.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = unsafe { &*p };
            p = a.Next;
            if a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let name = unsafe { a.FriendlyName.to_string() }.unwrap_or_default();
            let description = unsafe { a.Description.to_string() }.unwrap_or_default();
            let id = unsafe { a.AdapterName.to_string() }.unwrap_or_default();
            let kind = if a.IfType == IF_TYPE_TUNNEL {
                AdapterKind::VpnTunnel
            } else if looks_virtual(&description) {
                AdapterKind::Virtual
            } else if a.IfType == IF_TYPE_IEEE80211 {
                AdapterKind::WiFi
            } else {
                AdapterKind::Ethernet
            };
            out.push(Adapter {
                id,
                luid: unsafe { a.Luid.Value },
                if_index: unsafe { a.Anonymous1.Anonymous.IfIndex },
                ipv6_if_index: a.Ipv6IfIndex,
                name,
                description,
                kind,
                up: a.OperStatus.0 == IF_OPER_STATUS_UP,
                ipv4: first_ipv4(a),
                gateways: collect_gateways(a),
                dns_servers: collect_dns_servers(a),
                link_speed: normalized_link_speed(
                    a.OperStatus.0 == IF_OPER_STATUS_UP,
                    a.ReceiveLinkSpeed,
                    a.TransmitLinkSpeed,
                ),
            });
        }
        return out;
    }
    Vec::new()
}

fn is_legacy_site_local_dns(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    seg[0] == 0xfec0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0xffff
}

fn sockaddr_ip(sa: *const SOCKADDR, ipv4_only: bool) -> Option<String> {
    if sa.is_null() {
        return None;
    }
    match unsafe { (*sa).sa_family } {
        AF_INET => {
            let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
            let b = unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes();
            Some(Ipv4Addr::from(b).to_string())
        }
        AF_INET6 if !ipv4_only => {
            let sin6 = unsafe { &*(sa as *const SOCKADDR_IN6) };
            let ip = Ipv6Addr::from(unsafe { sin6.sin6_addr.u.Byte });
            (!is_legacy_site_local_dns(ip)).then(|| ip.to_string())
        }
        _ => None,
    }
}

fn push_unique_ip(out: &mut Vec<String>, ip: Option<String>) {
    if let Some(ip) = ip {
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
}

fn first_ipv4(a: &IP_ADAPTER_ADDRESSES_LH) -> Option<String> {
    let mut u = a.FirstUnicastAddress;
    while !u.is_null() {
        let ua = unsafe { &*u };
        if let Some(ip) = sockaddr_ip(ua.Address.lpSockaddr, true) {
            return Some(ip);
        }
        u = ua.Next;
    }
    None
}

fn collect_gateways(a: &IP_ADAPTER_ADDRESSES_LH) -> Vec<String> {
    let mut out = Vec::new();
    let mut g = a.FirstGatewayAddress;
    while !g.is_null() {
        let ga = unsafe { &*g };
        push_unique_ip(&mut out, sockaddr_ip(ga.Address.lpSockaddr, false));
        g = ga.Next;
    }
    out
}

fn collect_dns_servers(a: &IP_ADAPTER_ADDRESSES_LH) -> Vec<String> {
    let mut out = Vec::new();
    let mut d = a.FirstDnsServerAddress;
    while !d.is_null() {
        let da = unsafe { &*d };
        push_unique_ip(&mut out, sockaddr_ip(da.Address.lpSockaddr, false));
        d = da.Next;
    }
    out
}

pub fn counters(luid: u64) -> Option<(u64, u64)> {
    let mut row = MIB_IF_ROW2::default();
    row.InterfaceLuid.Value = luid;
    unsafe { GetIfEntry2(&mut row) }
        .is_ok()
        .then_some((row.InOctets, row.OutOctets))
}

fn best_ipv4_interface() -> Option<u32> {
    let mut addr = SOCKADDR_IN {
        sin_family: AF_INET,
        ..Default::default()
    };
    addr.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
    let mut index = 0u32;
    let r =
        unsafe { GetBestInterfaceEx(&addr as *const SOCKADDR_IN as *const SOCKADDR, &mut index) };
    (r == NO_ERROR.0).then_some(index)
}

fn best_ipv6_interface() -> Option<u32> {
    let mut addr = SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        ..Default::default()
    };
    // 2606:4700:4700::1111 (Cloudflare public IPv6 DNS)
    addr.sin6_addr.u.Byte = [
        0x26, 0x06, 0x47, 0x00, 0x47, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x11,
        0x11,
    ];
    let mut index = 0u32;
    let r =
        unsafe { GetBestInterfaceEx(&addr as *const SOCKADDR_IN6 as *const SOCKADDR, &mut index) };
    (r == NO_ERROR.0).then_some(index)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NetReading {
    pub measured: bool,
    pub down_bps: f64,
    pub up_bps: f64,
    pub rx: u64,
    pub tx: u64,
}

pub struct NetSampler {
    adapters: Vec<Adapter>,
    refreshed: Option<Instant>,
    prev: HashMap<u64, (u64, u64, Instant)>,
    active: Vec<u64>,
    selection: Option<Connection>,
}

const REFRESH_EVERY: Duration = Duration::from_secs(6);

impl Default for NetSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl NetSampler {
    pub fn new() -> Self {
        Self {
            adapters: Vec::new(),
            refreshed: None,
            prev: HashMap::new(),
            active: Vec::new(),
            selection: None,
        }
    }

    pub fn adapters(&self) -> &[Adapter] {
        &self.adapters
    }

    pub fn active(&self) -> Vec<&Adapter> {
        self.active
            .iter()
            .filter_map(|l| self.adapters.iter().find(|a| a.luid == *l))
            .collect()
    }

    pub fn active_luids(&self) -> &[u64] {
        &self.active
    }

    pub fn vpn_tunnel_luids(&self) -> Vec<u64> {
        self.adapters
            .iter()
            .filter(|a| a.up && a.kind == AdapterKind::VpnTunnel)
            .map(|a| a.luid)
            .collect()
    }

    pub fn force_refresh(&mut self) {
        self.refreshed = None;
    }

    pub fn reset_baselines(&mut self) {
        self.prev.clear();
        self.refreshed = None;
    }

    fn refresh(&mut self, sel: &Connection) {
        self.adapters = list_adapters();
        self.refreshed = Some(Instant::now());
        self.selection = Some(sel.clone());
        self.active = match sel {
            Connection::All => {
                // Exclude Virtual & VpnTunnel adapters so encrypted tunnel traffic isn't double-counted
                // with the underlying physical NIC; on VMs with only virtual NICs, fall back to them.
                let physical: Vec<u64> = self
                    .adapters
                    .iter()
                    .filter(|a| {
                        a.up && !matches!(a.kind, AdapterKind::Virtual | AdapterKind::VpnTunnel)
                    })
                    .map(|a| a.luid)
                    .collect();
                if physical.is_empty() {
                    self.adapters
                        .iter()
                        .filter(|a| a.up && a.kind == AdapterKind::Virtual)
                        .map(|a| a.luid)
                        .collect()
                } else {
                    physical
                }
            }
            Connection::Adapter { id, .. } => self
                .adapters
                .iter()
                .filter(|a| &a.id == id)
                .map(|a| a.luid)
                .collect(),
            Connection::Auto => self.auto_pick().into_iter().collect(),
        };
    }

    fn auto_pick(&self) -> Option<u64> {
        if let Some(idx) = best_ipv4_interface() {
            if let Some(a) = self.adapters.iter().find(|a| a.up && a.if_index == idx) {
                return Some(a.luid);
            }
        }
        if let Some(idx6) = best_ipv6_interface() {
            if let Some(a) = self
                .adapters
                .iter()
                .find(|a| a.up && (a.ipv6_if_index == idx6 || a.if_index == idx6))
            {
                return Some(a.luid);
            }
        }
        let busiest = |physical_only: bool| {
            self.adapters
                .iter()
                .filter(|a| {
                    a.up && (!physical_only
                        || matches!(a.kind, AdapterKind::Ethernet | AdapterKind::WiFi))
                })
                .filter_map(|a| counters(a.luid).map(|(r, t)| (a.luid, r + t)))
                .max_by_key(|(_, total)| *total)
                .map(|(l, _)| l)
        };
        busiest(true).or_else(|| busiest(false))
    }

    pub fn sample(&mut self, sel: &Connection) -> NetReading {
        let due = self.refreshed.is_none_or(|t| t.elapsed() >= REFRESH_EVERY);
        if due || self.selection.as_ref() != Some(sel) {
            self.refresh(sel);
        }
        let now = Instant::now();
        self.prev.retain(|luid, _| self.active.contains(luid));

        let mut reading = NetReading::default();
        let mut observed = 0;
        for &luid in &self.active {
            let Some((r, t)) = counters(luid) else {
                self.prev.remove(&luid);
                continue;
            };
            if let Some(&(pr, pt, prev_at)) = self.prev.get(&luid) {
                let adapter_dt = now.duration_since(prev_at).as_secs_f64();
                if adapter_dt < 0.05 {
                    continue;
                }
                if r < pr || t < pt {
                    // A reset invalidates this interval; the new counters are the next baseline.
                    self.prev.insert(luid, (r, t, now));
                    continue;
                }
                let dr = r - pr;
                let dt_ = t - pt;
                observed += 1;
                reading.down_bps += dr as f64 / adapter_dt;
                reading.rx += dr;
                reading.up_bps += dt_ as f64 / adapter_dt;
                reading.tx += dt_;
            }
            self.prev.insert(luid, (r, t, now));
        }
        reading.measured = observed > 0;
        reading
    }
}

pub fn selection_label(sel: &Connection, active: &[&Adapter]) -> (String, String) {
    match sel {
        Connection::All => (
            "All networks".into(),
            format!("{} active interfaces", active.len()),
        ),
        Connection::Adapter { name, .. } => match active.first() {
            Some(a) => (a.name.clone(), a.description.clone()),
            None => (name.clone(), "Disconnected".into()),
        },
        Connection::Auto => match active.first() {
            Some(a) => (a.name.clone(), a.description.clone()),
            None => ("No connection".into(), "Waiting for a network".into()),
        },
    }
}

#[cfg(test)]
mod live_counter_tests {
    use super::*;

    #[test]
    fn filters_windows_site_local_dns_and_parses_sockaddr_ips() {
        let mut sin = SOCKADDR_IN {
            sin_family: AF_INET,
            ..Default::default()
        };
        sin.sin_addr.S_un.S_addr = u32::from_ne_bytes([192, 168, 1, 1]);
        assert_eq!(
            sockaddr_ip(&sin as *const SOCKADDR_IN as *const SOCKADDR, false),
            Some("192.168.1.1".to_string())
        );

        let mut legacy_dns = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            ..Default::default()
        };
        legacy_dns.sin6_addr.u.Byte = [
            0xfe, 0xc0, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01,
        ];
        assert_eq!(
            sockaddr_ip(&legacy_dns as *const SOCKADDR_IN6 as *const SOCKADDR, false),
            None
        );

        let mut real_v6 = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            ..Default::default()
        };
        real_v6.sin6_addr.u.Byte = [
            0x26, 0x06, 0x47, 0x00, 0x47, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x11, 0x11,
        ];
        assert_eq!(
            sockaddr_ip(&real_v6 as *const SOCKADDR_IN6 as *const SOCKADDR, false),
            Some("2606:4700:4700::1111".to_string())
        );
    }

    #[test]
    fn filters_ndis_sentinel_link_speeds() {
        assert_eq!(
            normalized_link_speed(false, 1_000_000_000, 1_000_000_000),
            0
        );
        assert_eq!(normalized_link_speed(true, u64::MAX, u64::MAX), 0);
        assert_eq!(
            normalized_link_speed(true, 866_000_000, u64::MAX),
            866_000_000
        );
        assert_eq!(
            normalized_link_speed(true, 425_000_000, 425_000_000),
            425_000_000
        );
    }

    #[test]
    fn force_refresh_preserves_counter_baselines_while_reset_clears_them() {
        let mut sampler = NetSampler::new();
        sampler.prev.insert(7, (1000, 500, Instant::now()));
        sampler.refreshed = Some(Instant::now());

        sampler.force_refresh();
        assert!(sampler.refreshed.is_none());
        assert_eq!(sampler.prev.len(), 1);

        sampler.reset_baselines();
        assert!(sampler.prev.is_empty());
    }

    #[test]
    fn cost_bitmask_detects_metered_connections() {
        use windows::Win32::Networking::NetworkListManager::{
            NLM_CONNECTION_COST_APPROACHINGDATALIMIT, NLM_CONNECTION_COST_FIXED,
            NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING,
            NLM_CONNECTION_COST_UNKNOWN, NLM_CONNECTION_COST_UNRESTRICTED,
            NLM_CONNECTION_COST_VARIABLE,
        };
        assert!(!is_cost_metered(NLM_CONNECTION_COST_UNKNOWN.0 as u32));
        assert!(!is_cost_metered(NLM_CONNECTION_COST_UNRESTRICTED.0 as u32));
        assert!(is_cost_metered(NLM_CONNECTION_COST_FIXED.0 as u32));
        assert!(is_cost_metered(NLM_CONNECTION_COST_VARIABLE.0 as u32));
        assert!(is_cost_metered(
            (NLM_CONNECTION_COST_UNRESTRICTED.0 | NLM_CONNECTION_COST_ROAMING.0) as u32
        ));
        assert!(is_cost_metered(NLM_CONNECTION_COST_OVERDATALIMIT.0 as u32));
        assert!(is_cost_metered(
            NLM_CONNECTION_COST_APPROACHINGDATALIMIT.0 as u32
        ));
    }

    #[test]
    #[ignore = "requires a connected Windows network adapter"]
    fn selected_adapter_bytes_match_windows_counter_bounds() {
        let adapter = list_adapters()
            .into_iter()
            .find(|a| a.up && matches!(a.kind, AdapterKind::Ethernet | AdapterKind::WiFi))
            .expect("active adapter");
        let selection = Connection::Adapter {
            id: adapter.id,
            name: adapter.name,
        };
        let mut sampler = NetSampler::new();
        let mut before = counters(adapter.luid).unwrap();
        assert!(!sampler.sample(&selection).measured);
        let mut after = counters(adapter.luid).unwrap();
        for _ in 0..4 {
            std::thread::sleep(Duration::from_secs(1));
            let next_before = counters(adapter.luid).unwrap();
            let sample = sampler.sample(&selection);
            let next_after = counters(adapter.luid).unwrap();
            assert!(sample.measured);
            for (label, delta, low, high) in [
                (
                    "rx",
                    sample.rx,
                    next_before.0.saturating_sub(after.0),
                    next_after.0 - before.0,
                ),
                (
                    "tx",
                    sample.tx,
                    next_before.1.saturating_sub(after.1),
                    next_after.1 - before.1,
                ),
            ] {
                println!("{label}: {delta} bytes, Windows bounds {low}..={high}");
                assert!((low..=high).contains(&delta));
            }
            before = next_before;
            after = next_after;
        }
    }
}
