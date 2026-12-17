//! Desktop window visibility, Z-order occlusion, per-PID WASAPI audio session detection,
//! UWP unwrapping, and browser/app context extractor for OmniMeter Screen Time & Digital Wellbeing.

use omnimeter_core::{config, sys};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionEnumerator,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::RemoteDesktop::{
    WTSClientProtocolType, WTSFreeMemory, WTSQuerySessionInformationW, WTS_CURRENT_SERVER_HANDLE,
    WTS_CURRENT_SESSION,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed, ShowWindow, GWL_EXSTYLE, GWL_STYLE, SM_REMOTESESSION, SW_MINIMIZE,
    WS_CAPTION, WS_EX_TOOLWINDOW,
};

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
    pub virtual_desktop: u8,
    pub is_remote_session: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopWindowSample {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub pid: u32,
    pub hwnd_raw: isize,
    pub is_foreground: bool,
    pub is_minimized: bool,
    pub is_visible_split: bool,
    pub has_active_audio: bool,
    pub virtual_desktop: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopActivitySnapshot {
    pub foreground: ForegroundSample,
    pub windows: Vec<DesktopWindowSample>,
    pub active_virtual_desktop: u8,
    pub is_remote_session: bool,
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
    config::friendly_app_name(path, "")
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
        let _ = EnumChildWindows(
            frame_hwnd,
            Some(cb),
            LPARAM(&mut state as *mut Search as isize),
        );
    }
    state.found_pid
}

fn resolve_window_process(hwnd: HWND) -> (u32, String) {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let mut raw_path = process_image_path(pid).unwrap_or_default();
    let host_is_uwp_frame = raw_path
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
    if host_is_uwp_frame {
        if let Some(child_pid) = unwrap_uwp_child_pid(hwnd, pid) {
            if let Some(real_path) = process_image_path(child_pid) {
                pid = child_pid;
                raw_path = real_path;
            }
        }
    }
    (pid, raw_path)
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
        "code.exe"
            | "cursor.exe"
            | "antigravity.exe"
            | "windsurf.exe"
            | "zed.exe"
            | "devenv.exe"
            | "idea64.exe"
            | "rider64.exe"
            | "clion64.exe"
            | "pycharm64.exe"
            | "rustrover64.exe"
            | "webstorm64.exe"
            | "goland64.exe"
            | "studio64.exe"
    )
}

fn is_doc_exe(exe_low: &str) -> bool {
    matches!(
        exe_low,
        "winword.exe"
            | "excel.exe"
            | "powerpnt.exe"
            | "onenote.exe"
            | "soffice.exe"
            | "acrobat.exe"
            | "acrord32.exe"
            | "sumatrapdf.exe"
            | "obsidian.exe"
            | "notion.exe"
    )
}

fn strip_leading_badge(mut s: &str) -> &str {
    loop {
        s = s.trim();
        let prev_len = s.len();
        for (open, close) in [('(', ')'), ('[', ']')] {
            if let Some(rest) = s.strip_prefix(open) {
                if let Some(idx) = rest.find(close) {
                    let inside = rest[..idx].trim();
                    if !inside.is_empty()
                        && inside.len() <= 6
                        && inside
                            .chars()
                            .all(|c| c.is_ascii_digit() || c == '+' || c == '*')
                    {
                        s = rest[idx + 1..].trim_start();
                    }
                }
            }
        }
        for prefix in ['•', '●', '·', '*', '▶'] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim_start();
            }
        }
        if s.len() == prev_len {
            break;
        }
    }
    s
}

fn strip_browser_profile_suffix(mut core: &str) -> &str {
    for prof in [
        " - Work",
        " - Personal",
        " - InPrivate",
        " - Guest",
        " - Incognito",
    ] {
        if let Some(stripped) = core.strip_suffix(prof) {
            return stripped.trim();
        }
    }
    for prefix in [" - Profile ", " - Person "] {
        if let Some((head, tail)) = core.rsplit_once(prefix) {
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                core = head.trim();
                break;
            }
        }
    }
    core
}

fn truncate_clean(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let budget = max_chars.saturating_sub(1);
    let mut chars: String = trimmed.chars().take(budget).collect();
    if let Some(space_ix) = chars.rfind(|c: char| c.is_whitespace() || c == '/' || c == ':') {
        if space_ix * 5 >= chars.len() * 3 {
            chars.truncate(space_ix);
            chars = chars.trim_end().to_string();
        }
    }
    chars.push('…');
    chars
}

