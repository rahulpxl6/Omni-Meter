//! Logical disk capacity, live throughput (`IOCTL_DISK_PERFORMANCE`),
//! physical volume-to-disk mapping, real hardware model/bus names, and SMART temperature.

use omnimeter_ipc::shm::LiveDisk;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    BusTypeNvme, BusTypeSata, BusTypeUsb, CreateFileW, GetDiskFreeSpaceExW,
    GetLogicalDriveStringsW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceTemperatureProperty,
    DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE, IOCTL_STORAGE_QUERY_PROPERTY,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    VOLUME_DISK_EXTENTS,
};
use windows::Win32::System::IO::DeviceIoControl;

const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
const IOCTL_ATA_PASS_THROUGH: u32 = 0x0004_D02C;
const ATA_FLAGS_DRDY_REQUIRED: u16 = 1 << 0;
const ATA_FLAGS_DATA_IN: u16 = 1 << 1;

struct PrevPerf {
    read: u64,
    write: u64,
    idle_100ns: i64,
    rw_100ns: i64,
    read_ops: u32,
    write_ops: u32,
    at: Instant,
}

/// Stateful per-volume disk throughput, hardware identity, & thermal sampler.
pub struct DiskSampler {
    prev: HashMap<String, PrevPerf>,
    cached: Vec<LiveDisk>,
    tick: u64,
    pub temperature_timestamp_ms: i64,
}

impl Default for DiskSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl DiskSampler {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            cached: Vec::new(),
            tick: 0,
            temperature_timestamp_ms: 0,
        }
    }

    pub fn sample(&mut self) -> Vec<LiveDisk> {
        let now = Instant::now();
        // Refresh volume geometry, hardware names, & temperature every 6 ticks (6s).
        if self.tick.is_multiple_of(6) || self.cached.is_empty() {
            let prev_rates: HashMap<String, (f32, f32, f32, f32)> = self
                .cached
                .iter()
                .map(|d| {
                    (
                        d.mount.clone(),
                        (d.read_bps, d.write_bps, d.active_pct, d.latency_ms),
                    )
                })
                .collect();
            self.cached = sample_volume_geometry();
            self.temperature_timestamp_ms = chrono::Utc::now().timestamp_millis();
            for d in &mut self.cached {
                if let Some(&(r, w, a, l)) = prev_rates.get(&d.mount) {
                    d.read_bps = r;
                    d.write_bps = w;
                    d.active_pct = a;
                    d.latency_ms = l;
                }
            }
        }
        self.tick += 1;

        for disk in &mut self.cached {
            if let Some((read_bytes, write_bytes, idle_100ns, rw_100ns, read_ops, write_ops)) =
                volume_io_counters(&disk.mount)
            {
                if let Some(prev) = self.prev.get_mut(&disk.mount) {
                    let dt = now.duration_since(prev.at).as_secs_f64();
                    if dt > 0.05 {
                        if let (Some(dr), Some(dw)) = (
                            read_bytes.checked_sub(prev.read),
                            write_bytes.checked_sub(prev.write),
                        ) {
                            let (read, write) = (dr as f64 / dt, dw as f64 / dt);
                            disk.read_bps = read as f32;
                            disk.write_bps = write as f32;
                            let d_idle =
                                (idle_100ns - prev.idle_100ns).max(0) as f64 / 10_000_000.0;
                            let busy = ((dt - d_idle) / dt * 100.0).clamp(0.0, 100.0);
                            disk.active_pct = busy as f32;
                            let d_ops = u64::from(read_ops.wrapping_sub(prev.read_ops))
                                + u64::from(write_ops.wrapping_sub(prev.write_ops));
                            let d_rw = (rw_100ns - prev.rw_100ns).max(0) as f64 / 10_000.0;
                            disk.latency_ms = if d_ops > 0 {
                                (d_rw / d_ops as f64).clamp(0.0, 999.9) as f32
                            } else {
                                0.0
                            };
                        } else {
                            disk.read_bps = f32::NAN;
                            disk.write_bps = f32::NAN;
                            disk.active_pct = f32::NAN;
                            disk.latency_ms = f32::NAN;
                        }
                        prev.read = read_bytes;
                        prev.write = write_bytes;
                        prev.idle_100ns = idle_100ns;
                        prev.rw_100ns = rw_100ns;
                        prev.read_ops = read_ops;
                        prev.write_ops = write_ops;
                        prev.at = now;
                    }
                } else {
                    disk.read_bps = f32::NAN;
                    disk.write_bps = f32::NAN;
                    disk.active_pct = f32::NAN;
                    disk.latency_ms = f32::NAN;
                    self.prev.insert(
                        disk.mount.clone(),
                        PrevPerf {
                            read: read_bytes,
                            write: write_bytes,
                            idle_100ns,
                            rw_100ns,
                            read_ops,
                            write_ops,
                            at: now,
                        },
                    );
                }
            } else {
                disk.read_bps = f32::NAN;
                disk.write_bps = f32::NAN;
                disk.active_pct = f32::NAN;
                disk.latency_ms = f32::NAN;
                self.prev.remove(&disk.mount);
            }
        }
        self.cached.clone()
    }
}

