//! Background ICMP ping/jitter/loss probe and Wi-Fi link/RSSI diagnostics.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{GetLastError, ERROR_INVALID_HANDLE, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    Icmp6CreateFile, Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    ICMPV6_ECHO_REPLY_LH, ICMP_ECHO_REPLY, IP_OPTION_INFORMATION,
};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_channel_number, wlan_intf_opcode_current_connection, wlan_intf_opcode_rssi,
    WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanGetNetworkBssList, WlanOpenHandle,
    WlanQueryInterface, WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Networking::WinSock::{
    AF_INET6, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN6, SOCKADDR_IN6_0,
};

/// Bitflag on the probe policy atomic indicating the active network is metered.
pub const POLICY_METERED_BIT: u8 = 0x80;

#[derive(Clone, Debug, Default)]
pub struct ProbeStatus {
    pub target: String,
    pub gateway_ip: String,
    pub gateway_rtt_ms: f32,
    pub attempt: u64,
    pub timestamp_ms: i64,
    pub completed: Option<std::time::Instant>,
    pub replied: bool,
    pub rtt_ms: f32,
    pub dns_rtt_ms: f32,
    pub jitter_ms: f32,
    pub loss_pct: f32,
    pub wifi_ssid: String,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
    pub wifi_tx_mbps: u32,
    pub wifi_channel: u16,
    pub wifi_band_ghz: u8,
    pub wifi_phy: String,
}

#[derive(Clone, Debug)]
pub struct TracerouteHop {
    pub ttl: u8,
    pub addr: String,
    pub rtt_ms: f32,
    pub timed_out: bool,
}

/// Mean absolute RTT change for consecutive answered attempts in the window.
pub fn reply_jitter(attempts: &[f32]) -> Option<f32> {
    let mut sum = 0.0;
    let mut count = 0;
    for pair in attempts.windows(2) {
        if pair[0].is_finite() && pair[1].is_finite() {
            sum += (pair[1] - pair[0]).abs();
            count += 1;
        }
    }
    (count > 0).then(|| sum / count as f32)
}

/// Updates the rolling ping RTT queue without counting unsent DNS-pending ticks or small <4 probe warmup windows.
pub(crate) fn record_ping_attempt(
    rtts: &mut VecDeque<f32>,
    ping: Option<f32>,
    sent: bool,
) -> (f32, f32) {
    if sent {
        rtts.push_back(ping.unwrap_or(f32::NAN));
        if rtts.len() > 20 {
            rtts.pop_front();
        }
    }
    let jitter = reply_jitter(rtts.make_contiguous()).unwrap_or(f32::NAN);
    let loss_pct = if rtts.len() >= 4 {
        let losses = rtts.iter().filter(|rtt| !rtt.is_finite()).count();
        losses as f32 * 100.0 / rtts.len() as f32
    } else {
        0.0
    };
    (jitter, loss_pct)
}

pub fn spawn_probe(target: Arc<Mutex<String>>) -> Arc<Mutex<ProbeStatus>> {
    spawn_probe_with_gateway(target, Arc::new(Mutex::new(String::new())))
}

pub fn spawn_probe_with_gateway(
    target: Arc<Mutex<String>>,
    gateway: Arc<Mutex<String>>,
) -> Arc<Mutex<ProbeStatus>> {
    spawn_probe_with_policy(target, gateway, Arc::new(AtomicU8::new(0)))
}

