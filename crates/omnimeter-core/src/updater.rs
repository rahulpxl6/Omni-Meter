//! GitHub Releases update checker using Windows WinHTTP (`winhttp.dll`).
//! Zero external HTTP crate dependencies to preserve `--locked` workspace builds.

use serde::Deserialize;
use std::ffi::c_void;
use windows::core::{s, w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, BOOL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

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
    pub sha256: Option<String>,
    pub download_url: Option<String>,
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
                    format!(
                        "Up to date on OmniMeter v{current_version} (latest {})",
                        rel.tag_name
                    )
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
        || matches!(owner, "." | "..")
        || matches!(repo, "." | "..")
        || owner.contains("..")
        || repo.contains("..")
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

fn is_allowed_release_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com" | "www.github.com" | "omni-meter.vercel.app"
    )
}

fn is_allowed_installer_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com"
            | "www.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
            | "omni-meter.vercel.app"
    )
}

fn parse_https_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS URLs are permitted".to_string())?;
    let (host, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains('@') || host.contains(':') {
        return Err("Unsupported HTTPS host format".into());
    }
    Ok((host.to_ascii_lowercase(), path.to_string()))
}
fn fallback_release_url(repo: &str) -> String {
    format!("https://github.com/{repo}/releases/latest")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerDownloadOutcome {
    pub path: std::path::PathBuf,
    pub sha256: String,
    pub bytes: u64,
    pub authenticode: omnimeter_ipc::trust::AuthenticodeStatus,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreReleaseId {
    Numeric(u64),
    Alpha(String),
}

impl Ord for PreReleaseId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::Alpha(_)) => std::cmp::Ordering::Less,
            (Self::Alpha(_), Self::Numeric(_)) => std::cmp::Ordering::Greater,
            (Self::Alpha(a), Self::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreReleaseId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreReleaseId>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let no_build = s.split('+').next().unwrap_or("");
    let (core, pre_raw) = match no_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (no_build, None),
    };
    let (major, minor, patch) = parse_semver_triple(core)?;
    let mut pre = Vec::new();
    if let Some(p) = pre_raw {
        for part in p.split('.').filter(|seg| !seg.is_empty()) {
            if let Ok(num) = part.parse::<u64>() {
                pre.push(PreReleaseId::Numeric(num));
            } else {
                pre.push(PreReleaseId::Alpha(part.to_ascii_lowercase()));
            }
        }
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

pub fn is_newer_version(current: &str, remote_tag: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(rem) = parse_semver(remote_tag) else {
        return false;
    };
    rem > cur
}

#[derive(Deserialize)]
struct GitHubReleaseAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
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
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubReleaseAsset>,
}

fn normalize_sha256_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

pub fn parse_sha256_sum_file(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first_token = trimmed.split([' ', '\t']).next().unwrap_or(trimmed);
        if let Some(hex) = normalize_sha256_hex(first_token) {
            return Some(hex);
        }
    }
    None
}

