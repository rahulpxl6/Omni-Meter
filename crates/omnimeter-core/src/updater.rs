//! GitHub Releases update checker using Windows WinHTTP (`winhttp.dll`).
//! Zero external HTTP crate dependencies to preserve `--locked` workspace builds.

use serde::Deserialize;
use std::ffi::c_void;
use windows::Win32::Foundation::{FreeLibrary, BOOL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HSTRING, PCWSTR, s, w};

pub const DEFAULT_GITHUB_REPO: &str = "rahulpxl6/Omni-Meter";
pub const DEFAULT_WEBSITE_URL: &str = "https://omni-meter.vercel.app";
const OFFICIAL_RELEASE_HOST: &str = "omni-meter.vercel.app";
const OFFICIAL_RELEASE_PATH: &str = "/api/release/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub repo: String,
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub html_url: String,
    pub published_at: String,
    pub prerelease: bool,
    pub update_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate(ReleaseInfo),
    UpdateAvailable(ReleaseInfo),
    NoReleasePublished { repo: String, detail: String },
    Error(String),
}

impl UpdateCheckOutcome {
    pub fn status_line(&self, current_version: &str) -> String {
        match self {
            Self::UpdateAvailable(rel) => format!(
                "Update available: {} (running v{current_version})",
                rel.tag_name
            ),
            Self::UpToDate(rel) => {
                if rel.tag_name.is_empty() {
                    format!("Up to date on OmniMeter v{current_version}")
                } else {
                    format!("Up to date on OmniMeter v{current_version} (latest {})", rel.tag_name)
                }
            }
            Self::NoReleasePublished { repo, detail } => {
                format!("No GitHub release published for {repo} ({detail}) · running v{current_version}")
            }
            Self::Error(err) => format!("Update check failed: {err}"),
        }
    }

    pub fn release_url(&self) -> Option<&str> {
        match self {
            Self::UpdateAvailable(r) | Self::UpToDate(r) if !r.html_url.is_empty() => {
                Some(&r.html_url)
            }
            _ => None,
        }
    }
}

pub fn normalize_github_repo(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    let stripped = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))
        .unwrap_or(trimmed);
    let stripped = stripped.strip_suffix(".git").unwrap_or(stripped).trim();
    let mut parts = stripped.split('/');
    let owner = parts.next().unwrap_or("").trim();
    let repo = parts.next().unwrap_or("").trim();
    if owner.is_empty()
        || repo.is_empty()
        || parts.next().is_some()
        || !owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        || !repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("Use owner/repo format (for example rahulpxl6/Omni-Meter).");
    }
    Ok(format!("{owner}/{repo}"))
}

pub fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next().unwrap_or("");
    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u64>().ok()?;
    let minor = nums.next()?.parse::<u64>().ok()?;
    let patch = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    if nums.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, remote_tag: &str) -> bool {
    let Some(cur) = parse_semver_triple(current) else {
        return false;
    };
    let Some(rem) = parse_semver_triple(remote_tag) else {
        return false;
    };
    rem > cur
}

#[derive(Deserialize)]
struct GitHubReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
}

pub fn parse_github_release_json(
    repo: &str,
    current_version: &str,
    json: &str,
) -> UpdateCheckOutcome {
    let parsed: GitHubReleasePayload = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => return UpdateCheckOutcome::Error(format!("Invalid GitHub API JSON: {e}")),
    };
    if parsed.tag_name.trim().is_empty() || parsed.draft {
        return UpdateCheckOutcome::NoReleasePublished {
            repo: repo.to_string(),
            detail: "no public release tag".to_string(),
        };
    }
    let clean_ver = parsed
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(current_version, &parsed.tag_name);
    let info = ReleaseInfo {
        repo: repo.to_string(),
        tag_name: parsed.tag_name,
        version: clean_ver,
        name: parsed.name,
        html_url: parsed.html_url,
        published_at: parsed.published_at,
        prerelease: parsed.prerelease,
        update_available,
    };
    if update_available {
        UpdateCheckOutcome::UpdateAvailable(info)
    } else {
        UpdateCheckOutcome::UpToDate(info)
    }
}

type HInternet = *mut c_void;
type WinHttpOpenFn = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> HInternet;
type WinHttpSetTimeoutsFn = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> BOOL;
type WinHttpConnectFn = unsafe extern "system" fn(HInternet, PCWSTR, u16, u32) -> HInternet;
type WinHttpOpenRequestFn =
    unsafe extern "system" fn(HInternet, PCWSTR, PCWSTR, PCWSTR, PCWSTR, *const PCWSTR, u32) -> HInternet;
type WinHttpSendRequestFn =
    unsafe extern "system" fn(HInternet, PCWSTR, u32, *const c_void, u32, u32, usize) -> BOOL;
