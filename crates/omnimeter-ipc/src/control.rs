//! Control-plane commands sent over Named Pipe `\\.\pipe\OmniMeter.Control.v1`.
//! Eliminates config.json mtime polling races between Agent and Studio.

use crate::instance_suffix;
use crate::locking::sddl_for_current_user;
use crate::shm::StudioPage;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

const MAX_CONTROL_FRAME_BYTES: usize = 32 * 1024;

pub fn pipe_name() -> String {
    let sid = crate::current_session_id().unwrap_or(0);
    format!(r"\\.\pipe\OmniMeter.Control.v1.s{sid}{}", instance_suffix())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ControlCommand {
    Ping,
    ReloadConfig {
        history_changed: bool,
    },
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
    StartFocus {
        minutes: u32,
    },
    StopFocus,
    ToggleScreenTracking,
    TogglePrivacyPause,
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
        &open_studio_target_cmd(req.page, false, req.filter_pid, req.section.as_deref()),
    )
}

#[cfg(test)]
fn request_studio_named(
    pipe: &str,
    page: StudioPage,
    filter_pid: Option<u32>,
    section: Option<&str>,
) -> Result<ControlReply, String> {
    send_to(
        pipe,
        &open_studio_target_cmd(page, false, filter_pid, section),
    )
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
    if payload.len() > MAX_CONTROL_FRAME_BYTES {
        return Err("control payload exceeds frame limit".into());
    }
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
            return written as usize == bytes.len();
        }
        if GetLastError() != ERROR_IO_PENDING {
            return false;
        }
        if WaitForSingleObject(event, timeout_ms) != WAIT_OBJECT_0 {
            let _ = CancelIo(pipe);
            let _ = GetOverlappedResult(pipe, &ov, &mut written, true);
            return false;
        }
        GetOverlappedResult(pipe, &ov, &mut written, false).is_ok()
            && written as usize == bytes.len()
    }
}

fn overlapped_read_line(pipe: HANDLE, event: HANDLE, timeout_ms: u32) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(512);
    let mut chunk = [0u8; 2048];
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
    loop {
        let rem_dur = deadline.checked_duration_since(std::time::Instant::now())?;
        let rem = rem_dur.as_millis().min(u128::from(u32::MAX)) as u32;
        let n = overlapped_read(pipe, event, &mut chunk, rem.max(1))?;
        if n == 0 {
            return None;
        }
        let room = MAX_CONTROL_FRAME_BYTES.saturating_sub(out.len());
        let slice = &chunk[..n.min(room)];
        out.extend_from_slice(slice);
        if let Some(nl) = out.iter().position(|&b| b == b'\n') {
            out.truncate(nl + 1);
            return Some(out);
        }
        if out.len() >= MAX_CONTROL_FRAME_BYTES || n > room {
            return None;
        }
    }
}

fn current_user_pipe_sddl() -> Option<crate::locking::SddlAttributes> {
    sddl_for_current_user("GRGW")
}

fn serve_pipe_client(
    pipe: HANDLE,
    event: HANDLE,
    handler: &(impl Fn(ControlCommand) -> ControlReply + ?Sized),
) {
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
        if bytes.len() <= MAX_CONTROL_FRAME_BYTES && overlapped_write(pipe, event, &bytes, 2000) {
            // Drain/wait briefly for client close so unread bytes aren't discarded without blocking hung clients.
            let mut eof_buf = [0u8; 8];
            let _ = overlapped_read(pipe, event, &mut eof_buf, 150);
        }
    }
}

