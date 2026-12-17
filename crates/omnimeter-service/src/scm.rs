//! Service Control Manager integration for `OmniMeterTelemetry`.

use omnimeter_ipc::service_table::{SERVICE_EXE, SERVICE_NAME};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GetLastError, LocalFree, ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_CANNOT_ACCEPT_CTRL,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, HLOCAL, NO_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{SetFileSecurityW, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Services::*;

pub static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicIsize = AtomicIsize::new(0);
static CHECKPOINT: AtomicU32 = AtomicU32::new(1);

const DISPLAY: PCWSTR = w!("OmniMeter Telemetry Service");
const DESCRIPTION: &str = "Collects session-isolated per-process internet and DXGI Present timing telemetry for OmniMeter. \
Runs as Local Service with minimal privileges and exposes read-only byte counters.";

fn report(state: SERVICE_STATUS_CURRENT_STATE, exit: u32) {
    let pending = matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING);
    let checkpoint = if pending {
        CHECKPOINT.fetch_add(1, Ordering::Relaxed)
    } else {
        CHECKPOINT.store(1, Ordering::Relaxed);
        0
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: exit,
        dwCheckPoint: checkpoint,
        dwWaitHint: if pending { 5000 } else { 0 },
        ..Default::default()
    };
    let h = SERVICE_STATUS_HANDLE(STATUS.load(Ordering::Acquire) as *mut _);
    unsafe {
        let _ = SetServiceStatus(h, &status);
    }
}

unsafe extern "system" fn handler(
    control: u32,
    _: u32,
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            report(SERVICE_STOP_PENDING, 0);
            STOP.store(true, Ordering::Release);
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

fn mark_running() {
    report(SERVICE_RUNNING, 0);
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    let Ok(h) = RegisterServiceCtrlHandlerExW(SERVICE_NAME, Some(handler), None) else {
        return;
    };
    STATUS.store(h.0 as isize, Ordering::Release);
    report(SERVICE_START_PENDING, 0);
    let exit = crate::run(&STOP, None, Some(mark_running));
    report(SERVICE_STOPPED, exit);
}

pub fn dispatch() -> bool {
    let mut name: Vec<u16> = "OmniMeterTelemetry\0".encode_utf16().collect();
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()).is_ok() }
}

fn install_dir() -> PathBuf {
    let base = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .unwrap_or_else(|| "C:\\Program Files".into());
    PathBuf::from(base).join("OmniMeter")
}

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn err_code(e: &windows::core::Error) -> u32 {
    (e.code().0 as u32) & 0xFFFF
}

fn stop_and_wait(svc: &Handle) -> Result<(), u32> {
    unsafe {
        let mut st = SERVICE_STATUS::default();
        if QueryServiceStatus(svc.0, &mut st).is_ok() && st.dwCurrentState == SERVICE_STOPPED {
            return Ok(());
        }
        let ctrl_until = Instant::now() + Duration::from_secs(6);
        loop {
            match ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st) {
                Ok(()) => break,
                Err(e) if err_code(&e) == ERROR_SERVICE_NOT_ACTIVE.0 => return Ok(()),
                Err(e)
                    if err_code(&e) == ERROR_SERVICE_CANNOT_ACCEPT_CTRL.0
                        && Instant::now() < ctrl_until =>
                {
                    if QueryServiceStatus(svc.0, &mut st).is_ok()
                        && st.dwCurrentState == SERVICE_STOPPED
                    {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(err_code(&e)),
            }
        }
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            QueryServiceStatus(svc.0, &mut st).map_err(|e| err_code(&e))?;
            if st.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(1460) // ERROR_TIMEOUT
    }
}

fn harden_path_acl(path: &std::path::Path) -> Result<(), u32> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)(A;OICI;GRGX;;;LS)(A;OICI;GRGX;;;AU)"),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| err_code(&e))?;
        let wp = HSTRING::from(path.as_os_str());
        let res = SetFileSecurityW(&wp, DACL_SECURITY_INFORMATION, sd);
        let err = if res.as_bool() { 0 } else { GetLastError().0 };
        let _ = LocalFree(HLOCAL(sd.0));
        if err == 0 {
            Ok(())
        } else {
            Err(err)
        }
    }
}