/// Spawns the ICMP ping and Wi-Fi link probe loop with adaptive operating-mode intervals:
/// `0` = Balanced (2s ping, Wi-Fi/6s), `1` = Eco (6s ping, Wi-Fi/30s),
/// `2` = Performance (2s ping, Wi-Fi/6s), `3` = Diagnostic (1s ping, Wi-Fi/2s).
pub fn spawn_probe_with_policy(
    target: Arc<Mutex<String>>,
    gateway: Arc<Mutex<String>>,
    policy: Arc<AtomicU8>,
) -> Arc<Mutex<ProbeStatus>> {
    let status = Arc::new(Mutex::new(ProbeStatus {
        rtt_ms: f32::NAN,
        dns_rtt_ms: f32::NAN,
        gateway_rtt_ms: f32::NAN,
        ..Default::default()
    }));
    let out = status.clone();
    let _ = std::thread::Builder::new()
        .name("omnimeter-net-probe".into())
        .spawn(move || {
            // (requested_host, resolved_ip, resolved_at, in_flight, last_dns_rtt_ms)
            type DnsLookupState =
                Arc<Mutex<(String, Option<IpAddr>, Option<Instant>, bool, Option<f32>)>>;
            let dns_out: DnsLookupState =
                Arc::new(Mutex::new((String::new(), None, None, false, None)));
            let (dns_wake_tx, dns_wake_rx) = std::sync::mpsc::sync_channel::<(String, String)>(1);
            let dns_out_worker = Arc::clone(&dns_out);
            let _ = std::thread::Builder::new()
                .name("omnimeter-dns".into())
                .spawn(move || {
                    while let Ok((host, query_host)) = dns_wake_rx.recv() {
                        let started = Instant::now();
                        let resolved = (!host.trim().is_empty())
                            .then(|| resolve_host(&host))
                            .flatten();
                        let rtt_ms =
                            if !query_host.is_empty() && query_host.parse::<IpAddr>().is_err() {
                                if query_host == host && resolved.is_some() {
                                    Some(started.elapsed().as_secs_f32() * 1000.0)
                                } else {
                                    let t0 = Instant::now();
                                    resolve_host(&query_host)
                                        .map(|_| t0.elapsed().as_secs_f32() * 1000.0)
                                }
                            } else {
                                None
                            };
                        if let Ok(mut st) = dns_out_worker.lock() {
                            if st.0 == host || st.0.is_empty() {
                                st.0 = host;
                                st.1 = resolved;
                                st.2 = resolved.map(|_| Instant::now());
                                st.3 = false;
                                st.4 = rtt_ms;
                            }
                        }
                    }
                });
            let mut rtts: VecDeque<f32> = VecDeque::with_capacity(20);
            let mut tick = 0u64;
            let mut last_target = String::new();
            let mut cached_ip: Option<IpAddr> = None;
            let mut resolved_at: Option<Instant> = None;
            let mut last_dns_rtt_at: Option<Instant> = None;
            let mut last_dns_rtt_ms: Option<f32> = None;
            let mut consecutive_miss = 0u32;
            let mut wifi_miss_streak = 0u32;
            let mut prev_cycle_at: Option<Instant> = None;
            let mut icmp4 = unsafe { IcmpCreateFile().ok() };
            let mut icmp6 = unsafe { Icmp6CreateFile().ok() };
            loop {
                let cycle_start = Instant::now();
                if prev_cycle_at.is_some_and(|t| {
                    cycle_start.saturating_duration_since(t) >= Duration::from_secs(30)
                }) {
                    rtts.clear();
                    consecutive_miss = 0;
                }
                prev_cycle_at = Some(cycle_start);
                tick += 1;
                let host = target
                    .lock()
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                let gw_str = gateway
                    .lock()
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                let raw_policy = policy.load(Ordering::Relaxed);
                let metered = (raw_policy & POLICY_METERED_BIT) != 0;
                let mode = raw_policy & 0x0F;
                if host != last_target {
                    rtts.clear();
                    last_target.clone_from(&host);
                    cached_ip = host.parse::<IpAddr>().ok();
                    resolved_at = cached_ip.map(|_| Instant::now());
                    last_dns_rtt_ms = None;
                    last_dns_rtt_at = None;
                    consecutive_miss = 0;
                    if let Ok(mut st) = dns_out.lock() {
                        *st = (host.clone(), cached_ip, resolved_at, false, None);
                    }
                }
                let dns_cadence_secs = if metered || mode == 1 {
                    90
                } else if mode == 3 {
                    8
                } else {
                    20
                };
                if let Ok(mut st) = dns_out.lock() {
                    if st.0 == host {
                        if st.1.is_some() {
                            cached_ip = st.1;
                            resolved_at = st.2;
                        }
                        if st.4.is_some() {
                            last_dns_rtt_ms = st.4;
                            last_dns_rtt_at = st.2;
                        }
                    }
                    let stale_dns =
                        resolved_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(120));
                    let due_dns_rtt = !metered
                        && consecutive_miss < 2
                        && !host.is_empty()
                        && last_dns_rtt_at
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(dns_cadence_secs));
                    if cached_ip.is_none() && (consecutive_miss >= 3 || resolved_at.is_none())
                        || stale_dns
                        || due_dns_rtt
                    {
                        if cached_ip.is_none() {
                            if let Ok(ip) = host.parse::<IpAddr>() {
                                cached_ip = Some(ip);
                                resolved_at = Some(Instant::now());
                            }
                        }
                        if !st.3 && !host.is_empty() {
                            let query_host = if host.parse::<IpAddr>().is_ok() {
                                "dns.msftncsi.com".to_owned()
                            } else {
                                host.clone()
                            };
                            st.0 = host.clone();
                            st.3 = true;
                            let _ = dns_wake_tx.try_send((host.clone(), query_host));
                        }
                    }
                }
                if consecutive_miss >= 3 && host.parse::<IpAddr>().is_err() {
                    cached_ip = None;
                }
                if icmp4.is_none() {
                    icmp4 = unsafe { IcmpCreateFile().ok() };
                }
                if icmp6.is_none() {
                    icmp6 = unsafe { Icmp6CreateFile().ok() };
                }
                let sent = cached_ip.is_some();
                let ping =
                    cached_ip.and_then(|addr| ping_with_handles(addr, 900, &mut icmp4, &mut icmp6));
                let gw_ip = (!gw_str.is_empty())
                    .then(|| gw_str.parse::<IpAddr>().ok())
                    .flatten();
                let gw_ping = gw_ip
                    .filter(|ip| Some(*ip) != cached_ip)
                    .and_then(|ip| ping_with_handles(ip, 500, &mut icmp4, &mut icmp6))
                    .or_else(|| {
                        if gw_ip.is_some() && gw_ip == cached_ip {
                            ping
                        } else {
                            None
                        }
                    });
                if sent {
                    if ping.is_some() {
                        consecutive_miss = 0;
                    } else {
                        consecutive_miss = consecutive_miss.saturating_add(1);
                    }
                }
                let (jitter, loss_pct) = record_ping_attempt(&mut rtts, ping, sent);
                let (ping_secs, wifi_every) = if metered {
                    (6u64, 5u64)
                } else {
                    match mode {
                        1 => (6u64, 5u64),
                        3 => (1u64, 2u64),
                        _ => (2u64, 3u64),
                    }
                };
                let poll_wifi = tick == 1 || tick.is_multiple_of(wifi_every);
                let wifi = if poll_wifi {
                    query_wifi_detailed()
                } else {
                    None
                };
                if let Ok(mut st) = out.lock() {
                    st.replied = ping.is_some();
                    st.rtt_ms = ping.unwrap_or(f32::NAN);
                    st.dns_rtt_ms = last_dns_rtt_ms
                        .filter(|_| {
                            last_dns_rtt_at.is_some_and(|t| t.elapsed() < Duration::from_secs(120))
                        })
                        .unwrap_or(f32::NAN);
                    st.gateway_ip = gw_str;
                    st.gateway_rtt_ms = gw_ping.unwrap_or(f32::NAN);
                    st.target = host;
                    st.attempt = tick;
                    st.timestamp_ms = chrono::Utc::now().timestamp_millis();
                    st.completed = Some(std::time::Instant::now());
                    st.jitter_ms = jitter;
                    st.loss_pct = loss_pct;
                    if poll_wifi {
                        if let Some(w) = wifi {
                            wifi_miss_streak = 0;
                            st.wifi_ssid = w.ssid;
                            st.wifi_rssi_dbm = w.rssi_dbm;
                            st.wifi_link_mbps = w.rx_mbps;
                            st.wifi_tx_mbps = w.tx_mbps;
                            st.wifi_channel = w.channel;
                            st.wifi_band_ghz = w.band_ghz;
                            st.wifi_phy = w.phy;
                        } else {
                            wifi_miss_streak = wifi_miss_streak.saturating_add(1);
                            if wifi_miss_streak >= 2 {
                                st.wifi_ssid.clear();
                                st.wifi_rssi_dbm = 0;
                                st.wifi_link_mbps = 0;
                                st.wifi_tx_mbps = 0;
                                st.wifi_channel = 0;
                                st.wifi_band_ghz = 0;
                                st.wifi_phy.clear();
                            }
                        }
                    }
                }
                let sleep_for =
                    Duration::from_secs(ping_secs).saturating_sub(cycle_start.elapsed());
                if !sleep_for.is_zero() {
                    std::thread::sleep(sleep_for);
                }
            }
        });
    status
}

