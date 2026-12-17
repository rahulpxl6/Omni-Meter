//! Per-app & kernel ETW telemetry table shared by `omnimeter-service.exe`
//! (`Global\OmniMeter.Service.v5.S<session>`). Expands capacity to 4,096 flow entries
//! so busy dev/container/browser workloads never truncate silently.

use crate::{get_wide, set_wide};
use std::sync::atomic::{fence, AtomicU32, Ordering};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP, FILE_MAP_READ,
    MEMORY_MAPPED_VIEW_ADDRESS,
};

pub const SERVICE_MAPPING: PCWSTR = w!("Global\\OmniMeter.Service.v5");
pub const SERVICE_MAGIC: u32 = 0x4F4D_5331; // "OMS1"
pub const SERVICE_VERSION: u32 = 5;

/// Per-session read-isolated shared memory mapping name.
pub fn session_mapping_name(session_id: u32) -> HSTRING {
    HSTRING::from(format!(
        "Global\\OmniMeter.Service.v5.S{}{}",
        session_id,
        crate::instance_suffix()
    ))
}

/// Writer-only mutex protecting service publication without blocking unprivileged readers.
pub fn service_writer_lock_name() -> String {
    format!(
        "Global\\OmniMeter.Service.v5{}.writer.lock",
        crate::instance_suffix()
    )
}
pub const SERVICE_NAME: PCWSTR = w!("OmniMeterTelemetry");
pub const SERVICE_NAME_STR: &str = "OmniMeterTelemetry";
pub const SERVICE_EXE: &str = "omnimeter-service.exe";
pub const SERVICE_CAPACITY: usize = 4096;
pub const ADAPTER_CAPACITY: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ByteCounters {
    pub rx: u64,
    pub tx: u64,
}

impl ByteCounters {
    pub fn record(&mut self, bytes: u32, received: bool) {
        if received {
            self.rx += u64::from(bytes);
        } else {
            self.tx += u64::from(bytes);
        }
    }

    pub fn since(self, prev: Self) -> Self {
        Self {
            rx: self.rx.saturating_sub(prev.rx),
            tx: self.tx.saturating_sub(prev.tx),
        }
    }
}

