//! Native Windows Device, Motherboard, BIOS, CPU Cache/Topology, SMBIOS Memory,
//! Active Power Plan, and Uptime collector (zero external process spawns).

use crate::memory::smbios_ram_speed_mts;
use crate::power::PowerReading;
use omnimeter_ipc::shm::{ChassisKind, SystemSpecs};
use windows::core::{GUID, HSTRING, PWSTR};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
    DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::LocalFree;
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemFirmwareTable, GetTickCount64, RelationAll,
    RelationCache, RelationProcessorCore, CACHE_RELATIONSHIP, FIRMWARE_TABLE_PROVIDER,
    LOGICAL_PROCESSOR_RELATIONSHIP, PROCESSOR_RELATIONSHIP,
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};

pub fn collect_static_specs(power: &PowerReading) -> SystemSpecs {
    let (phys_cores, threads, p_cores, e_cores, l1_kb, l2_kb, l3_kb) = query_cpu_topology_cache();
    let cpu_brand = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .unwrap_or_else(|| "x64 Processor".into());
    let cpu_base_mhz = reg_dword(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "~MHz",
    )
    .unwrap_or(0);

    let system_manufacturer = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\BIOS",
        "SystemManufacturer",
    )
    .unwrap_or_default();
    let system_model = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\BIOS",
        "SystemProductName",
    )
    .unwrap_or_default();
    let baseboard = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\BIOS",
        "BaseBoardProduct",
    )
    .unwrap_or_default();
    let bios_ver = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\BIOS",
        "BIOSVersion",
    )
    .unwrap_or_default();
    let bios_date = reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\BIOS",
        "BIOSReleaseDate",
    )
    .unwrap_or_default();
    let bios_version = if !bios_ver.is_empty() && !bios_date.is_empty() {
        format!("{bios_ver} ({bios_date})")
    } else {
        bios_ver
    };

    let os_version = read_os_version();
    let (ram_summary, chassis_kind, chassis_label) = read_smbios_info();
    let battery_name = battery_label(power, chassis_kind);

    SystemSpecs {
        cpu_brand,
        system_manufacturer,
        system_model,
        baseboard,
        bios_version,
        os_version,
        ram_summary,
        battery_name,
        power_plan: active_power_plan(),
        acpi_zone: String::new(),
        chassis_label,
        chassis_kind,
        cpu_phys_cores: phys_cores,
        cpu_threads: threads,
        cpu_p_cores: p_cores,
        cpu_e_cores: e_cores,
        l1_cache_kb: l1_kb,
        l2_cache_kb: l2_kb,
        l3_cache_kb: l3_kb,
        cpu_base_mhz,
        uptime_secs: unsafe { GetTickCount64() / 1000 },
    }
}

pub fn refresh_dynamic_specs(specs: &mut SystemSpecs, power: &PowerReading) {
    specs.uptime_secs = unsafe { GetTickCount64() / 1000 };
    specs.power_plan = active_power_plan();
    specs.battery_name = battery_label(power, specs.chassis_kind);
}