fn ping_with_handles(
    addr: IpAddr,
    timeout_ms: u32,
    h4: &mut Option<HANDLE>,
    h6: &mut Option<HANDLE>,
) -> Option<f32> {
    match addr {
        IpAddr::V4(v4) => {
            if let Some(h) = *h4 {
                match icmp_ping_handle_checked(h, v4, timeout_ms, None) {
                    Ok(rtt) => return rtt,
                    Err(()) => {
                        unsafe {
                            let _ = IcmpCloseHandle(h);
                        }
                        *h4 = None;
                    }
                }
            }
            icmp_ping(v4, timeout_ms)
        }
        IpAddr::V6(v6) => {
            if let Some(h) = *h6 {
                match icmp6_ping_handle_checked(h, v6, timeout_ms) {
                    Ok(rtt) => return rtt,
                    Err(()) => {
                        unsafe {
                            let _ = IcmpCloseHandle(h);
                        }
                        *h6 = None;
                    }
                }
            }
            icmp6_ping(v6, timeout_ms)
        }
    }
}

pub fn traceroute(host: &str, max_hops: u8) -> Result<Vec<TracerouteHop>, String> {
    let target_ip =
        resolve_host(host.trim()).ok_or_else(|| format!("Cannot resolve host: {host}"))?;
    let IpAddr::V4(v4) = target_ip else {
        return Err("Traceroute currently supports IPv4 targets".into());
    };
    let h = unsafe { IcmpCreateFile().map_err(|e| format!("ICMP init failed: {e}"))? };
    let mut hops = Vec::new();
    for ttl in 1..=max_hops.clamp(1, 30) {
        let opt = IP_OPTION_INFORMATION {
            Ttl: ttl,
            ..Default::default()
        };
        let res = icmp_ping_hop(h, v4, 900, Some(&opt));
        match res {
            Some((hop_ip, rtt, reached)) => {
                hops.push(TracerouteHop {
                    ttl,
                    addr: hop_ip.to_string(),
                    rtt_ms: rtt,
                    timed_out: false,
                });
                if reached || hop_ip == v4 {
                    break;
                }
            }
            None => hops.push(TracerouteHop {
                ttl,
                addr: "*".into(),
                rtt_ms: f32::NAN,
                timed_out: true,
            }),
        }
    }
    unsafe {
        let _ = IcmpCloseHandle(h);
    }
    Ok(hops)
}