pub fn sample_disks() -> Vec<LiveDisk> {
    sample_volume_geometry()
}

fn sample_volume_geometry() -> Vec<LiveDisk> {
    let mut buf = [0u16; 256];
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    if n == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    let slice = &buf[..n.min(buf.len())];
    let mut phys_cache: HashMap<u32, (String, String, Option<f32>, Option<NvmeSmartHealth>)> =
        HashMap::new();

    while start < slice.len() {
        let Some(rel_end) = slice[start..].iter().position(|&c| c == 0) else {
            break;
        };
        if rel_end == 0 {
            break;
        }
        let drive = String::from_utf16_lossy(&slice[start..start + rel_end]);
        let mount = drive.trim_end_matches('\\').to_string();
        let (mut free, mut total) = (0u64, 0u64);
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(slice[start..].as_ptr()),
                None,
                Some(&mut total),
                Some(&mut free),
            )
            .is_ok()
        };
        if ok && total > 0 {
            let mut model = mount.clone();
            let mut bus_type = String::new();
            let mut temp_c = f32::NAN;
            let mut wear_pct = f32::NAN;
            let mut smart_written_bytes = 0u64;
            let mut smart_media_errors = 0u32;
            let mut smart_unsafe_shutdowns = 0u32;
            let mut smart_critical_warning = 0u8;
            let mut smart_valid = false;
            let mut smart_power_on_hours = None;
            let mut physical_index = u32::MAX;
            if let Some(disk_idx) = volume_physical_disk(&mount) {
                physical_index = disk_idx;
                let (hw_name, hw_bus, hw_temp, hw_smart) =
                    phys_cache.entry(disk_idx).or_insert_with(|| {
                        let (desc, bus) =
                            physical_drive_model_and_bus(disk_idx).unwrap_or_default();
                        let temp = physical_drive_temp(disk_idx);
                        let smart = physical_drive_nvme_smart(disk_idx)
                            .or_else(|| physical_drive_ata_smart(disk_idx));
                        (desc, bus, temp, smart)
                    });
                if !hw_name.is_empty() {
                    model = hw_name.clone();
                }
                if !hw_bus.is_empty() {
                    bus_type = hw_bus.clone();
                }
                if let Some(t) = *hw_temp {
                    temp_c = t;
                } else if let Some(t) = hw_smart.and_then(|s| s.temp_c) {
                    temp_c = t;
                }
                if let Some(smart) = *hw_smart {
                    wear_pct = smart.wear_pct;
                    smart_written_bytes = smart.written_bytes;
                    smart_media_errors = smart.media_errors;
                    smart_unsafe_shutdowns = smart.unsafe_shutdowns;
                    smart_critical_warning = smart.critical_warning;
                    smart_power_on_hours = smart.power_on_hours;
                    smart_valid = true;
                }
            }
            out.push(LiveDisk {
                model,
                mount,
                bus_type,
                temp_c,
                wear_pct,
                free_bytes: free,
                total_bytes: total,
                physical_index,
                smart_written_bytes,
                smart_media_errors,
                smart_unsafe_shutdowns,
                smart_critical_warning,
                smart_valid,
                smart_power_on_hours,
                ..Default::default()
            });
        }
        start += rel_end + 1;
    }
    out
}