fn match_known_site(title: &str) -> Option<&'static str> {
    let low = title.to_ascii_lowercase();
    const SITES: &[(&[&str], &str)] = &[
        // Audio before YouTube so "YouTube Music" isn't collapsed into "YouTube".
        (&["youtube music", "music.youtube.com"], "YouTube Music"),
        (&["youtube"], "YouTube"),
        (&["spotify"], "Spotify"),
        (&["apple music", "music.apple.com"], "Apple Music"),
        (&["soundcloud"], "SoundCloud"),
        (&["tidal"], "Tidal"),
        (&["netflix"], "Netflix"),
        (&["prime video", "primevideo"], "Prime Video"),
        (&["disney+"], "Disney+"),
        (&["twitch"], "Twitch"),
        (&["crunchyroll"], "Crunchyroll"),
        (&["hianime", "hianime."], "HiAnime"),
        (&["ani.pm"], "ani.pm"),
        (&["aniwave"], "AniWave"),
        (&["aniwatch"], "AniWatch"),
        (&["animepahe"], "AnimePahe"),
        (&["miruro"], "Miruro"),
        (&["kotoplay", "stream sub & dub"], "KotoPlay"),
        (&["re:anime"], "Re:ANIME"),
        (&["anikai"], "AniKai"),
        (&["hotstar"], "JioHotstar"),
        (&["jiocinema"], "JioCinema"),
        (&["bilibili"], "Bilibili"),
        (&["hulu"], "Hulu"),
        (&["github"], "GitHub"),
        (&["gitlab"], "GitLab"),
        (&["bitbucket"], "Bitbucket"),
        (&["chatgpt", "chatgpt.com", "openai"], "ChatGPT"),
        (
            &[
                "claude.ai",
                " - claude",
                "claude —",
                "| claude",
                "claude code",
            ],
            "Claude",
        ),
        (&["gemini", "gemini.google.com"], "Gemini"),
        (&["perplexity"], "Perplexity"),
        (&["deepseek"], "DeepSeek"),
        (&["grok"], "Grok"),
        (&["notebooklm"], "NotebookLM"),
        (&["hugging face", "huggingface"], "Hugging Face"),
        (
            &["v0.app", "v0 by vercel", "build full-stack web apps"],
            "v0.app",
        ),
        (&["bolt.new"], "Bolt.new"),
        (&["lovable"], "Lovable"),
        (&["vercel"], "Vercel"),
        (&["supabase"], "Supabase"),
        (&["cloudflare"], "Cloudflare"),
        (&["stack overflow", "stackoverflow.com"], "Stack Overflow"),
        (&["crates.io"], "crates.io"),
        (&["docs.rs"], "docs.rs"),
        (&["mdn web docs", "developer.mozilla.org"], "MDN Web Docs"),
        (&["leetcode"], "LeetCode"),
        (&["hacker news", "news.ycombinator.com"], "Hacker News"),
        (&["wikipedia"], "Wikipedia"),
        (&["reddit", "reddit.com"], "Reddit"),
        (&[" / x", "twitter.com", "x.com"], "X / Twitter"),
        (&["instagram"], "Instagram"),
        (&["linkedin"], "LinkedIn"),
        (&["discord"], "Discord"),
        (&["whatsapp"], "WhatsApp Web"),
        (&["slack"], "Slack"),
        (&["telegram"], "Telegram"),
        (&["gmail", "mail.google.com"], "Gmail"),
        (
            &["outlook", "outlook.live.com", "outlook.office"],
            "Outlook",
        ),
    ];
    for (needles, canonical) in SITES {
        if needles.iter().any(|n| low.contains(n)) {
            return Some(canonical);
        }
    }
    const SUITE_SITES: &[(&[&str], &str)] = &[
        (&["google docs", "docs.google.com"], "Google Docs"),
        (&["google sheets", "sheets.google.com"], "Google Sheets"),
        (&["google slides", "slides.google.com"], "Google Slides"),
        (&["google drive", "drive.google.com"], "Google Drive"),
        (&["google meet", "meet.google.com"], "Google Meet"),
        (&["notion"], "Notion"),
        (&["figma"], "Figma"),
        (&["canva"], "Canva"),
        (&["linear", "jira", "atlassian"], "Linear / Jira"),
    ];
    for (needles, canonical) in SUITE_SITES {
        if needles.iter().any(|n| low.contains(n)) {
            return Some(canonical);
        }
    }
    let t = low.trim();
    if t == "x" || t == "home / x" || t == "explore / x" {
        return Some("X / Twitter");
    }
    if low.contains("localhost") || low.contains("127.0.0.1") {
        return Some("Localhost Dev");
    }
    None
}

