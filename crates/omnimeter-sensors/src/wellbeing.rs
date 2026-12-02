//! Foreground window, idle/media awareness, UWP unwrapping, and browser/app context extractor
//! for OmniMeter Screen Time & Digital Wellbeing tracking.

use omnimeter_core::sys;
use std::cell::Cell;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, ShowWindow, SW_MINIMIZE,
};
use windows::core::PWSTR;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForegroundSample {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub hwnd_raw: isize,
    pub pid: u32,
    pub idle_secs: u32,
    pub is_fullscreen: bool,
    pub media_playing: bool,
    pub is_shell_idle: bool,
}

fn process_image_path(pid: u32) -> Option<String> {
    if pid <= 4 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        res.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn friendly_app_name(path: &str) -> String {
    let base = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .trim();
    match base.to_ascii_lowercase().as_str() {
        "brave.exe" => "Brave".into(),
        "chrome.exe" => "Google Chrome".into(),
        "msedge.exe" => "Microsoft Edge".into(),
        "firefox.exe" => "Firefox".into(),
        "opera.exe" => "Opera".into(),
        "opera_gx.exe" => "Opera GX".into(),
        "vivaldi.exe" => "Vivaldi".into(),
        "arc.exe" => "Arc".into(),
        "code.exe" => "VS Code".into(),
        "cursor.exe" => "Cursor".into(),
        "antigravity.exe" => "Antigravity".into(),
        "windsurf.exe" => "Windsurf".into(),
        "devenv.exe" => "Visual Studio".into(),
        "windowsterminal.exe" | "wt.exe" => "Windows Terminal".into(),
        "explorer.exe" => "File Explorer".into(),
        "taskmgr.exe" => "Task Manager".into(),
        "systemsettings.exe" => "Windows Settings".into(),
        "whatsapp.root.exe" | "whatsapp.exe" => "WhatsApp".into(),
        "discord.exe" => "Discord".into(),
        "telegram.exe" => "Telegram".into(),
        "slack.exe" => "Slack".into(),
        "spotify.exe" => "Spotify".into(),
        "vlc.exe" => "VLC Media Player".into(),
        "omnimeter-studio.exe" => "OmniMeter Studio".into(),
        "winword.exe" => "Word".into(),
        "excel.exe" => "Excel".into(),
        "powerpnt.exe" => "PowerPoint".into(),
        "steam.exe" => "Steam".into(),
        _ => base
            .strip_suffix(".exe")
            .or_else(|| base.strip_suffix(".EXE"))
            .unwrap_or(base)
            .to_string(),
    }
}

fn unwrap_uwp_child_pid(frame_hwnd: HWND, host_pid: u32) -> Option<u32> {
    struct Search {
        host_pid: u32,
        found_pid: Option<u32>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let s = &mut *(lp.0 as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid > 4 && pid != s.host_pid {
            s.found_pid = Some(pid);
            return false.into();
        }
        true.into()
    }
    let mut state = Search {
        host_pid,
        found_pid: None,
    };
    unsafe {
        let _ = EnumChildWindows(frame_hwnd, Some(cb), LPARAM(&mut state as *mut Search as isize));
    }
    state.found_pid
}

fn is_browser_exe(exe_low: &str) -> bool {
    matches!(
        exe_low,
        "chrome.exe"
            | "msedge.exe"
            | "brave.exe"
            | "firefox.exe"
            | "opera.exe"
            | "opera_gx.exe"
            | "vivaldi.exe"
            | "arc.exe"
            | "zen.exe"
            | "waterfox.exe"
            | "librewolf.exe"
    )
}

fn is_editor_exe(exe_low: &str) -> bool {
    matches!(
        exe_low,
        "code.exe" | "cursor.exe" | "antigravity.exe" | "windsurf.exe" | "devenv.exe"
    )
}

fn strip_leading_badge(mut s: &str) -> &str {
    s = s.trim();
    if let Some(rest) = s.strip_prefix('(') {
        if let Some(idx) = rest.find(')') {
            let inside = rest[..idx].trim();
            if !inside.is_empty()
                && inside.len() <= 5
                && inside.chars().all(|c| c.is_ascii_digit() || c == '+' || c == '*')
            {
                return rest[idx + 1..].trim_start();
            }
        }
    }
    s
}

fn truncate_clean(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn match_known_site(title: &str) -> Option<&'static str> {
    let low = title.to_ascii_lowercase();
    const SITES: [(&[&str], &str); 26] = [
        (&["youtube"], "YouTube"),
        (&["github"], "GitHub"),
        (&["gitlab"], "GitLab"),
        (&["chatgpt", "chatgpt.com", "openai"], "ChatGPT"),
        (&["claude.ai", " - claude", "claude"], "Claude"),
        (&["gemini", "gemini.google.com"], "Gemini"),
        (&["stack overflow", "stackoverflow.com"], "Stack Overflow"),
        (&["reddit", "reddit.com"], "Reddit"),
        (&[" / x", "twitter.com", "x.com"], "X / Twitter"),
        (&["linkedin"], "LinkedIn"),
        (&["discord"], "Discord"),
        (&["whatsapp"], "WhatsApp Web"),
        (&["slack"], "Slack"),
        (&["gmail", "mail.google.com"], "Gmail"),
        (&["google docs", "docs.google.com"], "Google Docs"),
        (&["google sheets", "sheets.google.com"], "Google Sheets"),
        (&["google drive", "drive.google.com"], "Google Drive"),
        (&["outlook"], "Outlook"),
        (&["notion"], "Notion"),
        (&["figma"], "Figma"),
        (&["linear"], "Linear"),
        (&["jira", "atlassian"], "Jira"),
        (&["twitch"], "Twitch"),
        (&["netflix"], "Netflix"),
        (&["prime video", "primevideo"], "Prime Video"),
        (&["spotify"], "Spotify"),
    ];
    for (needles, canonical) in SITES {
        if needles.iter().any(|n| low.contains(n)) {
            return Some(canonical);
        }
    }
    if low.contains("localhost") || low.contains("127.0.0.1") {
        return Some("Localhost Dev");
    }
    None
}

fn extract_domain_token(s: &str) -> Option<String> {
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, '/' | '|' | '(' | ')' | '[' | ']' | ':' | ',')) {
        let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-');
        if clean.len() >= 4
            && clean.len() <= 40
            && clean.contains('.')
            && !clean.starts_with('.')
            && !clean.ends_with('.')
        {
            if let Some((_, tld)) = clean.rsplit_once('.') {
                if (2..=6).contains(&tld.len())
                    && tld.chars().all(|c| c.is_ascii_alphabetic())
                    && !matches!(
                        tld.to_ascii_lowercase().as_str(),
                        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "md" | "txt" | "png" | "jpg" | "exe" | "json" | "toml"
                    )
                {
                    return Some(clean.strip_prefix("www.").unwrap_or(clean).to_ascii_lowercase());
                }
            }
        }
    }
    None
}