/// Enumerates active displays via Windows DisplayConfig (resolution, refresh Hz, bpc, and HDR state).
pub fn collect_displays() -> Vec<omnimeter_ipc::shm::LiveDisplay> {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    if unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    }
    .0 != 0
        || path_count == 0
    {
        return Vec::new();
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    }
    .0 != 0
    {
        return Vec::new();
    }
    paths.truncate(path_count as usize);
    modes.truncate(mode_count as usize);

    let mut out = Vec::with_capacity(paths.len().min(omnimeter_ipc::shm::MAX_DISPLAYS));
    for p in &paths {
        let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            },
            ..Default::default()
        };
        let name = if unsafe { DisplayConfigGetDeviceInfo(&mut target_name.header) } == 0 {
            let s = omnimeter_core::sys::from_wide(&target_name.monitorFriendlyDeviceName);
            if s.is_empty() {
                "Monitor".to_string()
            } else {
                s
            }
        } else {
            "Monitor".to_string()
        };

        let mut width_px = 0u32;
        let mut height_px = 0u32;
        let mut is_primary = false;
        let src_idx = unsafe { p.sourceInfo.Anonymous.modeInfoIdx } as usize;
        if let Some(m) = modes.get(src_idx) {
            if m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                let sm = unsafe { m.Anonymous.sourceMode };
                width_px = sm.width;
                height_px = sm.height;
                is_primary = sm.position.x == 0 && sm.position.y == 0;
            }
        }

        let mut refresh_millihz = if p.targetInfo.refreshRate.Denominator > 0 {
            ((u64::from(p.targetInfo.refreshRate.Numerator) * 1000)
                / u64::from(p.targetInfo.refreshRate.Denominator)) as u32
        } else {
            0
        };
        if refresh_millihz == 0 {
            let tgt_idx = unsafe { p.targetInfo.Anonymous.modeInfoIdx } as usize;
            if let Some(m) = modes.get(tgt_idx) {
                if m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET {
                    let vs = unsafe { m.Anonymous.targetMode.targetVideoSignalInfo.vSyncFreq };
                    if vs.Denominator > 0 {
                        refresh_millihz =
                            ((u64::from(vs.Numerator) * 1000) / u64::from(vs.Denominator)) as u32;
                    }
                }
            }
        }

        let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            },
            ..Default::default()
        };
        let (hdr_supported, hdr_enabled, bpc) =
            if unsafe { DisplayConfigGetDeviceInfo(&mut color.header) } == 0 {
                let flags = unsafe { color.Anonymous.value };
                (
                    (flags & 0x1) != 0,
                    (flags & 0x2) != 0,
                    color.bitsPerColorChannel.min(255) as u8,
                )
            } else {
                (false, false, 0)
            };

        out.push(omnimeter_ipc::shm::LiveDisplay {
            name,
            width_px,
            height_px,
            refresh_millihz,
            bpc,
            hdr_supported,
            hdr_enabled,
            is_primary,
        });
    }
    out.sort_by_key(|d| {
        (
            !d.is_primary,
            std::cmp::Reverse(d.width_px.saturating_mul(d.height_px)),
        )
    });
    out
}

fn battery_label(power: &PowerReading, chassis: ChassisKind) -> String {
    if power.has_battery {
        match (power.device_name.is_empty(), power.chemistry.is_empty()) {
            (false, false) => format!("{} · {}", power.device_name, power.chemistry),
            (false, true) => power.device_name.clone(),
            (true, false) => format!("System Battery · {}", power.chemistry),
            (true, true) => "System Battery".into(),
        }
    } else if chassis.is_desktop() {
        "Direct AC power".into()
    } else {
        "No active battery".into()
    }
}

fn read_os_version() -> String {
    let raw_name = reg_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "ProductName",
    )
    .unwrap_or_else(|| "Windows".into());
    let disp = reg_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "DisplayVersion",
    )
    .unwrap_or_default();
    let build_str = reg_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .unwrap_or_default();
    let build_num: u32 = build_str.parse().unwrap_or(0);
    let ubr = reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "UBR",
    )
    .unwrap_or(0);

    // Windows 11 keeps "Windows 10" in Registry ProductName; normalize for builds >= 22000.
    let product = if build_num >= 22000 && raw_name.contains("Windows 10") {
        raw_name.replacen("Windows 10", "Windows 11", 1)
    } else {
        raw_name
    };
    let build_tag = if build_num > 0 && ubr > 0 {
        format!("{build_num}.{ubr}")
    } else {
        build_str
    };
    match (disp.is_empty(), build_tag.is_empty()) {
        (false, false) => format!("{product} {disp} (Build {build_tag})"),
        (false, true) => format!("{product} {disp}"),
        (true, false) => format!("{product} (Build {build_tag})"),
        (true, true) => product,
    }
}