type WinHttpReceiveResponseFn = unsafe extern "system" fn(HInternet, *mut c_void) -> BOOL;
type WinHttpQueryHeadersFn =
    unsafe extern "system" fn(HInternet, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> BOOL;
type WinHttpQueryDataAvailableFn = unsafe extern "system" fn(HInternet, *mut u32) -> BOOL;
type WinHttpReadDataFn = unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> BOOL;
type WinHttpCloseHandleFn = unsafe extern "system" fn(HInternet) -> BOOL;

pub fn check_for_updates(repo_input: &str, current_version: &str) -> UpdateCheckOutcome {
    let repo = match normalize_github_repo(if repo_input.trim().is_empty() {
        DEFAULT_GITHUB_REPO
    } else {
        repo_input
    }) {
        Ok(r) => r,
        Err(msg) => return UpdateCheckOutcome::Error(msg.to_string()),
    };

    if repo.eq_ignore_ascii_case(DEFAULT_GITHUB_REPO) {
        if let Ok((200, body)) =
            winhttp_https_get(OFFICIAL_RELEASE_HOST, OFFICIAL_RELEASE_PATH, current_version)
        {
            let outcome = parse_github_release_json(&repo, current_version, &body);
            if !matches!(
                outcome,
                UpdateCheckOutcome::Error(_) | UpdateCheckOutcome::NoReleasePublished { .. }
            ) {
                return outcome;
            }
        }
    }

    check_github_release(&repo, current_version)
}

pub fn check_github_release(repo_input: &str, current_version: &str) -> UpdateCheckOutcome {
    let repo = match normalize_github_repo(if repo_input.trim().is_empty() {
        DEFAULT_GITHUB_REPO
    } else {
        repo_input
    }) {
        Ok(r) => r,
        Err(msg) => return UpdateCheckOutcome::Error(msg.to_string()),
    };
    let path = format!("/repos/{repo}/releases/latest");
    match winhttp_https_get("api.github.com", &path, current_version) {
        Ok((200, body)) => parse_github_release_json(&repo, current_version, &body),
        Ok((404, _)) => UpdateCheckOutcome::NoReleasePublished {
            repo,
            detail: "HTTP 404".to_string(),
        },
        Ok((403 | 429, _)) => UpdateCheckOutcome::Error("GitHub API rate limit reached".into()),
        Ok((code, _)) => UpdateCheckOutcome::Error(format!("GitHub API returned HTTP {code}")),
        Err(err) => UpdateCheckOutcome::Error(err),
    }
}

fn winhttp_https_get(
    host: &str,
    path: &str,
    current_version: &str,
) -> Result<(u32, String), String> {
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const MAX_BODY_BYTES: usize = 256 * 1024;

    let lib = unsafe { LoadLibraryW(w!("winhttp.dll")) }
        .map_err(|e| format!("Could not load winhttp.dll: {e}"))?;

    struct LibGuard(windows::Win32::Foundation::HMODULE);
    impl Drop for LibGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = FreeLibrary(self.0);
            }
        }
    }
    let _lib_guard = LibGuard(lib);

    macro_rules! load_sym {
        ($name:literal, $ty:ty) => {{
            let sym = unsafe { GetProcAddress(lib, s!($name)) }
                .ok_or_else(|| format!("winhttp export missing: {}", $name))?;
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(sym) }
        }};
    }

    let fn_open = load_sym!("WinHttpOpen", WinHttpOpenFn);
    let fn_timeouts = load_sym!("WinHttpSetTimeouts", WinHttpSetTimeoutsFn);
    let fn_connect = load_sym!("WinHttpConnect", WinHttpConnectFn);
    let fn_open_req = load_sym!("WinHttpOpenRequest", WinHttpOpenRequestFn);
    let fn_send = load_sym!("WinHttpSendRequest", WinHttpSendRequestFn);
    let fn_recv = load_sym!("WinHttpReceiveResponse", WinHttpReceiveResponseFn);
    let fn_query_hdr = load_sym!("WinHttpQueryHeaders", WinHttpQueryHeadersFn);
    let fn_query_avail = load_sym!("WinHttpQueryDataAvailable", WinHttpQueryDataAvailableFn);
    let fn_read = load_sym!("WinHttpReadData", WinHttpReadDataFn);
    let fn_close = load_sym!("WinHttpCloseHandle", WinHttpCloseHandleFn);

    struct HandleGuard(HInternet, WinHttpCloseHandleFn);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = (self.1)(self.0);
                }
            }
        }
    }

    let agent = HSTRING::from(format!("OmniMeter/{current_version}"));
    let mut h_session = unsafe {
        fn_open(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if h_session.is_null() {
        h_session = unsafe {
            fn_open(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
    }
    if h_session.is_null() {
        return Err("WinHttpOpen failed".into());
    }
    let session_guard = HandleGuard(h_session, fn_close);
    unsafe {
        let _ = fn_timeouts(session_guard.0, 5_000, 5_000, 5_000, 7_000);
    }

    let host_w = HSTRING::from(host);
    let h_connect = unsafe { fn_connect(session_guard.0, PCWSTR(host_w.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0) };
    if h_connect.is_null() {
        return Err(format!("Unable to connect to {host}"));
    }
    let connect_guard = HandleGuard(h_connect, fn_close);

    let path_w = HSTRING::from(path);
    let h_req = unsafe {
        fn_open_req(
            connect_guard.0,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if h_req.is_null() {
        return Err("WinHttpOpenRequest failed".into());
    }
    let req_guard = HandleGuard(h_req, fn_close);

    let hdrs = w!("Accept: application/vnd.github+json, application/json\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
    if !unsafe { fn_send(req_guard.0, hdrs, u32::MAX, std::ptr::null(), 0, 0, 0) }.as_bool() {
        return Err("Network offline or TLS request failed".into());
    }
    if !unsafe { fn_recv(req_guard.0, std::ptr::null_mut()) }.as_bool() {
        return Err(format!("No response received from {host}"));
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut hdr_index: u32 = 0;
    let _ = unsafe {
        fn_query_hdr(
            req_guard.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            &mut hdr_index,
        )
    };

    let mut body = Vec::new();
    loop {
        let mut avail: u32 = 0;
        if !unsafe { fn_query_avail(req_guard.0, &mut avail) }.as_bool() || avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(16 * 1024).min(MAX_BODY_BYTES.saturating_sub(body.len()));
        if to_read == 0 {
            break;
        }
        let mut chunk = vec![0u8; to_read];
        let mut read = 0u32;
        if !unsafe { fn_read(req_guard.0, chunk.as_mut_ptr().cast(), to_read as u32, &mut read) }.as_bool()
            || read == 0
        {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if body.len() >= MAX_BODY_BYTES {
            break;
        }
    }
    Ok((status_code, String::from_utf8_lossy(&body).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_repo_slugs_and_rejects_invalid_inputs() {
        assert_eq!(normalize_github_repo("rahulpxl6/Omni-Meter").unwrap(), "rahulpxl6/Omni-Meter");
        assert_eq!(
            normalize_github_repo("https://github.com/rahulpxl6/Omni-Meter.git/").unwrap(),
            "rahulpxl6/Omni-Meter"
        );
        assert!(normalize_github_repo("just-owner").is_err());
        assert!(normalize_github_repo("https://evil.com/a/b").is_err());
        assert!(normalize_github_repo("a/b/c").is_err());
    }

    #[test]
    fn compares_semver_and_parses_github_release_payloads() {
        assert_eq!(parse_semver_triple("v2.1.0"), Some((2, 1, 0)));
        assert_eq!(parse_semver_triple("2.0.4-rc.1"), Some((2, 0, 4)));
        assert!(is_newer_version("2.0.4", "v2.1.0"));
        assert!(!is_newer_version("2.0.4", "v2.0.4"));
        assert!(!is_newer_version("2.1.0", "v2.0.9"));

        let newer = parse_github_release_json(
            "rahulpxl6/Omni-Meter",
            "2.0.4",
            r#"{"tag_name":"v2.1.0","name":"OmniMeter v2.1.0","html_url":"https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.1.0","published_at":"2026-12-10T00:00:00Z","prerelease":false,"draft":false}"#,
        );
        assert!(matches!(newer, UpdateCheckOutcome::UpdateAvailable(_)));
        assert_eq!(
            newer.release_url(),
            Some("https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.1.0")
        );

        let same = parse_github_release_json(
            "rahulpxl6/Omni-Meter",
            "2.1.0",
            r#"{"tag_name":"v2.1.0","html_url":"https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.1.0"}"#,
        );
        assert!(matches!(same, UpdateCheckOutcome::UpToDate(_)));

        let draft = parse_github_release_json(
            "rahulpxl6/Omni-Meter",
            "2.0.4",
            r#"{"tag_name":"v2.1.0","draft":true}"#,
        );
        assert!(matches!(draft, UpdateCheckOutcome::NoReleasePublished { .. }));

        let web_manifest = parse_github_release_json(
            DEFAULT_GITHUB_REPO,
            "2.0.5",
            r#"{"tag_name":"v2.0.6","version":"2.0.6","name":"OmniMeter v2.0.6","html_url":"https://omni-meter.vercel.app/changelog","published_at":"2026-12-10T10:00:00Z","prerelease":false,"draft":false}"#,
        );
        assert!(matches!(web_manifest, UpdateCheckOutcome::UpdateAvailable(_)));
        assert_eq!(
            web_manifest.release_url(),
            Some("https://omni-meter.vercel.app/changelog")
        );
    }
}
