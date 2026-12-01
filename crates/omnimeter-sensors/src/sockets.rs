//! Active IPv4/IPv6 TCP & UDP socket inspector via `GetExtendedTcpTable` / `GetExtendedUdpTable`.

use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Clone, Debug)]
pub struct TcpSocketRow {
    pub pid: u32,
    pub proto: &'static str,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: &'static str,
}

fn tcp_state_name(s: u32) -> &'static str {
    match s {
        1 => "CLOSED",
        2 => "LISTEN",
        3 => "SYN_SENT",
        4 => "SYN_RCVD",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "UNKNOWN",
    }
}

pub fn list_tcp_v4() -> Vec<TcpSocketRow> {
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize];
        let ret = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            continue;
        }
        if ret != NO_ERROR.0 {
            return Vec::new();
        }
        let table = unsafe { &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID) };
        let count = table.dwNumEntries as usize;
        let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count) };
        return rows
            .iter()
            .map(|r: &MIB_TCPROW_OWNER_PID| {
                let la = Ipv4Addr::from(u32::from_be(r.dwLocalAddr));
                let ra = Ipv4Addr::from(u32::from_be(r.dwRemoteAddr));
                let lp = u16::from_be(r.dwLocalPort as u16);
                let rp = u16::from_be(r.dwRemotePort as u16);
                TcpSocketRow {
                    pid: r.dwOwningPid,
                    proto: "TCPv4",
                    local_addr: la.to_string(),
                    local_port: lp,
                    remote_addr: ra.to_string(),
                    remote_port: rp,
                    state: tcp_state_name(r.dwState),
                }
            })
            .collect();
    }
    Vec::new()
}

pub fn list_tcp_v6() -> Vec<TcpSocketRow> {
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize];
        let ret = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                false,
                AF_INET6.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            continue;
        }
        if ret != NO_ERROR.0 {
            return Vec::new();
        }
        let table = unsafe { &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID) };
        let count = table.dwNumEntries as usize;
        let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count) };
        return rows
            .iter()
            .map(|r: &MIB_TCP6ROW_OWNER_PID| TcpSocketRow {
                pid: r.dwOwningPid,
                proto: "TCPv6",
                local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                local_port: u16::from_be(r.dwLocalPort as u16),
                remote_addr: Ipv6Addr::from(r.ucRemoteAddr).to_string(),
                remote_port: u16::from_be(r.dwRemotePort as u16),
                state: tcp_state_name(r.dwState),
            })
            .collect();
    }
    Vec::new()
}

pub fn list_udp_v4() -> Vec<TcpSocketRow> {
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize];
        let ret = unsafe {
            GetExtendedUdpTable(
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                false,
                AF_INET.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            )
        };
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            continue;
        }
        if ret != NO_ERROR.0 {
            return Vec::new();
        }
        let table = unsafe { &*(buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID) };
        let count = table.dwNumEntries as usize;
        let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count) };
        return rows
            .iter()
            .map(|r: &MIB_UDPROW_OWNER_PID| TcpSocketRow {
                pid: r.dwOwningPid,
                proto: "UDPv4",
                local_addr: Ipv4Addr::from(u32::from_be(r.dwLocalAddr)).to_string(),
                local_port: u16::from_be(r.dwLocalPort as u16),
                remote_addr: "*".into(),
                remote_port: 0,
                state: "UDP",
            })
            .collect();
    }
    Vec::new()
}

pub fn list_all_sockets() -> Vec<TcpSocketRow> {
    let mut all = list_tcp_v4();
    all.extend(list_tcp_v6());
    all.extend(list_udp_v4());
    all
}
