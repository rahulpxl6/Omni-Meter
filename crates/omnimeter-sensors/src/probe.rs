//! Background ICMP ping/jitter/loss probe and Wi-Fi link/RSSI diagnostics.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY,
};
use windows::Win32::NetworkManagement::WiFi::{
    WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    wlan_intf_opcode_current_connection, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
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

#[cfg(test)]
#[test]
fn jitter_requires_adjacent_replies() {
    assert_eq!(reply_jitter(&[1.0, f32::NAN, 9.0]), None);
    assert_eq!(reply_jitter(&[5.0, 5.0, f32::NAN, 12.0, 16.0]), Some(2.0));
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
            loop {
                tick += 1;
                let host = target.lock().map(|s| s.trim().to_owned()).unwrap_or_default();
                if host != last_target {
                    rtts.clear();

                    last_target.clone_from(&host);
                }
                let ip = (host.as_str(), 0).to_socket_addrs().ok().and_then(|mut addresses| {
                    addresses.find_map(|a| match a.ip() { IpAddr::V4(v4) => Some(v4), _ => None })
                });
                let ping = ip.and_then(|addr| icmp_ping(addr, 900));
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
