//! Native Windows Device, Motherboard, BIOS, CPU Cache/Topology, SMBIOS Memory,
//! Active Power Plan, and Uptime collector (zero external process spawns).

use crate::memory::smbios_ram_speed_mts;
use crate::power::PowerReading;
use omnimeter_ipc::shm::SystemSpecs;
use windows::core::{GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::LocalFree;
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemFirmwareTable, GetTickCount64, RelationAll,
    RelationCache, RelationProcessorCore, FIRMWARE_TABLE_PROVIDER,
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
    let ram_summary = smbios_ram_summary();
    let battery_name = battery_label(power);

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
    specs.battery_name = battery_label(power);
}

fn battery_label(power: &PowerReading) -> String {
    if power.has_battery {
        match (power.device_name.is_empty(), power.chemistry.is_empty()) {
            (false, false) => format!("{} · {}", power.device_name, power.chemistry),
            (false, true) => power.device_name.clone(),
            (true, false) => format!("System Battery · {}", power.chemistry),
            (true, true) => "System Battery".into(),
        }
    } else {
        "No battery reading".into()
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
            return "Balanced".into();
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
                let wide: Vec<u16> = chunks
                    .iter()
                    .map(|&c| u16::from_le_bytes(c))
                    .collect();
                name = omnimeter_core::sys::from_wide(&wide);
            }
        }
        let _ = LocalFree(HLOCAL(guid_ptr as *mut _));
        if name.is_empty() {
            "Custom".into()
        } else {
            name
        }
    }
}

fn smbios_ram_summary() -> String {
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let speed = smbios_ram_speed_mts();
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size < 16 {
        return if speed > 0 {
            format!("{speed} MT/s")
        } else {
            String::new()
        };
    }
    let mut buf = vec![0u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) };
    if got < 16 || got > size {
        return String::new();
    }
    let data = &buf[8..got as usize];
    let mut i = 0usize;
    let mut populated_kib = 0u64;
    let mut active_slots = 0u32;
    let mut total_slots = 0u32;
    let mut mem_type_code = 0u8;
    let mut form_code = 0u8;

    while i + 4 <= data.len() {
        let typ = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        if typ == 17 && len >= 0x17 {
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
    if populated_kib == 0 { return String::new(); }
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
    let mut buf = vec![0u8; len as usize];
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

    let mut classes = Vec::new();
    let mut l1_bytes = 0u64;
    let mut l2_bytes = 0u64;
    let mut l3_bytes = 0u64;
    let mut off = 0usize;
    while off + 8 <= len as usize {
        let entry =
            unsafe { &*(buf.as_ptr().add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX) };
        if entry.Size == 0 {
            break;
        }
        if entry.Relationship == RelationProcessorCore {
            classes.push(unsafe { entry.Anonymous.Processor.EfficiencyClass });
        } else if entry.Relationship == RelationCache {
            let cache = unsafe { entry.Anonymous.Cache };
            match cache.Level {
                1 => l1_bytes += cache.CacheSize as u64,
                2 => l2_bytes += cache.CacheSize as u64,
                3 => l3_bytes += cache.CacheSize as u64,
                _ => {}
            }
        }
        off += entry.Size as usize;
    }

    let phys = classes.len() as u32;
    let (p_cores, e_cores) = if let (Some(&hi), Some(&lo)) = (classes.iter().max(), classes.iter().min()) {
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
    let _ = unsafe {
        RegQueryValueExW(hkey, &val_name, None, Some(&mut ty), None, Some(&mut bytes))
    };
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
    fn collects_device_specs_without_error() {
        let s = collect_static_specs(&PowerReading::default());
        assert!(!s.cpu_brand.is_empty());
        assert!(s.cpu_threads >= 1);
        assert!(s.uptime_secs > 0);
    }
}
