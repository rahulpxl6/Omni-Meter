//! Control-plane commands sent over Named Pipe `\\.\pipe\OmniMeter.Control.v1`.
//! Eliminates config.json mtime polling races between Agent and Studio.

use crate::instance_suffix;
use crate::shm::StudioPage;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    GetLastError, CloseHandle, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};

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
        Self { ok: true, message: msg.into(), reclaimed_bytes: 0 }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self { ok: false, message: msg.into(), reclaimed_bytes: 0 }
    }
}

pub fn send_command(cmd: &ControlCommand) -> Result<ControlReply, String> {
    let name = HSTRING::from(pipe_name());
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
    let name = HSTRING::from(pipe_name());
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
                            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | windows::Win32::System::Pipes::PIPE_REJECT_REMOTE_CLIENTS,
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
                    let ok = unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok();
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
    ControlCommand::OpenStudio { page: page.as_str().to_string(), hud }
}

// Keep unused import warnings clean when io traits aren't needed directly.
#[allow(dead_code)]
fn _keep_io(_: &mut dyn Read, _: &mut dyn Write) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_pipe_round_trip() {
        std::env::set_var("OMNIMETER_DATA_DIR", format!("omnimeter-pipe-test-{}", std::process::id()));
        spawn_server(|cmd| match cmd {
            ControlCommand::Ping => ControlReply::ok("pong"),
            ControlCommand::TrimStandbyRam => ControlReply {
                ok: true,
                message: "trimmed".into(),
                reclaimed_bytes: 4096,
            },
            _ => ControlReply::err("unsupported"),
        });
        std::thread::sleep(std::time::Duration::from_millis(80));
        let pong = send_command(&ControlCommand::Ping).expect("ping reply");
        assert!(pong.ok && pong.message == "pong");
        let trim = send_command(&ControlCommand::TrimStandbyRam).expect("trim reply");
        assert!(trim.ok && trim.reclaimed_bytes == 4096);
    }
}