fn extract_domain_token(s: &str) -> Option<String> {
    const VALID_TLDS: &[&str] = &[
        "com", "org", "net", "io", "dev", "app", "ai", "co", "tv", "pm", "me", "gg", "rs", "to",
        "cc", "sh", "so", "ly", "ch", "fm", "uk", "in", "de", "jp", "fr", "ca", "au", "us", "edu",
        "gov", "xyz", "site", "online", "live", "pro", "tech", "wiki", "club", "zone", "lol",
        "fun", "moe", "sx", "vc", "watch", "stream", "anime", "video", "music", "cloud", "space",
        "store", "shop", "news", "blog", "page", "work", "systems", "studio", "design", "bz", "gs",
        "ms", "la", "ws", "ag", "ac", "nu", "is", "it", "es", "nl", "pl", "br", "kr", "cn", "tw",
        "hk", "sg", "id", "my", "ph", "th", "vn", "eu", "info",
    ];
    for tok in s.split(|c: char| {
        c.is_whitespace() || matches!(c, '/' | '|' | '(' | ')' | '[' | ']' | ':' | ',')
    }) {
        let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-');
        if clean.len() >= 4
            && clean.len() <= 40
            && clean.contains('.')
            && !clean.starts_with('.')
            && !clean.ends_with('.')
            && clean.chars().any(|c| c.is_ascii_alphabetic())
        {
            if let Some((_, tld)) = clean.rsplit_once('.') {
                let tld_low = tld.to_ascii_lowercase();
                if VALID_TLDS.contains(&tld_low.as_str()) {
                    return Some(
                        clean
                            .strip_prefix("www.")
                            .unwrap_or(clean)
                            .to_ascii_lowercase(),
                    );
                }
            }
        }
    }
    None
}

/// Returns true when the browser title indicates InPrivate, Incognito, or Private Browsing.
pub fn is_private_browser_title(raw_title: &str) -> bool {
    let low = raw_title.to_ascii_lowercase();
    low.contains(" - inprivate")
        || low.contains(" - incognito")
        || low.contains("(incognito)")
        || low.contains(" - private browsing")
        || low.contains(" — private browsing")
        || low.contains("new inprivate tab")
        || low.contains("new incognito tab")
        || low.contains("new private tab")
        || low.ends_with("inprivate")
        || low.ends_with("incognito")
}

/// Extracts a concise website, workspace, or window context from an application's title bar.
pub fn extract_window_context(app_key: &str, app_name: &str, raw_title: &str) -> String {
    extract_window_context_with_opts(app_key, app_name, raw_title, true, false)
}