fn active_power_plan() -> String {
    unsafe {
        let mut guid_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut guid_ptr).0 != 0 || guid_ptr.is_null() {
            return "Unknown".into();
        }
        let mut bytes: u32 = 0;
        let _ = PowerReadFriendlyName(None, Some(guid_ptr), None, None, None, &mut bytes);
        let mut name = String::new();
        if (2..=1024).contains(&bytes) {
            let mut buf = vec![0u8; bytes as usize];
            if PowerReadFriendlyName(
                None,
                Some(guid_ptr),
                None,
                None,
                Some(buf.as_mut_ptr()),
                &mut bytes,
            )
            .0 == 0
            {
                let (chunks, _) = buf[..bytes as usize].as_chunks::<2>();
                let wide: Vec<u16> = chunks.iter().map(|&c| u16::from_le_bytes(c)).collect();
                name = omnimeter_core::sys::from_wide(&wide);
            }
        }
        let _ = LocalFree(HLOCAL(guid_ptr as *mut _));
        if name.is_empty() {
            "Unknown".into()
        } else {
            name
        }
    }
}

/// Maps an SMBIOS Type 3 System Enclosure byte (`byte & 0x7F`) to its form factor.
pub fn decode_smbios_chassis(raw_type: u8) -> (ChassisKind, &'static str) {
    match raw_type & 0x7F {
        0x03 => (ChassisKind::Desktop, "Desktop"),
        0x04 => (ChassisKind::Desktop, "Low-Profile Desktop"),
        0x05 => (ChassisKind::Desktop, "Desktop Enclosure"),
        0x06 => (ChassisKind::Desktop, "Mini Tower"),
        0x07 => (ChassisKind::Desktop, "Desktop Tower"),
        0x08 => (ChassisKind::Laptop, "Portable"),
        0x09 => (ChassisKind::Laptop, "Laptop"),
        0x0A => (ChassisKind::Laptop, "Notebook"),
        0x0B => (ChassisKind::Laptop, "Handheld PC"),
        0x0D => (ChassisKind::Desktop, "All-in-One PC"),
        0x0E => (ChassisKind::Laptop, "Sub-Notebook"),
        0x0F | 0x10 => (ChassisKind::Desktop, "Compact Desktop"),
        0x11 | 0x17 | 0x1C => (ChassisKind::Desktop, "Workstation / Server"),
        0x18 => (ChassisKind::Desktop, "Compact PC"),
        0x1E => (ChassisKind::Tablet, "Tablet"),
        0x1F => (ChassisKind::Laptop, "Convertible Laptop"),
        0x20 => (ChassisKind::Tablet, "Detachable 2-in-1"),
        0x22..=0x24 => (ChassisKind::Desktop, "Mini PC"),
        _ => (ChassisKind::Unknown, ""),
    }
}

fn read_smbios_raw() -> Option<Vec<u8>> {
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size < 16 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) };
    if got < 16 || got > size {
        return None;
    }
    buf.truncate(got as usize);
    Some(buf)
}

pub fn detect_smbios_chassis() -> (ChassisKind, String) {
    let Some(buf) = read_smbios_raw() else {
        return (ChassisKind::Unknown, String::new());
    };
    let (_, kind, label) = parse_smbios_tables(&buf[8..], 0);
    (kind, label)
}

fn read_smbios_info() -> (String, ChassisKind, String) {
    let speed = smbios_ram_speed_mts();
    let Some(buf) = read_smbios_raw() else {
        let ram = if speed > 0 {
            format!("{speed} MT/s")
        } else {
            String::new()
        };
        return (ram, ChassisKind::Unknown, String::new());
    };
    parse_smbios_tables(&buf[8..], speed)
}

