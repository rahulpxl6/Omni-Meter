//! Windows OS integration helpers completely rebranded to OmniMeter.

use std::path::PathBuf;
use windows::core::{w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, BOOL, HWND, LPARAM, MAX_PATH};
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
    SetForegroundWindow, ShowWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SW_RESTORE,
    SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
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

/// Reads the Windows user locale preference for 24-hour (`true`) vs 12-hour (`false`) clocks.
pub fn windows_uses_24h() -> bool {
    let intl = w!("Control Panel\\International");
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    if unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            intl,
            w!("iTime"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    {
        match from_wide(&buf).trim() {
            "1" => return true,
            "0" => return false,
            _ => {}
        }
    }
    let mut fmt_buf = [0u16; 64];
    let mut fmt_size = (fmt_buf.len() * 2) as u32;
    if unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            intl,
            w!("sTimeFormat"),
            RRF_RT_REG_SZ,
            None,
            Some(fmt_buf.as_mut_ptr().cast()),
            Some(&mut fmt_size),
        )
    }
    .is_ok()
    {
        return from_wide(&fmt_buf).contains('H');
    }
    false
}

pub fn apps_are_dark() -> bool {
    reg_dword(PERSONALIZE, w!("AppsUseLightTheme")).unwrap_or(0) == 0
}

/// Converts Windows' `TextScaleFactor` DWORD percentage (`100..=225`) into a UI font multiplier.
pub fn normalize_text_scale_pct(pct: u32) -> f32 {
    (pct.clamp(100, 225) as f32) / 100.0
}

/// Reads Windows Accessibility "Make text bigger" scale factor (`1.0..=2.25`).
/// Isolated test profiles may pass `OMNIMETER_TEXT_SCALE` (`1.0..=2.25`) to simulate enlarged text.
pub fn windows_text_scale_factor() -> f32 {
    if crate::config::is_isolated_instance() {
        if let Ok(raw) = std::env::var("OMNIMETER_TEXT_SCALE") {
            if let Ok(v) = raw.trim().parse::<f32>() {
                if v.is_finite() {
                    return v.clamp(1.0, 2.25);
                }
            }
        }
    }
    let pct = reg_dword(
        w!("Software\\Microsoft\\Accessibility"),
        w!("TextScaleFactor"),
    )
    .unwrap_or(100);
    normalize_text_scale_pct(pct)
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
    reg_set_sz(
        AUMID_KEY,
        w!("IconUri"),
        &agent_exe_path().display().to_string(),
    );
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
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(f) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(lib, PCSTR(136 as *const u8)) {
            let flush_menu_themes: extern "system" fn() = std::mem::transmute(f);
            flush_menu_themes();
        }
        let _ = FreeLibrary(lib);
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
        Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..len as usize],
        )))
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
                    || (!crate::config::is_isolated_instance()
                        && p.file_name() == s.exe.file_name()) =>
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

fn rotated_log_path(path: &std::path::Path, index: usize) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    std::path::PathBuf::from(name)
}

