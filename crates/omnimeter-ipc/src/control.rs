//! Control-plane commands sent over Named Pipe `\\.\pipe\OmniMeter.Control.v1`.
//! Eliminates config.json mtime polling races between Agent and Studio.

use crate::instance_suffix;
use crate::shm::StudioPage;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE, FlushFileBuffers,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT, WaitNamedPipeW,
};
use windows::core::HSTRING;

pub fn pipe_name() -> String {
    format!(r"\\.\pipe\OmniMeter.Control.v1{}", instance_suffix())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ControlCommand {
    Ping,
    ReloadConfig { history_changed: bool },
    HistoryImported,
    OpenStudio { page: String, hud: bool },
    TrimStandbyRam,
    ToggleOsd,
    ForceAdapterRefresh,
    TestAlert,
    QuitAll,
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
    request_studio_named(&format!("{}.Studio", pipe_name()), page)
}

fn request_studio_named(pipe: &str, page: StudioPage) -> Result<ControlReply, String> {
    send_to(pipe, &open_studio_cmd(page, false))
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
            Default::default(),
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

    struct Guard(HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _g = Guard(handle);

    let mut payload = serde_json::to_vec(cmd).map_err(|e| e.to_string())?;
    payload.push(b'\n');
    let mut written = 0u32;
    unsafe {
        WriteFile(handle, Some(&payload), Some(&mut written), None)
            .map_err(|e| format!("pipe write failed: {e}"))?;
    }

    let mut buf = [0u8; 4096];
    let mut read = 0u32;
    unsafe {
        ReadFile(handle, Some(&mut buf), Some(&mut read), None)
            .map_err(|e| format!("pipe read failed: {e}"))?;
    }
    let slice = &buf[..read as usize];
    serde_json::from_slice(slice).map_err(|e| format!("invalid reply JSON: {e}"))
}

/// Spawns the control pipe listener thread inside `omnimeter-agent`.
pub fn spawn_server(handler: impl Fn(ControlCommand) -> ControlReply + Send + Sync + 'static) {
    spawn_named_server(pipe_name(), handler);
}

pub fn spawn_studio_server(handler: impl Fn(StudioPage) -> ControlReply + Send + Sync + 'static) {
    spawn_studio_server_named(format!("{}.Studio", pipe_name()), handler)
}

fn spawn_studio_server_named(
    pipe: String,
    handler: impl Fn(StudioPage) -> ControlReply + Send + Sync + 'static,
) {
    spawn_named_server(pipe, move |cmd| match cmd {
        ControlCommand::OpenStudio { page, .. } => handler(StudioPage::from_name(&page)),
        _ => ControlReply::err("Expected Studio navigation"),
    });
}

fn spawn_named_server(
    pipe: String,
    handler: impl Fn(ControlCommand) -> ControlReply + Send + Sync + 'static,
) {
    let name = HSTRING::from(pipe);
    std::thread::Builder::new()
        .name("omnimeter-control-pipe".into())
        .spawn(move || {
            let mut pipe = INVALID_HANDLE_VALUE;
            loop {
                if pipe == INVALID_HANDLE_VALUE {
                    pipe = unsafe {
                        CreateNamedPipeW(
                            &name,
                            PIPE_ACCESS_DUPLEX,
                            PIPE_TYPE_BYTE
                                | PIPE_READMODE_BYTE
                                | PIPE_WAIT
                                | windows::Win32::System::Pipes::PIPE_REJECT_REMOTE_CLIENTS,
                            8,
                            4096,
                            4096,
                            0,
                            None,
                        )
                    };
                    if pipe == INVALID_HANDLE_VALUE {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                }
                let connected = unsafe {
                    ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if connected {
                    let mut buf = [0u8; 4096];
                    let mut read = 0u32;
                    let ok =
                        unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok();
                    let reply = if ok {
                        let line = std::str::from_utf8(&buf[..read as usize])
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches('\u{feff}');
                        match serde_json::from_str::<ControlCommand>(line) {
                            Ok(cmd) => handler(cmd),
                            Err(e) => ControlReply::err(format!("bad command: {e}")),
                        }
                    } else {
                        ControlReply::err("read error")
                    };
                    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
                        bytes.push(b'\n');
                        let mut written = 0u32;
                        unsafe {
                            let _ = WriteFile(pipe, Some(&bytes), Some(&mut written), None);
                            let _ = FlushFileBuffers(pipe);
                        }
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
    ControlCommand::OpenStudio {
        page: page.as_str().to_string(),
        hud,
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
        spawn_studio_server_named(pipe.clone(), move |page| {
            send.send(page).unwrap();
            ControlReply::ok("accepted")
        });
        let mut reply = None;
        for _ in 0..20 {
            if let Ok(value) = request_studio_named(&pipe, StudioPage::Designer) {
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
            StudioPage::Designer
        );
    }
}