/// Extracts a concise website, workspace, or window context from an application's title bar.
pub fn extract_window_context(app_key: &str, app_name: &str, raw_title: &str) -> String {
    let exe = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .to_ascii_lowercase();
    let title = strip_leading_badge(raw_title);
    if title.is_empty() || title.eq_ignore_ascii_case(app_name) {
        return String::new();
    }

    if is_browser_exe(&exe) {
        let mut core = title;
        for suffix in [
            " - Google Chrome",
            " - Brave",
            " - Microsoft Edge",
            " — Mozilla Firefox",
            " - Mozilla Firefox",
            " - Opera",
            " - Opera GX",
            " - Vivaldi",
            " - Arc",
            " — Zen Browser",
            " - Zen Browser",
        ] {
            if let Some(stripped) = core.strip_suffix(suffix) {
                core = stripped.trim();
                break;
            }
        }
        // Strip Edge/Chrome profile tags such as " - Personal" or " - Work" after stripping browser suffix.
        for prof in [" - Personal", " - Work", " - Guest", " - InPrivate", " - Incognito"] {
            if let Some(stripped) = core.strip_suffix(prof) {
                core = stripped.trim();
                break;
            }
        }
        if core.is_empty()
            || matches!(
                core.to_ascii_lowercase().as_str(),
                "new tab" | "start page" | "untitled" | "brave" | "google chrome" | "microsoft edge"
            )
        {
            return "New Tab".into();
        }
        if let Some(site) = match_known_site(core) {
            return site.into();
        }
        if let Some(dom) = extract_domain_token(core) {
            return dom;
        }
        for sep in [" - ", " — ", " | ", " · "] {
            if let Some((_, right)) = core.rsplit_once(sep) {
                let candidate = right.trim();
                if candidate.len() >= 2 && candidate.len() <= 36 {
                    return truncate_clean(candidate, 36);
                }
            }
        }
        return truncate_clean(core, 36);
    }

    if is_editor_exe(&exe) {
        let parts: Vec<&str> = title.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect();
        if parts.len() >= 3 {
            // Pattern: "<file> - <workspace> - Visual Studio Code / Antigravity / Cursor"
            return truncate_clean(parts[parts.len() - 2], 36);
        }
        if parts.len() == 2 {
            return truncate_clean(parts[0], 36);
        }
        return truncate_clean(title, 36);
    }

    String::new()
}