fn append_bounded_log(path: &std::path::Path, msg: &str, max_bytes: u64, backups: usize) {
    use std::io::Write;
    let should_rotate = std::fs::metadata(path)
        .map(|m| m.len() >= max_bytes)
        .unwrap_or(false);
    if should_rotate {
        if let Some(parent) = path.parent() {
            if let Ok(entries) = std::fs::read_dir(parent) {
                let prefix = format!(
                    "{}.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    if let Some(suffix) = fname.strip_prefix(&prefix) {
                        if suffix.parse::<usize>().is_ok_and(|n| n > backups) {
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
        if backups == 0 {
            let _ = std::fs::remove_file(path);
        } else {
            for idx in (1..=backups).rev() {
                let src = if idx == 1 {
                    path.to_path_buf()
                } else {
                    rotated_log_path(path, idx - 1)
                };
                if src.exists() {
                    let dst = rotated_log_path(path, idx);
                    let _ = std::fs::remove_file(&dst);
                    if std::fs::rename(&src, &dst).is_err() {
                        let _ = std::fs::remove_file(&src);
                    }
                }
            }
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "[{}] {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            msg
        );
    }
}

pub fn log(msg: &str) {
    static LOG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = crate::config::log_path();
    append_bounded_log(&path, msg, 512 * 1024, 2);
}

fn collect_dos_drives() -> Vec<(String, String)> {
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
}

/// Translates an NT kernel device path (e.g. `\Device\HarddiskVolume3\Windows\...`) to a Win32 drive path (`C:\Windows\...`).
pub fn dos_device_path(path: &str) -> Option<String> {
    if !path
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\Device\"))
    {
        return None;
    }
    struct DriveCache {
        drives: Vec<(String, String)>,
        refreshed_at: std::time::Instant,
    }
    static CACHE: std::sync::OnceLock<std::sync::Mutex<DriveCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        std::sync::Mutex::new(DriveCache {
            drives: collect_dos_drives(),
            refreshed_at: std::time::Instant::now(),
        })
    });
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = translate_device_path(path, &guard.drives) {
        return Some(hit);
    }
    if guard.refreshed_at.elapsed() >= std::time::Duration::from_secs(5) {
        guard.drives = collect_dos_drives();
        guard.refreshed_at = std::time::Instant::now();
        return translate_device_path(path, &guard.drives);
    }
    None
}

/// Pure device-prefix matcher used by `dos_device_path`.
pub fn translate_device_path(path: &str, drives: &[(String, String)]) -> Option<String> {
    drives.iter().find_map(|(device, drive)| {
        let (prefix, suffix) = path.split_at_checked(device.len())?;
        (prefix.eq_ignore_ascii_case(device) && suffix.starts_with('\\'))
            .then(|| format!("{drive}{suffix}"))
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

fn split_camel_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 6);
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' || c == '.' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        if i > 0 && c.is_ascii_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if (prev.is_ascii_lowercase() || (prev.is_ascii_uppercase() && next_lower))
                && !out.ends_with(' ')
            {
                out.push(' ');
            }
        }
        out.push(c);
    }
    let joined = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for (bad, good) in [
        ("Whats App", "WhatsApp"),
        ("You Tube", "YouTube"),
        ("One Note", "OneNote"),
        ("Power Point", "PowerPoint"),
        ("Git Hub", "GitHub"),
        ("Git Lab", "GitLab"),
        ("Linked In", "LinkedIn"),
        ("Libre Office", "LibreOffice"),
        ("Power Toys", "PowerToys"),
        ("Note Pad", "Notepad"),
    ] {
        if joined.eq_ignore_ascii_case(bad) || joined.contains(bad) {
            return joined.replace(bad, good);
        }
    }
    joined
}

fn clean_pe_display_string(raw: &str) -> Option<String> {
    let mut s = raw.replace(['®', '™'], "").trim().to_string();
    for suffix in [
        " Application",
        " (64-bit)",
        " (32-bit)",
        " 64-bit",
        " 32-bit",
        ".exe",
        ".EXE",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.len() < 2 || normalized.len() > 44 {
        return None;
    }
    let low = normalized.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "microsoft windows operating system"
            | "microsoft windows"
            | "windows operating system"
            | "electron"
            | "chromium"
            | "nwjs"
            | ".net host"
            | "host process for windows services"
            | "windows host process (rundll32)"
            | "com surrogate"
            | "console window host"
            | "runtime broker"
            | "application"
            | "launcher"
            | "updater"
            | "helper"
    ) || low.contains("operating system")
    {
        return None;
    }
    Some(normalized)
}

/// Extracts a human-readable Store app name from a `...\WindowsApps\<Pkg>\...` path.
pub fn uwp_package_display_name(path: &str) -> Option<String> {
    let norm = path.replace('/', "\\");
    let lower = norm.to_ascii_lowercase();
    let idx = lower.find("\\windowsapps\\")?;
    let after = &norm[idx + "\\windowsapps\\".len()..];
    let pkg = after.split('\\').next()?.trim();
    // Package family folder format: `<Publisher>.<AppName>_<version>_<arch>__<hash>`
    let before_ver = pkg.split('_').next()?;
    let raw_name = if let Some((_, rhs)) = before_ver.split_once('.') {
        rhs
    } else {
        before_ver
    };
    let mut cleaned = raw_name.trim();
    for suffix in ["Desktop", "Win", "UWP", "Store"] {
        if cleaned.len() > suffix.len() + 3 && cleaned.ends_with(suffix) {
            cleaned = &cleaned[..cleaned.len() - suffix.len()];
            break;
        }
    }
    let spaced = split_camel_words(cleaned);
    (!spaced.is_empty()).then_some(spaced)
}

fn read_pe_version_string(path: &std::path::Path) -> Option<String> {
    use std::ptr;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    let wide_path = wide(&path.to_string_lossy());
    let mut handle = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle)) };
    if size == 0 || size > 2 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    unsafe {
        if GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            handle,
            size,
            buf.as_mut_ptr().cast(),
        )
        .is_err()
        {
            return None;
        }
    }

    let query_str = |block: &str| -> Option<String> {
        let q = wide(block);
        let mut ptr_out: *mut std::ffi::c_void = ptr::null_mut();
        let mut len = 0u32;
        let ok = unsafe {
            VerQueryValueW(
                buf.as_ptr().cast(),
                PCWSTR(q.as_ptr()),
                &mut ptr_out,
                &mut len,
            )
            .as_bool()
        };
        if !ok || ptr_out.is_null() || len == 0 {
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr_out as *const u16, len as usize) };
        let val = from_wide(slice);
        clean_pe_display_string(&val)
    };

    let mut codepages: Vec<(u16, u16)> = Vec::with_capacity(4);
    let tq = wide(r"\VarFileInfo\Translation");
    let mut tptr: *mut std::ffi::c_void = ptr::null_mut();
    let mut tlen = 0u32;
    let tok = unsafe {
        VerQueryValueW(
            buf.as_ptr().cast(),
            PCWSTR(tq.as_ptr()),
            &mut tptr,
            &mut tlen,
        )
        .as_bool()
    };
    if tok && !tptr.is_null() && tlen >= 4 {
        let pairs = tlen as usize / 4;
        let slice = unsafe { std::slice::from_raw_parts(tptr as *const [u16; 2], pairs) };
        for &[lang, cp] in slice.iter().take(4) {
            codepages.push((lang, cp));
        }
    }
    codepages.push((0x0409, 0x04B0));
    codepages.push((0x0409, 0x04E4));

    for (lang, cp) in &codepages {
        if let Some(prod) = query_str(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\ProductName")) {
            return Some(prod);
        }
    }
    for (lang, cp) in &codepages {
        if let Some(desc) = query_str(&format!(
            r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription"
        )) {
            return Some(desc);
        }
    }
    None
}