pub fn configure_lan_policy(include_cgnat: bool, cidrs: &str) -> u32 {
    unsafe {
        let mut key = HKEY::default();
        let create_err = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\OmniMeter\\Telemetry"),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if create_err.0 != 0 {
            return create_err.0;
        }
        let val = u32::from(include_cgnat);
        let r1 = RegSetValueExW(
            key,
            w!("TreatCgnatAsLan"),
            0,
            REG_DWORD,
            Some(&val.to_le_bytes()),
        );
        let wide: Vec<u16> = cidrs
            .trim()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let r2 = RegSetValueExW(key, w!("LanCidrs"), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        if r1.0 != 0 {
            return r1.0;
        }
        r2.0
    }
}

pub fn install() -> u32 {
    match try_install() {
        Ok(()) => 0,
        Err(e) => e,
    }
}

pub fn start() -> u32 {
    unsafe {
        let scm = match Handle::open_connect() {
            Ok(s) => s,
            Err(code) => return code,
        };
        match OpenServiceW(scm.0, SERVICE_NAME, SERVICE_START | SERVICE_QUERY_STATUS) {
            Ok(h) => {
                let svc = Handle(h);
                let mut st = SERVICE_STATUS::default();
                if QueryServiceStatus(svc.0, &mut st).is_ok() {
                    if st.dwCurrentState == SERVICE_RUNNING {
                        return 0;
                    }
                    if st.dwCurrentState == SERVICE_STOP_PENDING {
                        let until = Instant::now() + Duration::from_secs(10);
                        while Instant::now() < until {
                            std::thread::sleep(Duration::from_millis(150));
                            if QueryServiceStatus(svc.0, &mut st).is_err()
                                || st.dwCurrentState == SERVICE_STOPPED
                            {
                                break;
                            }
                        }
                    }
                }
                match StartServiceW(svc.0, None) {
                    Ok(()) => 0,
                    Err(e) => err_code(&e),
                }
            }
            Err(e) if err_code(&e) == ERROR_SERVICE_DOES_NOT_EXIST.0 => install(),
            Err(e) => err_code(&e),
        }
    }
}

impl Handle {
    fn open_connect() -> Result<Self, u32> {
        unsafe {
            OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)
                .map(Handle)
                .map_err(|e| err_code(&e))
        }
    }
}

