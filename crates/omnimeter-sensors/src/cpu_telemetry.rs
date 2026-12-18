//! Self-contained in-process CPU package temperature & RAPL power readers
//! for Intel and AMD processors without requiring external LibreHardwareMonitor WMI.
//!
//! Supported native hardware interfaces (in priority order):
//! 1. AMD Adrenalin / Radeon ADL2 (`gpu.rs`, caller-supplied, zero-driver).
//! 2. Signed PawnIO kernel bridge (`\\.\PawnIO` + `PawnIOLib.dll` + signed
//!    `IntelMSR.bin` / `AMDFamily17.bin` / `RyzenSMU.bin` modules when present).
//! 3. Intel Power Gadget runtime (`EnergyLib64.dll`, when installed on Intel CPUs).
//!
//! When Windows blocks ring-0 MSR/SMN temperature access on non-admin or driverless
//! hosts, `CpuTelemetryReader` reports exact diagnostic state (`diag_code`) so Studio
//! never guesses or mislabels ACPI thermal zones as CPU die temperatures.

use std::ffi::c_char;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{s, w, HRESULT, HSTRING, PCSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, ERROR_ACCESS_DENIED, GENERIC_READ, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

// Intel Thermal & RAPL MSR addresses (Intel 64 and IA-32 SDM Vol. 4)
const MSR_IA32_THERM_STATUS: u64 = 0x0000_019C;
const MSR_IA32_TEMPERATURE_TARGET: u64 = 0x0000_01A2;
const MSR_IA32_PACKAGE_THERM_STATUS: u64 = 0x0000_01B1;
const MSR_INTEL_RAPL_POWER_UNIT: u64 = 0x0000_0606;
const MSR_INTEL_PKG_ENERGY_STATUS: u64 = 0x0000_0611;

// AMD Zen SMN Thermal & RAPL MSR addresses (Family 17h/19h/1Ah)
const AMD_SMU_THM_TCON_CUR_TMP: u64 = 0x0005_9800;
const MSR_AMD_RAPL_PWR_UNIT: u64 = 0xC001_0299;
const MSR_AMD_PKG_ENERGY_STAT: u64 = 0xC001_029B;

pub const TEMP_SRC_PAWNIO_INTEL_MSR: u32 = 4;
pub const TEMP_SRC_PAWNIO_AMD_SMU: u32 = 5;
pub const TEMP_SRC_INTEL_POWER_GADGET: u32 = 6;

pub const POWER_SRC_PAWNIO_RAPL: u32 = 3;
pub const POWER_SRC_INTEL_POWER_GADGET: u32 = 4;

pub const DIAG_NONE: u32 = 0;
pub const DIAG_DRIVER_MISSING: u32 = 1;
pub const DIAG_PAWNIO_ACCESS_DENIED: u32 = 2;
pub const DIAG_PAWNIO_MODULES_MISSING: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuVendor {
    Intel,
    Amd,
    Other,
}

#[derive(Clone, Debug)]
pub struct CpuIdInfo {
    pub vendor: CpuVendor,
    pub family: u32,
    pub model: u32,
    pub brand: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PawnIoDeviceState {
    NotInstalled,
    AccessDenied,
    Accessible,
    ModulesLoadedNoReading,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CpuTelemetrySample {
    pub temp_c: Option<f32>,
    pub temp_source: u32,
    pub power_w: Option<f32>,
    pub power_source: u32,
    pub diag_code: u32,
    pub thermal_throttle: bool,
    pub prochot_active: bool,
}

pub fn detect_cpuid() -> CpuIdInfo {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        #[cfg(target_arch = "x86")]
        use core::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use core::arch::x86_64::__cpuid;

        let leaf0 = __cpuid(0);
        let mut vendor_bytes = [0u8; 12];
        vendor_bytes[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
        vendor_bytes[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
        vendor_bytes[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
        let vendor = match &vendor_bytes {
            b"GenuineIntel" => CpuVendor::Intel,
            b"AuthenticAMD" => CpuVendor::Amd,
            _ => CpuVendor::Other,
        };

        let (family, model) = if leaf0.eax >= 1 {
            let leaf1 = __cpuid(1);
            let base_fam = (leaf1.eax >> 8) & 0xF;
            let ext_fam = (leaf1.eax >> 20) & 0xFF;
            let base_mod = (leaf1.eax >> 4) & 0xF;
            let ext_mod = (leaf1.eax >> 16) & 0xF;
            let family = if base_fam == 0xF {
                base_fam + ext_fam
            } else {
                base_fam
            };
            let model = if base_fam == 0x6 || base_fam == 0xF {
                (ext_mod << 4) | base_mod
            } else {
                base_mod
            };
            (family, model)
        } else {
            (0, 0)
        };

        let max_ext = __cpuid(0x8000_0000).eax;
        let mut brand_raw = [0u8; 48];
        if max_ext >= 0x8000_0004 {
            for (idx, leaf) in [0x8000_0002_u32, 0x8000_0003_u32, 0x8000_0004_u32]
                .into_iter()
                .enumerate()
            {
                let r = __cpuid(leaf);
                let base = idx * 16;
                brand_raw[base..base + 4].copy_from_slice(&r.eax.to_le_bytes());
                brand_raw[base + 4..base + 8].copy_from_slice(&r.ebx.to_le_bytes());
                brand_raw[base + 8..base + 12].copy_from_slice(&r.ecx.to_le_bytes());
                brand_raw[base + 12..base + 16].copy_from_slice(&r.edx.to_le_bytes());
            }
        }
        let brand = String::from_utf8_lossy(&brand_raw)
            .trim_matches('\0')
            .trim()
            .to_string();

        CpuIdInfo {
            vendor,
            family,
            model,
            brand,
        }
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    CpuIdInfo {
        vendor: CpuVendor::Other,
        family: 0,
        model: 0,
        brand: String::new(),
    }
}

pub fn decode_intel_tjmax(temp_target_msr: u64) -> f32 {
    let raw = ((temp_target_msr >> 16) & 0xFF) as f32;
    if (70.0..=125.0).contains(&raw) {
        raw
    } else {
        100.0
    }
}

pub fn decode_intel_dts_temp(therm_status_msr: u64, tjmax: f32) -> Option<f32> {
    if (therm_status_msr & (1u64 << 31)) == 0 {
        return None;
    }
    let delta = ((therm_status_msr >> 16) & 0x7F) as f32;
    let temp = tjmax - delta;
    (5.0..=130.0).contains(&temp).then_some(temp)
}

/// Decodes Intel `IA32_THERM_STATUS` / `IA32_PACKAGE_THERM_STATUS` live throttle bits
/// (bit 0 = Thermal Status, bit 2 = PROCHOT# / ForcePR status).
pub fn decode_intel_thermal_flags(therm_status_msr: u64) -> (bool, bool) {
    let thermal = (therm_status_msr & 1) != 0;
    let prochot = (therm_status_msr & (1 << 2)) != 0;
    (thermal, prochot)
}

pub fn decode_rapl_energy_unit_j(unit_msr: u64) -> Option<f64> {
    let esu = ((unit_msr >> 8) & 0x1F) as i32;
    let unit = 0.5_f64.powi(esu);
    (unit.is_finite() && (1e-7..=1.0).contains(&unit)).then_some(unit)
}

pub fn decode_rapl_watts_delta(
    prev_raw: u32,
    cur_raw: u32,
    unit_j: f64,
    dt_secs: f64,
) -> Option<f32> {
    if !(0.2..=30.0).contains(&dt_secs) || !unit_j.is_finite() || unit_j <= 0.0 {
        return None;
    }
    // After sleep/resume MSR energy counters can reset to zero while Instant didn't advance past 30s;
    // avoid turning a wraparound-looking drop into a bogus hundreds-of-watts spike.
    let wrapped = cur_raw < prev_raw;
    let delta = cur_raw.wrapping_sub(prev_raw);
    if delta == 0 {
        return None;
    }
    let watts = (f64::from(delta) * unit_j) / dt_secs;
    if wrapped && watts > 250.0 {
        return None;
    }
    (watts.is_finite() && (0.05..=1000.0).contains(&watts)).then_some(watts as f32)
}

pub fn amd_tctl_offset_c(family: u32, brand: &str) -> f32 {
    if family != 0x17 {
        return 0.0;
    }
    let upper = brand.to_ascii_uppercase();
    if upper.contains("THREADRIPPER 19") || upper.contains("THREADRIPPER 29") {
        27.0
    } else if upper.contains("1600X") || upper.contains("1700X") || upper.contains("1800X") {
        20.0
    } else if upper.contains("2700X") {
        10.0
    } else {
        0.0
    }
}

pub fn decode_amd_smn_tctl(reg_val: u32, tctl_offset_c: f32) -> Option<f32> {
    if reg_val == 0 || reg_val == u32::MAX {
        return None;
    }
    let raw = ((reg_val >> 21) & 0x7FF) as f32 * 0.125;
    let range_offset = if (reg_val & (1u32 << 19)) != 0 {
        49.0
    } else {
        0.0
    };
    let temp = raw - range_offset - tctl_offset_c;
    (5.0..=130.0).contains(&temp).then_some(temp)
}

pub fn probe_pawnio_device() -> PawnIoDeviceState {
    let h = unsafe {
        CreateFileW(
            w!(r"\\.\PawnIO"),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    };
    match h {
        Ok(handle) if !handle.is_invalid() && handle != INVALID_HANDLE_VALUE => {
            unsafe {
                let _ = CloseHandle(handle);
            }
            PawnIoDeviceState::Accessible
        }
        Err(e) if ((e.code().0 as u32) & 0xFFFF) == ERROR_ACCESS_DENIED.0 => {
            PawnIoDeviceState::AccessDenied
        }
        Ok(_) | Err(_) => PawnIoDeviceState::NotInstalled,
    }
}

fn candidate_pawnio_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            dirs.push(parent.join("pawnio"));
            dirs.push(parent.join("modules"));
            dirs.push(parent.join("modules").join("PawnIO"));
        }
    }
    for env_key in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(env_key) {
            let root = PathBuf::from(pf);
            dirs.push(root.join("PawnIO"));
            dirs.push(root.join("PawnIO").join("modules"));
            dirs.push(root.join("FanControl"));
            dirs.push(root.join("FanControl").join("Plugins"));
            dirs.push(root.join("FanControl").join("PawnIO"));
            dirs.push(root.join("LibreHardwareMonitor"));
            dirs.push(root.join("LibreHardwareMonitor").join("Modules"));
            dirs.push(root.join("LibreHardwareMonitor").join("PawnIO"));
            dirs.push(root.join("HWiNFO64"));
        }
    }
    dirs
}

fn find_file_in_dirs(dirs: &[PathBuf], file_name: &str) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(file_name)).find(|p| p.is_file())
}

type PawnIoOpenFn = unsafe extern "C" fn(*mut HANDLE) -> HRESULT;
type PawnIoLoadFn = unsafe extern "C" fn(HANDLE, *const u8, usize) -> HRESULT;
type PawnIoExecuteFn =
    unsafe extern "C" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;
type PawnIoCloseFn = unsafe extern "C" fn(HANDLE) -> HRESULT;

struct PawnIoHandle {
    lib: HMODULE,
    handle: HANDLE,
    smn_handle: Option<HANDLE>,
    execute: PawnIoExecuteFn,
    close: PawnIoCloseFn,
    vendor: CpuVendor,
    amd_tctl_offset: f32,
    intel_tjmax: Option<f32>,
    has_msr: bool,
    has_smn: bool,
    rapl_unit_j: Option<f64>,
    prev_energy: Option<(u32, Instant)>,
}

unsafe impl Send for PawnIoHandle {}

impl Drop for PawnIoHandle {
    fn drop(&mut self) {
        unsafe {
            if let Some(smn) = self.smn_handle {
                if !smn.is_invalid() && smn != self.handle {
                    let _ = (self.close)(smn);
                }
            }
            if !self.handle.is_invalid() {
                let _ = (self.close)(self.handle);
            }
            if !self.lib.is_invalid() {
                let _ = FreeLibrary(self.lib);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct PawnIoApi {
    open: PawnIoOpenFn,
    load: PawnIoLoadFn,
    exec: PawnIoExecuteFn,
    close: PawnIoCloseFn,
}

fn load_verified_pawnio_module(
    dirs: &[PathBuf],
    candidates: &[&str],
    api: PawnIoApi,
    probe_fn: PCSTR,
    probe_arg: u64,
) -> Result<Option<HANDLE>, PawnIoDeviceState> {
    for name in candidates {
        let Some(path) = find_file_in_dirs(dirs, name) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let mut handle = INVALID_HANDLE_VALUE;
        let open_hr = unsafe { (api.open)(&mut handle) };
        if open_hr.is_err() || handle.is_invalid() {
            return Err(PawnIoDeviceState::AccessDenied);
        }
        if unsafe { (api.load)(handle, bytes.as_ptr(), bytes.len()) }.is_err() {
            unsafe {
                let _ = (api.close)(handle);
            }
            continue;
        }
        let mut out = [0u64; 1];
        let mut ret = 0usize;
        let ok = unsafe {
            (api.exec)(
                handle,
                probe_fn,
                &probe_arg,
                1,
                out.as_mut_ptr(),
                1,
                &mut ret,
            )
        };
        if ok.is_ok() && ret >= 1 {
            return Ok(Some(handle));
        }
        unsafe {
            let _ = (api.close)(handle);
        }
    }
    Ok(None)
}

impl PawnIoHandle {
    fn try_open(cpu: &CpuIdInfo) -> Result<Self, PawnIoDeviceState> {
        let dev = probe_pawnio_device();
        if dev != PawnIoDeviceState::Accessible {
            return Err(dev);
        }
        let dirs = candidate_pawnio_dirs();
        let dll_path = find_file_in_dirs(&dirs, "PawnIOLib.dll")
            .filter(|p| omnimeter_ipc::trust::is_safe_local_executable(p).is_ok());
        let lib = unsafe {
            match dll_path {
                Some(ref p) => {
                    LoadLibraryExW(&HSTRING::from(p.as_os_str()), None, Default::default())
                }
                None => LoadLibraryExW(w!("PawnIOLib.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32),
            }
        }
        .map_err(|_| PawnIoDeviceState::Accessible)?;

        let (open_fn, load_fn, exec_fn, close_fn) = unsafe {
            let Some(p_open) = GetProcAddress(lib, s!("pawnio_open")) else {
                let _ = FreeLibrary(lib);
                return Err(PawnIoDeviceState::Accessible);
            };
            let Some(p_load) = GetProcAddress(lib, s!("pawnio_load")) else {
                let _ = FreeLibrary(lib);
                return Err(PawnIoDeviceState::Accessible);
            };
            let Some(p_exec) = GetProcAddress(lib, s!("pawnio_execute")) else {
                let _ = FreeLibrary(lib);
                return Err(PawnIoDeviceState::Accessible);
            };
            let Some(p_close) = GetProcAddress(lib, s!("pawnio_close")) else {
                let _ = FreeLibrary(lib);
                return Err(PawnIoDeviceState::Accessible);
            };
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, PawnIoOpenFn>(p_open),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, PawnIoLoadFn>(p_load),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, PawnIoExecuteFn>(
                    p_exec,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, PawnIoCloseFn>(p_close),
            )
        };
        let api = PawnIoApi {
            open: open_fn,
            load: load_fn,
            exec: exec_fn,
            close: close_fn,
        };

        let (msr_handle, smn_handle, has_msr, has_smn) = match cpu.vendor {
            CpuVendor::Intel => {
                let msr = load_verified_pawnio_module(
                    &dirs,
                    &["IntelMSR.bin"],
                    api,
                    s!("ioctl_read_msr"),
                    MSR_IA32_THERM_STATUS,
                );
                match msr {
                    Ok(Some(h)) => (h, None, true, false),
                    Ok(None) => {
                        unsafe {
                            let _ = FreeLibrary(lib);
                        }
                        return Err(PawnIoDeviceState::Accessible);
                    }
                    Err(st) => {
                        unsafe {
                            let _ = FreeLibrary(lib);
                        }
                        return Err(st);
                    }
                }
            }
            CpuVendor::Amd => {
                // Separate RyzenSMU (SMN thermal) and AMDFamily17/15/10 (MSR RAPL) handles ensure
                // having both .bin files installed never shadows SMN temperature with MSR-only code.
                let smn = match load_verified_pawnio_module(
                    &dirs,
                    &["RyzenSMU.bin", "AMDFamily17.bin"],
                    api,
                    s!("ioctl_read_smn"),
                    AMD_SMU_THM_TCON_CUR_TMP,
                ) {
                    Ok(h) => h,
                    Err(st) => {
                        unsafe {
                            let _ = FreeLibrary(lib);
                        }
                        return Err(st);
                    }
                };
                let msr = match load_verified_pawnio_module(
                    &dirs,
                    &["AMDFamily17.bin", "AMDFamily15.bin", "AMDFamily10.bin"],
                    api,
                    s!("ioctl_read_msr"),
                    MSR_AMD_RAPL_PWR_UNIT,
                ) {
                    Ok(h) => h,
                    Err(st) => {
                        unsafe {
                            if let Some(h) = smn {
                                let _ = close_fn(h);
                            }
                            let _ = FreeLibrary(lib);
                        }
                        return Err(st);
                    }
                };
                match (msr, smn) {
                    (Some(mh), Some(sh)) => (mh, Some(sh), true, true),
                    (None, Some(sh)) => (sh, Some(sh), false, true),
                    (Some(mh), None) => (mh, None, true, false),
                    (None, None) => {
                        unsafe {
                            let _ = FreeLibrary(lib);
                        }
                        return Err(PawnIoDeviceState::Accessible);
                    }
                }
            }
            CpuVendor::Other => {
                unsafe {
                    let _ = FreeLibrary(lib);
                }
                return Err(PawnIoDeviceState::Accessible);
            }
        };

        let mut client = Self {
            lib,
            handle: msr_handle,
            smn_handle,
            execute: exec_fn,
            close: close_fn,
            vendor: cpu.vendor,
            amd_tctl_offset: amd_tctl_offset_c(cpu.family, &cpu.brand),
            intel_tjmax: None,
            has_msr,
            has_smn,
            rapl_unit_j: None,
            prev_energy: None,
        };
        client.prime();
        Ok(client)
    }

    fn exec1(&self, fn_name: PCSTR, arg: u64) -> Option<u64> {
        self.exec1_on(self.handle, fn_name, arg)
    }

    fn exec1_smn(&self, arg: u64) -> Option<u64> {
        let h = self.smn_handle.unwrap_or(self.handle);
        self.exec1_on(h, s!("ioctl_read_smn"), arg)
    }

    fn exec1_on(&self, handle: HANDLE, fn_name: PCSTR, arg: u64) -> Option<u64> {
        let mut out = [0u64; 1];
        let mut ret = 0usize;
        let hr = unsafe { (self.execute)(handle, fn_name, &arg, 1, out.as_mut_ptr(), 1, &mut ret) };
        (hr.is_ok() && ret >= 1).then_some(out[0])
    }

    fn prime(&mut self) {
        match self.vendor {
            CpuVendor::Intel => {
                if let Some(target) = self.exec1(s!("ioctl_read_msr"), MSR_IA32_TEMPERATURE_TARGET)
                {
                    self.intel_tjmax = Some(decode_intel_tjmax(target));
                }
                if let Some(unit_msr) = self.exec1(s!("ioctl_read_msr"), MSR_INTEL_RAPL_POWER_UNIT)
                {
                    self.rapl_unit_j = decode_rapl_energy_unit_j(unit_msr);
                }
            }
            CpuVendor::Amd => {
                if let Some(unit_msr) = self.exec1(s!("ioctl_read_msr"), MSR_AMD_RAPL_PWR_UNIT) {
                    self.rapl_unit_j = decode_rapl_energy_unit_j(unit_msr);
                }
            }
            CpuVendor::Other => {}
        }
    }

    fn sample(&mut self) -> (Option<f32>, u32, Option<f32>, u32, bool, bool) {
        match self.vendor {
            CpuVendor::Intel => {
                if self.intel_tjmax.is_none() {
                    if let Some(target) =
                        self.exec1(s!("ioctl_read_msr"), MSR_IA32_TEMPERATURE_TARGET)
                    {
                        self.intel_tjmax = Some(decode_intel_tjmax(target));
                    }
                }
                if self.rapl_unit_j.is_none() {
                    if let Some(unit_msr) =
                        self.exec1(s!("ioctl_read_msr"), MSR_INTEL_RAPL_POWER_UNIT)
                    {
                        self.rapl_unit_j = decode_rapl_energy_unit_j(unit_msr);
                    }
                }
                let tjmax = self.intel_tjmax.unwrap_or(100.0);
                let pkg_msr = self.exec1(s!("ioctl_read_msr"), MSR_IA32_PACKAGE_THERM_STATUS);
                let core_msr = if pkg_msr
                    .and_then(|v| decode_intel_dts_temp(v, tjmax))
                    .is_some()
                {
                    None
                } else {
                    self.exec1(s!("ioctl_read_msr"), MSR_IA32_THERM_STATUS)
                };
                let temp = pkg_msr
                    .and_then(|v| decode_intel_dts_temp(v, tjmax))
                    .or_else(|| core_msr.and_then(|v| decode_intel_dts_temp(v, tjmax)));
                let (thermal, prochot) = pkg_msr
                    .or(core_msr)
                    .map(decode_intel_thermal_flags)
                    .unwrap_or((false, false));
                let temp_src = if temp.is_some() {
                    TEMP_SRC_PAWNIO_INTEL_MSR
                } else {
                    0
                };
                let power = self.sample_rapl_msr(MSR_INTEL_PKG_ENERGY_STATUS);
                let power_src = if power.is_some() {
                    POWER_SRC_PAWNIO_RAPL
                } else {
                    0
                };
                (temp, temp_src, power, power_src, thermal, prochot)
            }
            CpuVendor::Amd => {
                let temp = if self.has_smn {
                    self.exec1_smn(AMD_SMU_THM_TCON_CUR_TMP)
                        .and_then(|v| decode_amd_smn_tctl(v as u32, self.amd_tctl_offset))
                } else {
                    None
                };
                let temp_src = if temp.is_some() {
                    TEMP_SRC_PAWNIO_AMD_SMU
                } else {
                    0
                };
                let power = if self.has_msr {
                    self.sample_rapl_msr(MSR_AMD_PKG_ENERGY_STAT)
                } else {
                    None
                };
                let power_src = if power.is_some() {
                    POWER_SRC_PAWNIO_RAPL
                } else {
                    0
                };
                (temp, temp_src, power, power_src, false, false)
            }
            CpuVendor::Other => (None, 0, None, 0, false, false),
        }
    }

    fn sample_rapl_msr(&mut self, msr: u64) -> Option<f32> {
        let unit_j = self.rapl_unit_j?;
        let raw = self.exec1(s!("ioctl_read_msr"), msr)? as u32;
        let now = Instant::now();
        let watts = self.prev_energy.and_then(|(prev, prev_at)| {
            let dt = now.saturating_duration_since(prev_at).as_secs_f64();
            decode_rapl_watts_delta(prev, raw, unit_j, dt)
        });
        self.prev_energy = Some((raw, now));
        watts
    }
}

type IpgInitFn = unsafe extern "C" fn() -> bool;
type IpgShutdownFn = unsafe extern "C" fn();
type IpgReadSampleFn = unsafe extern "C" fn() -> bool;
type IpgGetTempFn = unsafe extern "C" fn(i32, *mut i32) -> bool;
type IpgGetNumMsrsFn = unsafe extern "C" fn(*mut i32) -> bool;
type IpgGetMsrNameFn = unsafe extern "C" fn(i32, *mut c_char) -> bool;
type IpgGetMsrFuncFn = unsafe extern "C" fn(i32, *mut i32) -> bool;
type IpgGetPowerDataFn = unsafe extern "C" fn(i32, i32, *mut f64, *mut i32) -> bool;

struct IntelPowerGadgetHandle {
    lib: HMODULE,
    shutdown: Option<IpgShutdownFn>,
    read_sample: IpgReadSampleFn,
    get_temp: IpgGetTempFn,
    get_power: Option<IpgGetPowerDataFn>,
    pkg_msr_ix: Option<i32>,
}

unsafe impl Send for IntelPowerGadgetHandle {}

impl Drop for IntelPowerGadgetHandle {
    fn drop(&mut self) {
        unsafe {
            if let Some(shutdown_fn) = self.shutdown {
                shutdown_fn();
            }
            if !self.lib.is_invalid() {
                let _ = FreeLibrary(self.lib);
            }
        }
    }
}

fn find_ipg_dll() -> Option<PathBuf> {
    if let Some(ipg) = std::env::var_os("IPG_Dir") {
        let p = Path::new(&ipg).join("EnergyLib64.dll");
        if omnimeter_ipc::trust::verify_executable_trust(&p, false).is_ok() {
            return Some(p);
        }
    }
    for env_key in ["ProgramW6432", "ProgramFiles"] {
        if let Some(pf) = std::env::var_os(env_key) {
            let intel_dir = Path::new(&pf).join("Intel");
            for sub in [
                "Power Gadget 3.7",
                "Power Gadget 3.6",
                "Power Gadget 3.5",
                "Power Gadget 3.0",
            ] {
                let p = intel_dir.join(sub).join("EnergyLib64.dll");
                if omnimeter_ipc::trust::is_safe_local_executable(&p).is_ok() {
                    return Some(p);
                }
            }
        }
    }
    None
}

impl IntelPowerGadgetHandle {
    fn try_open() -> Option<Self> {
        let path = find_ipg_dll()?;
        let lib =
            unsafe { LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, Default::default()) }
                .ok()?;
        let (
            init_fn,
            shutdown_fn,
            read_fn,
            temp_fn,
            num_msrs_fn,
            msr_name_fn,
            msr_func_fn,
            power_fn,
        ) = unsafe {
            let Some(p_init) = GetProcAddress(lib, s!("IntelEnergyLibInitialize")) else {
                let _ = FreeLibrary(lib);
                return None;
            };
            let Some(p_read) = GetProcAddress(lib, s!("ReadSample")) else {
                let _ = FreeLibrary(lib);
                return None;
            };
            let Some(p_temp) = GetProcAddress(lib, s!("GetTemperature")) else {
                let _ = FreeLibrary(lib);
                return None;
            };
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgInitFn>(p_init),
                GetProcAddress(lib, s!("IntelEnergyLibShutdown")).map(|p| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgShutdownFn>(p)
                }),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgReadSampleFn>(
                    p_read,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgGetTempFn>(p_temp),
                GetProcAddress(lib, s!("GetNumMsrs")).map(|p| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgGetNumMsrsFn>(p)
                }),
                GetProcAddress(lib, s!("GetMsrName")).map(|p| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgGetMsrNameFn>(p)
                }),
                GetProcAddress(lib, s!("GetMsrFunc")).map(|p| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgGetMsrFuncFn>(p)
                }),
                GetProcAddress(lib, s!("GetPowerData")).map(|p| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, IpgGetPowerDataFn>(
                        p,
                    )
                }),
            )
        };
        if !unsafe { init_fn() } || !unsafe { read_fn() } {
            unsafe {
                if let Some(shutdown_fn) = shutdown_fn {
                    shutdown_fn();
                }
                let _ = FreeLibrary(lib);
            }
            return None;
        }
        let mut pkg_msr_ix = None;
        if let (Some(n_fn), Some(name_fn), Some(func_fn)) = (num_msrs_fn, msr_name_fn, msr_func_fn)
        {
            let mut n = 0i32;
            if unsafe { n_fn(&mut n) } {
                for idx in 0..n.clamp(0, 64) {
                    let mut func_ty = -1i32;
                    let mut name_buf = [0 as c_char; 64];
                    if unsafe { func_fn(idx, &mut func_ty) }
                        && func_ty == 1
                        && unsafe { name_fn(idx, name_buf.as_mut_ptr()) }
                    {
                        let name = unsafe { std::ffi::CStr::from_ptr(name_buf.as_ptr()) }
                            .to_string_lossy()
                            .to_ascii_lowercase();
                        if name.contains("package") || name.contains("processor") {
                            pkg_msr_ix = Some(idx);
                            break;
                        }
                    }
                }
            }
        }
        Some(Self {
            lib,
            shutdown: shutdown_fn,
            read_sample: read_fn,
            get_temp: temp_fn,
            get_power: power_fn,
            pkg_msr_ix,
        })
    }

    fn sample(&mut self) -> (Option<f32>, Option<f32>) {
        if !unsafe { (self.read_sample)() } {
            return (None, None);
        }
        let mut deg_c = 0i32;
        let temp = if unsafe { (self.get_temp)(0, &mut deg_c) } && (5..=130).contains(&deg_c) {
            Some(deg_c as f32)
        } else {
            None
        };
        let power = match (self.get_power, self.pkg_msr_ix) {
            (Some(p_fn), Some(ix)) => {
                let mut results = [0.0f64; 3];
                let mut n = 0i32;
                if unsafe { p_fn(0, ix, results.as_mut_ptr(), &mut n) }
                    && n >= 1
                    && results[0].is_finite()
                    && (0.05..=1000.0).contains(&results[0])
                {
                    Some(results[0] as f32)
                } else {
                    None
                }
            }
            _ => None,
        };
        (temp, power)
    }
}

pub struct CpuTelemetryReader {
    cpu: CpuIdInfo,
    pawnio: Option<PawnIoHandle>,
    pawnio_state: PawnIoDeviceState,
    ipg: Option<IntelPowerGadgetHandle>,
    last_probe_at: Option<Instant>,
}

impl Default for CpuTelemetryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuTelemetryReader {
    pub fn new() -> Self {
        let cpu = detect_cpuid();
        let mut reader = Self {
            cpu,
            pawnio: None,
            pawnio_state: PawnIoDeviceState::NotInstalled,
            ipg: None,
            last_probe_at: None,
        };
        reader.probe_providers();
        reader
    }

    fn probe_providers(&mut self) {
        self.last_probe_at = Some(Instant::now());
        if self.pawnio.is_none() {
            match PawnIoHandle::try_open(&self.cpu) {
                Ok(h) => {
                    self.pawnio_state = PawnIoDeviceState::ModulesLoadedNoReading;
                    self.pawnio = Some(h);
                }
                Err(st) => {
                    self.pawnio_state = st;
                }
            }
        }
        if self.cpu.vendor == CpuVendor::Intel && self.pawnio.is_none() && self.ipg.is_none() {
            self.ipg = IntelPowerGadgetHandle::try_open();
        }
    }

    pub fn sample(&mut self) -> CpuTelemetrySample {
        if self.pawnio.is_none()
            && self.ipg.is_none()
            && self
                .last_probe_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            self.probe_providers();
        }

        if let Some(pawn) = self.pawnio.as_mut() {
            let (temp_c, temp_source, power_w, power_source, thermal_throttle, prochot_active) =
                pawn.sample();
            if temp_c.is_some() || power_w.is_some() {
                return CpuTelemetrySample {
                    temp_c,
                    temp_source,
                    power_w,
                    power_source,
                    diag_code: DIAG_NONE,
                    thermal_throttle,
                    prochot_active,
                };
            }
            // Drop dead/stale PawnIO handle if both temperature & power vanish (e.g. sleep/wake) so probe retries cleanly.
            self.pawnio = None;
        }

        if let Some(ipg) = self.ipg.as_mut() {
            let (temp_c, power_w) = ipg.sample();
            if temp_c.is_some() || power_w.is_some() {
                return CpuTelemetrySample {
                    temp_c,
                    temp_source: if temp_c.is_some() {
                        TEMP_SRC_INTEL_POWER_GADGET
                    } else {
                        0
                    },
                    power_w,
                    power_source: if power_w.is_some() {
                        POWER_SRC_INTEL_POWER_GADGET
                    } else {
                        0
                    },
                    diag_code: DIAG_NONE,
                    thermal_throttle: false,
                    prochot_active: false,
                };
            }
        }

        let diag_code = match self.pawnio_state {
            PawnIoDeviceState::AccessDenied => DIAG_PAWNIO_ACCESS_DENIED,
            PawnIoDeviceState::Accessible => DIAG_PAWNIO_MODULES_MISSING,
            PawnIoDeviceState::ModulesLoadedNoReading => DIAG_NONE,
            PawnIoDeviceState::NotInstalled => DIAG_DRIVER_MISSING,
        };
        CpuTelemetrySample {
            diag_code,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_intel_tjmax_and_dts_package_temperature() {
        // TjMax = 100°C in bits [23:16], valid bit 31 = 1, readout offset = 37°C -> 63°C
        let target_msr = 100u64 << 16;
        let tjmax = decode_intel_tjmax(target_msr);
        assert_eq!(tjmax, 100.0);

        let therm_msr = (1u64 << 31) | (37u64 << 16);
        assert_eq!(decode_intel_dts_temp(therm_msr, tjmax), Some(63.0));

        // Reading Valid bit clear -> invalid
        assert_eq!(decode_intel_dts_temp(37u64 << 16, tjmax), None);

        // Out-of-range TjMax falls back safely to 100°C
        assert_eq!(decode_intel_tjmax(0), 100.0);
    }

    #[test]
    fn decodes_amd_smn_tctl_and_sku_offsets() {
        // 74.0°C = 592 * 0.125 -> 592 << 21
        let reg_74c = 592u32 << 21;
        assert_eq!(decode_amd_smn_tctl(reg_74c, 0.0), Some(74.0));

        // Bit 19 set -> -49°C range offset: (600 * 0.125) - 49.0 = 26.0°C
        let reg_range = (600u32 << 21) | (1u32 << 19);
        assert_eq!(decode_amd_smn_tctl(reg_range, 0.0), Some(26.0));

        // Ryzen 7 1800X (Family 0x17) applies 20°C Tctl->Tdie offset; Ryzen 5 5600H (Family 0x19) = 0°C
        assert_eq!(
            amd_tctl_offset_c(0x17, "AMD Ryzen 7 1800X Eight-Core Processor"),
            20.0
        );
        assert_eq!(
            amd_tctl_offset_c(0x17, "AMD Ryzen Threadripper 1950X"),
            27.0
        );
        assert_eq!(
            amd_tctl_offset_c(0x19, "AMD Ryzen 5 5600H with Radeon Graphics"),
            0.0
        );
        assert_eq!(decode_amd_smn_tctl(reg_74c, 20.0), Some(54.0));
        assert_eq!(decode_amd_smn_tctl(u32::MAX, 0.0), None);
    }

    #[test]
    fn decodes_rapl_msr_energy_units_and_wraparound_watts() {
        // ESU = 14 => 0.5^14 J (~61.035 uJ) per tick, common on Intel Core & AMD Zen
        let unit_msr = 14u64 << 8;
        let unit_j = decode_rapl_energy_unit_j(unit_msr).unwrap();
        let expected_ticks = (15.0 * 2.0 / unit_j).round() as u32;
        let watts =
            decode_rapl_watts_delta(u32::MAX - 99, expected_ticks.wrapping_sub(100), unit_j, 2.0)
                .unwrap();
        assert!((watts - 15.0).abs() < 0.05);
    }

    #[test]
    fn cpuid_detects_supported_x86_vendor_and_brand() {
        let info = detect_cpuid();
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        {
            assert_ne!(info.vendor, CpuVendor::Other);
            assert!(info.family > 0);
            assert!(!info.brand.is_empty());
        }
    }
}