fn icmp_ping_hop(
    h: HANDLE,
    addr: Ipv4Addr,
    timeout_ms: u32,
    opt: Option<&IP_OPTION_INFORMATION>,
) -> Option<(Ipv4Addr, f32, bool)> {
    unsafe {
        let data = [0x4Fu8; 32];
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 32];
        let dest = u32::from_ne_bytes(addr.octets());
        let count = IcmpSendEcho(
            h,
            dest,
            data.as_ptr() as *const _,
            data.len() as u16,
            opt.map(|o| o as *const IP_OPTION_INFORMATION),
            reply_buf.as_mut_ptr() as *mut _,
            reply_buf.len() as u32,
            timeout_ms,
        );
        if count == 0 {
            return None;
        }
        let reply = &*(reply_buf.as_ptr() as *const ICMP_ECHO_REPLY);
        // 0 = IP_SUCCESS, 11013 = IP_TTL_EXPIRED_TRANSIT
        if reply.Status == 0 || reply.Status == 11013 {
            let hop_ip = Ipv4Addr::from(reply.Address.to_ne_bytes());
            Some((hop_ip, reply.RoundTripTime as f32, reply.Status == 0))
        } else {
            None
        }
    }
}

fn icmp_ping_handle_checked(
    h: HANDLE,
    addr: Ipv4Addr,
    timeout_ms: u32,
    opt: Option<&IP_OPTION_INFORMATION>,
) -> Result<Option<f32>, ()> {
    unsafe {
        let data = [0x4Fu8; 32];
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 32];
        let dest = u32::from_ne_bytes(addr.octets());
        let count = IcmpSendEcho(
            h,
            dest,
            data.as_ptr() as *const _,
            data.len() as u16,
            opt.map(|o| o as *const IP_OPTION_INFORMATION),
            reply_buf.as_mut_ptr() as *mut _,
            reply_buf.len() as u32,
            timeout_ms,
        );
        if count == 0 {
            if GetLastError() == ERROR_INVALID_HANDLE {
                return Err(());
            }
            return Ok(None);
        }
        let reply = &*(reply_buf.as_ptr() as *const ICMP_ECHO_REPLY);
        Ok((reply.Status == 0).then_some(reply.RoundTripTime as f32))
    }
}