unsafe fn rollback_service_binary(
    replaced_from_backup: bool,
    backup: &std::path::Path,
    target: &std::path::Path,
) {
    if replaced_from_backup && backup.exists() {
        let bak_w = HSTRING::from(backup.as_os_str());
        let dst_w = HSTRING::from(target.as_os_str());
        for attempt in 0..5 {
            if MoveFileExW(
                &bak_w,
                &dst_w,
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
            .is_ok()
            {
                break;
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

struct ServiceConfigBackup {
    service_type: ENUM_SERVICE_TYPE,
    start_type: SERVICE_START_TYPE,
    error_control: SERVICE_ERROR,
    binary_path: Vec<u16>,
    load_order_group: Vec<u16>,
    dependencies: Vec<u16>,
    start_name: Vec<u16>,
    display_name: Vec<u16>,
    description: Option<Vec<u16>>,
}

unsafe fn wide_z(ptr: PWSTR) -> Vec<u16> {
    if ptr.is_null() {
        return Vec::new();
    }
    let mut len = 0usize;
    while len < 4096 && *ptr.0.add(len) != 0 {
        len += 1;
    }
    let mut out = std::slice::from_raw_parts(ptr.0, len).to_vec();
    out.push(0);
    out
}

unsafe fn wide_zz(ptr: PWSTR) -> Vec<u16> {
    if ptr.is_null() {
        return Vec::new();
    }
    let mut len = 0usize;
    while len + 1 < 4096 {
        if *ptr.0.add(len) == 0 && *ptr.0.add(len + 1) == 0 {
            let mut out = std::slice::from_raw_parts(ptr.0, len + 2).to_vec();
            if out.len() < 2 {
                out.resize(2, 0);
            }
            return out;
        }
        len += 1;
    }
    Vec::new()
}

unsafe fn snapshot_service_config(svc: &Handle) -> Option<ServiceConfigBackup> {
    let mut needed = 0u32;
    let _ = QueryServiceConfigW(svc.0, None, 0, &mut needed);
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    let cfg_ptr = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
    if QueryServiceConfigW(svc.0, Some(cfg_ptr), needed, &mut needed).is_err() {
        return None;
    }
    let cfg = &*cfg_ptr;
    let mut desc_needed = 0u32;
    let _ = QueryServiceConfig2W(svc.0, SERVICE_CONFIG_DESCRIPTION, None, &mut desc_needed);
    let description = if desc_needed > 0 {
        let mut dbuf = vec![0u64; (desc_needed as usize).div_ceil(8)];
        let slice =
            std::slice::from_raw_parts_mut(dbuf.as_mut_ptr() as *mut u8, desc_needed as usize);
        if QueryServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(slice),
            &mut desc_needed,
        )
        .is_ok()
        {
            let d = &*(dbuf.as_ptr() as *const SERVICE_DESCRIPTIONW);
            (!d.lpDescription.is_null()).then(|| wide_z(d.lpDescription))
        } else {
            None
        }
    } else {
        None
    };
    Some(ServiceConfigBackup {
        service_type: cfg.dwServiceType,
        start_type: cfg.dwStartType,
        error_control: cfg.dwErrorControl,
        binary_path: wide_z(cfg.lpBinaryPathName),
        load_order_group: wide_z(cfg.lpLoadOrderGroup),
        dependencies: wide_zz(cfg.lpDependencies),
        start_name: wide_z(cfg.lpServiceStartName),
        display_name: wide_z(cfg.lpDisplayName),
        description,
    })
}

unsafe fn restore_service_config(svc: &Handle, backup: Option<&ServiceConfigBackup>) {
    let Some(b) = backup else {
        return;
    };
    let to_pcwstr = |v: &[u16]| {
        if v.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(v.as_ptr())
        }
    };
    let _ = ChangeServiceConfigW(
        svc.0,
        b.service_type,
        b.start_type,
        b.error_control,
        to_pcwstr(&b.binary_path),
        to_pcwstr(&b.load_order_group),
        None,
        to_pcwstr(&b.dependencies),
        to_pcwstr(&b.start_name),
        PCWSTR::null(),
        to_pcwstr(&b.display_name),
    );
    if let Some(desc) = &b.description {
        let mut copy = desc.clone();
        let info = SERVICE_DESCRIPTIONW {
            lpDescription: PWSTR(copy.as_mut_ptr()),
        };
        let _ = ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(&info as *const _ as *const _),
        );
    }
}

unsafe fn rollback_service_creation(created_new: bool, svc: &Handle) {
    if created_new {
        let _ = DeleteService(svc.0);
    }
}

fn try_install() -> Result<(), u32> {
    unsafe {
        let scm = Handle(
            OpenSCManagerW(
                PCWSTR::null(),
                PCWSTR::null(),
                SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE,
            )
            .map_err(|e| err_code(&e))?,
        );
        let existing = OpenServiceW(scm.0, SERVICE_NAME, SERVICE_ALL_ACCESS)
            .ok()
            .map(Handle);
        let prev_config = existing
            .as_ref()
            .and_then(|svc| snapshot_service_config(svc));
        if let Some(svc) = &existing {
            stop_and_wait(svc)?;
        }
        let dir = install_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
        harden_path_acl(&dir)?;
        let target = dir.join(SERVICE_EXE);
        let backup = dir.join("omnimeter-service.exe.bak");
        let staged = dir.join("omnimeter-service.exe.new");
        let source = std::env::current_exe().map_err(|_| 2u32)?;
        if omnimeter_ipc::trust::verify_executable_trust(&source, false).is_err() {
            return Err(193);
        }
        let mut replaced_from_backup = false;
        if source.canonicalize().ok() != target.canonicalize().ok() {
            std::fs::copy(&source, &staged).map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
            harden_path_acl(&staged)?;
            if omnimeter_ipc::trust::verify_executable_trust(&staged, false).is_err() {
                let _ = std::fs::remove_file(&staged);
                return Err(193);
            }
            let _ = std::fs::remove_file(&backup);
            if target.exists() {
                std::fs::copy(&target, &backup)
                    .map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
                replaced_from_backup = true;
            }
            let src_w = HSTRING::from(staged.as_os_str());
            let dst_w = HSTRING::from(target.as_os_str());
            let mut moved = false;
            let mut last_err = 5u32;
            for tries in 0..20 {
                if MoveFileExW(
                    &src_w,
                    &dst_w,
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
                .is_ok()
                {
                    moved = true;
                    break;
                }
                last_err = windows::Win32::Foundation::GetLastError().0;
                if tries < 19 {
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            if !moved {
                let _ = std::fs::remove_file(&staged);
                let _ = std::fs::remove_file(&backup);
                return Err(last_err);
            }
            if let Err(code) = harden_path_acl(&target) {
                rollback_service_binary(replaced_from_backup, &backup, &target);
                return Err(code);
            }
            if omnimeter_ipc::trust::verify_executable_trust(&target, false).is_err() {
                rollback_service_binary(replaced_from_backup, &backup, &target);
                return Err(193);
            }
        }
        let created_new = existing.is_none();
        let command = HSTRING::from(format!("\"{}\"", target.display()));
        let svc_res: Result<Handle, u32> = match existing {
            Some(svc) => ChangeServiceConfigW(
                svc.0,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_AUTO_START,
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                &command,
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                w!("NT AUTHORITY\\LocalService"),
                PCWSTR::null(),
                DISPLAY,
            )
            .map(|()| svc)
            .map_err(|e| err_code(&e)),
            None => CreateServiceW(
                scm.0,
                SERVICE_NAME,
                DISPLAY,
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                &command,
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                w!("NT AUTHORITY\\LocalService"),
                PCWSTR::null(),
            )
            .map(Handle)
            .map_err(|e| err_code(&e)),
        };
        let svc = match svc_res {
            Ok(s) => s,
            Err(code) => {
                rollback_service_binary(replaced_from_backup, &backup, &target);
                return Err(code);
            }
        };

        let rollback_upgrade = |svc: &Handle| {
            if created_new {
                rollback_service_creation(true, svc);
            } else {
                restore_service_config(svc, prev_config.as_ref());
            }
            rollback_service_binary(replaced_from_backup, &backup, &target);
        };

        let mut desc: Vec<u16> = DESCRIPTION
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let info = SERVICE_DESCRIPTIONW {
            lpDescription: PWSTR(desc.as_mut_ptr()),
        };
        if let Err(e) = ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(&info as *const _ as *const _),
        ) {
            rollback_upgrade(&svc);
            return Err(err_code(&e));
        }

        let mut privs: Vec<u16> = "SeCreateGlobalPrivilege\0SeChangeNotifyPrivilege\0\0"
            .encode_utf16()
            .collect();
        let pinfo = SERVICE_REQUIRED_PRIVILEGES_INFOW {
            pmszRequiredPrivileges: PWSTR(privs.as_mut_ptr()),
        };
        if let Err(e) = ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            Some(&pinfo as *const _ as *const _),
        ) {
            rollback_upgrade(&svc);
            return Err(err_code(&e));
        }

        let mut actions = [
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 3_000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 10_000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 30_000,
            },
        ];
        let fail_cfg = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 86_400,
            lpRebootMsg: PWSTR::null(),
            lpCommand: PWSTR::null(),
            cActions: actions.len() as u32,
            lpsaActions: actions.as_mut_ptr(),
        };
        if let Err(e) = ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some(&fail_cfg as *const _ as *const _),
        ) {
            rollback_upgrade(&svc);
            return Err(err_code(&e));
        }

        if let Err(e) = StartServiceW(svc.0, None) {
            let code = err_code(&e);
            rollback_upgrade(&svc);
            return Err(code);
        }
        let _ = std::fs::remove_file(&backup);
        Ok(())
    }
}

pub fn uninstall() -> u32 {
    unsafe {
        let scm = match OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) {
            Ok(h) => Handle(h),
            Err(e) => return err_code(&e),
        };
        match OpenServiceW(
            scm.0,
            SERVICE_NAME,
            SERVICE_STOP | SERVICE_QUERY_STATUS | 0x0001_0000,
        ) {
            Ok(h) => {
                let svc = Handle(h);
                if let Err(code) = stop_and_wait(&svc) {
                    return code;
                }
                if let Err(e) = DeleteService(svc.0) {
                    return err_code(&e);
                }
            }
            Err(e) if err_code(&e) == ERROR_SERVICE_DOES_NOT_EXIST.0 => {}
            Err(e) => return err_code(&e),
        }
    }
    let dir = install_dir();
    let target = dir.join(SERVICE_EXE);
    for _ in 0..20 {
        if !target.exists() || std::fs::remove_file(&target).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if target.exists() {
        return 5;
    }
    let _ = std::fs::remove_file(dir.join("omnimeter-service.exe.bak"));
    let _ = std::fs::remove_file(dir.join("omnimeter-service.exe.new"));
    let _ = std::fs::remove_dir(&dir);
    0
}