fn find_sha256_sidecar_url(json: &str) -> Option<String> {
    let parsed: GitHubReleasePayload = serde_json::from_str(json).ok()?;
    parsed
        .assets
        .into_iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.ends_with(".exe.sha256") && is_allowed_installer_url(&a.browser_download_url)
        })
        .map(|a| a.browser_download_url.trim().to_string())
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
    let current_is_prerelease = parse_semver(current_version).is_some_and(|v| !v.pre.is_empty());
    let remote_is_prerelease =
        parsed.prerelease || parse_semver(&parsed.tag_name).is_some_and(|v| !v.pre.is_empty());
    let update_available = if remote_is_prerelease && !current_is_prerelease {
        false
    } else {
        is_newer_version(current_version, &parsed.tag_name)
    };
    let html_url = if is_allowed_release_url(&parsed.html_url) {
        parsed.html_url.trim().to_string()
    } else {
        fallback_release_url(repo)
    };
    let installer_asset = parsed
        .assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.starts_with("omnimeter-setup-")
                && lower.ends_with(".exe")
                && is_allowed_installer_url(&a.browser_download_url)
        })
        .or_else(|| {
            parsed.assets.iter().find(|a| {
                a.name.to_ascii_lowercase().ends_with(".exe")
                    && is_allowed_installer_url(&a.browser_download_url)
            })
        });
    let download_url = parsed
        .download_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_allowed_release_url(u) || is_allowed_installer_url(u))
        .map(ToString::to_string)
        .or_else(|| installer_asset.map(|a| a.browser_download_url.trim().to_string()));
    let sha256 = parsed
        .sha256
        .as_deref()
        .and_then(normalize_sha256_hex)
        .or_else(|| {
            installer_asset
                .and_then(|a| a.digest.as_deref())
                .and_then(normalize_sha256_hex)
        });
    let info = ReleaseInfo {
        repo: repo.to_string(),
        tag_name: parsed.tag_name,
        version: clean_ver,
        name: parsed.name,
        html_url,
        published_at: parsed.published_at,
        prerelease: parsed.prerelease,
        update_available,
        sha256,
        download_url,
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
type WinHttpOpenRequestFn = unsafe extern "system" fn(
    HInternet,
    PCWSTR,
    PCWSTR,
    PCWSTR,
    PCWSTR,
    *const PCWSTR,
    u32,
) -> HInternet;
type WinHttpSetOptionFn = unsafe extern "system" fn(HInternet, u32, *const c_void, u32) -> BOOL;
type WinHttpSendRequestFn =
    unsafe extern "system" fn(HInternet, PCWSTR, u32, *const c_void, u32, u32, usize) -> BOOL;
type WinHttpReceiveResponseFn = unsafe extern "system" fn(HInternet, *mut c_void) -> BOOL;
type WinHttpQueryHeadersFn =
    unsafe extern "system" fn(HInternet, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> BOOL;
type WinHttpQueryDataAvailableFn = unsafe extern "system" fn(HInternet, *mut u32) -> BOOL;
type WinHttpReadDataFn = unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> BOOL;
type WinHttpCloseHandleFn = unsafe extern "system" fn(HInternet) -> BOOL;

fn attach_sha256_sidecar(outcome: &mut UpdateCheckOutcome, body: &str, current_version: &str) {
    let missing_sha = match outcome {
        UpdateCheckOutcome::UpdateAvailable(info) | UpdateCheckOutcome::UpToDate(info) => {
            info.sha256.is_none()
        }
        _ => false,
    };
    if !missing_sha {
        return;
    }
    if let Some(sidecar_url) = find_sha256_sidecar_url(body) {
        if let Ok((host, side_path)) = parse_https_url(&sidecar_url) {
            if let Ok((200, sum_text)) = winhttp_https_get(&host, &side_path, current_version) {
                if let Some(hex) = parse_sha256_sum_file(&sum_text) {
                    match outcome {
                        UpdateCheckOutcome::UpdateAvailable(info)
                        | UpdateCheckOutcome::UpToDate(info) => {
                            info.sha256 = Some(hex);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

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
        if let Ok((200, body)) = winhttp_https_get(
            OFFICIAL_RELEASE_HOST,
            OFFICIAL_RELEASE_PATH,
            current_version,
        ) {
            let mut outcome = parse_github_release_json(&repo, current_version, &body);
            match outcome {
                UpdateCheckOutcome::UpdateAvailable(_) | UpdateCheckOutcome::UpToDate(_) => {
                    attach_sha256_sidecar(&mut outcome, &body, current_version);
                    // Official manifest succeeded cleanly; avoid redundant unauthenticated GitHub calls.
                    return outcome;
                }
                UpdateCheckOutcome::Error(_) | UpdateCheckOutcome::NoReleasePublished { .. } => {}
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
        Ok((200, body)) => {
            let mut outcome = parse_github_release_json(&repo, current_version, &body);
            attach_sha256_sidecar(&mut outcome, &body, current_version);
            outcome
        }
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
    const MAX_BODY_BYTES: usize = 256 * 1024;
    let hdrs = w!("Accept: application/vnd.github+json, application/json\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
    let mut body = Vec::new();
    let status = winhttp_https_stream(host, path, current_version, hdrs, 7_000, None, |chunk| {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(format!("Response from {host} exceeded maximum size"));
        }
        body.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// Explicitly user-initiated HTTPS download throughput check (Cloudflare speed CDN, capped at `max_bytes`).
/// Never called automatically by background polling. Returns `(bytes_downloaded, elapsed_secs, bytes_per_sec)`.
pub fn measure_https_download_throughput(
    max_bytes: usize,
    current_version: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(u64, f64, f64), String> {
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Cancelled by user".into());
    }
    let target_bytes = max_bytes.clamp(256 * 1024, 25 * 1024 * 1024);
    let path = format!("/__down?bytes={target_bytes}");
    let hdrs = w!("Accept: application/octet-stream\r\n");
    let started = std::time::Instant::now();
    let mut total: u64 = 0;
    let status = winhttp_https_stream(
        "speed.cloudflare.com",
        &path,
        current_version,
        hdrs,
        15_000,
        Some(cancel),
        |chunk| {
            total = total.saturating_add(chunk.len() as u64);
            if total >= target_bytes as u64 {
                Err("__DONE__".into())
            } else {
                Ok(())
            }
        },
    );
    match status {
        Ok(code) if code != 200 => return Err(format!("Speed endpoint returned HTTP {code}")),
        Err(e) if e != "__DONE__" => return Err(e),
        _ => {}
    }
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Cancelled by user".into());
    }
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    if total == 0 {
        return Err("No throughput payload received".into());
    }
    Ok((total, elapsed, total as f64 / elapsed))
}

/// Explicitly user-initiated HTTPS upload throughput check (Cloudflare speed CDN).
/// Never called automatically. Returns `(bytes_uploaded, elapsed_secs, bytes_per_sec)`.
pub fn measure_https_upload_throughput(
    payload_bytes: usize,
    current_version: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(u64, f64, f64), String> {
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Cancelled by user".into());
    }
    let target_bytes = payload_bytes.clamp(256 * 1024, 8 * 1024 * 1024);
    let mut payload = vec![0u8; target_bytes];
    for (idx, byte) in payload.iter_mut().enumerate() {
        *byte = (idx.wrapping_mul(73) ^ (idx >> 5)) as u8;
    }
    let hdrs = w!("Content-Type: application/octet-stream\r\n");
    let started = std::time::Instant::now();
    let status = winhttp_https_request(
        w!("POST"),
        "speed.cloudflare.com",
        "/__up",
        current_version,
        hdrs,
        Some(&payload),
        20_000,
        Some(cancel),
        |_chunk, _| Ok(()),
    )?;
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Cancelled by user".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("Upload endpoint returned HTTP {status}"));
    }
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    Ok((target_bytes as u64, elapsed, target_bytes as f64 / elapsed))
}

/// Downloads an installer over allowlisted HTTPS, verifies SHA-256 & Authenticode trust,
/// and writes it atomically to `dest_path`.
pub fn download_and_verify_installer(
    url: &str,
    expected_sha256: &str,
    dest_path: &std::path::Path,
    current_version: &str,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<InstallerDownloadOutcome, String> {
    use std::io::Write;
    if !is_allowed_installer_url(url) {
        return Err("Installer URL is not from an allowlisted release host".into());
    }
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Valid 64-hex SHA-256 checksum required before downloading installer".into());
    }
    if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire)) {
        return Err("Cancelled by user".into());
    }
    let (host, path) = parse_https_url(url)?;
    let parent = dest_path
        .parent()
        .ok_or_else(|| "Invalid installer destination path".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Cannot create download directory: {e}"))?;
    let part = dest_path.with_extension("exe.part");
    let _ = std::fs::remove_file(&part);
    let mut file = std::fs::File::create(&part)
        .map_err(|e| format!("Cannot create staging file {}: {e}", part.display()))?;

    const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;
    let mut written = 0u64;
    let hdrs = w!("Accept: application/octet-stream\r\n");
    let res = winhttp_https_request(
        w!("GET"),
        &host,
        &path,
        current_version,
        hdrs,
        None,
        60_000,
        cancel,
        |chunk, expected_total| {
            written = written.saturating_add(chunk.len() as u64);
            if written > MAX_INSTALLER_BYTES {
                return Err("Installer payload exceeds 256 MiB safety cap".into());
            }
            file.write_all(chunk)
                .map_err(|e| format!("Write error while staging installer: {e}"))?;
            on_progress(written, expected_total);
            Ok(())
        },
    );
    drop(file);
    let status = match res {
        Ok(code) => code,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    if status != 200 || written == 0 {
        let _ = std::fs::remove_file(&part);
        return Err(format!("Installer download failed (HTTP {status})"));
    }
    let sha256 = match verify_file_sha256(&part, &expected) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    let authenticode = match omnimeter_ipc::trust::verify_executable_trust(&part, false) {
        Ok(status) => status,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    let _ = std::fs::remove_file(dest_path);
    std::fs::rename(&part, dest_path)
        .map_err(|e| format!("Could not move verified installer into place: {e}"))?;
    Ok(InstallerDownloadOutcome {
        path: dest_path.to_path_buf(),
        sha256,
        bytes: written,
        authenticode,
    })
}

fn winhttp_https_stream(
    host: &str,
    path: &str,
    current_version: &str,
    hdrs: PCWSTR,
    recv_timeout_ms: i32,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<u32, String> {
    winhttp_https_request(
        w!("GET"),
        host,
        path,
        current_version,
        hdrs,
        None,
        recv_timeout_ms,
        cancel,
        |chunk, _| on_chunk(chunk),
    )
}

#[allow(clippy::too_many_arguments)]
fn winhttp_https_request(
    method: PCWSTR,
    host: &str,
    path: &str,
    current_version: &str,
    hdrs: PCWSTR,
    body: Option<&[u8]>,
    recv_timeout_ms: i32,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_chunk: impl FnMut(&[u8], u64) -> Result<(), String>,
) -> Result<u32, String> {
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP: u32 = 1;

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
    let fn_set_opt = load_sym!("WinHttpSetOption", WinHttpSetOptionFn);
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
        let _ = fn_timeouts(session_guard.0, 5_000, 5_000, 5_000, recv_timeout_ms);
    }

    let host_w = HSTRING::from(host);
    let h_connect = unsafe {
        fn_connect(
            session_guard.0,
            PCWSTR(host_w.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        )
    };
    if h_connect.is_null() {
        return Err(format!("Unable to connect to {host}"));
    }
    let connect_guard = HandleGuard(h_connect, fn_close);

    let path_w = HSTRING::from(path);
    let h_req = unsafe {
        fn_open_req(
            connect_guard.0,
            method,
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
    let redir_policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
    unsafe {
        let _ = fn_set_opt(
            req_guard.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&redir_policy as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let (opt_ptr, opt_len) = match body {
        Some(slice) => {
            let len = slice.len().min(u32::MAX as usize) as u32;
            (slice.as_ptr().cast(), len)
        }
        None => (std::ptr::null(), 0u32),
    };
    if !unsafe { fn_send(req_guard.0, hdrs, u32::MAX, opt_ptr, opt_len, opt_len, 0) }.as_bool() {
        return Err("Network offline or TLS request failed".into());
    }
    if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire)) {
        return Err("Cancelled by user".into());
    }
    if !unsafe { fn_recv(req_guard.0, std::ptr::null_mut()) }.as_bool() {
        return Err(format!("No response received from {host}"));
    }

    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut hdr_index: u32 = 0;
    if !unsafe {
        fn_query_hdr(
            req_guard.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            &mut hdr_index,
        )
    }
    .as_bool()
        || status_code == 0
    {
        return Err(format!("Unable to read HTTP status from {host}"));
    }
    let mut content_len: u32 = 0;
    let mut cl_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut cl_index: u32 = 0;
    let ok_cl = unsafe {
        fn_query_hdr(
            req_guard.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            (&mut content_len as *mut u32).cast(),
            &mut cl_len,
            &mut cl_index,
        )
    }
    .as_bool();
    let expected_total = if ok_cl { u64::from(content_len) } else { 0 };

    let mut total_read: u64 = 0;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire)) {
            return Err("Cancelled by user".into());
        }
        let mut avail: u32 = 0;
        if !unsafe { fn_query_avail(req_guard.0, &mut avail) }.as_bool() {
            let err = unsafe { windows::Win32::Foundation::GetLastError().0 };
            return Err(format!("WinHTTP query failed from {host} (error {err})"));
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(chunk.len());
        let mut read = 0u32;
        if !unsafe {
            fn_read(
                req_guard.0,
                chunk.as_mut_ptr().cast(),
                to_read as u32,
                &mut read,
            )
        }
        .as_bool()
        {
            let err = unsafe { windows::Win32::Foundation::GetLastError().0 };
            return Err(format!("WinHTTP read failed from {host} (error {err})"));
        }
        if read == 0 {
            break;
        }
        total_read = total_read.saturating_add(u64::from(read));
        on_chunk(&chunk[..read as usize], expected_total)?;
    }
    if expected_total > 0 && total_read < expected_total {
        return Err(format!(
            "Truncated HTTPS response from {host}: received {total_read} of {expected_total} bytes"
        ));
    }
    Ok(status_code)
}

pub fn verify_file_sha256(path: &std::path::Path, expected_hex: &str) -> Result<String, String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Release manifest did not provide a valid 64-hex SHA-256 checksum".into());
    }
    let actual = crate::security::sha256_file(path)?;
    if actual != expected {
        return Err(format!(
            "SHA-256 verification failed: expected {expected}, computed {actual}"
        ));
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_repo_slugs_and_rejects_invalid_inputs() {
        assert_eq!(
            normalize_github_repo("rahulpxl6/Omni-Meter").unwrap(),
            "rahulpxl6/Omni-Meter"
        );
        assert_eq!(
            normalize_github_repo("https://github.com/rahulpxl6/Omni-Meter.git/").unwrap(),
            "rahulpxl6/Omni-Meter"
        );
        assert!(normalize_github_repo("just-owner").is_err());
        assert!(normalize_github_repo("https://evil.com/a/b").is_err());
        assert!(normalize_github_repo("a/b/c").is_err());
        assert!(normalize_github_repo("../evil").is_err());
        assert!(normalize_github_repo("owner/..").is_err());
        assert!(normalize_github_repo("a..b/repo").is_err());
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
        assert!(matches!(
            draft,
            UpdateCheckOutcome::NoReleasePublished { .. }
        ));

        let web_manifest = parse_github_release_json(
            DEFAULT_GITHUB_REPO,
            "2.0.5",
            r#"{"tag_name":"v2.0.6","version":"2.0.6","name":"OmniMeter v2.0.6","html_url":"https://omni-meter.vercel.app/changelog","published_at":"2026-12-10T10:00:00Z","prerelease":false,"draft":false}"#,
        );
        assert!(matches!(
            web_manifest,
            UpdateCheckOutcome::UpdateAvailable(_)
        ));
        assert_eq!(
            web_manifest.release_url(),
            Some("https://omni-meter.vercel.app/changelog")
        );

        assert!(is_newer_version("2.1.0-rc.1", "2.1.0"));
        assert!(is_newer_version("2.0.6-rc.1", "v2.0.6-rc.2"));
        assert!(!is_newer_version("2.1.0", "2.1.0-rc.1"));

        let prerelease_for_stable = parse_github_release_json(
            DEFAULT_GITHUB_REPO,
            "2.0.5",
            r#"{"tag_name":"v2.0.6-rc.1","html_url":"https://evil.example/payload","prerelease":true}"#,
        );
        assert!(matches!(
            prerelease_for_stable,
            UpdateCheckOutcome::UpToDate(_)
        ));
        assert_eq!(
            prerelease_for_stable.release_url(),
            Some("https://github.com/rahulpxl6/Omni-Meter/releases/latest")
        );

        let gh_native = parse_github_release_json(
            DEFAULT_GITHUB_REPO,
            "2.4.1",
            r#"{"tag_name":"v2.4.2","html_url":"https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.4.2","assets":[{"name":"OmniMeter-Setup-2.4.2.exe","browser_download_url":"https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.4.2/OmniMeter-Setup-2.4.2.exe","digest":"sha256:0d8b412df1e502305d6ed33af2996e88b88b070da14e1aa3c4f30b99c4b7fee2"}]}"#,
        );
        match gh_native {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.version, "2.4.2");
                assert_eq!(
                    info.download_url.as_deref(),
                    Some("https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.4.2/OmniMeter-Setup-2.4.2.exe")
                );
                assert_eq!(
                    info.sha256.as_deref(),
                    Some("0d8b412df1e502305d6ed33af2996e88b88b070da14e1aa3c4f30b99c4b7fee2")
                );
            }
            other => panic!("expected native GitHub fallback UpdateAvailable, got {other:?}"),
        }
    }

    #[test]
    fn cancelled_throughput_test_aborts_before_network_io() {
        let flag = std::sync::atomic::AtomicBool::new(true);
        let res = measure_https_download_throughput(1024 * 1024, "2.3.0", &flag);
        assert_eq!(res.unwrap_err(), "Cancelled by user");
        let up_res = measure_https_upload_throughput(512 * 1024, "2.3.0", &flag);
        assert_eq!(up_res.unwrap_err(), "Cancelled by user");
        let dl_err = download_and_verify_installer(
            "https://evil.example.com/setup.exe",
            &"a".repeat(64),
            std::path::Path::new("unused.exe"),
            "2.3.0",
            None,
            |_, _| {},
        );
        assert!(dl_err.is_err());
    }

    #[test]
    fn sha256_verifier_accepts_matching_digest_and_rejects_mismatch() {
        let dir = std::env::temp_dir().join(format!(
            "omnimeter-upd-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("installer.exe");
        std::fs::write(&p, b"abc").unwrap();
        let good = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert_eq!(
            verify_file_sha256(&p, good).unwrap(),
            good.to_ascii_lowercase()
        );
        assert!(verify_file_sha256(&p, &"0".repeat(64)).is_err());
        assert!(verify_file_sha256(&p, "short").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha256_sidecar_and_portable_zip_filtering_behave_cleanly() {
        let sum = "AABBCCDDEEFF00112233445566778899AABBCCDDEEFF00112233445566778899 *OmniMeter-Setup-2.5.0.exe\r\n";
        assert_eq!(
            parse_sha256_sum_file(sum).as_deref(),
            Some("aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899")
        );

        let payload = r#"{
            "tag_name": "v2.5.0",
            "html_url": "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.5.0",
            "assets": [
                {"name": "OmniMeter-2.5.0-portable-x64.zip", "browser_download_url": "https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.5.0/OmniMeter-2.5.0-portable-x64.zip", "digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111"},
                {"name": "OmniMeter-Setup-2.5.0.exe", "browser_download_url": "https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.5.0/OmniMeter-Setup-2.5.0.exe"},
                {"name": "OmniMeter-Setup-2.5.0.exe.sha256", "browser_download_url": "https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.5.0/OmniMeter-Setup-2.5.0.exe.sha256"}
            ]
        }"#;
        match parse_github_release_json(DEFAULT_GITHUB_REPO, "2.4.2", payload) {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(
                    info.download_url.as_deref(),
                    Some("https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.5.0/OmniMeter-Setup-2.5.0.exe")
                );
                assert_eq!(info.sha256, None);
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
        assert_eq!(
            find_sha256_sidecar_url(payload).as_deref(),
            Some("https://github.com/rahulpxl6/Omni-Meter/releases/download/v2.5.0/OmniMeter-Setup-2.5.0.exe.sha256")
        );
    }
}
