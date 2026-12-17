//! `omnimeter-service.exe`: Least-privilege `LocalService` ETW telemetry service.
//!
//! Architecture:
//! * Decouples `ProcessTrace` callback from all heavy lookups via a bounded channel
//!   so ETW buffers never stall on `WTSEnumerateProcessesW` or `GetAdaptersAddresses`.
//! * Publishes up to 4,096 session-isolated flow entries (`Global\OmniMeter.Service.v5.S<session>`).
//! * Installs to `C:\Program Files\OmniMeter\omnimeter-service.exe` under `OmniMeterTelemetry`.

#![windows_subsystem = "windows"]

use omnimeter_service::{run, scm};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--install") => std::process::exit(scm::install() as i32),
        Some("--start") => std::process::exit(scm::start() as i32),
        Some("--uninstall") => std::process::exit(scm::uninstall() as i32),
        Some("--configure-lan") => {
            let include_cgnat = args
                .get(2)
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let cidrs = args.get(3).map(String::as_str).unwrap_or("");
            std::process::exit(scm::configure_lan_policy(include_cgnat, cidrs) as i32);
        }
        Some("--run") => {
            let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(15);
            let log = args.get(3).and_then(|p| std::fs::File::create(p).ok());
            let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(secs));
                stop.store(true, Ordering::Release);
            });
            let code = run(stop, log, None);
            std::process::exit(code as i32);
        }
        _ => {
            scm::dispatch();
        }
    }
}