pub fn extract_window_context_with_opts(
    app_key: &str,
    app_name: &str,
    raw_title: &str,
    suppress_private_browsing: bool,
    domain_only_browser: bool,
) -> String {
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
        if suppress_private_browsing && is_private_browser_title(title) {
            return String::new();
        }
        let mut core = title;
        for suffix in [
            " - Google Chrome",
            " - Microsoft Edge",
            " - Brave",
            " - Mozilla Firefox",
            " — Mozilla Firefox",
            " - Opera",
            " - Opera GX",
            " - Vivaldi",
            " - Arc",
            " - Zen Browser",
            " - Chromium",
        ] {
            if let Some(stripped) = core.strip_suffix(suffix) {
                core = strip_browser_profile_suffix(stripped);
                break;
            }
        }
        if matches!(
            core.to_ascii_lowercase().as_str(),
            "new tab"
                | "new incognito tab"
                | "new inprivate tab"
                | "new private tab"
                | "start page"
        ) {
            return if domain_only_browser {
                String::new()
            } else {
                "New Tab".into()
            };
        }
        if matches!(
            core.to_ascii_lowercase().as_str(),
            "settings" | "extensions" | "downloads" | "history" | "bookmarks" | "flags"
        ) {
            return if domain_only_browser {
                String::new()
            } else {
                "Browser Settings".into()
            };
        }
        if let Some(site) = match_known_site(core) {
            return config::canonical_context_name(site);
        }
        if let Some(dom) = extract_domain_token(core) {
            return config::canonical_context_name(&dom);
        }
        if domain_only_browser {
            return String::new();
        }
        for sep in [" | ", " · ", " — ", " - "] {
            if let Some((_, right)) = core.rsplit_once(sep) {
                let candidate = right.trim();
                if (2..=30).contains(&candidate.len()) && candidate.split_whitespace().count() <= 4
                {
                    return config::canonical_context_name(&truncate_clean(candidate, 30));
                }
            }
        }
        return config::canonical_context_name(&truncate_clean(core, 32));
    }

    if is_editor_exe(&exe) {
        if let Some((left, _)) = title.split_once(" – ") {
            let trimmed = left.trim();
            if !trimmed.is_empty() {
                return truncate_clean(trimmed, 32);
            }
        }
        let segs: Vec<&str> = if title.contains(" - ") {
            title
                .split(" - ")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect()
        } else {
            title
                .split(" — ")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect()
        };
        if segs.len() >= 3 {
            return truncate_clean(segs[segs.len() - 2], 32);
        }
        if segs.len() == 2 {
            return truncate_clean(segs[0], 32);
        }
        return truncate_clean(title, 32);
    }

    if is_doc_exe(&exe) {
        let mut core = title;
        for suffix in [
            " - Word",
            " - Excel",
            " - PowerPoint",
            " - OneNote",
            " - Adobe Acrobat",
            " - Adobe Acrobat Reader",
            " - SumatraPDF",
            " - Obsidian",
            " - Notion",
        ] {
            if let Some(stripped) = core.strip_suffix(suffix) {
                core = stripped.trim();
                break;
            }
        }
        if !core.is_empty() && !core.eq_ignore_ascii_case(app_name) {
            return truncate_clean(core, 32);
        }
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

fn ensure_com_init() {
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    windows::Win32::System::Com::CoUninitialize();
                }
            }
        }
    }
    thread_local! {
        static COM_INIT: std::cell::RefCell<Option<ComGuard>> = const { std::cell::RefCell::new(None) };
    }
    COM_INIT.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            *slot = Some(ComGuard(hr.is_ok()));
        }
    });
}

unsafe fn collect_device_audio_pids(dev: &IMMDevice, out: &mut HashSet<u32>) {
    let Ok(mgr): Result<IAudioSessionManager2, _> = dev.Activate(CLSCTX_ALL, None) else {
        return;
    };
    let Ok(sessions): Result<IAudioSessionEnumerator, _> = mgr.GetSessionEnumerator() else {
        return;
    };
    let Ok(count) = sessions.GetCount() else {
        return;
    };
    for i in 0..count {
        let Ok(ctrl) = sessions.GetSession(i) else {
            continue;
        };
        let Ok(state) = ctrl.GetState() else {
            continue;
        };
        if state != AudioSessionStateActive {
            continue;
        }
        let audible = ctrl
            .cast::<IAudioMeterInformation>()
            .ok()
            .and_then(|m| m.GetPeakValue().ok())
            .is_none_or(|peak| peak > 0.001);
        if !audible {
            continue;
        }
        if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
            if let Ok(pid) = ctrl2.GetProcessId() {
                if pid > 4 {
                    out.insert(pid);
                }
            }
        }
    }
}

/// Returns PIDs currently producing audible sound across all active WASAPI render endpoints (headphones, HDMI, Bluetooth, DACs).
pub fn active_audio_pids() -> HashSet<u32> {
    let mut out = HashSet::new();
    ensure_com_init();
    unsafe {
        let Ok(enum_dev): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return out;
        };
        if let Ok(col) = enum_dev.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            if let Ok(n) = col.GetCount() {
                for idx in 0..n {
                    if let Ok(dev) = col.Item(idx) {
                        collect_device_audio_pids(&dev, &mut out);
                    }
                }
                return out;
            }
        }
        if let Ok(dev) = enum_dev.GetDefaultAudioEndpoint(eRender, eMultimedia) {
            collect_device_audio_pids(&dev, &mut out);
        }
    }
    out
}

