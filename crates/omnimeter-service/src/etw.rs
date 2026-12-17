//! Decoupled ETW session (`OmniMeter-KernelTelemetry`, reader-serialized publisher table) covering
//! Kernel-Network, Kernel-Process, and DXGI Present timing events.
//! Note: Per-process I/O counters are read from Windows Process I/O counters in `omnimeter.exe`.

use super::counters::RawEvent;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc::SyncSender, Mutex, OnceLock};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::QueryPerformanceFrequency;

pub const NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
pub const PROCESS: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
pub const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const SESSION: PCWSTR = w!("OmniMeter-KernelTelemetry");
const SESSION_NAME: &str = "OmniMeter-KernelTelemetry";
const NETWORK_KEYWORDS: u64 = 0x10 | 0x20;
const PROCESS_KEYWORDS: u64 = 0x10;
const DXGI_EVENTS_KEYWORD: u64 = 0x2;

#[derive(Clone, Copy, Debug)]
struct NetLayout {
    received: bool,
    pid: usize,
    size: usize,
    local: (usize, usize),
    remote: (usize, usize),
}

type NetLayoutMap = HashMap<(u16, u8, u8, u8), Option<NetLayout>>;
type DxgiLayoutMap = HashMap<(u16, u8, u8, u8), Option<usize>>;

thread_local! {
    static NET_LAYOUTS: RefCell<NetLayoutMap> = RefCell::new(HashMap::new());
    static DXGI_LAYOUTS: RefCell<DxgiLayoutMap> = RefCell::new(HashMap::new());
}

fn qpc_freq_hz() -> i64 {
    static FREQ: OnceLock<i64> = OnceLock::new();
    *FREQ.get_or_init(|| {
        let mut f = 0i64;
        if unsafe { QueryPerformanceFrequency(&mut f) }.is_ok() && f > 0 {
            f
        } else {
            10_000_000
        }
    })
}

fn qpc_to_us(ticks: i64) -> i64 {
    let freq = qpc_freq_hz() as i128;
    ((ticks as i128 * 1_000_000) / freq) as i64
}

pub struct Shared {
    tx: SyncSender<RawEvent>,
    pub last_error: Mutex<String>,
    pub active: std::sync::atomic::AtomicBool,
    pub counted: AtomicU32,
    pub dropped: AtomicU64,
    pub latest_lost: AtomicU64,
}

impl Shared {
    pub fn new(tx: SyncSender<RawEvent>) -> Self {
        Self {
            tx,
            last_error: Mutex::new(String::new()),
            active: std::sync::atomic::AtomicBool::new(false),
            counted: AtomicU32::new(0),
            dropped: AtomicU64::new(0),
            latest_lost: AtomicU64::new(0),
        }
    }

    pub fn set_error(&self, msg: &str) {
        if let Ok(mut g) = self.last_error.lock() {
            g.clear();
            g.push_str(msg);
        }
    }

