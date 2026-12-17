//! Binary path safety, PE header validation, and offline Authenticode signature verification.
//!
//! Shared between the unprivileged Studio UI (pre-UAC checks) and the elevated
//! `omnimeter-service` installer (pre-copy and post-copy verification).

use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::core::{s, w, GUID, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// `WinVerifyTrust` return status indicating no signature was present on the binary.
pub const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100u32 as i32;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticodeStatus {
    TrustedPublisher,
    UnsignedOrUntrusted(i32),
    Unavailable(String),
}

impl AuthenticodeStatus {
    pub fn is_trusted(&self) -> bool {
        matches!(self, Self::TrustedPublisher)
    }
}

#[repr(C)]
struct WintrustFileInfo {
    cb_struct: u32,
    pcwsz_file_path: PCWSTR,
    h_file: HANDLE,
    pg_known_subject: *const GUID,
}

#[repr(C)]
struct WintrustData {
    cb_struct: u32,
    p_policy_callback_data: *mut c_void,
    p_sip_client_data: *mut c_void,
    dw_ui_choice: u32,
    fdw_revocation_checks: u32,
    dw_union_choice: u32,
    p_file: *mut WintrustFileInfo,
    dw_state_action: u32,
    h_wvt_state_data: HANDLE,
    pwsz_url_reference: PCWSTR,
    dw_prov_flags: u32,
    dw_ui_context: u32,
    p_signature_settings: *mut c_void,
}

type WinVerifyTrustFn = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void) -> i32;

struct LibGuard(HMODULE);
impl Drop for LibGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was returned by a successful `LoadLibraryW` call.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

unsafe fn load_sym<T>(lib: HMODULE, name: PCSTR, label: &str) -> Result<T, String> {
    // SAFETY: Caller passes a loaded `HMODULE` and NUL-terminated ASCII export name matching `T`.
    let sym = unsafe { GetProcAddress(lib, name) }
        .ok_or_else(|| format!("Windows trust export missing: {label}"))?;
    // SAFETY: Caller ensures `T` matches the Win32 `stdcall` function prototype for `label`.
    Ok(unsafe { std::mem::transmute_copy::<_, T>(&sym) })
}