pub fn is_audio_output_active() -> bool {
    ensure_com_init();
    unsafe {
        let Ok(enum_dev): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return false;
        };
        if let Ok(col) = enum_dev.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            if let Ok(n) = col.GetCount() {
                for idx in 0..n {
                    if let Ok(dev) = col.Item(idx) {
                        if let Ok(meter) = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                        {
                            if meter.GetPeakValue().is_ok_and(|peak| peak > 0.002) {
                                return true;
                            }
                        }
                    }
                }
                return false;
            }
        }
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
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if IsZoomed(hwnd).as_bool() && (style & WS_CAPTION.0) != 0 {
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

fn is_shell_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

fn should_keep_window_with_cloaking(cloaked: u32, on_current: bool, virtual_desktop: u8) -> bool {
    // Exclude app-cloaked windows (suspended UWP frames) everywhere; keep shell-cloaked windows on
    // other Virtual Desktops so background work/audio across desktops keeps accurate VD attribution.
    if (cloaked & 0b001) != 0 {
        return false;
    }
    !(cloaked != 0 && (on_current || virtual_desktop == 0))
}

fn window_cloaked_flags(hwnd: HWND) -> u32 {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if hr.is_ok() {
            cloaked
        } else {
            0
        }
    }
}

pub(crate) fn protocol_type_is_remote(proto: u16) -> bool {
    // WTSClientProtocolType: 0 = console, 1 = legacy ICA, 2 = RDP.
    proto == 2
}

/// Returns `true` when the active session is a Remote Desktop (RDP) session.
pub fn is_remote_desktop_session() -> bool {
    unsafe {
        if GetSystemMetrics(SM_REMOTESESSION) != 0 {
            return true;
        }
        let mut ptr: PWSTR = PWSTR::null();
        let mut bytes: u32 = 0;
        let ok = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSClientProtocolType,
            &mut ptr,
            &mut bytes,
        );
        if ok.is_ok() && !ptr.0.is_null() {
            let remote = bytes >= 2 && protocol_type_is_remote(*ptr.0);
            WTSFreeMemory(ptr.0.cast());
            return remote;
        }
        false
    }
}

static VIRTUAL_DESKTOP_IDS: OnceLock<Mutex<Vec<u128>>> = OnceLock::new();

pub(crate) fn register_desktop_guid(raw: u128) -> u8 {
    if raw == 0 {
        return 0;
    }
    let lock = VIRTUAL_DESKTOP_IDS.get_or_init(|| Mutex::new(Vec::new()));
    let Ok(mut ids) = lock.lock() else {
        return 0;
    };
    if let Some(pos) = ids.iter().position(|&id| id == raw) {
        return (pos + 1).min(255) as u8;
    }
    if ids.len() >= 255 {
        return 255;
    }
    ids.push(raw);
    ids.len() as u8
}

fn window_desktop_info(vdm: Option<&IVirtualDesktopManager>, hwnd: HWND) -> (bool, u8) {
    let Some(mgr) = vdm else {
        return (true, 0);
    };
    let on_current = unsafe { mgr.IsWindowOnCurrentVirtualDesktop(hwnd) }
        .map(|b| b.as_bool())
        .unwrap_or(true);
    let vd_idx = unsafe { mgr.GetWindowDesktopId(hwnd) }
        .ok()
        .map(|g| register_desktop_guid(g.to_u128()))
        .unwrap_or(0);
    (on_current, vd_idx)
}

fn rect_area(r: RECT) -> i64 {
    let w = i64::from((r.right - r.left).max(0));
    let h = i64::from((r.bottom - r.top).max(0));
    w.saturating_mul(h)
}

fn intersect_area(a: RECT, b: RECT) -> i64 {
    let w = i64::from((a.right.min(b.right) - a.left.max(b.left)).max(0));
    let h = i64::from((a.bottom.min(b.bottom) - a.top.max(b.top)).max(0));
    w.saturating_mul(h)
}