fn icmp6_ping_handle_checked(
    h: HANDLE,
    addr: Ipv6Addr,
    timeout_ms: u32,
) -> Result<Option<f32>, ()> {
    unsafe {
        let data = [0x4Fu8; 32];
        let mut reply_buf =
            vec![0u8; std::mem::size_of::<ICMPV6_ECHO_REPLY_LH>() + data.len() + 32];
        let src = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            sin6_port: 0,
            sin6_flowinfo: 0,
            sin6_addr: IN6_ADDR {
                u: IN6_ADDR_0 { Byte: [0; 16] },
            },
            Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
        };
        let dst = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            sin6_port: 0,
            sin6_flowinfo: 0,
            sin6_addr: IN6_ADDR {
                u: IN6_ADDR_0 {
                    Byte: addr.octets(),
                },
            },
            Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
        };
        let count = Icmp6SendEcho2(
            h,
            None,
            None,
            None,
            &src,
            &dst,
            data.as_ptr() as *const _,
            data.len() as u16,
            None,
            reply_buf.as_mut_ptr() as *mut _,
            reply_buf.len() as u32,
            timeout_ms,
        );
        if count == 0 {
            if GetLastError() == ERROR_INVALID_HANDLE {
                return Err(());
            }
            return Ok(None);
        }
        let reply = &*(reply_buf.as_ptr() as *const ICMPV6_ECHO_REPLY_LH);
        Ok((reply.Status == 0).then_some(reply.RoundTripTime as f32))
    }
}

fn resolve_host(host: &str) -> Option<IpAddr> {
    if host.is_empty() {
        return None;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(ip);
    }
    let addrs: Vec<IpAddr> = (host, 0).to_socket_addrs().ok()?.map(|a| a.ip()).collect();
    addrs
        .iter()
        .copied()
        .find(|ip| matches!(ip, IpAddr::V4(_)))
        .or_else(|| addrs.into_iter().next())
}

pub fn icmp_ping_ip(addr: IpAddr, timeout_ms: u32) -> Option<f32> {
    match addr {
        IpAddr::V4(v4) => icmp_ping(v4, timeout_ms),
        IpAddr::V6(v6) => icmp6_ping(v6, timeout_ms),
    }
}

pub fn icmp_ping(addr: Ipv4Addr, timeout_ms: u32) -> Option<f32> {
    unsafe {
        let h = IcmpCreateFile().ok()?;
        let data = [0x4Fu8; 32];
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 16];
        let dest = u32::from_ne_bytes(addr.octets());
        let count = IcmpSendEcho(
            h,
            dest,
            data.as_ptr() as *const _,
            data.len() as u16,
            None,
            reply_buf.as_mut_ptr() as *mut _,
            reply_buf.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(h);
        if count == 0 {
            return None;
        }
        let reply = &*(reply_buf.as_ptr() as *const ICMP_ECHO_REPLY);
        (reply.Status == 0).then_some(reply.RoundTripTime as f32)
    }
}