/// Ensures `path` points to a local non-reparse regular file (never a UNC share, symlink, or junction).
pub fn is_safe_local_executable(path: &Path) -> Result<(), String> {
    let raw = path.to_string_lossy();
    let raw_lower = raw.to_ascii_lowercase();
    if raw.starts_with("//")
        || raw_lower.starts_with(r"\\?\unc\")
        || (raw.starts_with(r"\\") && !raw_lower.starts_with(r"\\?\"))
    {
        return Err(format!(
            "Refusing remote/UNC executable path: {}",
            path.display()
        ));
    }
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("Executable unreadable ({}): {e}", path.display()))?;
    if meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    {
        return Err(format!(
            "Refusing symlink or reparse-point executable: {}",
            path.display()
        ));
    }
    if !meta.is_file() {
        return Err(format!(
            "Executable path is not a regular file: {}",
            path.display()
        ));
    }
    for anc in path.ancestors().skip(1) {
        if anc.parent().is_none() || anc.as_os_str().is_empty() {
            break;
        }
        if let Ok(pmeta) = std::fs::symlink_metadata(anc) {
            if pmeta.file_type().is_symlink()
                || (pmeta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
            {
                return Err(format!(
                    "Refusing executable inside symlink/reparse directory: {}",
                    anc.display()
                ));
            }
        }
    }
    Ok(())
}

/// Checks DOS (`MZ`) and PE (`PE\0\0`) headers without loading or executing the binary.
pub fn has_valid_pe_headers(path: &Path) -> Result<bool, String> {
    let mut f =
        std::fs::File::open(path).map_err(|e| format!("Cannot inspect {}: {e}", path.display()))?;
    let mut dos = [0u8; 64];
    if f.read_exact(&mut dos).is_err() {
        return Ok(false);
    }
    if &dos[0..2] != b"MZ" {
        return Ok(false);
    }
    let pe_off = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if !(64..4096).contains(&pe_off) {
        return Ok(false);
    }
    if f.seek(SeekFrom::Start(pe_off)).is_err() {
        return Ok(false);
    }
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() {
        return Ok(false);
    }
    Ok(&sig == b"PE\0\0")
}

/// Verifies Authenticode signature trust via `WinVerifyTrust` (`wintrust.dll`) offline.
pub fn verify_authenticode_signature(path: &Path) -> AuthenticodeStatus {
    const WTD_UI_NONE: u32 = 2;
    const WTD_REVOKE_NONE: u32 = 0;
    const WTD_CHOICE_FILE: u32 = 1;
    const WTD_STATEACTION_VERIFY: u32 = 1;
    const WTD_STATEACTION_CLOSE: u32 = 2;
    const WTD_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x0000_1000;
    // `WINTRUST_ACTION_GENERIC_VERIFY_V2` = `{00AAC56B-CD44-11d0-8CC2-00C04FC295EE}`
    const ACTION_GENERIC_VERIFY_V2: GUID =
        GUID::from_u128(0x00AA_C56B_CD44_11D0_8CC2_00C0_4FC2_95EE);

    let Ok(lib) = (unsafe {
        // SAFETY: Loading standard Windows system library `wintrust.dll` explicitly from System32.
        LoadLibraryExW(w!("wintrust.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
    }) else {
        return AuthenticodeStatus::Unavailable("wintrust.dll unavailable".into());
    };
    let _g = LibGuard(lib);
    let Ok(win_verify_trust) = (unsafe {
        // SAFETY: Resolving documented `WinVerifyTrust` export from `wintrust.dll`.
        load_sym::<WinVerifyTrustFn>(lib, s!("WinVerifyTrust"), "WinVerifyTrust")
    }) else {
        return AuthenticodeStatus::Unavailable("WinVerifyTrust export missing".into());
    };

    let wide_path = HSTRING::from(path.as_os_str());
    let mut file_info = WintrustFileInfo {
        cb_struct: std::mem::size_of::<WintrustFileInfo>() as u32,
        pcwsz_file_path: PCWSTR(wide_path.as_ptr()),
        h_file: HANDLE::default(),
        pg_known_subject: std::ptr::null(),
    };
    let mut data = WintrustData {
        cb_struct: std::mem::size_of::<WintrustData>() as u32,
        p_policy_callback_data: std::ptr::null_mut(),
        p_sip_client_data: std::ptr::null_mut(),
        dw_ui_choice: WTD_UI_NONE,
        fdw_revocation_checks: WTD_REVOKE_NONE,
        dw_union_choice: WTD_CHOICE_FILE,
        p_file: &mut file_info,
        dw_state_action: WTD_STATEACTION_VERIFY,
        h_wvt_state_data: HANDLE::default(),
        pwsz_url_reference: PCWSTR::null(),
        dw_prov_flags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        dw_ui_context: 0,
        p_signature_settings: std::ptr::null_mut(),
    };

    // SAFETY: `data` and `ACTION_GENERIC_VERIFY_V2` match Windows `WinVerifyTrust` ABI; always closed below.
    let status = unsafe {
        win_verify_trust(
            INVALID_HANDLE_VALUE,
            &ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast(),
        )
    };
    data.dw_state_action = WTD_STATEACTION_CLOSE;
    // SAFETY: Releases any WinVerifyTrust state handle allocated during the verification call above.
    unsafe {
        let _ = win_verify_trust(
            INVALID_HANDLE_VALUE,
            &ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast(),
        );
    }

    if status == 0 {
        AuthenticodeStatus::TrustedPublisher
    } else {
        AuthenticodeStatus::UnsignedOrUntrusted(status)
    }
}

/// Validates path locality/reparse safety, PE headers, and Authenticode status.
///
/// Rejects tampered/revoked/corrupted signatures (`!= TRUST_E_NOSIGNATURE`). Unsigned local
/// development builds are permitted unless `require_signed` or `OMNIMETER_REQUIRE_SIGNED` is set.
pub fn verify_executable_trust(
    path: &Path,
    require_signed: bool,
) -> Result<AuthenticodeStatus, String> {
    is_safe_local_executable(path)?;
    if !has_valid_pe_headers(path)? {
        return Err(format!(
            "Executable failed PE header validation: {}",
            path.display()
        ));
    }
    let strict = require_signed
        || std::env::var_os("OMNIMETER_REQUIRE_SIGNED").is_some_and(|v| !v.is_empty() && v != "0");
    let auth = verify_authenticode_signature(path);
    match &auth {
        AuthenticodeStatus::TrustedPublisher => Ok(auth),
        AuthenticodeStatus::UnsignedOrUntrusted(code) => {
            if *code == TRUST_E_NOSIGNATURE && !strict {
                Ok(auth)
            } else {
                Err(format!(
                    "Executable Authenticode verification rejected (0x{:08x}): {}",
                    *code as u32,
                    path.display()
                ))
            }
        }
        AuthenticodeStatus::Unavailable(reason) => {
            if strict {
                Err(format!("Authenticode verification unavailable: {reason}"))
            } else {
                Ok(auth)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unc_paths_and_non_pe_files() {
        assert!(is_safe_local_executable(Path::new(
            r"\\attacker-share\drop\omnimeter-service.exe"
        ))
        .is_err());
        assert!(is_safe_local_executable(Path::new(
            r"\\?\UNC\attacker-share\drop\omnimeter-service.exe"
        ))
        .is_err());
        assert!(is_safe_local_executable(Path::new(
            r"//attacker-share/drop/omnimeter-service.exe"
        ))
        .is_err());

        let dir = std::env::temp_dir().join(format!("omnimeter-trust-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let bad = dir.join("fake.exe");
        std::fs::write(&bad, b"not a valid PE binary").unwrap();
        assert!(verify_executable_trust(&bad, false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepts_valid_local_system_pe_and_rejects_unsigned_when_strict() {
        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        if notepad.exists() {
            assert!(is_safe_local_executable(notepad).is_ok());
            assert!(has_valid_pe_headers(notepad).unwrap());
            assert!(verify_executable_trust(notepad, false).is_ok());
        }
        let exe = std::env::current_exe().unwrap();
        assert!(is_safe_local_executable(&exe).is_ok());
        assert!(has_valid_pe_headers(&exe).unwrap());
        // Cargo test binaries are unsigned locally; non-strict passes while strict rejects.
        assert!(verify_executable_trust(&exe, false).is_ok());
        assert!(verify_executable_trust(&exe, true).is_err());
    }
}
