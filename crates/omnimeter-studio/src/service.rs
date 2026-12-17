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
                let running =
                    QueryServiceStatus(h, &mut st).is_ok() && st.dwCurrentState == SERVICE_RUNNING;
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
        .map(|p| {
            std::path::PathBuf::from(p)
                .join("OmniMeter")
                .join(SERVICE_EXE)
        });
    let (service_exists, _) = is_telemetry_service_running();

    // Always prefer the ACL-protected Program Files binary once the service is installed.
    let exe = if require_local {
        if !local_exe.exists() {
            return Err(format!("Service binary missing: {}", local_exe.display()));
        }
        let meta = std::fs::symlink_metadata(&local_exe)
            .map_err(|e| format!("Service binary unreadable: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err("Refusing symlinked service binary".into());
        }
        local_exe
            .canonicalize()
            .map_err(|e| format!("Invalid service binary path: {e}"))?
    } else if installed_exe.as_ref().is_some_and(|p| p.is_file()) {
        let p = installed_exe.unwrap();
        let meta = std::fs::symlink_metadata(&p)
            .map_err(|e| format!("Installed service unreadable: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err("Refusing symlinked installed service binary".into());
        }
        p
    } else if !service_exists && local_exe.is_file() {
        let meta = std::fs::symlink_metadata(&local_exe)
            .map_err(|e| format!("Service binary unreadable: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err("Refusing symlinked service binary".into());
        }
        local_exe
    } else {
        return Err("Protected Program Files telemetry service binary was not found".into());
    };
    if !omnimeter_core::security::has_valid_pe_headers(&exe).unwrap_or(false) {
        return Err("Telemetry service executable failed PE header validation".into());
    }
    const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100u32 as i32;
    match omnimeter_core::security::verify_authenticode_signature(&exe) {
        omnimeter_core::security::AuthenticodeStatus::TrustedPublisher => {
            if let Ok(sha) = omnimeter_core::security::sha256_file(&exe) {
                omnimeter_core::sys::log(&format!(
                    "Verified signed service binary {} (sha256: {sha})",
                    exe.display()
                ));
            }
        }
        omnimeter_core::security::AuthenticodeStatus::UnsignedOrUntrusted(code) => {
            if code != TRUST_E_NOSIGNATURE {
                return Err(format!(
                    "Telemetry service Authenticode verification rejected (0x{:08x})",
                    code as u32
                ));
            }
            if let Ok(sha) = omnimeter_core::security::sha256_file(&exe) {
                omnimeter_core::sys::log(&format!(
                    "Launching unsigned local service binary {} (sha256: {sha})",
                    exe.display()
                ));
            }
        }
        omnimeter_core::security::AuthenticodeStatus::Unavailable(_) => {}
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
    let args = if install {
        w!("--install")
    } else {
        w!("--uninstall")
    };
    run_service_action(args, install)
}

pub(crate) fn start_service_elevated() -> Result<(), String> {
    run_service_action(w!("--start"), false)
}

pub(crate) fn configure_lan_policy_elevated(
    include_cgnat: bool,
    cidrs: &str,
) -> Result<(), String> {
    let params = HSTRING::from(format!(
        "--configure-lan {} \"{}\"",
        u8::from(include_cgnat),
        cidrs.replace('"', "")
    ));
    run_service_action(PCWSTR(params.as_ptr()), false)
}

/// Runs built-in Windows `powercfg /srumutil /output <csv> /csv` with elevation to capture OS SRUM baseline data.
pub(crate) fn run_srumutil_elevated(out_csv: &std::path::Path) -> Result<(), String> {
    let args = HSTRING::from(format!("/srumutil /output \"{}\" /csv", out_csv.display()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: w!("powercfg.exe"),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "Administrator approval declined".to_string())?;
        if !info.hProcess.is_invalid() {
            let _ = WaitForSingleObject(info.hProcess, INFINITE);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
            if code != 0 {
                return Err(format!("powercfg /srumutil exited with code {code}"));
            }
        }
    }
    Ok(())
}