fn volume_physical_disk(mount: &str) -> Option<u32> {
    let dev = format!(r"\\.\{}", mount.trim_end_matches('\\'));
    let path = HSTRING::from(dev);
    let h = unsafe {
        CreateFileW(
            &path,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut ext = VOLUME_DISK_EXTENTS::default();
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            None,
            0,
            Some(&mut ext as *mut _ as *mut _),
            std::mem::size_of::<VOLUME_DISK_EXTENTS>() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if ok && ext.NumberOfDiskExtents > 0 {
        Some(ext.Extents[0].DiskNumber)
    } else {
        None
    }
}

fn physical_drive_model_and_bus(index: u32) -> Option<(String, String)> {
    let path = HSTRING::from(format!(r"\\.\PhysicalDrive{index}"));
    let h = unsafe {
        CreateFileW(
            &path,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut out_buf = [0u8; 512];
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(out_buf.as_mut_ptr() as *mut _),
            out_buf.len() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if !ok || (bytes as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    let desc = unsafe { &*(out_buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    let read_cstr = |off: u32| -> String {
        let o = off as usize;
        if o == 0 || o >= bytes as usize {
            return String::new();
        }
        let sl = &out_buf[o..bytes as usize];
        let end = sl.iter().position(|&b| b == 0).unwrap_or(sl.len());
        String::from_utf8_lossy(&sl[..end]).trim().to_string()
    };
    let vendor = read_cstr(desc.VendorIdOffset);
    let product = read_cstr(desc.ProductIdOffset);
    let name = if !vendor.is_empty() && !product.is_empty() && !product.starts_with(&vendor) {
        format!("{vendor} {product}")
    } else if !product.is_empty() {
        product
    } else {
        vendor
    };
    if name.is_empty() {
        return None;
    }
    let (bus, bus_short) = if desc.BusType == BusTypeNvme {
        ("NVMe · ", "NVMe")
    } else if desc.BusType == BusTypeSata {
        ("SATA · ", "SATA")
    } else if desc.BusType == BusTypeUsb {
        ("USB · ", "USB")
    } else if desc.BusType.0 == 8 {
        ("RAID · ", "RAID")
    } else if desc.BusType.0 == 14 {
        ("Virtual · ", "Virtual")
    } else {
        ("", "Disk")
    };
    Some((format!("{bus}{name}"), bus_short.to_string()))
}

fn volume_io_counters(mount: &str) -> Option<(u64, u64, i64, i64, u32, u32)> {
    let dev = format!(r"\\.\{}", mount.trim_end_matches('\\'));
    let path = HSTRING::from(dev);
    let h = unsafe {
        CreateFileW(
            &path,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut perf = DISK_PERFORMANCE::default();
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_PERFORMANCE,
            None,
            0,
            Some(&mut perf as *mut _ as *mut _),
            std::mem::size_of::<DISK_PERFORMANCE>() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if ok && (bytes as usize) >= std::mem::size_of::<DISK_PERFORMANCE>() {
        Some((
            u64::try_from(perf.BytesRead).ok()?,
            u64::try_from(perf.BytesWritten).ok()?,
            perf.IdleTime,
            perf.ReadTime.saturating_add(perf.WriteTime),
            perf.ReadCount,
            perf.WriteCount,
        ))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NvmeSmartHealth {
    pub wear_pct: f32,
    pub written_bytes: u64,
    pub media_errors: u32,
    pub unsafe_shutdowns: u32,
    pub critical_warning: u8,
    pub temp_c: Option<f32>,
    pub power_on_hours: Option<u32>,
}

/// Decodes a 512-byte NVMe SMART / Health Information Log (Log Page `0x02`).
pub fn decode_nvme_smart_log(smart: &[u8]) -> Option<NvmeSmartHealth> {
    if smart.len() < 176 {
        return None;
    }
    let critical_warning = smart[0];
    let temp_k = u16::from_le_bytes([smart[1], smart[2]]);
    let temp_c = (250..=400)
        .contains(&temp_k)
        .then_some(temp_k as f32 - 273.15);
    let wear_pct = (smart[5] as f32).clamp(0.0, 255.0);
    let data_units_written = u128::from_le_bytes(smart[48..64].try_into().ok()?);
    let written_bytes = data_units_written
        .saturating_mul(512_000)
        .min(u128::from(u64::MAX)) as u64;
    let power_on_hours = Some(
        u128::from_le_bytes(smart[128..144].try_into().ok()?).min(u128::from(u32::MAX)) as u32,
    );
    let unsafe_shutdowns =
        u128::from_le_bytes(smart[144..160].try_into().ok()?).min(u128::from(u32::MAX)) as u32;
    let media_errors =
        u128::from_le_bytes(smart[160..176].try_into().ok()?).min(u128::from(u32::MAX)) as u32;
    Some(NvmeSmartHealth {
        wear_pct,
        written_bytes,
        media_errors,
        unsafe_shutdowns,
        critical_warning,
        temp_c,
        power_on_hours,
    })
}

/// Decodes a standard 512-byte ATA/SATA SMART READ DATA (`0xB0`/`0xD0`) attribute table.
pub fn decode_ata_smart_attributes(raw: &[u8]) -> Option<NvmeSmartHealth> {
    if raw.len() < 362 {
        return None;
    }
    let mut wear_pct: Option<f32> = None;
    let mut written_bytes = 0u64;
    let mut media_errors = 0u32;
    let mut unsafe_shutdowns = 0u32;
    let mut critical_warning = 0u8;
    let mut temp_c: Option<f32> = None;
    let mut power_on_hours: Option<u32> = None;
    let mut seen_any = false;

    for slot in 0..30 {
        let base = 2 + slot * 12;
        let attr = &raw[base..base + 12];
        let id = attr[0];
        if id == 0 {
            continue;
        }
        seen_any = true;
        let current = attr[3];
        let mut raw_le = [0u8; 8];
        raw_le[..6].copy_from_slice(&attr[5..11]);
        let raw48 = u64::from_le_bytes(raw_le);
        let raw16 = u16::from_le_bytes([attr[5], attr[6]]) as u32;
        match id {
            0x05 | 0xBB | 0xC5 | 0xC6 => {
                // Reallocated / reported uncorrectable / pending / offline uncorrectable sectors.
                let count = raw48.min(u64::from(u32::MAX)) as u32;
                media_errors = media_errors.saturating_add(count);
                if matches!(id, 0xC5 | 0xC6) && count > 0 {
                    critical_warning |= 0x04;
                }
            }
            0x09 => {
                power_on_hours = Some(raw48.min(u64::from(u32::MAX)) as u32);
            }
            0xC0 => {
                unsafe_shutdowns = raw48.min(u64::from(u32::MAX)) as u32;
            }
            0xBE | 0xC2 => {
                let c = attr[5];
                if (1..=125).contains(&c) {
                    temp_c = Some(temp_c.map_or(c as f32, |prev| prev.max(c as f32)));
                }
            }
            0xE7 | 0xAD | 0xB1 | 0xE9 => {
                // Remaining SSD endurance / Media Wearout Indicator (`100` = new, `0` = worn).
                if wear_pct.is_none() && (1..=100).contains(&current) {
                    wear_pct = Some(100.0 - current as f32);
                }
            }
            0xF1 | 0xF6 => {
                // Total LBAs Written (512B logical sectors) or 32 MiB units depending on vendor;
                // SATA ATA ACS-4 Total LBAs Written (0xF1/0xF6) stores 512-byte sectors on most SATA SSDs.
                let bytes = raw48.saturating_mul(512);
                if bytes > 0 {
                    written_bytes = written_bytes.max(bytes);
                }
            }
            _ => {
                let _ = raw16;
            }
        }
    }
    seen_any.then_some(NvmeSmartHealth {
        wear_pct: wear_pct.unwrap_or(0.0),
        written_bytes,
        media_errors,
        unsafe_shutdowns,
        critical_warning,
        temp_c,
        power_on_hours,
    })
}

/// Queries ATA/SATA SMART READ DATA (`0xB0`/`0xD0`) via `IOCTL_ATA_PASS_THROUGH` when permitted.
pub fn physical_drive_ata_smart(index: u32) -> Option<NvmeSmartHealth> {
    #[repr(C)]
    struct AtaPassThroughEx {
        length: u16,
        ata_flags: u16,
        path_id: u8,
        target_id: u8,
        lun: u8,
        reserved_as_uchar: u8,
        data_transfer_length: u32,
        time_out_value: u32,
        reserved_as_ulong: u32,
        data_buffer_offset: usize,
        previous_task_file: [u8; 8],
        current_task_file: [u8; 8],
    }
    #[repr(C)]
    struct AtaSmartQuery {
        header: AtaPassThroughEx,
        data: [u8; 512],
    }

    let path = HSTRING::from(format!(r"\\.\PhysicalDrive{index}"));
    let h = unsafe {
        CreateFileW(
            &path,
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }

    let hdr_size = std::mem::size_of::<AtaPassThroughEx>();
    let mut query = AtaSmartQuery {
        header: AtaPassThroughEx {
            length: hdr_size as u16,
            ata_flags: ATA_FLAGS_DATA_IN | ATA_FLAGS_DRDY_REQUIRED,
            path_id: 0,
            target_id: 0,
            lun: 0,
            reserved_as_uchar: 0,
            data_transfer_length: 512,
            time_out_value: 5,
            reserved_as_ulong: 0,
            data_buffer_offset: hdr_size,
            previous_task_file: [0; 8],
            current_task_file: [0xD0, 0x01, 0x01, 0x4F, 0xC2, 0xA0, 0xB0, 0x00],
        },
        data: [0; 512],
    };
    let total_len = std::mem::size_of::<AtaSmartQuery>() as u32;
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_ATA_PASS_THROUGH,
            Some((&mut query as *mut AtaSmartQuery).cast()),
            total_len,
            Some((&mut query as *mut AtaSmartQuery).cast()),
            total_len,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if !ok || (bytes as usize) < hdr_size + 362 {
        return None;
    }
    decode_ata_smart_attributes(&query.data)
}

/// Queries NVMe SMART Health Log (`0x02`) telemetry via Windows native IOCTL.
pub fn physical_drive_nvme_smart(index: u32) -> Option<NvmeSmartHealth> {
    use windows::Win32::System::Ioctl::{
        ProtocolTypeNvme, StorageDeviceProtocolSpecificProperty, STORAGE_PROPERTY_ID,
        STORAGE_PROTOCOL_DATA_DESCRIPTOR, STORAGE_PROTOCOL_SPECIFIC_DATA, STORAGE_QUERY_TYPE,
    };
    let path = HSTRING::from(format!(r"\\.\PhysicalDrive{index}"));
    let h = unsafe {
        CreateFileW(
            &path,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    #[repr(C)]
    struct NvmeHealthQuery {
        property_id: STORAGE_PROPERTY_ID,
        query_type: STORAGE_QUERY_TYPE,
        protocol: STORAGE_PROTOCOL_SPECIFIC_DATA,
        data: [u8; 512],
    }
    #[repr(C)]
    struct NvmeHealthReply {
        desc: STORAGE_PROTOCOL_DATA_DESCRIPTOR,
        data: [u8; 512],
    }
    let mut query: NvmeHealthQuery = unsafe { std::mem::zeroed() };
    query.property_id = StorageDeviceProtocolSpecificProperty;
    query.query_type = PropertyStandardQuery;
    query.protocol.ProtocolType = ProtocolTypeNvme;
    query.protocol.DataType = 2; // NVMeDataTypeLogPage
    query.protocol.ProtocolDataRequestValue = 2; // SMART / Health Information Log
    query.protocol.ProtocolDataRequestSubValue = 0;
    query.protocol.ProtocolDataOffset =
        std::mem::size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32;
    query.protocol.ProtocolDataLength = 512;

    let mut reply: NvmeHealthReply = unsafe { std::mem::zeroed() };
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&query as *const NvmeHealthQuery).cast()),
            std::mem::size_of::<NvmeHealthQuery>() as u32,
            Some((&mut reply as *mut NvmeHealthReply).cast()),
            std::mem::size_of::<NvmeHealthReply>() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if !ok || (bytes as usize) < std::mem::size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() + 176 {
        return None;
    }
    let reply_bytes = unsafe {
        std::slice::from_raw_parts(
            (&reply as *const NvmeHealthReply).cast::<u8>(),
            std::mem::size_of::<NvmeHealthReply>(),
        )
    };
    let data_off = reply.desc.ProtocolSpecificData.ProtocolDataOffset as usize
        + std::mem::offset_of!(STORAGE_PROTOCOL_DATA_DESCRIPTOR, ProtocolSpecificData);
    reply_bytes.get(data_off..).and_then(decode_nvme_smart_log)
}

/// Queries NVMe SMART Health Log (`0x02`) PercentageUsed (0..=100+ %) via Windows native IOCTL.
pub fn physical_drive_wear(index: u32) -> Option<f32> {
    physical_drive_nvme_smart(index).map(|s| s.wear_pct)
}

pub fn physical_drive_temp(index: u32) -> Option<f32> {
    let path = HSTRING::from(format!(r"\\.\PhysicalDrive{index}"));
    let h = unsafe {
        CreateFileW(
            &path,
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
        .or_else(|_| {
            CreateFileW(
                &path,
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        })
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE {
        return None;
    }

    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceTemperatureProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut out_buf = [0u8; 512];
    let mut bytes = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(out_buf.as_mut_ptr() as *mut _),
            out_buf.len() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if !ok || (bytes as usize) < std::mem::size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
        return None;
    }
    let desc = unsafe { &*(out_buf.as_ptr() as *const STORAGE_TEMPERATURE_DATA_DESCRIPTOR) };
    let count = (desc.InfoCount as usize).min(
        (out_buf.len()
            - std::mem::offset_of!(STORAGE_TEMPERATURE_DATA_DESCRIPTOR, TemperatureInfo))
            / std::mem::size_of::<windows::Win32::System::Ioctl::STORAGE_TEMPERATURE_INFO>(),
    );
    let mut best: Option<f32> = None;
    for i in 0..count {
        let t = unsafe {
            let base = desc.TemperatureInfo.as_ptr().add(i);
            (*base).Temperature
        };
        if (1..130).contains(&t) {
            best = Some(best.map_or(t as f32, |m| m.max(t as f32)));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_sampler_enumerates_volumes_and_computes_non_negative_deltas() {
        let mut s = DiskSampler::new();
        let first = s.sample();
        assert!(!first.is_empty());
        std::thread::sleep(std::time::Duration::from_millis(80));
        let second = s.sample();
        assert_eq!(first.len(), second.len());
        assert!(second
            .iter()
            .all(|d| d.read_bps >= 0.0 && d.write_bps >= 0.0));
    }

    #[test]
    fn decodes_nvme_smart_tbw_media_errors_and_temp() {
        let mut raw = [0u8; 512];
        raw[0] = 0x02; // temperature warning bit
        let k: u16 = 315; // 41.85 C
        raw[1..3].copy_from_slice(&k.to_le_bytes());
        raw[5] = 4; // 4% wear
                    // 100,000 units = 51,200,000,000 bytes (~51.2 GB)
        raw[48..64].copy_from_slice(&(100_000u128).to_le_bytes());
        raw[144..160].copy_from_slice(&(17u128).to_le_bytes());
        raw[160..176].copy_from_slice(&(2u128).to_le_bytes());
        let parsed = decode_nvme_smart_log(&raw).unwrap();
        assert_eq!(parsed.critical_warning, 0x02);
        assert_eq!(parsed.wear_pct, 4.0);
        assert_eq!(parsed.written_bytes, 51_200_000_000);
        assert_eq!(parsed.unsafe_shutdowns, 17);
        assert_eq!(parsed.media_errors, 2);
        assert!((parsed.temp_c.unwrap() - 41.85).abs() < 0.05);
    }

    #[test]
    fn decodes_ata_sata_smart_attributes() {
        let mut raw = [0u8; 512];
        // Slot 0: Reallocated Sectors (0x05) = 3
        raw[2] = 0x05;
        raw[2 + 3] = 98;
        raw[2 + 5] = 3;
        // Slot 1: Power-On Hours (0x09) = 1,420 h
        let s1 = 2 + 12;
        raw[s1] = 0x09;
        raw[s1 + 3] = 99;
        raw[s1 + 5..s1 + 7].copy_from_slice(&1420u16.to_le_bytes());
        // Slot 2: Unsafe Shutdowns (0xC0) = 9
        let s2 = 2 + 24;
        raw[s2] = 0xC0;
        raw[s2 + 3] = 100;
        raw[s2 + 5] = 9;
        // Slot 3: Temp (0xC2) = 39 C
        let s3 = 2 + 36;
        raw[s3] = 0xC2;
        raw[s3 + 3] = 61;
        raw[s3 + 5] = 39;
        // Slot 4: SSD Life Left (0xE7) = 93% remaining -> 7% wear
        let s4 = 2 + 48;
        raw[s4] = 0xE7;
        raw[s4 + 3] = 93;

        let parsed = decode_ata_smart_attributes(&raw).unwrap();
        assert_eq!(parsed.wear_pct, 7.0);
        assert_eq!(parsed.media_errors, 3);
        assert_eq!(parsed.power_on_hours, Some(1420));
        assert_eq!(parsed.unsafe_shutdowns, 9);
        assert_eq!(parsed.temp_c, Some(39.0));
    }
}