fn parse_smbios_tables(data: &[u8], speed: u32) -> (String, ChassisKind, String) {
    let mut i = 0usize;
    let mut populated_kib = 0u64;
    let mut active_slots = 0u32;
    let mut total_slots = 0u32;
    let mut mem_type_code = 0u8;
    let mut form_code = 0u8;
    let mut chassis_kind = ChassisKind::Unknown;
    let mut chassis_label = String::new();

    while i + 4 <= data.len() {
        let typ = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        if typ == 3 && len >= 6 {
            let (kind, label) = decode_smbios_chassis(data[i + 5]);
            if chassis_kind == ChassisKind::Unknown || kind.is_portable() {
                chassis_kind = kind;
                chassis_label = label.into();
            }
        } else if typ == 17 && len >= 0x17 {
            total_slots += 1;
            let raw_mb = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            let size_kib = match raw_mb {
                0 | 0xffff => 0,
                0x7fff if len >= 0x20 => {
                    let extended = u32::from_le_bytes(data[i + 0x1c..i + 0x20].try_into().unwrap());
                    u64::from(extended & 0x7fff_ffff) * 1024
                }
                0x7fff => 0,
                value if value & 0x8000 != 0 => u64::from(value & 0x7fff),
                value => u64::from(value) * 1024,
            };
            if size_kib > 0 {
                active_slots += 1;
                populated_kib += size_kib;
                if mem_type_code == 0 {
                    mem_type_code = data[i + 0x12];
                }
                if form_code == 0 {
                    form_code = data[i + 0x0E];
                }
            }
        }
        let mut next = i + len;
        while next + 1 < data.len() && !(data[next] == 0 && data[next + 1] == 0) {
            next += 1;
        }
        i = next + 2;
    }

    let ddr = match mem_type_code {
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => "RAM",
    };
    let form = match form_code {
        0x0D => "SODIMM",
        0x09 => "DIMM",
        _ => "",
    };
    let ram_summary = if populated_kib == 0 {
        String::new()
    } else {
        let capacity = omnimeter_core::format::bytes_binary(populated_kib * 1024);
        let slot_txt = if total_slots >= active_slots && active_slots > 0 {
            format!("{active_slots}/{total_slots} slots")
        } else {
            String::new()
        };
        match (speed > 0, form.is_empty(), slot_txt.is_empty()) {
            (true, false, false) => format!("{capacity} {ddr}-{speed} {form} · {slot_txt}"),
            (true, true, false) => format!("{capacity} {ddr}-{speed} · {slot_txt}"),
            (true, _, true) => format!("{capacity} {ddr}-{speed}"),
            (false, _, false) => format!("{capacity} {ddr} · {slot_txt}"),
            _ => format!("{capacity} {ddr}"),
        }
    };
    (ram_summary, chassis_kind, chassis_label)
}

fn query_cpu_topology_cache() -> (u32, u32, u32, u32, u32, u32, u32) {
    let threads = crate::cpu::logical_processor_count();
    let mut len = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut len);
    }
    if len == 0 {
        return (0, threads, 0, 0, 0, 0, 0);
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            RelationAll,
            Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut len,
        )
        .is_ok()
    };
    if !ok {
        return (0, threads, 0, 0, 0, 0, 0);
    }

    let bytes = unsafe {
        std::slice::from_raw_parts(buf.as_ptr() as *const u8, (len as usize).min(buf.len() * 8))
    };
    let anon_off = std::mem::offset_of!(SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, Anonymous);
    let mut classes = Vec::new();
    let mut l1_bytes = 0u64;
    let mut l2_bytes = 0u64;
    let mut l3_bytes = 0u64;
    let mut off = 0usize;
    while off + 8 <= bytes.len() {
        let rel = LOGICAL_PROCESSOR_RELATIONSHIP(i32::from_ne_bytes(
            bytes[off..off + 4].try_into().unwrap_or([0; 4]),
        ));
        let size =
            u32::from_ne_bytes(bytes[off + 4..off + 8].try_into().unwrap_or([0; 4])) as usize;
        if size < 8 || off.checked_add(size).is_none_or(|end| end > bytes.len()) {
            break;
        }
        if rel == RelationProcessorCore {
            let eff_off =
                off + anon_off + std::mem::offset_of!(PROCESSOR_RELATIONSHIP, EfficiencyClass);
            if eff_off < off + size {
                classes.push(bytes[eff_off]);
            }
        } else if rel == RelationCache
            && size >= anon_off + std::mem::size_of::<CACHE_RELATIONSHIP>()
        {
            let cache = unsafe {
                std::ptr::read_unaligned(
                    bytes.as_ptr().add(off + anon_off) as *const CACHE_RELATIONSHIP
                )
            };
            match cache.Level {
                1 => l1_bytes += cache.CacheSize as u64,
                2 => l2_bytes += cache.CacheSize as u64,
                3 => l3_bytes += cache.CacheSize as u64,
                _ => {}
            }
        }
        off += size;
    }

    let phys = classes.len() as u32;
    let (p_cores, e_cores) =
        if let (Some(&hi), Some(&lo)) = (classes.iter().max(), classes.iter().min()) {
            if hi == lo {
                (phys, 0)
            } else {
                let p = classes.iter().filter(|&&c| c == hi).count() as u32;
                (p, phys - p)
            }
        } else {
            (phys, 0)
        };

    (
        phys,
        threads,
        p_cores,
        e_cores,
        (l1_bytes / 1024) as u32,
        (l2_bytes / 1024) as u32,
        (l3_bytes / 1024) as u32,
    )
}

