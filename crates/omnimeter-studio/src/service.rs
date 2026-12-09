use omnimeter_ipc::service_table::{SERVICE_EXE, SERVICE_NAME};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

pub(crate) fn is_telemetry_service_running() -> (bool, bool) {
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else {
            return (false, false);
        };
        let svc = OpenServiceW(scm, SERVICE_NAME, SERVICE_QUERY_STATUS);
        let res = match svc {
            Ok(h) => {
                let mut st = SERVICE_STATUS::default();
                let running = QueryServiceStatus(h, &mut st).is_ok() && st.dwCurrentState == SERVICE_RUNNING;
                let _ = CloseServiceHandle(h);
                (true, running)
            }
            Err(_) => (false, false),
        };
        let _ = CloseServiceHandle(scm);
        res
    }
}

fn run_service_action(args: PCWSTR, require_local: bool) -> Result<(), String> {
    let local_exe = omnimeter_core::sys::exe_path()
        .parent()
        .map(|d| d.join(SERVICE_EXE))
        .unwrap_or_else(|| SERVICE_EXE.into());
    let installed_exe = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(|p| std::path::PathBuf::from(p).join("OmniMeter").join(SERVICE_EXE));
    let exe = if local_exe.exists() {
        local_exe
    } else if !require_local && installed_exe.as_ref().is_some_and(|p| p.exists()) {
        installed_exe.unwrap()
    } else {
        local_exe
    };
    if require_local && !exe.exists() {
        return Err(format!("Service binary missing: {}", exe.display()));
    }
    let file = HSTRING::from(exe.as_os_str());
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: args,
            nShow: 0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|_| "Administrator approval declined".to_string())?;
        if !info.hProcess.is_invalid() {
            let _ = WaitForSingleObject(info.hProcess, INFINITE);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
            if code != 0 {
                return Err(format!("Service command exited with code {code}"));
            }
        }
    }
    Ok(())
}

pub(crate) fn manage_service_elevated(install: bool) -> Result<(), String> {
    let args = if install { w!("--install") } else { w!("--uninstall") };
    run_service_action(args, install)
}

pub(crate) fn start_service_elevated() -> Result<(), String> {
    run_service_action(w!("--start"), false)
}