pub fn icmp6_ping(addr: Ipv6Addr, timeout_ms: u32) -> Option<f32> {
    unsafe {
        let h = Icmp6CreateFile().ok()?;
        let data = [0x4Fu8; 32];
        let mut reply_buf =
            vec![0u8; std::mem::size_of::<ICMPV6_ECHO_REPLY_LH>() + data.len() + 32];
        let src = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            sin6_port: 0,
            sin6_flowinfo: 0,
            sin6_addr: IN6_ADDR {
                u: IN6_ADDR_0 { Byte: [0; 16] },
            },
            Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
        };
        let dst = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            sin6_port: 0,
            sin6_flowinfo: 0,
            sin6_addr: IN6_ADDR {
                u: IN6_ADDR_0 {
                    Byte: addr.octets(),
                },
            },
            Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
        };
        let count = Icmp6SendEcho2(
            h,
            None,
            None,
            None,
            &src,
            &dst,
            data.as_ptr() as *const _,
            data.len() as u16,
            None,
            reply_buf.as_mut_ptr() as *mut _,
            reply_buf.len() as u32,
            timeout_ms,
        );
        let ok = if count > 0 {
            let reply = &*(reply_buf.as_ptr() as *const ICMPV6_ECHO_REPLY_LH);
            (reply.Status == 0).then_some(reply.RoundTripTime as f32)
        } else {
            None
        };
        let _ = IcmpCloseHandle(h);
        ok
    }
}

pub struct WifiDetails {
    pub ssid: String,
    pub rssi_dbm: i32,
    pub rx_mbps: u32,
    pub tx_mbps: u32,
    pub channel: u16,
    pub band_ghz: u8,
    pub phy: String,
}

pub fn query_wifi() -> Option<(String, i32, u32)> {
    query_wifi_detailed().map(|w| (w.ssid, w.rssi_dbm, w.rx_mbps))
}