fn spawn_named_server(
    pipe: String,
    handler: impl Fn(ControlCommand) -> ControlReply + Send + Sync + 'static,
) {
    let name = HSTRING::from(pipe);
    let handler = std::sync::Arc::new(handler);
    let active_workers = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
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
            let mut first_instance = true;
            let mut first_denied_retries = 0u32;
            loop {
                if pipe == INVALID_HANDLE_VALUE {
                    let access = if first_instance {
                        PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE
                    } else {
                        PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED
                    };
                    pipe = unsafe {
                        CreateNamedPipeW(
                            &name,
                            access,
                            PIPE_TYPE_BYTE
                                | PIPE_READMODE_BYTE
                                | PIPE_WAIT
                                | PIPE_REJECT_REMOTE_CLIENTS,
                            9,
                            4096,
                            4096,
                            1500,
                            sa_ptr,
                        )
                    };
                    if pipe == INVALID_HANDLE_VALUE {
                        if first_instance && unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                            first_denied_retries += 1;
                            if first_denied_retries >= 10 {
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            continue;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                    first_instance = false;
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
                    if active_workers.load(std::sync::atomic::Ordering::Acquire) < 8 {
                        let client_pipe = pipe.0 as usize;
                        pipe = INVALID_HANDLE_VALUE;
                        let h = handler.clone();
                        let active = active_workers.clone();
                        active.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                        let spawn_res = std::thread::Builder::new()
                            .name("omnimeter-control-worker".into())
                            .spawn(move || {
                                struct WorkerCleanup {
                                    pipe: HANDLE,
                                    event: HANDLE,
                                    active: std::sync::Arc<std::sync::atomic::AtomicUsize>,
                                }
                                impl Drop for WorkerCleanup {
                                    fn drop(&mut self) {
                                        unsafe {
                                            let _ = DisconnectNamedPipe(self.pipe);
                                            let _ = CloseHandle(self.pipe);
                                            if self.event != INVALID_HANDLE_VALUE {
                                                let _ = CloseHandle(self.event);
                                            }
                                        }
                                        self.active
                                            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                                    }
                                }
                                let p = HANDLE(client_pipe as *mut core::ffi::c_void);
                                let ev = unsafe { CreateEventW(None, true, false, None) }
                                    .unwrap_or(INVALID_HANDLE_VALUE);
                                let _cleanup = WorkerCleanup {
                                    pipe: p,
                                    event: ev,
                                    active,
                                };
                                if ev != INVALID_HANDLE_VALUE {
                                    serve_pipe_client(p, ev, &*h);
                                }
                            });
                        if spawn_res.is_err() {
                            active_workers.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                            let p = HANDLE(client_pipe as *mut core::ffi::c_void);
                            unsafe {
                                let _ = DisconnectNamedPipe(p);
                                let _ = CloseHandle(p);
                            }
                        }
                    } else {
                        serve_pipe_client(pipe, event, &*handler);
                        unsafe {
                            let _ = DisconnectNamedPipe(pipe);
                        }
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
            if let Ok(value) =
                request_studio_named(&pipe, StudioPage::Designer, Some(4242), Some("themes"))
            {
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

    #[test]
    fn unterminated_pipe_frame_does_not_succeed_and_concurrent_clients_do_not_stall() {
        let pipe = format!(r"\\.\pipe\OmniMeter.Test.Concurrent.{}", std::process::id());
        spawn_named_server(pipe.clone(), |cmd| match cmd {
            ControlCommand::Ping => ControlReply::ok("fast-pong"),
            _ => ControlReply::err("unsupported"),
        });
        std::thread::sleep(std::time::Duration::from_millis(80));

        // Open a client pipe handle that writes partial bytes without newline (stalled/incomplete).
        let stalled_name = HSTRING::from(pipe.clone());
        let stalled = unsafe {
            CreateFileW(
                &stalled_name,
                FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .expect("connect stalled handle");
        let ev = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let _ = overlapped_write(stalled, ev, b"{\"cmd\":\"ping\"", 500);

        // Even while the incomplete client hasn't finished or closed, a second client succeeds immediately.
        let reply = send_to(&pipe, &ControlCommand::Ping).expect("second client pong");
        assert!(reply.ok && reply.message == "fast-pong");

        // The stalled client receives an explicit error reply after read timeout rather than accepting truncated JSON.
        let raw = overlapped_read_line(stalled, ev, 3_500).expect("error line on stalled pipe");
        let parsed: ControlReply =
            serde_json::from_str(std::str::from_utf8(&raw).unwrap().trim()).unwrap();
        assert!(!parsed.ok);
        unsafe {
            let _ = CloseHandle(ev);
            let _ = CloseHandle(stalled);
        }
    }
}
