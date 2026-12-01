//! Background ICMP ping/jitter/loss probe and Wi-Fi link/RSSI diagnostics.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    Icmp6CreateFile, Icmp6ParseReplies, Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile,
    IcmpSendEcho, ICMPV6_ECHO_REPLY_LH, ICMP_ECHO_REPLY,
};
use windows::Win32::NetworkManagement::WiFi::{
    WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    wlan_intf_opcode_current_connection, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Networking::WinSock::{
    AF_INET6, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN6, SOCKADDR_IN6_0,
};

#[derive(Clone, Debug, Default)]
pub struct ProbeStatus {
    pub target: String,
    pub attempt: u64,
    pub timestamp_ms: i64,
    pub completed: Option<std::time::Instant>,
    pub replied: bool,
    pub rtt_ms: f32,
    pub jitter_ms: f32,
    pub loss_pct: f32,
    pub wifi_ssid: String,
    pub wifi_rssi_dbm: i32,
    pub wifi_link_mbps: u32,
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

pub fn spawn_probe(target: Arc<Mutex<String>>) -> Arc<Mutex<ProbeStatus>> {
    let status = Arc::new(Mutex::new(ProbeStatus::default()));
    let out = status.clone();
    let _ = std::thread::Builder::new()
        .name("omnimeter-net-probe".into())
        .spawn(move || {
            let mut rtts: VecDeque<f32> = VecDeque::with_capacity(20);
            let mut tick = 0u64;
            let mut last_target = String::new();
            let mut cached_ip: Option<IpAddr> = None;
            let mut resolved_at: Option<Instant> = None;
            let mut consecutive_miss = 0u32;
            loop {
                tick += 1;
                let host = target.lock().map(|s| s.trim().to_owned()).unwrap_or_default();
                if host != last_target {
                    rtts.clear();
                    last_target.clone_from(&host);
                    cached_ip = None;
                    resolved_at = None;
                    consecutive_miss = 0;
                }
                let stale_dns = resolved_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(120));
                if cached_ip.is_none() || stale_dns || consecutive_miss >= 3 {
                    if let Some(ip) = resolve_host(&host) {
                        cached_ip = Some(ip);
                        resolved_at = Some(Instant::now());
                    } else if consecutive_miss >= 3 {
                        cached_ip = None;
                    }
                }
                let ping = cached_ip.and_then(|addr| icmp_ping_ip(addr, 900));
                if ping.is_some() {
                    consecutive_miss = 0;
                } else {
                    consecutive_miss = consecutive_miss.saturating_add(1);
                }
                rtts.push_back(ping.unwrap_or(f32::NAN));
                if rtts.len() > 20 { rtts.pop_front(); }
                let jitter = reply_jitter(rtts.make_contiguous()).unwrap_or(f32::NAN);
                let losses = rtts.iter().filter(|rtt| !rtt.is_finite()).count();
                let loss_pct = losses as f32 * 100.0 / rtts.len() as f32;
                let wifi = if tick % 3 == 1 { query_wifi() } else { None };
                if let Ok(mut st) = out.lock() {
                    st.replied = ping.is_some();
                    st.rtt_ms = ping.unwrap_or(0.0);
                    st.target = host;
                    st.attempt = tick;
                    st.timestamp_ms = chrono::Utc::now().timestamp_millis();
                    st.completed = Some(std::time::Instant::now());
                    st.jitter_ms = jitter;
                    st.loss_pct = loss_pct;
                    if tick % 3 == 1 {
                        let (ssid, rssi, mbps) = wifi.unwrap_or_default();
                        st.wifi_ssid = ssid;
                        st.wifi_rssi_dbm = rssi;
                        st.wifi_link_mbps = mbps;
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    status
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
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMPV6_ECHO_REPLY_LH>() + data.len() + 32];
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
            let parsed = Icmp6ParseReplies(reply_buf.as_mut_ptr() as *mut _, reply_buf.len() as u32);
            if parsed > 0 {
                let reply = &*(reply_buf.as_ptr() as *const ICMPV6_ECHO_REPLY_LH);
                (reply.Status == 0).then_some(reply.RoundTripTime as f32)
            } else {
                None
            }
        } else {
            None
        };
        let _ = IcmpCloseHandle(h);
        ok
    }
}

pub fn query_wifi() -> Option<(String, i32, u32)> {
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
                    let rssi = (quality / 2) - 100;
                    let mbps = conn.wlanAssociationAttributes.ulRxRate / 1000;
                    WlanFreeMemory(data);
                    out = Some((ssid, rssi, mbps));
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
        assert_eq!(resolve_host("127.0.0.1"), Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert_eq!(resolve_host("::1"), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }
}