    pub fn error(&self) -> String {
        self.last_error
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn send(&self, ev: RawEvent) {
        if self.tx.try_send(ev).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn properties() -> Vec<u64> {
    let size = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + 2 * 1024;
    let mut buf = vec![0u64; size.div_ceil(8)];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = size as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).BufferSize = 128; // 128 KB kernel buffers to avoid drops under multi-gigabit load
        (*p).MinimumBuffers = 8;
        (*p).MaximumBuffers = 128;
        (*p).FlushTimer = 1;
        (*p).LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        (*p).LogFileNameOffset = (std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + 1024) as u32;
    }
    buf
}

pub struct Session {
    handle: CONTROLTRACE_HANDLE,
    props: Vec<u64>,
}

fn check(e: WIN32_ERROR, what: &str) -> Result<(), (u32, String)> {
    if e.0 == 0 {
        Ok(())
    } else {
        Err((
            e.0,
            format!(
                "{what} failed: {}",
                windows::core::Error::from(e.to_hresult()).message()
            ),
        ))
    }
}

fn stop_by_name() {
    let mut props = properties();
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            SESSION,
            props.as_mut_ptr() as *mut _,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

impl Session {
    pub fn start() -> Result<Self, (u32, String)> {
        let mut props = properties();
        let mut handle = CONTROLTRACE_HANDLE::default();
        unsafe {
            let mut r = StartTraceW(&mut handle, SESSION, props.as_mut_ptr() as *mut _);
            if r == ERROR_ALREADY_EXISTS {
                stop_by_name();
                props = properties();
                r = StartTraceW(&mut handle, SESSION, props.as_mut_ptr() as *mut _);
            }
            check(r, "Starting trace")?;
            let s = Self { handle, props };
            let level = TRACE_LEVEL_INFORMATION as u8;
            let enable = EVENT_CONTROL_CODE_ENABLE_PROVIDER.0;
            check(
                EnableTraceEx2(
                    s.handle,
                    &NETWORK,
                    enable,
                    level,
                    NETWORK_KEYWORDS,
                    0,
                    0,
                    None,
                ),
                "Enabling network events",
            )?;
            check(
                EnableTraceEx2(
                    s.handle,
                    &PROCESS,
                    enable,
                    level,
                    PROCESS_KEYWORDS,
                    0,
                    0,
                    None,
                ),
                "Enabling process events",
            )?;
            let _ = EnableTraceEx2(
                s.handle,
                &DXGI,
                enable,
                level,
                DXGI_EVENTS_KEYWORD,
                0,
                0,
                None,
            );
            Ok(s)
        }
    }

    pub fn request_rundown(&self) {
        unsafe {
            let _ = EnableTraceEx2(
                self.handle,
                &PROCESS,
                EVENT_CONTROL_CODE_CAPTURE_STATE.0,
                TRACE_LEVEL_INFORMATION as u8,
                PROCESS_KEYWORDS,
                0,
                0,
                None,
            );
        }
    }

    pub fn events_lost(&mut self) -> u64 {
        unsafe {
            let p = self.props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
            if ControlTraceW(self.handle, PCWSTR::null(), p, EVENT_TRACE_CONTROL_QUERY).0 == 0 {
                (*p).EventsLost as u64
            } else {
                0
            }
        }
    }

    pub fn stop(&mut self) {
        unsafe {
            let mut props = properties();
            let _ = ControlTraceW(
                self.handle,
                PCWSTR::null(),
                props.as_mut_ptr() as *mut _,
                EVENT_TRACE_CONTROL_STOP,
            );
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn consume(shared: &'static Shared) -> Result<(), String> {
    let mut name: Vec<u16> = SESSION_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut log = EVENT_TRACE_LOGFILEW {
        LoggerName: PWSTR(name.as_mut_ptr()),
        ..Default::default()
    };
    log.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    log.Context = shared as *const Shared as *mut _;
    unsafe {
        let h = OpenTraceW(&mut log);
        if h.Value == u64::MAX {
            return Err(format!(
                "OpenTraceW failed: {}",
                windows::core::Error::from_win32().message()
            ));
        }
        shared.active.store(true, Ordering::Release);
        let r = ProcessTrace(&[h], None, None);
        shared.active.store(false, Ordering::Release);
        let _ = CloseTrace(h);
        if r.0 != 0 {
            return Err(format!("ProcessTrace failed: {}", r.0));
        }
    }
    Ok(())
}

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let rec = &*rec;
    let Some(shared) = (rec.UserContext as *const Shared).as_ref() else {
        return;
    };
    let provider = rec.EventHeader.ProviderId;
    if provider == NETWORK {
        network_event(shared, rec);
    } else if provider == PROCESS {
        process_event(shared, rec);
    } else if provider == DXGI && rec.EventHeader.EventDescriptor.Id == 42 {
        let pid = rec.EventHeader.ProcessId;
        if pid > 4 {
            let swapchain = dxgi_swapchain(rec);
            shared.send(RawEvent::Present {
                pid,
                swapchain,
                timestamp_us: qpc_to_us(rec.EventHeader.TimeStamp),
            });
        }
    }
}

unsafe fn dxgi_swapchain(rec: &EVENT_RECORD) -> u64 {
    let d = &rec.EventHeader.EventDescriptor;
    let pointer = if rec.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_64_BIT_HEADER != 0 {
        8u8
    } else {
        4u8
    };
    let offset = DXGI_LAYOUTS.with(|cell| {
        let mut layouts = cell.borrow_mut();
        *layouts
            .entry((d.Id, d.Version, d.Opcode, pointer))
            .or_insert_with(|| dxgi_swapchain_layout(rec, pointer as usize))
    });
    let Some(off) = offset else {
        return 0;
    };
    let data = payload(rec);
    if pointer == 8 {
        data.get(off..off + 8)
            .map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()))
    } else {
        read_u32(data, off).map_or(0, u64::from)
    }
}

unsafe fn dxgi_swapchain_layout(rec: &EVENT_RECORD, ptr_len: usize) -> Option<usize> {
    let info = event_info(rec)?;
    let byte_len = info.len() * std::mem::size_of::<u64>();
    if byte_len < std::mem::size_of::<TRACE_EVENT_INFO>() {
        return None;
    }
    let base = info.as_ptr() as *const u8;
    let ti = &*(base as *const TRACE_EVENT_INFO);
    let array_off = ti.EventPropertyInfoArray.as_ptr() as usize - base as usize;
    let max_props = byte_len.saturating_sub(array_off) / std::mem::size_of::<EVENT_PROPERTY_INFO>();
    let prop_count = (ti.TopLevelPropertyCount as usize).min(max_props);
    let props = std::slice::from_raw_parts(ti.EventPropertyInfoArray.as_ptr(), prop_count);
    let mut at = 0usize;
    for p in props {
        if p.Flags.0 & (PropertyStruct.0 | PropertyParamLength.0 | PropertyParamCount.0) != 0 {
            break;
        }
        let in_type = p.Anonymous1.nonStructType.InType as i32;
        let len = match _TDH_IN_TYPE(in_type) {
            TDH_INTYPE_INT8 | TDH_INTYPE_UINT8 => 1,
            TDH_INTYPE_INT16 | TDH_INTYPE_UINT16 => 2,
            TDH_INTYPE_INT32 | TDH_INTYPE_UINT32 | TDH_INTYPE_HEXINT32 | TDH_INTYPE_BOOLEAN => 4,
            TDH_INTYPE_INT64 | TDH_INTYPE_UINT64 | TDH_INTYPE_HEXINT64 | TDH_INTYPE_FILETIME => 8,
            TDH_INTYPE_POINTER | TDH_INTYPE_SIZET => ptr_len,
            TDH_INTYPE_GUID => 16,
            TDH_INTYPE_BINARY => p.Anonymous3.length as usize,
            _ => break,
        };
        let name = wide_at(base, byte_len, p.NameOffset);
        if name.eq_ignore_ascii_case("pIDXGISwapChain") || name.eq_ignore_ascii_case("SwapChain") {
            return Some(at);
        }
        let count = if p.Flags.0 & PropertyParamFixedCount.0 != 0 {
            p.Anonymous2.count.max(1) as usize
        } else {
            1
        };
        at += len * count;
    }
    None
}

unsafe fn payload(rec: &EVENT_RECORD) -> &[u8] {
    if rec.UserData.is_null() {
        &[]
    } else {
        std::slice::from_raw_parts(rec.UserData as *const u8, rec.UserDataLength as usize)
    }
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

unsafe fn network_event(shared: &Shared, rec: &EVENT_RECORD) {
    let d = &rec.EventHeader.EventDescriptor;
    let pointer = if rec.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_64_BIT_HEADER != 0 {
        8u8
    } else {
        4u8
    };
    let layout = NET_LAYOUTS.with(|cell| {
        let mut layouts = cell.borrow_mut();
        *layouts
            .entry((d.Id, d.Version, d.Opcode, pointer))
            .or_insert_with(|| network_layout(rec))
    });
    let Some(l) = layout else { return };
    let data = payload(rec);
    let (Some(pid), Some(size)) = (read_u32(data, l.pid), read_u32(data, l.size)) else {
        return;
    };
    let Some(local) = data.get(l.local.0..l.local.0 + l.local.1) else {
        return;
    };
    let Some(remote) = data.get(l.remote.0..l.remote.0 + l.remote.1) else {
        return;
    };
    let mut local_arr = [0u8; 16];
    let mut remote_arr = [0u8; 16];
    if local.len() > 16 || remote.len() > 16 {
        return;
    }
    local_arr[..local.len()].copy_from_slice(local);
    remote_arr[..remote.len()].copy_from_slice(remote);
    shared.send(RawEvent::Net {
        pid,
        bytes: size,
        received: l.received,
        local_len: local.len() as u8,
        local: local_arr,
        remote_len: remote.len() as u8,
        remote: remote_arr,
    });
    shared.counted.fetch_add(1, Ordering::Relaxed);
}

fn direction(opcode: u8) -> Option<bool> {
    match opcode {
        // TCPv4 Send (10), TCPv6 Send (26), UDPv4 Send (42), UDPv6 Send (58)
        10 | 26 | 42 | 58 => Some(false),
        // TCPv4 Recv (11), TCPv6 Recv (27), UDPv4 Recv (43), UDPv6 Recv (59)
        11 | 27 | 43 | 59 => Some(true),
        _ => None,
    }
}

unsafe fn network_layout(rec: &EVENT_RECORD) -> Option<NetLayout> {
    let info = event_info(rec)?;
    let byte_len = info.len() * std::mem::size_of::<u64>();
    if byte_len < std::mem::size_of::<TRACE_EVENT_INFO>() {
        return None;
    }
    let base = info.as_ptr() as *const u8;
    let ti = &*(base as *const TRACE_EVENT_INFO);
    let received = direction(rec.EventHeader.EventDescriptor.Opcode)?;
    let pointer = if rec.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_64_BIT_HEADER != 0 {
        8
    } else {
        4
    };
    let array_off = ti.EventPropertyInfoArray.as_ptr() as usize - base as usize;
    let max_props = byte_len.saturating_sub(array_off) / std::mem::size_of::<EVENT_PROPERTY_INFO>();
    let prop_count = (ti.TopLevelPropertyCount as usize).min(max_props);
    let props = std::slice::from_raw_parts(ti.EventPropertyInfoArray.as_ptr(), prop_count);
    let (mut pid, mut size, mut saddr, mut daddr) = (None, None, None, None);
    let mut at = 0usize;
    for p in props {
        if p.Flags.0 & (PropertyStruct.0 | PropertyParamLength.0 | PropertyParamCount.0) != 0 {
            break;
        }
        let in_type = p.Anonymous1.nonStructType.InType as i32;
        let len = match _TDH_IN_TYPE(in_type) {
            TDH_INTYPE_INT8 | TDH_INTYPE_UINT8 => 1,
            TDH_INTYPE_INT16 | TDH_INTYPE_UINT16 => 2,
            TDH_INTYPE_INT32 | TDH_INTYPE_UINT32 | TDH_INTYPE_HEXINT32 | TDH_INTYPE_BOOLEAN => 4,
            TDH_INTYPE_INT64 | TDH_INTYPE_UINT64 | TDH_INTYPE_HEXINT64 | TDH_INTYPE_FILETIME => 8,
            TDH_INTYPE_POINTER | TDH_INTYPE_SIZET => pointer,
            TDH_INTYPE_GUID => 16,
            TDH_INTYPE_BINARY => p.Anonymous3.length as usize,
            _ => break,
        };
        let count = if p.Flags.0 & PropertyParamFixedCount.0 != 0 {
            p.Anonymous2.count.max(1) as usize
        } else {
            1
        };
        match wide_at(base, byte_len, p.NameOffset).as_str() {
            "PID" => pid = Some(at),
            "size" => size = Some(at),
            "saddr" => saddr = Some((at, len)),
            "daddr" => daddr = Some((at, len)),
            _ => {}
        }
        at += len * count;
    }
    Some(NetLayout {
        received,
        pid: pid?,
        size: size?,
        local: saddr?,
        remote: daddr?,
    })
}

unsafe fn event_info(rec: &EVENT_RECORD) -> Option<Vec<u64>> {
    let mut size = 0u32;
    if TdhGetEventInformation(rec, None, None, &mut size) != ERROR_INSUFFICIENT_BUFFER.0 {
        return None;
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    (TdhGetEventInformation(
        rec,
        None,
        Some(buf.as_mut_ptr() as *mut TRACE_EVENT_INFO),
        &mut size,
    ) == 0)
        .then_some(buf)
}

unsafe fn wide_at(base: *const u8, byte_len: usize, offset: u32) -> String {
    let off = offset as usize;
    if off == 0 || off + 2 > byte_len {
        return String::new();
    }
    let max_u16 = (byte_len - off) / 2;
    let p = base.add(off) as *const u16;
    let mut n = 0;
    let limit = max_u16.min(512);
    while n < limit && *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

unsafe fn property(rec: &EVENT_RECORD, name: PCWSTR) -> Option<Vec<u8>> {
    let desc = [PROPERTY_DATA_DESCRIPTOR {
        PropertyName: name.0 as u64,
        ArrayIndex: u32::MAX,
        Reserved: 0,
    }];
    let mut size = 0u32;
    if TdhGetPropertySize(rec, None, &desc, &mut size) != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    (TdhGetProperty(rec, None, &desc, &mut buf) == 0).then_some(buf)
}

unsafe fn property_u32(rec: &EVENT_RECORD, name: PCWSTR) -> Option<u32> {
    property(rec, name).and_then(|b| {
        b.get(..4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    })
}

unsafe fn property_u64(rec: &EVENT_RECORD, name: PCWSTR) -> Option<u64> {
    property(rec, name).and_then(|b| {
        b.get(..8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    })
}

unsafe fn property_text(rec: &EVENT_RECORD, name: PCWSTR) -> Option<String> {
    let b = property(rec, name)?;
    let w: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&w))
}

unsafe fn process_event(shared: &Shared, rec: &EVENT_RECORD) {
    let d = &rec.EventHeader.EventDescriptor;
    let Some(pid) = property_u32(rec, w!("ProcessID")) else {
        return;
    };
    let created = property_u64(rec, w!("CreateTime")).unwrap_or(0);
    if d.Opcode == 2 {
        shared.send(RawEvent::ProcEnd { pid, created });
        return;
    }
    let Some(image) = property_text(rec, w!("ImageName")) else {
        return;
    };
    let session = property_u32(rec, w!("SessionID")).unwrap_or(u32::MAX);
    shared.send(RawEvent::ProcSeen {
        pid,
        created,
        session,
        image,
    });
}
