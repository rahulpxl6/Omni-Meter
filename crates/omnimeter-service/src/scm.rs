//! Service Control Manager integration for `OmniMeterTelemetry`.

use omnimeter_ipc::service_table::{SERVICE_EXE, SERVICE_NAME};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_DOES_NOT_EXIST, NO_ERROR};
use windows::Win32::System::Services::*;

pub static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicIsize = AtomicIsize::new(0);
static CHECKPOINT: AtomicU32 = AtomicU32::new(1);

const DISPLAY: PCWSTR = w!("OmniMeter Telemetry Service");
const DESCRIPTION: &str = "Collects per-process network, disk, and frame timing telemetry for OmniMeter. \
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
    let Ok(h) = RegisterServiceCtrlHandlerExW(SERVICE_NAME, Some(handler), None) else { return };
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

fn stop_and_wait(svc: &Handle) {
    unsafe {
        let mut st = SERVICE_STATUS::default();
        let _ = ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st);
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            if QueryServiceStatus(svc.0, &mut st).is_err() || st.dwCurrentState == SERVICE_STOPPED {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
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

fn try_install() -> Result<(), u32> {
    unsafe {
        let scm = Handle(
            OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)
                .map_err(|e| err_code(&e))?,
        );
        let existing = OpenServiceW(scm.0, SERVICE_NAME, SERVICE_ALL_ACCESS).ok().map(Handle);
        if let Some(svc) = &existing {
            stop_and_wait(svc);
        }
        let dir = install_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
        let target = dir.join(SERVICE_EXE);
        let source = std::env::current_exe().map_err(|_| 2u32)?;
        if source.canonicalize().ok() != target.canonicalize().ok() {
            for tries in 0..20 {
                match std::fs::copy(&source, &target) {
                    Ok(_) => break,
                    Err(_) if tries < 19 => std::thread::sleep(Duration::from_millis(250)),
                    Err(e) => return Err(e.raw_os_error().unwrap_or(5) as u32),
                }
            }
        }
        let command = HSTRING::from(format!("\"{}\"", target.display()));
        let svc = match existing {
            Some(svc) => {
                ChangeServiceConfigW(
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
                .map_err(|e| err_code(&e))?;
                svc
            }
            None => Handle(
                CreateServiceW(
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
                .map_err(|e| err_code(&e))?,
            ),
        };

        let mut desc: Vec<u16> = DESCRIPTION.encode_utf16().chain(std::iter::once(0)).collect();
        let info = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(desc.as_mut_ptr()) };
        let _ = ChangeServiceConfig2W(svc.0, SERVICE_CONFIG_DESCRIPTION, Some(&info as *const _ as *const _));

        let mut privs: Vec<u16> = "SeCreateGlobalPrivilege\0SeChangeNotifyPrivilege\0\0".encode_utf16().collect();
        let pinfo = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(privs.as_mut_ptr()) };
        let _ = ChangeServiceConfig2W(svc.0, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, Some(&pinfo as *const _ as *const _));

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
        let _ = ChangeServiceConfig2W(svc.0, SERVICE_CONFIG_FAILURE_ACTIONS, Some(&fail_cfg as *const _ as *const _));

        StartServiceW(svc.0, None).map_err(|e| err_code(&e))?;
        Ok(())
    }
}

pub fn uninstall() -> u32 {
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map(Handle) else {
            return 5;
        };
        match OpenServiceW(scm.0, SERVICE_NAME, SERVICE_STOP | SERVICE_QUERY_STATUS | 0x0001_0000) {
            Ok(h) => {
                let svc = Handle(h);
                stop_and_wait(&svc);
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
    let _ = std::fs::remove_dir(&dir);
    0
}