fn reg_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let sk = HSTRING::from(subkey);
    let val_name = HSTRING::from(name);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &sk, 0, KEY_READ, &mut hkey) }.0 != 0 {
        return None;
    }
    let mut ty = REG_SZ;
    let mut bytes = 0u32;
    let _ =
        unsafe { RegQueryValueExW(hkey, &val_name, None, Some(&mut ty), None, Some(&mut bytes)) };
    let res = if (2..=4096).contains(&bytes) {
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        if unsafe {
            RegQueryValueExW(
                hkey,
                &val_name,
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut bytes),
            )
        }
        .0 == 0
        {
            let s = PWSTR(buf.as_mut_ptr());
            let parsed = unsafe { s.to_string().ok() }
                .unwrap_or_else(|| omnimeter_core::sys::from_wide(&buf));
            let trimmed = parsed.trim().to_string();
            (!trimmed.is_empty()).then_some(trimmed)
        } else {
            None
        }
    } else {
        None
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

fn reg_dword(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    let sk = HSTRING::from(subkey);
    let val_name = HSTRING::from(name);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &sk, 0, KEY_READ, &mut hkey) }.0 != 0 {
        return None;
    }
    let mut ty = REG_DWORD;
    let mut val = 0u32;
    let mut bytes = 4u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &val_name,
            None,
            Some(&mut ty),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut bytes),
        )
    }
    .0 == 0;
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok.then_some(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_device_specs_and_displays_without_error() {
        let s = collect_static_specs(&PowerReading::default());
        assert!(!s.cpu_brand.is_empty());
        assert!(s.cpu_threads >= 1);
        assert!(s.uptime_secs > 0);
        let displays = collect_displays();
        for d in displays {
            assert!(d.width_px > 0 && d.height_px > 0);
        }
    }

    #[test]
    fn parses_smbios_type3_chassis_and_type17_ram() {
        // Synthetic SMBIOS stream: Type 3 Mini Tower with lock bit (0x86) + Type 17 16GiB DDR5 DIMM.
        let mut smbios = vec![
            3, 9, 0x01, 0x00, // Type 3, len 9, handle 1
            1,    // Manufacturer str
            0x86, // Type = Mini Tower (0x06) + lock bit 7 (0x80)
            0, 0, 0, 0, 0, // end of strings
        ];
        let mut type17 = vec![0u8; 0x20];
        type17[0] = 17;
        type17[1] = 0x20;
        type17[0x0C..0x0E].copy_from_slice(&16384u16.to_le_bytes()); // 16384 MiB = 16 GiB
        type17[0x0E] = 0x09; // DIMM
        type17[0x12] = 0x22; // DDR5
        smbios.extend_from_slice(&type17);
        smbios.extend_from_slice(&[0, 0]);

        let (ram, kind, label) = parse_smbios_tables(&smbios, 6000);
        assert_eq!(kind, ChassisKind::Desktop);
        assert_eq!(label, "Mini Tower");
        assert!(ram.contains("DDR5-6000 DIMM · 1/1 slots"), "got {ram}");

        assert_eq!(
            decode_smbios_chassis(0x0A),
            (ChassisKind::Laptop, "Notebook")
        );
        assert_eq!(decode_smbios_chassis(0x1E), (ChassisKind::Tablet, "Tablet"));
        assert_eq!(
            decode_smbios_chassis(0x23),
            (ChassisKind::Desktop, "Mini PC")
        );
    }
}
