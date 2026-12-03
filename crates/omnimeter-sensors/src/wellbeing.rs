//! Desktop window visibility, Z-order occlusion, per-PID WASAPI audio session detection,
//! UWP unwrapping, and browser/app context extractor for OmniMeter Screen Time & Digital Wellbeing.

use omnimeter_core::{config, sys};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionEnumerator,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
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
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    ShowWindow, GWL_EXSTYLE, SW_MINIMIZE, WS_EX_TOOLWINDOW,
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopActivitySnapshot {
    pub foreground: ForegroundSample,
    pub windows: Vec<DesktopWindowSample>,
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
        let _ = EnumChildWindows(frame_hwnd, Some(cb), LPARAM(&mut state as *mut Search as isize));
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
                        && inside.chars().all(|c| c.is_ascii_digit() || c == '+' || c == '*')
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
        (&["claude.ai", " - claude", "claude"], "Claude"),
        (&["gemini", "gemini.google.com"], "Gemini"),
        (&["perplexity"], "Perplexity"),
        (&["deepseek"], "DeepSeek"),
        (&["grok"], "Grok"),
        (&["notebooklm"], "NotebookLM"),
        (&["hugging face", "huggingface"], "Hugging Face"),
        (&["v0.app", "v0 by vercel", "build full-stack web apps"], "v0.app"),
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
        (&["outlook", "outlook.live.com", "outlook.office"], "Outlook"),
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
        "com", "org", "net", "io", "dev", "app", "ai", "co", "tv", "pm", "me", "gg", "rs",
        "to", "cc", "sh", "so", "ly", "ch", "fm", "uk", "in", "de", "jp", "fr", "ca", "au",
        "us", "edu", "gov", "xyz", "site", "online", "live", "pro", "tech", "wiki", "club",
        "zone", "lol", "fun", "moe", "sx", "vc", "watch", "stream", "anime", "video", "music",
        "cloud", "space", "store", "shop", "news", "blog", "page", "work", "systems", "studio",
        "design", "bz", "gs", "ms", "la", "ws", "ag", "ac", "nu", "is", "it", "es", "nl", "pl",
        "br", "kr", "cn", "tw", "hk", "sg", "id", "my", "ph", "th", "vn", "eu", "info",
    ];
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, '/' | '|' | '(' | ')' | '[' | ']' | ':' | ',')) {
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
            "new tab" | "new incognito tab" | "new inprivate tab" | "new private tab" | "start page"
        ) {
            return "New Tab".into();
        }
        if matches!(
            core.to_ascii_lowercase().as_str(),
            "settings" | "extensions" | "downloads" | "history" | "bookmarks" | "flags"
        ) {
            return "Browser Settings".into();
        }
        if let Some(site) = match_known_site(core) {
            return config::canonical_context_name(site);
        }
        if let Some(dom) = extract_domain_token(core) {
            return config::canonical_context_name(&dom);
        }
        for sep in [" | ", " · ", " — ", " - "] {
            if let Some((_, right)) = core.rsplit_once(sep) {
                let candidate = right.trim();
                if (2..=30).contains(&candidate.len()) && candidate.split_whitespace().count() <= 4 {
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
        let parts: Vec<&str> = title
            .split(['-', '—'])
            .filter(|_| false)
            .collect();
        let _ = parts;
        let segs: Vec<&str> = if title.contains(" - ") {
            title.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect()
        } else {
            title.split(" — ").map(str::trim).filter(|p| !p.is_empty()).collect()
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
    thread_local! {
        static COM_INIT: Cell<bool> = const { Cell::new(false) };
    }
    COM_INIT.with(|init| {
        if !init.get() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            init.set(true);
        }
    });
}

/// Returns PIDs currently producing audible sound via WASAPI per-session enumeration.
pub fn active_audio_pids() -> HashSet<u32> {
    let mut out = HashSet::new();
    ensure_com_init();
    unsafe {
        let Ok(enum_dev): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return out;
        };
        let Ok(dev) = enum_dev.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return out;
        };
        let Ok(mgr): Result<IAudioSessionManager2, _> = dev.Activate(CLSCTX_ALL, None) else {
            return out;
        };
        let Ok(sessions): Result<IAudioSessionEnumerator, _> = mgr.GetSessionEnumerator() else {
            return out;
        };
        let Ok(count) = sessions.GetCount() else {
            return out;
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

fn is_cloaked_window(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        hr.is_ok() && cloaked != 0
    }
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
    false
}

pub fn sample_foreground(track_window_context: bool, check_media: bool) -> ForegroundSample {
    sample_desktop_snapshot(track_window_context, check_media, true).foreground
}

pub fn sample_desktop_snapshot(
    track_window_context: bool,
    check_media: bool,
    filter_os_overlays: bool,
) -> DesktopActivitySnapshot {
    let idle_secs = user_idle_secs();
    let audio_pids = active_audio_pids();
    let media_playing = if check_media && idle_secs >= 10 {
        !audio_pids.is_empty() || is_audio_output_active()
    } else {
        !audio_pids.is_empty()
    };

    unsafe {
        let fg = GetForegroundWindow();
        let foreground = if fg.is_invalid() {
            ForegroundSample {
                idle_secs,
                media_playing,
                is_shell_idle: true,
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
            if is_shell_class(&cls_name) {
                ForegroundSample {
                    hwnd_raw: fg.0 as isize,
                    idle_secs,
                    media_playing,
                    is_shell_idle: true,
                    ..Default::default()
                }
            } else {
                let (pid, raw_path) = resolve_window_process(fg);
                if raw_path.is_empty() || (filter_os_overlays && config::is_system_overlay_exe(&raw_path)) {
                    ForegroundSample {
                        hwnd_raw: fg.0 as isize,
                        pid,
                        idle_secs,
                        media_playing,
                        is_shell_idle: true,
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
        };

        struct EnumCtx {
            fg_hwnd: isize,
            track_ctx: bool,
            filter_os: bool,
            audio_pids: HashSet<u32>,
            above_rects: Vec<RECT>,
            by_app: HashMap<String, DesktopWindowSample>,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut EnumCtx);
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return true.into();
            }
            if is_cloaked_window(hwnd) {
                return true.into();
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
            let is_foreground = hwnd.0 as isize == ctx.fg_hwnd;
            let is_visible_split = if is_minimized {
                false
            } else {
                let vis = is_foreground || !mostly_occluded(rect, &ctx.above_rects);
                ctx.above_rects.push(rect);
                vis && !is_foreground
            };
            let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
            let context = if ctx.track_ctx {
                extract_window_context(&app_key, &app_name, &title)
            } else {
                String::new()
            };
            let has_active_audio = ctx.audio_pids.contains(&pid);

            let rank = |s: &DesktopWindowSample| -> u8 {
                if s.is_foreground {
                    4
                } else if s.has_active_audio {
                    3
                } else if s.is_visible_split {
                    2
                } else if !s.is_minimized {
                    1
                } else {
                    0
                }
            };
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
            };
            match ctx.by_app.get_mut(&app_key) {
                Some(existing) => {
                    let cand_rank = rank(&cand);
                    let ex_rank = rank(existing);
                    let audio = existing.has_active_audio || cand.has_active_audio;
                    if cand_rank > ex_rank || (cand_rank == ex_rank && existing.context.is_empty() && !cand.context.is_empty()) {
                        *existing = cand;
                    }
                    existing.has_active_audio = audio;
                }
                None => {
                    ctx.by_app.insert(app_key, cand);
                }
            }
            true.into()
        }

        let mut enum_ctx = EnumCtx {
            fg_hwnd: foreground.hwnd_raw,
            track_ctx: track_window_context,
            filter_os: filter_os_overlays,
            audio_pids,
            above_rects: Vec::with_capacity(16),
            by_app: HashMap::with_capacity(16),
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut enum_ctx as *mut EnumCtx as isize));

        // Merge child/audio-session-owned audio PIDs with matching app if a browser audio helper PID differs from window PID.
        let mut audio_app_keys: HashSet<String> = HashSet::new();
        for &apid in &enum_ctx.audio_pids {
            if let Some(raw_path) = process_image_path(apid) {
                if !raw_path.is_empty() {
                    audio_app_keys.insert(sys::canonical_app_key(&raw_path));
                }
            }
        }
        let mut windows: Vec<DesktopWindowSample> = enum_ctx.by_app.into_values().collect();
        for w in &mut windows {
            if !w.has_active_audio && audio_app_keys.contains(&w.app_key) {
                w.has_active_audio = true;
            }
        }
        DesktopActivitySnapshot { foreground, windows }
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
    }

    #[test]
    fn occlusion_detects_covered_vs_split_windows() {
        let left_half = RECT { left: 0, top: 0, right: 960, bottom: 1040 };
        let right_half = RECT { left: 960, top: 0, right: 1920, bottom: 1040 };
        let maximized = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert!(!mostly_occluded(right_half, &[left_half]));
        assert!(mostly_occluded(left_half, &[maximized]));
    }
}