#[repr(C)]
pub struct ServiceHeader {
    pub magic: u32,
    pub version: u32,
    pub seq: AtomicU32,
    pub flow_count: u32,
    pub adapter_count: u32,
    pub _pad: u32,
    pub generation: u64,
    pub updated_ms: i64,
    pub monotonic_ms: u64,
    pub events_lost: u64,
    pub error: u32,
    pub counted: u32,
    pub truncated_flows: u32,
    pub truncated_adapters: u32,
    pub error_text: [u16; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FlowEntry {
    pub pid: u32,
    pub session: u32,
    pub created: u64,
    pub luid: u64,
    pub total: ByteCounters,
    pub internet: ByteCounters,
    pub disk_read: u64,
    pub disk_write: u64,
    pub present_count: u32,
    pub present_last_us: u32,
    pub present_p99_us: u32,
    pub present_p999_us: u32,
    pub present_stutters: u32,
    pub _pad_present: u32,
    pub image: [u16; 260],
}

impl Default for FlowEntry {
    fn default() -> Self {
        Self {
            pid: 0,
            session: u32::MAX,
            created: 0,
            luid: 0,
            total: ByteCounters::default(),
            internet: ByteCounters::default(),
            disk_read: 0,
            disk_write: 0,
            present_count: 0,
            present_last_us: 0,
            present_p99_us: 0,
            present_p999_us: 0,
            present_stutters: 0,
            _pad_present: 0,
            image: [0; 260],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AdapterCounters {
    pub luid: u64,
    pub internet: ByteCounters,
}

#[repr(C)]
pub struct ServiceTable {
    pub header: ServiceHeader,
    pub flows: [FlowEntry; SERVICE_CAPACITY],
    pub adapters: [AdapterCounters; ADAPTER_CAPACITY],
}

#[derive(Clone, Default)]
pub struct ServiceSnapshot {
    pub version: u32,
    pub generation: u64,
    pub updated_ms: i64,
    pub monotonic_ms: u64,
    pub events_lost: u64,
    pub error: u32,
    pub counted: u32,
    pub truncated_flows: u32,
    pub truncated_adapters: u32,
    pub error_text: String,
    pub flows: Vec<FlowEntry>,
    pub adapters: Vec<AdapterCounters>,
}

impl ServiceSnapshot {
    pub fn is_fresh(&self) -> bool {
        self.monotonic_ms > 0 && crate::monotonic_ms().saturating_sub(self.monotonic_ms) < 5000
    }
}

pub struct ServiceMapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl ServiceMapping {
    /// # Safety
    /// Caller must own `handle` with valid mapping bounds `size`.
    pub unsafe fn map(handle: HANDLE, access: FILE_MAP, size: usize) -> Option<Self> {
        let view = MapViewOfFile(handle, access, 0, 0, size);
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(Self { handle, view })
    }

    pub fn ptr<T>(&self) -> *mut T {
        self.view.Value.cast()
    }
}

impl Drop for ServiceMapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

pub struct ServiceReader {
    mapping: ServiceMapping,
}

unsafe impl Send for ServiceReader {}

impl ServiceReader {
    pub fn open() -> Option<Self> {
        let sid = crate::current_session_id()?;
        let name = session_mapping_name(sid);
        Self::open_named(PCWSTR(name.as_ptr()))
    }

    pub fn open_named(name: PCWSTR) -> Option<Self> {
        let size = std::mem::size_of::<ServiceTable>();
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
            let mapping = ServiceMapping::map(handle, FILE_MAP_READ, size)?;
            let header = mapping.ptr::<ServiceHeader>();
            let seq = &*std::ptr::addr_of!((*header).seq);
            for _ in 0..32 {
                let s1 = seq.load(Ordering::Acquire);
                if s1 & 1 != 0 {
                    std::thread::yield_now();
                    continue;
                }
                fence(Ordering::Acquire);
                let magic = std::ptr::read_volatile(std::ptr::addr_of!((*header).magic));
                let version = std::ptr::read_volatile(std::ptr::addr_of!((*header).version));
                fence(Ordering::Acquire);
                if seq.load(Ordering::Acquire) == s1 {
                    if magic == 0 && version == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        continue;
                    }
                    if magic != SERVICE_MAGIC || version != SERVICE_VERSION {
                        return None;
                    }
                    return Some(Self { mapping });
                }
            }
            None
        }
    }

    pub fn read(&self, out: &mut ServiceSnapshot) -> bool {
        std::thread_local! {
            static SCRATCH: std::cell::RefCell<ServiceSnapshot> =
                std::cell::RefCell::new(ServiceSnapshot::default());
        }
        SCRATCH.with(|cell| {
            let mut candidate = cell.borrow_mut();
            let table = self.mapping.ptr::<ServiceTable>();
            for _ in 0..32 {
                unsafe {
                    let h = &(*table).header;
                    let s1 = h.seq.load(Ordering::Acquire);
                    if s1 % 2 == 1 {
                        std::hint::spin_loop();
                        continue;
                    }
                    fence(Ordering::Acquire);
                    let magic = std::ptr::read_volatile(&h.magic);
                    let version = std::ptr::read_volatile(&h.version);
                    if magic != SERVICE_MAGIC || version != SERVICE_VERSION {
                        return false;
                    }
                    let fc =
                        (std::ptr::read_volatile(&h.flow_count) as usize).min(SERVICE_CAPACITY);
                    let ac =
                        (std::ptr::read_volatile(&h.adapter_count) as usize).min(ADAPTER_CAPACITY);
                    candidate.flows.clear();
                    for i in 0..fc {
                        candidate
                            .flows
                            .push(std::ptr::read_volatile(&(*table).flows[i]));
                    }
                    candidate.adapters.clear();
                    for i in 0..ac {
                        candidate
                            .adapters
                            .push(std::ptr::read_volatile(&(*table).adapters[i]));
                    }
                    candidate.version = version;
                    candidate.generation = std::ptr::read_volatile(&h.generation);
                    candidate.updated_ms = std::ptr::read_volatile(&h.updated_ms);
                    candidate.monotonic_ms = std::ptr::read_volatile(&h.monotonic_ms);
                    candidate.events_lost = std::ptr::read_volatile(&h.events_lost);
                    candidate.error = std::ptr::read_volatile(&h.error);
                    candidate.counted = std::ptr::read_volatile(&h.counted);
                    candidate.truncated_flows = std::ptr::read_volatile(&h.truncated_flows);
                    candidate.truncated_adapters = std::ptr::read_volatile(&h.truncated_adapters);
                    candidate.error_text = get_wide(&std::ptr::read_volatile(&h.error_text));
                    fence(Ordering::Acquire);
                    if h.seq.load(Ordering::Acquire) == s1 {
                        std::mem::swap(out, &mut *candidate);
                        return true;
                    }
                }
            }
            false
        })
    }
}

pub fn write_image(dst: &mut [u16; 260], s: &str) {
    set_wide(dst, s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, PAGE_READWRITE};

    #[test]
    fn service_table_round_trip() {
        let name = HSTRING::from(format!("Local\\OmniMeter.Svc.Test.{}", std::process::id()));
        let size = std::mem::size_of::<ServiceTable>();
        let mapping = unsafe {
            let h = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                &name,
            )
            .unwrap();
            ServiceMapping::map(h, FILE_MAP_ALL_ACCESS, size).unwrap()
        };
        unsafe {
            let t = &mut *mapping.ptr::<ServiceTable>();
            t.header.magic = SERVICE_MAGIC;
            t.header.version = SERVICE_VERSION;
            t.header.monotonic_ms = crate::monotonic_ms();
            t.header.flow_count = 1;
            t.header.adapter_count = 1;
            t.header.truncated_flows = 2;
            t.flows[0] = FlowEntry {
                pid: 888,
                luid: 42,
                total: ByteCounters { rx: 1000, tx: 250 },
                internet: ByteCounters { rx: 800, tx: 200 },
                disk_read: 4096,
                present_count: 60,
                present_last_us: 16_000,
                present_p99_us: 24_500,
                present_p999_us: 31_200,
                present_stutters: 2,
                ..Default::default()
            };
            write_image(&mut t.flows[0].image, r"\Device\HarddiskVolume3\app.exe");
            t.adapters[0] = AdapterCounters {
                luid: 42,
                internet: ByteCounters { rx: 800, tx: 200 },
            };
        }
        let reader = ServiceReader::open_named(PCWSTR(name.as_ptr())).unwrap();
        let mut snap = ServiceSnapshot::default();
        assert!(reader.read(&mut snap));
        assert!(snap.is_fresh());
        assert_eq!(snap.truncated_flows, 2);
        assert_eq!(snap.flows[0].pid, 888);
        assert_eq!(snap.flows[0].disk_read, 4096);
        assert_eq!(snap.flows[0].present_p99_us, 24_500);
        assert_eq!(snap.flows[0].present_p999_us, 31_200);
        assert_eq!(snap.flows[0].present_stutters, 2);
        assert_eq!(
            get_wide(&snap.flows[0].image),
            r"\Device\HarddiskVolume3\app.exe"
        );
    }

    #[test]
    fn seqlock_rejects_in_progress_write_without_acquiring_writer_mutex() {
        let lock = crate::locking::SharedLock::new_user_scoped(&format!(
            "Local\\OmniMeter.Svc.LockTest.{}",
            std::process::id()
        ))
        .unwrap();
        let _guard = lock.acquire().unwrap();
        let name = HSTRING::from(format!("Local\\OmniMeter.Svc.Seq.{}", std::process::id()));
        let size = std::mem::size_of::<ServiceTable>();
        let mapping = unsafe {
            let h = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                &name,
            )
            .unwrap();
            ServiceMapping::map(h, FILE_MAP_ALL_ACCESS, size).unwrap()
        };
        unsafe {
            let t = &mut *mapping.ptr::<ServiceTable>();
            t.header.magic = SERVICE_MAGIC;
            t.header.version = SERVICE_VERSION;
            t.header.seq.store(2, Ordering::Release);
            t.header.monotonic_ms = crate::monotonic_ms();
        }
        let reader = ServiceReader::open_named(PCWSTR(name.as_ptr())).unwrap();
        let mut snap = ServiceSnapshot::default();
        assert!(reader.read(&mut snap));
        unsafe {
            (*mapping.ptr::<ServiceTable>())
                .header
                .seq
                .store(3, Ordering::Release);
        }
        assert!(!reader.read(&mut snap));
    }
}