pub fn user_idle_secs() -> u32 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii).as_bool() {
            let now_ms = GetTickCount64();
            let now32 = (now_ms & 0xFFFF_FFFF) as u32;
            now32.wrapping_sub(lii.dwTime) / 1000
        } else {
            0
        }
    }
}

pub fn is_audio_output_active() -> bool {
    thread_local! {
        static COM_INIT: Cell<bool> = const { Cell::new(false) };
    }
    unsafe {
        COM_INIT.with(|init| {
            if !init.get() {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                init.set(true);
            }
        });
        let Ok(enum_dev): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return false;
        };
        let Ok(dev) = enum_dev.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return false;
        };
        let Ok(meter): Result<IAudioMeterInformation, _> = dev.Activate(CLSCTX_ALL, None) else {
            return false;
        };
        meter.GetPeakValue().is_ok_and(|peak| peak > 0.002)
    }
}

fn is_window_fullscreen(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let r = mi.rcMonitor;
        rect.left <= r.left && rect.top <= r.top && rect.right >= r.right && rect.bottom >= r.bottom
    }
}

pub fn sample_foreground(track_window_context: bool, check_media: bool) -> ForegroundSample {
    let idle_secs = user_idle_secs();
    let media_playing = if check_media && idle_secs >= 10 {
        is_audio_output_active()
    } else {
        false
    };
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return ForegroundSample {
                idle_secs,
                media_playing,
                is_shell_idle: true,
                ..Default::default()
            };
        }
        let mut cls = [0u16; 64];
        let cls_len = GetClassNameW(fg, &mut cls);
        if cls_len > 0 {
            let class_name = String::from_utf16_lossy(&cls[..cls_len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return ForegroundSample {
                    hwnd_raw: fg.0 as isize,
                    idle_secs,
                    media_playing,
                    is_shell_idle: true,
                    ..Default::default()
                };
            }
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let mut raw_path = process_image_path(pid).unwrap_or_default();
        let host_is_uwp_frame = raw_path
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
        if host_is_uwp_frame {
            if let Some(child_pid) = unwrap_uwp_child_pid(fg, pid) {
                if let Some(real_path) = process_image_path(child_pid) {
                    pid = child_pid;
                    raw_path = real_path;
                }
            }
        }
        if raw_path.is_empty() {
            return ForegroundSample {
                hwnd_raw: fg.0 as isize,
                pid,
                idle_secs,
                media_playing,
                is_shell_idle: true,
                ..Default::default()
            };
        }
        let app_key = sys::canonical_app_key(&raw_path);
        let app_file = sys::dos_device_path(&raw_path).unwrap_or(raw_path);
        let app_name = friendly_app_name(&app_file);
        let context = if track_window_context {
            let mut title_buf = [0u16; 512];
            let tlen = GetWindowTextW(fg, &mut title_buf);
            if tlen > 0 {
                let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
                extract_window_context(&app_key, &app_name, &title)
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let is_fullscreen = is_window_fullscreen(fg);
        ForegroundSample {
            app_key,
            app_name,
            app_file,
            context,
            hwnd_raw: fg.0 as isize,
            pid,
            idle_secs,
            is_fullscreen,
            media_playing,
            is_shell_idle: false,
        }
    }
}

pub fn minimize_window(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe { ShowWindow(HWND(hwnd_raw as *mut _), SW_MINIMIZE).as_bool() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_browser_sites_and_editor_projects_cleanly() {
        assert_eq!(
            extract_window_context(
                r"c:\program files\bravesoftware\brave-browser\application\brave.exe",
                "Brave",
                "(4) Lo-fi Beats - YouTube - Brave"
            ),
            "YouTube"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files (x86)\microsoft\edge\application\msedge.exe",
                "Microsoft Edge",
                "omnimeter/README.md - Work - Microsoft Edge"
            ),
            "omnimeter/README.md"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "rust-lang/rust: Pull Requests · GitHub - Google Chrome"
            ),
            "GitHub"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\mozilla firefox\firefox.exe",
                "Firefox",
                "Crate documentation — docs.rs — Mozilla Firefox"
            ),
            "docs.rs"
        );
        assert_eq!(
            extract_window_context(
                r"c:\users\dev\appdata\local\programs\microsoft vs code\code.exe",
                "VS Code",
                "main.rs - omnimeter - Visual Studio Code"
            ),
            "omnimeter"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "New Tab - Google Chrome"
            ),
            "New Tab"
        );
    }
}