/// Resolves and caches an executable's friendly display name using UWP package metadata and PE version resources.
fn resolve_pe_friendly_app_name(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || !trimmed.contains(['\\', '/']) {
        return None;
    }
    let resolved_str = dos_device_path(trimmed)
        .unwrap_or_else(|| trimmed.strip_prefix(r"\??\").unwrap_or(trimmed).to_string());
    let path = std::path::Path::new(&resolved_str);
    uwp_package_display_name(&resolved_str).or_else(|| {
        (path.is_absolute() && path.is_file())
            .then(|| read_pe_version_string(path))
            .flatten()
    })
}

const PE_NAME_CACHE_CAP: usize = 4096;

#[derive(Default)]
struct PeNameCache {
    map: std::collections::HashMap<String, Option<String>>,
    order: std::collections::VecDeque<String>,
}

impl PeNameCache {
    fn insert(&mut self, key: String, val: Option<String>) {
        if let Some(slot) = self.map.get_mut(&key) {
            *slot = val;
            return;
        }
        while self.map.len() >= PE_NAME_CACHE_CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                self.map.clear();
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }
}

fn pe_name_cache() -> &'static std::sync::Mutex<PeNameCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<PeNameCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        std::sync::Mutex::new(PeNameCache {
            map: std::collections::HashMap::with_capacity(128),
            order: std::collections::VecDeque::with_capacity(128),
        })
    })
}

/// Non-blocking cache lookup for [`pe_friendly_app_name`].
///
/// Returns `Some(cached)` when the executable metadata has already been probed
/// (or when the key has no filesystem path / is UWP-resolvable in-memory), or
/// `None` when disk/PE inspection has not been performed yet.
pub fn try_cached_pe_friendly_app_name(raw_path: &str) -> Option<Option<String>> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || !trimmed.contains(['\\', '/']) {
        return Some(None);
    }
    let key = canonical_app_key(trimmed);
    if let Ok(guard) = pe_name_cache().lock() {
        if let Some(hit) = guard.map.get(&key) {
            return Some(hit.clone());
        }
    }
    if let Some(uwp) = uwp_package_display_name(trimmed) {
        return Some(Some(uwp));
    }
    None
}

/// Pre-resolves and caches PE `FileDescription`/`ProductName` strings for a batch
/// of executable paths (designed for background threads).
///
/// Returns the number of newly cached entries that resolved to a `Some(name)` label.
pub fn warm_pe_friendly_app_names<I, S>(paths: I) -> usize
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut unseen: Vec<(String, String)> = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    {
        let guard = pe_name_cache().lock().ok();
        for raw in paths {
            let trimmed = raw.as_ref().trim();
            if trimmed.is_empty() || !trimmed.contains(['\\', '/']) {
                continue;
            }
            let key = canonical_app_key(trimmed);
            if !seen_keys.insert(key.clone()) {
                continue;
            }
            if guard.as_ref().is_some_and(|g| g.map.contains_key(&key)) {
                continue;
            }
            unseen.push((key, trimmed.to_string()));
        }
    }
    if unseen.is_empty() {
        return 0;
    }
    let mut resolved = Vec::with_capacity(unseen.len());
    let mut discovered_names = 0usize;
    for (key, raw) in unseen {
        let val = resolve_pe_friendly_app_name(&raw);
        if val.is_some() {
            discovered_names += 1;
        }
        resolved.push((key, val));
    }
    if let Ok(mut guard) = pe_name_cache().lock() {
        for (key, val) in resolved {
            guard.insert(key, val);
        }
    }
    discovered_names
}

