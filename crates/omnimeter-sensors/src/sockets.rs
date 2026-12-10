//! Active IPv4/IPv6 TCP & UDP socket inspector via `GetExtendedTcpTable` / `GetExtendedUdpTable`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID,
    MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{
    GetNameInfoW, WSACleanup, WSAStartup, AF_INET, AF_INET6, IN6_ADDR, IN6_ADDR_0, IN_ADDR,
    IN_ADDR_0, NI_NAMEREQD, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_IN6_0, WSADATA,
    socklen_t,
};

#[derive(Clone, Debug, PartialEq, Eq)]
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
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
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
        let byte_len = buf.len() * 8;
        let max_rows = byte_len
            .saturating_sub(std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table))
            / std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        let count = (table.dwNumEntries as usize).min(max_rows);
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
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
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
        let byte_len = buf.len() * 8;
        let max_rows = byte_len
            .saturating_sub(std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table))
            / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
        let count = (table.dwNumEntries as usize).min(max_rows);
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
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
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
        let byte_len = buf.len() * 8;
        let max_rows = byte_len
            .saturating_sub(std::mem::offset_of!(MIB_UDPTABLE_OWNER_PID, table))
            / std::mem::size_of::<MIB_UDPROW_OWNER_PID>();
        let count = (table.dwNumEntries as usize).min(max_rows);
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

pub fn list_udp_v6() -> Vec<TcpSocketRow> {
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
        let ret = unsafe {
            GetExtendedUdpTable(
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                false,
                AF_INET6.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            )
        };
        if ret == ERROR_INSUFFICIENT_BUFFER.0 {
            continue;
        }
        if ret != NO_ERROR.0 {
            break;
        }
        let table = unsafe { &*(buf.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID) };
        let count = table.dwNumEntries as usize;
        let max_rows = (buf.len() * 8)
            .saturating_sub(std::mem::offset_of!(MIB_UDP6TABLE_OWNER_PID, table))
            / std::mem::size_of::<MIB_UDP6ROW_OWNER_PID>();
        let count = count.min(max_rows);
        let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count) };
        return rows
            .iter()
            .map(|r: &MIB_UDP6ROW_OWNER_PID| TcpSocketRow {
                pid: r.dwOwningPid,
                proto: "UDPv6",
                local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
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
    all.extend(list_udp_v6());
    all
}

pub fn dns_lookup_timed(host: &str) -> Result<(Vec<String>, f32), String> {
    use std::net::ToSocketAddrs;
    let host = host.trim();
    if host.is_empty() {
        return Err("Empty host".into());
    }
    let started = std::time::Instant::now();
    let addrs = (host, 0)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed: {e}"))?;
    let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
    let mut ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();
    ips.sort();
    ips.dedup();
    Ok((ips, elapsed_ms))
}

/// Resolves a numeric IPv4/IPv6 string to its PTR hostname using WinSock `GetNameInfoW`.
pub fn reverse_dns(ip: &str) -> Option<String> {
    let parsed: IpAddr = ip.parse().ok()?;
    if parsed.is_unspecified() {
        return None;
    }
    if parsed.is_loopback() {
        return Some("localhost".into());
    }
    unsafe {
        let mut wsa = WSADATA::default();
        if WSAStartup(0x0202, &mut wsa) != 0 {
            return None;
        }
        let mut host = [0u16; 256];
        let rc = match parsed {
            IpAddr::V4(v4) => {
                let mut sa = SOCKADDR_IN {
                    sin_family: AF_INET,
                    sin_port: 0,
                    sin_addr: IN_ADDR {
                        S_un: IN_ADDR_0 {
                            S_addr: u32::from_ne_bytes(v4.octets()),
                        },
                    },
                    sin_zero: [0; 8],
                };
                GetNameInfoW(
                    &mut sa as *mut SOCKADDR_IN as *const SOCKADDR,
                    socklen_t(std::mem::size_of::<SOCKADDR_IN>() as i32),
                    Some(&mut host),
                    None,
                    NI_NAMEREQD as i32,
                )
            }
            IpAddr::V6(v6) => {
                let mut sa6 = SOCKADDR_IN6 {
                    sin6_family: AF_INET6,
                    sin6_port: 0,
                    sin6_flowinfo: 0,
                    sin6_addr: IN6_ADDR {
                        u: IN6_ADDR_0 {
                            Byte: v6.octets(),
                        },
                    },
                    Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
                };
                GetNameInfoW(
                    &mut sa6 as *mut SOCKADDR_IN6 as *const SOCKADDR,
                    socklen_t(std::mem::size_of::<SOCKADDR_IN6>() as i32),
                    Some(&mut host),
                    None,
                    NI_NAMEREQD as i32,
                )
            }
        };
        let end = host.iter().position(|&c| c == 0).unwrap_or(host.len());
        let name = String::from_utf16_lossy(&host[..end]).trim().to_string();
        let _ = WSACleanup();
        if rc != 0 {
            return None;
        }
        (!name.is_empty()).then_some(name)
    }
}

#[cfg(test)]
#[test]
fn reverse_dns_handles_unspecified_and_loopback() {
    assert_eq!(reverse_dns("0.0.0.0"), None);
    assert_eq!(reverse_dns("::"), None);
    assert_eq!(reverse_dns("127.0.0.1").as_deref(), Some("localhost"));
    assert_eq!(reverse_dns("::1").as_deref(), Some("localhost"));
}