fn mostly_occluded(target: RECT, above: &[RECT]) -> bool {
    let total = rect_area(target);
    if total <= 0 {
        return true;
    }
    for &front in above {
        if intersect_area(target, front) * 100 >= total * 85 {
            return true;
        }
    }
    if above.len() < 2 {
        return false;
    }
    let w = target.right - target.left;
    let h = target.bottom - target.top;
    if w <= 0 || h <= 0 {
        return true;
    }
    let mut covered = 0u32;
    for gx in 0..8 {
        let px = target.left + (w * (2 * gx + 1)) / 16;
        for gy in 0..8 {
            let py = target.top + (h * (2 * gy + 1)) / 16;
            if above
                .iter()
                .any(|r| px >= r.left && px < r.right && py >= r.top && py < r.bottom)
            {
                covered += 1;
            }
        }
    }
    covered >= 55
}

pub fn sample_foreground(track_window_context: bool, check_media: bool) -> ForegroundSample {
    sample_desktop_snapshot(track_window_context, check_media, true).foreground
}

pub fn sample_desktop_snapshot(
    track_window_context: bool,
    check_media: bool,
    filter_os_overlays: bool,
) -> DesktopActivitySnapshot {
    sample_desktop_snapshot_with_opts(
        track_window_context,
        check_media,
        filter_os_overlays,
        true,
        false,
    )
}

