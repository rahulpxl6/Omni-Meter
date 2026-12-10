//! Control-plane commands sent over Named Pipe `\\.\pipe\OmniMeter.Control.v1`.
//! Eliminates config.json mtime polling races between Agent and Studio.

use crate::instance_suffix;
use crate::locking::SddlAttributes;
use crate::shm::StudioPage;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
    HLOCAL, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
    FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcessToken, ResetEvent, WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const MAX_CONTROL_FRAME_BYTES: usize = 32 * 1024;

pub fn pipe_name() -> String {
    format!(r"\\.\pipe\OmniMeter.Control.v1{}", instance_suffix())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ControlCommand {
    Ping,
    ReloadConfig { history_changed: bool },
    HistoryImported,
    ClearHistory {
        titles_only: bool,
    },
    OpenStudio {
        page: String,
        hud: bool,
        #[serde(default)]
        filter_pid: Option<u32>,
        #[serde(default)]
        section: Option<String>,
    },
    TrimStandbyRam,
    ToggleOsd,
    ForceAdapterRefresh,
    TestAlert,
    StartFocus { minutes: u32 },
    StopFocus,
    ToggleScreenTracking,
    QuitAll,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StudioNavRequest {
    pub page: StudioPage,
    pub filter_pid: Option<u32>,
    pub section: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ControlReply {
    pub ok: bool,
    pub message: String,
    pub reclaimed_bytes: u64,
}

impl ControlReply {
    pub fn ok(msg: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: msg.into(),
            reclaimed_bytes: 0,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: msg.into(),
            reclaimed_bytes: 0,
        }
    }
}

pub fn send_command(cmd: &ControlCommand) -> Result<ControlReply, String> {
    send_to(&pipe_name(), cmd)
}

pub fn request_studio(page: StudioPage) -> Result<ControlReply, String> {
    request_studio_target(&StudioNavRequest {
        page,
        filter_pid: None,
        section: None,
    })
}

pub fn request_studio_target(req: &StudioNavRequest) -> Result<ControlReply, String> {
    send_to(
        &format!("{}.Studio", pipe_name()),
        &open_studio_target_cmd(
            req.page,
            false,
            req.filter_pid,
            req.section.as_deref(),
        ),
    )
}

#[cfg(test)]
fn request_studio_named(
    pipe: &str,
    page: StudioPage,
    filter_pid: Option<u32>,
    section: Option<&str>,
) -> Result<ControlReply, String> {
    send_to(pipe, &open_studio_target_cmd(page, false, filter_pid, section))
}

fn send_to(pipe: &str, cmd: &ControlCommand) -> Result<ControlReply, String> {
    let name = HSTRING::from(pipe);
    let open = || unsafe {
        CreateFileW(
            &name,
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
    };
    let mut handle = None;
    let mut last_err = None;
    for attempt in 0..4 {
        match open() {
            Ok(h) => {
                handle = Some(h);
                break;
            }
            Err(err) => {
                last_err = Some(err);
                if unsafe { GetLastError() } == ERROR_PIPE_BUSY {
                    unsafe {
                        let _ = WaitNamedPipeW(&name, 500);
                    }
                } else if attempt < 3 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }
    let handle = handle.ok_or_else(|| format!("agent pipe unreachable: {:?}", last_err))?;
    let event = unsafe { CreateEventW(None, true, false, None) }
        .map_err(|e| format!("pipe event failed: {e}"))?;

    struct Guard(HANDLE, HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.1);
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _g = Guard(handle, event);

    let mut payload = serde_json::to_vec(cmd).map_err(|e| e.to_string())?;
    payload.push(b'\n');
    if !overlapped_write(handle, event, &payload, 3_000) {
        return Err("pipe write failed or timed out".into());
    }

    let raw = overlapped_read_line(handle, event, 4_000)
        .ok_or_else(|| "pipe read failed or timed out".to_string())?;
    let text = std::str::from_utf8(&raw)
        .map_err(|e| format!("invalid reply UTF-8: {e}"))?
        .trim();
    serde_json::from_str(text).map_err(|e| format!("invalid reply JSON: {e}"))
}

/// Spawns the control pipe listener thread inside `omnimeter-agent`.
pub fn spawn_server(handler: impl Fn(ControlCommand) -> ControlReply + Send + Sync + 'static) {
    spawn_named_server(pipe_name(), handler);
}

pub fn spawn_studio_server(handler: impl Fn(StudioPage) -> ControlReply + Send + Sync + 'static) {
    spawn_studio_target_server(move |req| handler(req.page));
}

pub fn spawn_studio_target_server(
    handler: impl Fn(StudioNavRequest) -> ControlReply + Send + Sync + 'static,
) {
    spawn_studio_server_named(format!("{}.Studio", pipe_name()), handler);
}

fn spawn_studio_server_named(
    pipe: String,
    handler: impl Fn(StudioNavRequest) -> ControlReply + Send + Sync + 'static,
) {
    spawn_named_server(pipe, move |cmd| match cmd {
        ControlCommand::OpenStudio {
            page,
            filter_pid,
            section,
            ..
        } => handler(StudioNavRequest {
            page: StudioPage::from_name(&page),
            filter_pid,
            section,
        }),
        _ => ControlReply::err("Expected Studio navigation"),
    });
}

fn overlapped_read(pipe: HANDLE, event: HANDLE, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
    unsafe {
        let _ = ResetEvent(event);
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let mut read = 0u32;
        if ReadFile(pipe, Some(buf), Some(&mut read), Some(&mut ov)).is_ok() {
            return Some(read as usize);
        }
        if GetLastError() != ERROR_IO_PENDING {
            return None;
        }
        if WaitForSingleObject(event, timeout_ms) != WAIT_OBJECT_0 {
            let _ = CancelIo(pipe);
            let _ = GetOverlappedResult(pipe, &ov, &mut read, true);
            return None;
        }
        GetOverlappedResult(pipe, &ov, &mut read, false)
            .ok()
            .map(|()| read as usize)
    }
}

fn overlapped_write(pipe: HANDLE, event: HANDLE, bytes: &[u8], timeout_ms: u32) -> bool {
    unsafe {
        let _ = ResetEvent(event);
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let mut written = 0u32;
        if WriteFile(pipe, Some(bytes), Some(&mut written), Some(&mut ov)).is_ok() {
            let _ = FlushFileBuffers(pipe);
            return true;
        }
        if GetLastError() != ERROR_IO_PENDING {
            return false;
        }
        if WaitForSingleObject(event, timeout_ms) != WAIT_OBJECT_0 {
            let _ = CancelIo(pipe);
            let _ = GetOverlappedResult(pipe, &ov, &mut written, true);
            return false;
        }
        if GetOverlappedResult(pipe, &ov, &mut written, false).is_ok() {
            let _ = FlushFileBuffers(pipe);
            true
        } else {
            false
        }
    }
}

fn overlapped_read_line(pipe: HANDLE, event: HANDLE, timeout_ms: u32) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(512);
    let mut chunk = [0u8; 2048];
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
    loop {
        let rem = deadline
            .checked_duration_since(std::time::Instant::now())
            .map(|d| d.as_millis().min(u128::from(u32::MAX)) as u32)
            .unwrap_or(0);
        if rem == 0 && !out.is_empty() {
            break;
        }
        let Some(n) = overlapped_read(pipe, event, &mut chunk, rem.max(1)) else {
            return if out.is_empty() { None } else { Some(out) };
        };
        if n == 0 {
            break;
        }
        let room = MAX_CONTROL_FRAME_BYTES.saturating_sub(out.len());
        let slice = &chunk[..n.min(room)];
        out.extend_from_slice(slice);
        if out.contains(&b'\n') || out.len() >= MAX_CONTROL_FRAME_BYTES {
            break;
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn current_user_pipe_sddl() -> Option<SddlAttributes> {
    let mut token = HANDLE::default();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_ok();
    let user_sid_str = if ok {
        let mut needed = 0u32;
        unsafe {
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        }
        let sid_str = if needed > 0 {
            let mut buf = vec![0u8; needed as usize];
            if unsafe {
                GetTokenInformation(
                    token,
                    TokenUser,
                    Some(buf.as_mut_ptr().cast()),
                    needed,
                    &mut needed,
                )
            }
            .is_ok()
            {
                let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
                let mut wide = PWSTR::null();
                if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut wide) }.is_ok()
                    && !wide.0.is_null()
                {
                    let s = unsafe { wide.to_string().ok() };
                    unsafe {
                        let _ = LocalFree(HLOCAL(wide.0.cast()));
                    }
                    s
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        unsafe {
            let _ = CloseHandle(token);
        }
        sid_str
    } else {
        None
    };

    if let Some(sid) = user_sid_str {
        let sddl = HSTRING::from(format!(
            "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;CO)(A;;GRGW;;;{sid})"
        ));
        if let Some(attrs) = SddlAttributes::from_sddl(PCWSTR(sddl.as_ptr())) {
            return Some(attrs);
        }
    }
    SddlAttributes::from_sddl(w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;CO)"))
}

fn spawn_named_server(
    pipe: String,
    handler: impl Fn(ControlCommand) -> ControlReply + Send + Sync + 'static,
) {
    let name = HSTRING::from(pipe);
    std::thread::Builder::new()
        .name("omnimeter-control-pipe".into())
        .spawn(move || {
            let Ok(event) = (unsafe { CreateEventW(None, true, false, None) }) else {
                return;
            };
            // Restrict pipe read/write to SYSTEM, Builtin Admins, Creator Owner, and the current user SID.
            let sec = current_user_pipe_sddl();
            let sa_ptr = sec.as_ref().map(|s| &s.attrs as *const _);
            let mut pipe = INVALID_HANDLE_VALUE;
            loop {
                if pipe == INVALID_HANDLE_VALUE {
                    pipe = unsafe {
                        CreateNamedPipeW(
                            &name,
                            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                            8,
                            4096,
                            4096,
                            1500,
                            sa_ptr,
                        )
                    };
                    if pipe == INVALID_HANDLE_VALUE {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                }
                let connected = unsafe {
                    let _ = ResetEvent(event);
                    let mut ov = OVERLAPPED {
                        hEvent: event,
                        ..Default::default()
                    };
                    if ConnectNamedPipe(pipe, Some(&mut ov)).is_ok() {
                        true
                    } else {
                        match GetLastError() {
                            ERROR_PIPE_CONNECTED => true,
                            ERROR_IO_PENDING => {
                                let mut dummy = 0u32;
                                WaitForSingleObject(event, u32::MAX) == WAIT_OBJECT_0
                                    && GetOverlappedResult(pipe, &ov, &mut dummy, false).is_ok()
                            }
                            _ => false,
                        }
                    }
                };
                if connected {
                    let reply = if let Some(buf) = overlapped_read_line(pipe, event, 2000) {
                        let line = std::str::from_utf8(&buf)
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches('\u{feff}');
                        match serde_json::from_str::<ControlCommand>(line) {
                            Ok(cmd) => handler(cmd),
                            Err(e) => ControlReply::err(format!("bad command: {e}")),
                        }
                    } else {
                        ControlReply::err("read error or timeout")
                    };
                    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
                        bytes.push(b'\n');
                        let _ = overlapped_write(pipe, event, &bytes, 2000);
                    }
                    unsafe {
                        let _ = DisconnectNamedPipe(pipe);
                    }
                } else {
                    unsafe {
                        let _ = CloseHandle(pipe);
                    }
                    pipe = INVALID_HANDLE_VALUE;
                }
            }
        })
        .ok();
}

pub fn open_studio_cmd(page: StudioPage, hud: bool) -> ControlCommand {
    open_studio_target_cmd(page, hud, None, None)
}

pub fn open_studio_target_cmd(
    page: StudioPage,
    hud: bool,
    filter_pid: Option<u32>,
    section: Option<&str>,
) -> ControlCommand {
    ControlCommand::OpenStudio {
        page: page.as_str().to_string(),
        hud,
        filter_pid,
        section: section.map(ToString::to_string),
    }
}

// Keep unused import warnings clean when io traits aren't needed directly.
#[allow(dead_code)]
fn _keep_io(_: &mut dyn Read, _: &mut dyn Write) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_pipe_round_trip() {
        let pipe = format!(r"\\.\pipe\OmniMeter.Test.Control.{}", std::process::id());
        spawn_named_server(pipe.clone(), |cmd| match cmd {
            ControlCommand::Ping => ControlReply::ok("pong"),
            ControlCommand::TrimStandbyRam => ControlReply {
                ok: true,
                message: "trimmed".into(),
                reclaimed_bytes: 4096,
            },
            _ => ControlReply::err("unsupported"),
        });
        std::thread::sleep(std::time::Duration::from_millis(80));
        let pong = send_to(&pipe, &ControlCommand::Ping).expect("ping reply");
        assert!(pong.ok && pong.message == "pong");
        let trim = send_to(&pipe, &ControlCommand::TrimStandbyRam).expect("trim reply");
        assert!(trim.ok && trim.reclaimed_bytes == 4096);
    }
    #[test]
    fn studio_navigation_uses_a_separate_control_route() {
        let (send, receive) = std::sync::mpsc::channel();
        let pipe = format!(r"\\.\pipe\OmniMeter.Test.Studio.{}", std::process::id());
        spawn_studio_server_named(pipe.clone(), move |req| {
            send.send(req).unwrap();
            ControlReply::ok("accepted")
        });
        let mut reply = None;
        for _ in 0..20 {
            if let Ok(value) = request_studio_named(&pipe, StudioPage::Designer, Some(4242), Some("themes")) {
                reply = Some(value);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(reply.unwrap().ok);
        assert_eq!(
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap(),
            StudioNavRequest {
                page: StudioPage::Designer,
                filter_pid: Some(4242),
                section: Some("themes".into()),
            }
        );
    }
}
