//! Windows OS integration helpers completely rebranded to OmniMeter.

use std::path::PathBuf;
use windows::core::{w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, MAX_PATH};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SW_RESTORE, SW_SHOW,
};

pub const APP_USER_MODEL_ID: &str = "OmniMeter.Desktop.1";
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("OmniMeter");
const AUMID_KEY: PCWSTR = w!("Software\\Classes\\AppUserModelId\\OmniMeter.Desktop.1");
const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn reg_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(value)
}

fn reg_set_sz(subkey: PCWSTR, value_name: PCWSTR, text: &str) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_ok()
        {
            let data = wide(text);
            let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            let _ = RegSetValueExW(key, value_name, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(key);
        }
    }
}

pub fn taskbar_is_dark() -> bool {
    let light = reg_dword(PERSONALIZE, w!("SystemUsesLightTheme")).unwrap_or(0) != 0;
    let accent = reg_dword(PERSONALIZE, w!("ColorPrevalence")).unwrap_or(0) != 0;
    !light || accent
}

pub fn apps_are_dark() -> bool {
    reg_dword(PERSONALIZE, w!("AppsUseLightTheme")).unwrap_or(0) == 0
}

pub fn taskbar_centered() -> bool {
    reg_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
        w!("TaskbarAl"),
    )
    .unwrap_or(1)
        != 0
}

fn sibling_exe_path(current: &std::path::Path, file_name: &str) -> PathBuf {
    current
        .parent()
        .map(|p| p.join(file_name))
        .unwrap_or_else(|| PathBuf::from(file_name))
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("omnimeter.exe"))
}

pub fn agent_exe_path() -> PathBuf {
    sibling_exe_path(&exe_path(), "omnimeter.exe")
}

pub fn studio_exe_path() -> PathBuf {
    sibling_exe_path(&exe_path(), "omnimeter-studio.exe")
}

pub fn register_aumid() {
    if crate::config::is_isolated_instance() {
        return;
    }
    reg_set_sz(AUMID_KEY, w!("DisplayName"), "OmniMeter");
    reg_set_sz(AUMID_KEY, w!("IconUri"), &agent_exe_path().display().to_string());
}

pub fn autostart_value() -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then(|| from_wide(&buf))
}

pub fn set_autostart(enable: bool) {
    if crate::config::is_isolated_instance() {
        return;
    }
    let cmd = format!("\"{}\" --background", agent_exe_path().display());
    if enable {
        if autostart_value().as_deref() != Some(cmd.as_str()) {
            reg_set_sz(RUN_KEY, RUN_VALUE, &cmd);
        }
    } else if autostart_value().is_some() {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

pub fn set_menu_theme(dark: bool) {
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(lib, PCSTR(136 as *const u8)) {
            let flush_menu_themes: extern "system" fn() = std::mem::transmute(f);
            flush_menu_themes();
        }
    }
}

fn process_exe(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

pub fn find_own_window(title: &str) -> Option<HWND> {
    struct Search {
        title: String,
        exe: PathBuf,
        own_pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let s = &mut *(lp.0 as *mut Search);
        if !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
            return true.into();
        }
        let mut buf = [0u16; 128];
        let n = GetWindowTextW(hwnd, &mut buf);
        if n <= 0 || String::from_utf16_lossy(&buf[..n as usize]) != s.title {
            return true.into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == s.own_pid {
            return true.into();
        }
        match process_exe(pid) {
            Some(p)
                if p == s.exe
                    || (!crate::config::is_isolated_instance() && p.file_name() == s.exe.file_name()) =>
            {
                s.found = Some(hwnd);
                false.into()
            }
            _ => true.into(),
        }
    }
    let mut s = Search {
        title: title.to_string(),
        exe: exe_path(),
        own_pid: std::process::id(),
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut s as *mut Search as isize));
    }
    s.found
}

pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn open_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !url.starts_with("https://") {
        return;
    }
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            &HSTRING::from(url),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn windows_animations_enabled() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    on.as_bool()
}

pub fn log(msg: &str) {
    use std::io::Write;
    let path = crate::config::log_path();
    if std::fs::metadata(&path).map(|m| m.len() > 1024 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg);
    }
}

/// Translates an NT kernel device path (e.g. `\Device\HarddiskVolume3\Windows\...`) to a Win32 drive path (`C:\Windows\...`).
pub fn dos_device_path(path: &str) -> Option<String> {
    if !path.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\Device\")) {
        return None;
    }
    static DRIVES: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    let drives = DRIVES.get_or_init(|| {
        use windows::Win32::Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW};
        let mask = unsafe { GetLogicalDrives() };
        (0..26)
            .filter(|index| mask & (1 << index) != 0)
            .filter_map(|index| {
                let drive = format!("{}:", char::from(b'A' + index as u8));
                let mut target = [0u16; 1024];
                let size = unsafe { QueryDosDeviceW(&HSTRING::from(&drive), Some(&mut target)) };
                (size > 0).then(|| (from_wide(&target), drive))
            })
            .collect()
    });
    translate_device_path(path, drives)
}

/// Pure device-prefix matcher used by `dos_device_path`.
pub fn translate_device_path(path: &str, drives: &[(String, String)]) -> Option<String> {
    drives.iter().find_map(|(device, drive)| {
        let (prefix, suffix) = path.split_at_checked(device.len())?;
        (prefix.eq_ignore_ascii_case(device) && suffix.starts_with('\\')).then(|| format!("{drive}{suffix}"))
    })
}

/// Canonicalizes executable identifiers into lowercase Win32 paths where possible.
pub fn canonical_app_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix(r"\??\").unwrap_or(trimmed);
    dos_device_path(stripped)
        .unwrap_or_else(|| stripped.to_string())
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_nt_device_paths_without_prefix_collisions() {
        let drives = vec![
            (r"\Device\HarddiskVolume3".to_string(), "C:".to_string()),
            (r"\Device\HarddiskVolume30".to_string(), "D:".to_string()),
        ];
        assert_eq!(
            translate_device_path(r"\device\harddiskvolume3\Program Files\Brave\brave.exe", &drives).as_deref(),
            Some(r"C:\Program Files\Brave\brave.exe")
        );
        assert_eq!(
            translate_device_path(r"\Device\HarddiskVolume30\Games\app.exe", &drives).as_deref(),
            Some(r"D:\Games\app.exe")
        );
        assert_eq!(
            translate_device_path(r"\Device\HarddiskVolume31\foo.exe", &drives),
            None
        );
        assert_eq!(canonical_app_key(r"\??\C:\Tools\App.EXE"), r"c:\tools\app.exe");
    }

    #[test]
    fn resolves_agent_and_studio_exe_from_either_binary() {
        let studio = std::path::Path::new(r"C:\Apps\OmniMeter\omnimeter-studio.exe");
        let agent = std::path::Path::new(r"C:\Apps\OmniMeter\omnimeter.exe");
        assert_eq!(
            sibling_exe_path(studio, "omnimeter.exe"),
            std::path::Path::new(r"C:\Apps\OmniMeter\omnimeter.exe")
        );
        assert_eq!(
            sibling_exe_path(agent, "omnimeter-studio.exe"),
            std::path::Path::new(r"C:\Apps\OmniMeter\omnimeter-studio.exe")
        );
    }
}