pub fn pe_friendly_app_name(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || !trimmed.contains(['\\', '/']) {
        return None;
    }
    let key = canonical_app_key(trimmed);
    if let Ok(guard) = pe_name_cache().lock() {
        if let Some(hit) = guard.map.get(&key) {
            return hit.clone();
        }
    }

    let discovered = resolve_pe_friendly_app_name(trimmed);

    if let Ok(mut guard) = pe_name_cache().lock() {
        guard.insert(key, discovered.clone());
    }
    discovered
}

/// Converts a raw exe stem like `mpc-hc64.exe` or `LenovoVantage.exe` into a readable fallback name.
pub fn humanize_exe_stem(exe_or_path: &str) -> String {
    let base = exe_or_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_or_path)
        .trim();
    let stem = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base)
        .trim();
    let spaced = split_camel_words(stem);
    if spaced.is_empty() {
        return stem.to_string();
    }
    spaced
        .split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                None => String::new(),
                Some(_) if w.chars().all(|c| !c.is_ascii_lowercase()) && w.len() <= 5 => {
                    w.to_string()
                }
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), cs.as_str()),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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
            translate_device_path(
                r"\device\harddiskvolume3\Program Files\Brave\brave.exe",
                &drives
            )
            .as_deref(),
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
        assert_eq!(
            canonical_app_key(r"\??\C:\Tools\App.EXE"),
            r"c:\tools\app.exe"
        );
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

    #[test]
    fn resolves_uwp_names_and_humanizes_exe_stems() {
        assert_eq!(
            uwp_package_display_name(r"C:\Program Files\WindowsApps\AppleInc.AppleMusicWin_1.4.2_x64__nzyj5cx40ttqa\AppleMusic.exe").as_deref(),
            Some("Apple Music")
        );
        assert_eq!(
            uwp_package_display_name(r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.24.0_x64__cv1g1gvanyjgm\WhatsApp.Root.exe").as_deref(),
            Some("WhatsApp")
        );
        assert_eq!(
            clean_pe_display_string("Microsoft® Windows® Operating System"),
            None
        );
        assert_eq!(
            clean_pe_display_string("OBS Studio (64-bit)").as_deref(),
            Some("OBS Studio")
        );
        assert_eq!(
            humanize_exe_stem(r"C:\Tools\lenovo-vantage.exe"),
            "Lenovo Vantage"
        );
    }

    #[test]
    fn clamps_windows_text_scale_percentages() {
        assert!((normalize_text_scale_pct(0) - 1.0).abs() < 1e-5);
        assert!((normalize_text_scale_pct(100) - 1.0).abs() < 1e-5);
        assert!((normalize_text_scale_pct(150) - 1.5).abs() < 1e-5);
        assert!((normalize_text_scale_pct(200) - 2.0).abs() < 1e-5);
        assert!((normalize_text_scale_pct(400) - 2.25).abs() < 1e-5);
    }

    #[test]
    fn bounded_log_rotation_caps_file_count_and_size() {
        let dir = std::env::temp_dir().join(format!(
            "omnimeter-logrot-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let log_file = dir.join("omnimeter.log");
        let stale = rotated_log_path(&log_file, 3);
        std::fs::write(&stale, b"stale overflow").unwrap();

        let payload = "X".repeat(120);
        for i in 0..25 {
            append_bounded_log(&log_file, &format!("{i}:{payload}"), 300, 2);
        }

        assert!(log_file.exists());
        assert!(rotated_log_path(&log_file, 1).exists());
        assert!(rotated_log_path(&log_file, 2).exists());
        assert!(
            !stale.exists(),
            "backups beyond cap must be pruned automatically"
        );
        let total_bytes: u64 = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum();
        assert!(
            total_bytes <= 1800,
            "total rotated log footprint must stay tightly bounded: {total_bytes}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nonblocking_pe_name_lookup_and_warm_respect_cache() {
        assert_eq!(try_cached_pe_friendly_app_name("svchost.exe"), Some(None));
        let uwp = try_cached_pe_friendly_app_name(
            r"C:\Program Files\WindowsApps\Microsoft.ScreenSketch_11.2409_x64__8wekyb3d8bbwe\SnippingTool\SnippingTool.exe",
        );
        assert_eq!(uwp, Some(Some("Screen Sketch".to_string())));

        let fake = format!(
            r"C:\NonExistentOmniMeterTest_{}\fake_tool.exe",
            std::process::id()
        );
        assert_eq!(try_cached_pe_friendly_app_name(&fake), None);
        assert_eq!(warm_pe_friendly_app_names([&fake, "bare.exe"]), 0);
        assert_eq!(try_cached_pe_friendly_app_name(&fake), Some(None));
    }
}
