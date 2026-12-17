//! `omnimeter-service.exe`: Least-privilege `LocalService` ETW telemetry service.
//!
//! Architecture:
//! * Decouples `ProcessTrace` callback from all heavy lookups via a bounded channel
//!   so ETW buffers never stall on `WTSEnumerateProcessesW` or `GetAdaptersAddresses`.
//! * Publishes up to 4,096 session-isolated flow entries (`Global\OmniMeter.Service.v3.S<session>`).
//! * Installs to `C:\Program Files\OmniMeter\omnimeter-service.exe` under `OmniMeterTelemetry`.

#![windows_subsystem = "windows"]

mod counters;
mod etw;
mod scm;

use counters::{Counters, Publisher, RawEvent};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn run(stop: &AtomicBool, mut log: Option<std::fs::File>, on_ready: Option<fn()>) -> u32 {
    let mut note = |line: &str| {
        if let Some(f) = log.as_mut() {
            let _ = writeln!(
                f,
                "[{}] {line}",
                chrono::Local::now().format("%H:%M:%S%.3f")
            );
        }
    };
    let mut publisher = match Publisher::create() {
        Ok(p) => p,
        Err(e) => {
            note(&format!("can't create shared table: {e}"));
            return 1;
        }
    };
    if let Some(ready) = on_ready {
        ready();
    }

    let (ev_tx, ev_rx) = mpsc::sync_channel::<RawEvent>(65_536);
    let shared: &'static etw::Shared = Box::leak(Box::new(etw::Shared::new(ev_tx)));

    let agg_stop = std::sync::Arc::new(AtomicBool::new(false));
    let agg_stop_worker = std::sync::Arc::clone(&agg_stop);
    let counters_handle = std::thread::Builder::new()
        .name("omnimeter-svc-agg".into())
        .spawn(move || {
            let mut counters = Counters::new();
            let mut last_pub = Instant::now();
            while !agg_stop_worker.load(Ordering::Acquire) {
                match ev_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(ev) => {
                        counters.apply(ev);
                        while let Ok(more) = ev_rx.try_recv() {
                            counters.apply(more);
                            if last_pub.elapsed() >= Duration::from_millis(450) {
                                break;
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if last_pub.elapsed() >= Duration::from_millis(450) {
                    counters.publish(&mut publisher, shared);
                    last_pub = Instant::now();
                }
            }
        })
        .ok();

    let wait = |secs: u64| {
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until && !stop.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(250));
        }
    };

    while !stop.load(Ordering::Acquire) {
        let mut session = match etw::Session::start() {
            Ok(s) => s,
            Err((code, text)) => {
                let err = format!("{text} ({code})");
                shared.set_error(&err);
                note(&err);
                wait(30);
                continue;
            }
        };
        shared.set_error("");
        shared.dropped.store(0, Ordering::Relaxed);
        note("OmniMeter ETW trace started");
        let consumer = std::thread::spawn(move || {
            if let Err(err) = etw::consume(shared) {
                shared.set_error(&err);
            }
        });
        let rundown_deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < rundown_deadline
            && !stop.load(Ordering::Acquire)
            && !consumer.is_finished()
            && !shared.active.load(Ordering::Acquire)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
        if !stop.load(Ordering::Acquire) && shared.active.load(Ordering::Acquire) {
            session.request_rundown();
        }

        while !stop.load(Ordering::Acquire) && !consumer.is_finished() {
            std::thread::sleep(Duration::from_millis(500));
            let lost = session.events_lost() + shared.dropped.load(Ordering::Relaxed);
            shared.latest_lost.store(lost, Ordering::Relaxed);
        }
        session.stop();
        let _ = consumer.join();
        drop(session);
        if !stop.load(Ordering::Acquire) {
            wait(10);
        }
    }
    agg_stop.store(true, Ordering::Release);
    if let Some(h) = counters_handle {
        let _ = h.join();
    }
    0
}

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