pub fn query_wifi_detailed() -> Option<WifiDetails> {
    unsafe {
        let mut negotiated = 0u32;
        let mut client = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated, &mut client) != 0 {
            return None;
        }
        let mut if_list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut out = None;
        if WlanEnumInterfaces(client, None, &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).dwNumberOfItems as usize;
            let infos = std::slice::from_raw_parts((*if_list).InterfaceInfo.as_ptr(), count);
            for info in infos {
                let mut data_size = 0u32;
                let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
                if WlanQueryInterface(
                    client,
                    &info.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    None,
                    &mut data_size,
                    &mut data,
                    None,
                ) == 0
                    && !data.is_null()
                {
                    let conn = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let ssid_raw = &conn.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid_raw.uSSIDLength as usize).min(ssid_raw.ucSSID.len());
                    let ssid = String::from_utf8_lossy(&ssid_raw.ucSSID[..len]).into_owned();
                    let quality = conn.wlanAssociationAttributes.wlanSignalQuality as i32;
                    let mut rssi_dbm = (quality / 2) - 100;
                    let rx_mbps = conn.wlanAssociationAttributes.ulRxRate / 1000;
                    let tx_mbps = conn.wlanAssociationAttributes.ulTxRate / 1000;
                    let phy = match conn.wlanAssociationAttributes.dot11PhyType.0 {
                        4 => "802.11a",
                        5 => "802.11b",
                        6 => "802.11g",
                        7 => "Wi-Fi 4",
                        8 => "Wi-Fi 5",
                        9 => "WiGig",
                        10 => "Wi-Fi 6",
                        11 => "Wi-Fi 7",
                        _ => "WLAN",
                    }
                    .to_string();
                    let bssid = conn.wlanAssociationAttributes.dot11Bssid;
                    let ssid_copy = conn.wlanAssociationAttributes.dot11Ssid;
                    let bss_type = conn.wlanAssociationAttributes.dot11BssType;
                    WlanFreeMemory(data);

                    let mut band_from_freq = 0u8;
                    let mut bss_ptr: *mut WLAN_BSS_LIST = std::ptr::null_mut();
                    if WlanGetNetworkBssList(
                        client,
                        &info.InterfaceGuid,
                        Some(&ssid_copy),
                        bss_type,
                        conn.wlanSecurityAttributes.bSecurityEnabled.as_bool(),
                        None,
                        &mut bss_ptr,
                    ) == 0
                        && !bss_ptr.is_null()
                    {
                        let n = (*bss_ptr).dwNumberOfItems as usize;
                        let entries =
                            std::slice::from_raw_parts((*bss_ptr).wlanBssEntries.as_ptr(), n);
                        if let Some(entry) = entries.iter().find(|e| e.dot11Bssid == bssid) {
                            band_from_freq = match entry.ulChCenterFrequency {
                                2_400_000..=2_500_000 => 2,
                                5_000_000..=5_900_000 => 5,
                                5_925_000..=7_125_000 => 6,
                                _ => 0,
                            };
                        }
                        WlanFreeMemory(bss_ptr.cast());
                    }

                    let mut rssi_sz = 0u32;
                    let mut rssi_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                    if WlanQueryInterface(
                        client,
                        &info.InterfaceGuid,
                        wlan_intf_opcode_rssi,
                        None,
                        &mut rssi_sz,
                        &mut rssi_ptr,
                        None,
                    ) == 0
                        && !rssi_ptr.is_null()
                    {
                        if rssi_sz as usize >= std::mem::size_of::<i32>() {
                            let exact = *(rssi_ptr as *const i32);
                            if (-120..=-5).contains(&exact) {
                                rssi_dbm = exact;
                            }
                        }
                        WlanFreeMemory(rssi_ptr);
                    }

                    let mut ch_sz = 0u32;
                    let mut ch_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                    let mut channel = 0u16;
                    let mut band_ghz = band_from_freq;
                    if WlanQueryInterface(
                        client,
                        &info.InterfaceGuid,
                        wlan_intf_opcode_channel_number,
                        None,
                        &mut ch_sz,
                        &mut ch_ptr,
                        None,
                    ) == 0
                        && !ch_ptr.is_null()
                    {
                        if ch_sz as usize >= std::mem::size_of::<u32>() {
                            let ch = *(ch_ptr as *const u32);
                            channel = ch.min(u16::MAX as u32) as u16;
                            if band_ghz == 0 {
                                band_ghz = match ch {
                                    1..=14 => 2,
                                    32..=177 => 5,
                                    178.. => 6,
                                    0 => 0,
                                    _ => 5,
                                };
                            }
                        }
                        WlanFreeMemory(ch_ptr);
                    }

                    out = Some(WifiDetails {
                        ssid,
                        rssi_dbm,
                        rx_mbps,
                        tx_mbps,
                        channel,
                        band_ghz,
                        phy,
                    });
                    break;
                }
            }
            WlanFreeMemory(if_list as *mut _);
        }
        let _ = WlanCloseHandle(client, None);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_requires_adjacent_replies() {
        assert_eq!(reply_jitter(&[1.0, f32::NAN, 9.0]), None);
        assert_eq!(reply_jitter(&[5.0, 5.0, f32::NAN, 12.0, 16.0]), Some(2.0));
    }

    #[test]
    fn resolves_ipv4_and_ipv6_literals() {
        assert_eq!(
            resolve_host("127.0.0.1"),
            Some(IpAddr::V4(Ipv4Addr::LOCALHOST))
        );
        assert_eq!(resolve_host("::1"), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }

    #[test]
    fn record_ping_attempt_skips_unsent_and_warmup_loss_spikes() {
        let mut q = VecDeque::new();
        // Unsent DNS-pending ticks must never inflate packet loss.
        for _ in 0..5 {
            let (_, loss) = record_ping_attempt(&mut q, None, false);
            assert_eq!(loss, 0.0);
        }
        assert!(q.is_empty());

        // Single timeout in <4 probes keeps loss at 0.0 until a 4-sample window exists.
        assert_eq!(record_ping_attempt(&mut q, None, true).1, 0.0);
        assert_eq!(record_ping_attempt(&mut q, Some(18.0), true).1, 0.0);
        assert_eq!(record_ping_attempt(&mut q, Some(20.0), true).1, 0.0);
        let (jitter, loss) = record_ping_attempt(&mut q, Some(21.0), true);
        assert!((loss - 25.0).abs() < 0.01);
        assert!(jitter.is_finite());
    }
}