pub fn sample_desktop_snapshot_with_opts(
    track_window_context: bool,
    check_media: bool,
    filter_os_overlays: bool,
    suppress_private_browsing: bool,
    domain_only_browser: bool,
) -> DesktopActivitySnapshot {
    let idle_secs = user_idle_secs();
    let is_remote_session = is_remote_desktop_session();
    let audio_pids = active_audio_pids();
    let audio_app_keys: HashSet<_> = audio_pids
        .iter()
        .filter_map(|&pid| process_image_path(pid))
        .map(|path| sys::canonical_app_key(&path))
        .collect();
    ensure_com_init();
    let vdm: Option<IVirtualDesktopManager> =
        unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok();

    unsafe {
        let fg = GetForegroundWindow();
        let foreground = if fg.is_invalid() {
            ForegroundSample {
                idle_secs,
                is_shell_idle: true,
                is_remote_session,
                ..Default::default()
            }
        } else {
            let mut cls = [0u16; 64];
            let cls_len = GetClassNameW(fg, &mut cls);
            let cls_name = if cls_len > 0 {
                String::from_utf16_lossy(&cls[..cls_len as usize])
            } else {
                String::new()
            };
            let (_, fg_vd) = window_desktop_info(vdm.as_ref(), fg);
            if is_shell_class(&cls_name) {
                ForegroundSample {
                    hwnd_raw: fg.0 as isize,
                    idle_secs,
                    is_shell_idle: true,
                    virtual_desktop: fg_vd,
                    is_remote_session,
                    ..Default::default()
                }
            } else {
                let (pid, raw_path) = resolve_window_process(fg);
                if raw_path.is_empty()
                    || (filter_os_overlays && config::is_system_overlay_exe(&raw_path))
                {
                    ForegroundSample {
                        hwnd_raw: fg.0 as isize,
                        pid,
                        idle_secs,
                        is_shell_idle: true,
                        virtual_desktop: fg_vd,
                        is_remote_session,
                        ..Default::default()
                    }
                } else {
                    let app_key = sys::canonical_app_key(&raw_path);
                    let app_file = sys::dos_device_path(&raw_path).unwrap_or(raw_path);
                    let app_name = friendly_app_name(&app_file);
                    let context = if track_window_context {
                        let mut title_buf = [0u16; 512];
                        let tlen = GetWindowTextW(fg, &mut title_buf);
                        if tlen > 0 {
                            let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
                            extract_window_context_with_opts(
                                &app_key,
                                &app_name,
                                &title,
                                suppress_private_browsing,
                                domain_only_browser,
                            )
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    let is_fullscreen = is_window_fullscreen(fg);
                    let media_playing = check_media
                        && (audio_pids.contains(&pid) || audio_app_keys.contains(&app_key));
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
                        virtual_desktop: fg_vd,
                        is_remote_session,
                    }
                }
            }
        };

        struct EnumCtx<'a> {
            fg_hwnd: isize,
            track_ctx: bool,
            suppress_private: bool,
            domain_only: bool,
            filter_os: bool,
            vdm: Option<&'a IVirtualDesktopManager>,
            audio_pids: HashSet<u32>,
            above_rects: Vec<RECT>,
            windows: Vec<DesktopWindowSample>,
            current_desktop_idx: u8,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut EnumCtx<'_>);
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return true.into();
            }
            let cloaked = window_cloaked_flags(hwnd);
            let (on_current, virtual_desktop) = window_desktop_info(ctx.vdm, hwnd);
            if !should_keep_window_with_cloaking(cloaked, on_current, virtual_desktop) {
                return true.into();
            }
            if on_current && virtual_desktop > 0 && ctx.current_desktop_idx == 0 {
                ctx.current_desktop_idx = virtual_desktop;
            }
            let mut cls = [0u16; 64];
            let cls_len = GetClassNameW(hwnd, &mut cls);
            if cls_len > 0 {
                let class_name = String::from_utf16_lossy(&cls[..cls_len as usize]);
                if is_shell_class(&class_name) {
                    return true.into();
                }
            }
            let mut title_buf = [0u16; 512];
            let tlen = GetWindowTextW(hwnd, &mut title_buf);
            if tlen <= 0 {
                return true.into();
            }
            let is_minimized = IsIconic(hwnd).as_bool();
            let mut rect = RECT::default();
            if !is_minimized && GetWindowRect(hwnd, &mut rect).is_err() {
                return true.into();
            }
            if !is_minimized && ((rect.right - rect.left) < 140 || (rect.bottom - rect.top) < 90) {
                return true.into();
            }
            let (pid, raw_path) = resolve_window_process(hwnd);
            if raw_path.is_empty() || (ctx.filter_os && config::is_system_overlay_exe(&raw_path)) {
                return true.into();
            }
            let app_key = sys::canonical_app_key(&raw_path);
            let app_file = sys::dos_device_path(&raw_path).unwrap_or(raw_path);
            let app_name = friendly_app_name(&app_file);
            let is_foreground = on_current && hwnd.0 as isize == ctx.fg_hwnd;
            let is_visible_split = if is_minimized || !on_current {
                false
            } else {
                let vis = is_foreground || !mostly_occluded(rect, &ctx.above_rects);
                ctx.above_rects.push(rect);
                vis && !is_foreground
            };
            let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
            let context = if ctx.track_ctx {
                extract_window_context_with_opts(
                    &app_key,
                    &app_name,
                    &title,
                    ctx.suppress_private,
                    ctx.domain_only,
                )
            } else {
                String::new()
            };
            let has_active_audio = ctx.audio_pids.contains(&pid);

            let cand = DesktopWindowSample {
                app_key: app_key.clone(),
                app_name,
                app_file,
                context,
                pid,
                hwnd_raw: hwnd.0 as isize,
                is_foreground,
                is_minimized,
                is_visible_split,
                has_active_audio,
                virtual_desktop,
            };
            ctx.windows.push(cand);
            true.into()
        }

        let mut enum_ctx = EnumCtx {
            fg_hwnd: foreground.hwnd_raw,
            track_ctx: track_window_context,
            suppress_private: suppress_private_browsing,
            domain_only: domain_only_browser,
            filter_os: filter_os_overlays,
            vdm: vdm.as_ref(),
            audio_pids,
            above_rects: Vec::with_capacity(16),
            windows: Vec::with_capacity(16),
            current_desktop_idx: foreground.virtual_desktop,
        };
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut enum_ctx as *mut EnumCtx<'_> as isize),
        );

        // Browser audio often runs inside a helper utility PID rather than the visible browser window PID.
        // Assign it directly when there is one window, or to the foreground / first visible window of that app if none matched by PID.
        let active_virtual_desktop = enum_ctx.current_desktop_idx.max(foreground.virtual_desktop);
        let mut windows = enum_ctx.windows;
        let mut has_direct_audio_app: HashSet<String> = HashSet::new();
        for w in &windows {
            if w.has_active_audio {
                has_direct_audio_app.insert(w.app_key.clone());
            }
        }
        for w in &mut windows {
            if !w.has_active_audio
                && !has_direct_audio_app.contains(&w.app_key)
                && audio_app_keys.contains(&w.app_key)
            {
                w.has_active_audio = true;
                has_direct_audio_app.insert(w.app_key.clone());
            }
        }
        DesktopActivitySnapshot {
            foreground,
            windows,
            active_virtual_desktop,
            is_remote_session,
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
                "Home / X - Google Chrome"
            ),
            "X / Twitter"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "New Tab - Google Chrome"
            ),
            "New Tab"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "• (4) [2] Synthwave Radio - YouTube Music - Google Chrome"
            ),
            "YouTube Music"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\bravesoftware\brave-browser\application\brave.exe",
                "Brave",
                "Build Full-Stack Web Apps with AI - Profile 2 - Brave"
            ),
            "v0.app"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\microsoft\office\root\office16\excel.exe",
                "Microsoft Excel",
                "Q4 Budget 2026.xlsx - Excel"
            ),
            "Q4 Budget 2026.xlsx"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\antigravity\antigravity.exe",
                "Antigravity",
                "Speedmeter App Comprehensive Redesign and Polish - Antigravity"
            ),
            "Speedmeter App Comprehensive…"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\bravesoftware\brave-browser\application\brave.exe",
                "Brave",
                "Episode 9 | Re:ANIME - Brave"
            ),
            "Re:ANIME"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\bravesoftware\brave-browser\application\brave.exe",
                "Brave",
                "KotoPlay - Stream Sub & Dub in HD - Brave"
            ),
            "KotoPlay"
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\bravesoftware\brave-browser\application\brave.exe",
                "Brave",
                "Reading about everything.more in docs - Brave"
            ),
            "Reading about everything.more…"
        );
        // Private / Incognito titles must be suppressed before suffix stripping.
        assert_eq!(
            extract_window_context(
                r"c:\program files (x86)\microsoft\edge\application\msedge.exe",
                "Microsoft Edge",
                "Bank Login - InPrivate - Microsoft Edge"
            ),
            ""
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "Secret Docs - Google Chrome (Incognito)"
            ),
            ""
        );
        assert_eq!(
            extract_window_context(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "Claude Monet - Wikipedia - Google Chrome"
            ),
            "Wikipedia"
        );
        // Domain-only mode keeps known site/domain tokens while omitting arbitrary article titles.
        assert_eq!(
            extract_window_context_with_opts(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "Private Pull Request · GitHub - Google Chrome",
                true,
                true
            ),
            "GitHub"
        );
        assert_eq!(
            extract_window_context_with_opts(
                r"c:\program files\google\chrome\application\chrome.exe",
                "Google Chrome",
                "Arbitrary Page Title Without Domain - Google Chrome",
                true,
                true
            ),
            ""
        );
    }

    #[test]
    fn occlusion_detects_covered_vs_split_windows() {
        let left_half = RECT {
            left: 0,
            top: 0,
            right: 960,
            bottom: 1040,
        };
        let right_half = RECT {
            left: 960,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let maximized = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert!(!mostly_occluded(right_half, &[left_half]));
        assert!(mostly_occluded(left_half, &[maximized]));
    }

    #[test]
    fn rdp_protocol_and_virtual_desktop_registry_work() {
        assert!(!protocol_type_is_remote(0));
        assert!(!protocol_type_is_remote(1));
        assert!(protocol_type_is_remote(2));
        assert_eq!(register_desktop_guid(0), 0);
        let first = register_desktop_guid(0x1111_2222_3333_4444_5555_6666_7777_8888);
        let second = register_desktop_guid(0x9999_AAAA_BBBB_CCCC_DDDD_EEEE_FFFF_0001);
        assert_ne!(first, 0);
        assert_ne!(second, 0);
        assert_ne!(first, second);
        assert_eq!(
            register_desktop_guid(0x1111_2222_3333_4444_5555_6666_7777_8888),
            first
        );
    }

    #[test]
    fn virtual_desktop_cloaking_keeps_off_desktop_shell_windows() {
        // Normal visible window on active desktop.
        assert!(should_keep_window_with_cloaking(0, true, 1));
        // Window cloaked by Explorer (`DWM_CLOAKED_SHELL = 0b010`) because it lives on Virtual Desktop 2.
        assert!(should_keep_window_with_cloaking(0b010, false, 2));
        // Hidden/cloaked shell window on the current desktop or unresolved desktop must still be excluded.
        assert!(!should_keep_window_with_cloaking(0b010, true, 1));
        assert!(!should_keep_window_with_cloaking(0b010, false, 0));
        // Suspended/app-cloaked UWP windows (`DWM_CLOAKED_APP = 0b001`) stay excluded everywhere.
        assert!(!should_keep_window_with_cloaking(0b001, false, 2));
        assert!(!should_keep_window_with_cloaking(0b011, false, 2));
    }
}
