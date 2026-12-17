//! End-to-end telemetry pipeline & SQLite soak integration tests.
//!
//! Exercises the real multi-crate boundary across Win32 shared memory and SQLite WAL:
//! `Counters::publish_with_clock` -> `ServiceTable` (`Local\...`) -> `ServiceReader`
//! -> `AppTracker::tick_with_vpn` -> `HistoryWriter` -> `telemetry.db` queries.

use chrono::{Datelike, Local, TimeZone};
use omnimeter_agent::apps::AppTracker;
use omnimeter_core::config::Connection;
use omnimeter_ipc::service_table::ServiceReader;
use omnimeter_service::counters::{Counters, Publisher, RawEvent};
use omnimeter_service::etw::Shared;
use omnimeter_storage::{
    apps_between, apps_for_hour, day_totals, hours_of_day, open_readonly, prune, spawn_writer,
    AppDelta, AppMinute, FocusAppDelta, FocusContextDelta, FocusMinute, MinuteRecord, WriteMsg,
};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use windows::core::{HSTRING, PCWSTR};

fn ipv4_padded(octets: [u8; 4]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&octets);
    out
}

fn unix_ms_to_filetime(unix_ms: i64) -> u64 {
    (unix_ms.max(0) as u64 + 11_644_473_600_000) * 10_000
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn flush_writer(writer: &omnimeter_storage::HistoryWriter) {
    let (ack_tx, ack_rx) = mpsc::channel();
    writer.send(WriteMsg::Flush(ack_tx)).expect("send flush");
    ack_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("flush ack");
}

#[test]
fn end_to_end_etw_to_sqlite_pipeline_and_restart_continuity() {
    let dir = TempDir::new("omnimeter-e2e");
    let db_path = dir.path().join("telemetry.db");
    let writer = spawn_writer(db_path.clone());

    let session_id = 7u32;
    let pid_salt = std::process::id();
    let map_name_1 = format!("Local\\OmniMeter.E2E.Svc1.{pid_salt}");
    let map_name_2 = format!("Local\\OmniMeter.E2E.Svc2.{pid_salt}");
    let lock_name = format!("Local\\OmniMeter.E2E.Lock.{pid_salt}");

    let mut publisher = Publisher::create_local_for_test(&map_name_1, &lock_name, session_id, 1001)
        .expect("create local publisher 1");
    let wide_map_1 = HSTRING::from(&map_name_1);
    let reader_1 = ServiceReader::open_named(PCWSTR(wide_map_1.as_ptr())).expect("open reader 1");

    let (tx, _rx) = mpsc::sync_channel(16);
    let shared = Shared::new(tx);
    shared.active.store(true, Ordering::Release);

    let mut counters = Counters::new_isolated();
    let wlan_luid = 5001u64;
    let vpn_luid = 6001u64;
    counters.register_ipv4_adapter([192, 168, 1, 20], 24, wlan_luid);
    counters.register_ipv4_adapter([10, 8, 0, 2], 24, vpn_luid);
    counters.set_lan_policy(true, &["172.30.0.0/16"]);

    let now_local = Local::now();
    let day_date = now_local.date_naive();
    let day_str = day_date.format("%Y-%m-%d").to_string();
    let m1_dt = Local
        .from_local_datetime(&day_date.and_hms_opt(10, 15, 0).unwrap())
        .unwrap();
    let m2_dt = Local
        .from_local_datetime(&day_date.and_hms_opt(10, 16, 0).unwrap())
        .unwrap();
    let h10_dt = Local
        .from_local_datetime(&day_date.and_hms_opt(10, 0, 0).unwrap())
        .unwrap();
    let m1_ts = m1_dt.timestamp();
    let m2_ts = m2_dt.timestamp();
    let h10_ts = h10_dt.timestamp();

    // Existing process FileTime from 1 minute before tick 0 so AppTracker seeds baseline on tick 0.
    let created_ft = unix_ms_to_filetime(m1_ts * 1000 - 60_000);
    let brave_pid = 41_234u32;
    let vpn_pid = 42_000u32;
    let foreign_pid = 49_999u32;

    counters.apply(RawEvent::ProcSeen {
        pid: brave_pid,
        created: created_ft,
        session: session_id,
        image: r"C:\Apps\Brave\brave.exe".into(),
    });
    counters.apply(RawEvent::ProcSeen {
        pid: vpn_pid,
        created: created_ft,
        session: session_id,
        image: r"C:\Program Files\WireGuard\wireguard.exe".into(),
    });
    counters.apply(RawEvent::ProcSeen {
        pid: foreign_pid,
        created: created_ft,
        session: session_id + 1,
        image: r"C:\OtherUser\secret.exe".into(),
    });

    // Seed tick 0 baseline counters (also tests cross-session isolation of foreign_pid).
    counters.apply(RawEvent::Net {
        pid: brave_pid,
        bytes: 10_000,
        received: true,
        local_len: 4,
        local: ipv4_padded([192, 168, 1, 20]),
        remote_len: 4,
        remote: ipv4_padded([93, 184, 216, 34]),
    });
    counters.apply(RawEvent::Net {
        pid: brave_pid,
        bytes: 1_000,
        received: false,
        local_len: 4,
        local: ipv4_padded([10, 8, 0, 2]),
        remote_len: 4,
        remote: ipv4_padded([1, 1, 1, 1]),
    });
    counters.apply(RawEvent::Net {
        pid: vpn_pid,
        bytes: 5_000,
        received: false,
        local_len: 4,
        local: ipv4_padded([192, 168, 1, 20]),
        remote_len: 4,
        remote: ipv4_padded([198, 51, 100, 10]),
    });
    counters.apply(RawEvent::Net {
        pid: foreign_pid,
        bytes: 999_999,
        received: true,
        local_len: 4,
        local: ipv4_padded([192, 168, 1, 20]),
        remote_len: 4,
        remote: ipv4_padded([93, 184, 216, 34]),
    });
    let mut frame_ts_us = 1_000_000i64;
    counters.apply(RawEvent::Present {
        pid: brave_pid,
        timestamp_us: frame_ts_us,
        swapchain: 0,
    });

    let base_mono = omnimeter_ipc::monotonic_ms();
    let mono_step = |step: u64| base_mono.saturating_sub((8 - step) * 500);

    let mut tracker = AppTracker::new_with_reader(reader_1, session_id);
    let mut snap_check = omnimeter_ipc::service_table::ServiceSnapshot::default();

    counters.publish_with_clock(&mut publisher, &shared, m1_ts * 1000, mono_step(0));
    assert_eq!(publisher.generation(), 1001);
    let seed = tracker.tick_with_vpn(&Connection::All, &[wlan_luid], &[vpn_luid], false);
    assert!(seed.live.is_empty(), "initial tick must seed baselines");
    assert!(seed.history.is_empty());

    // Confirm foreign session flow was never published into session 7 mapping.
    let direct_reader = ServiceReader::open_named(PCWSTR(wide_map_1.as_ptr())).unwrap();
    assert!(direct_reader.read(&mut snap_check));
    assert!(!snap_check.flows.iter().any(|f| f.pid == foreign_pid));

    // Ticks 1..=3 (inside minute M1): accumulate WAN + LAN + CGNAT + Custom CIDR + VPN inner/carrier + DXGI Present.
    let mut m1_record = MinuteRecord {
        ts: m1_ts,
        day: day_str.clone(),
        ..Default::default()
    };
    let mut m1_apps: HashMap<String, AppDelta> = HashMap::new();
    let mut last_fps = None;

    for step in 1u64..=3 {
        // WAN download: 120_000 B per step
        counters.apply(RawEvent::Net {
            pid: brave_pid,
            bytes: 120_000,
            received: true,
            local_len: 4,
            local: ipv4_padded([192, 168, 1, 20]),
            remote_len: 4,
            remote: ipv4_padded([93, 184, 216, 34]),
        });
        // LAN transfer (local subnet): 40_000 B per step (wire only, NOT WAN)
        counters.apply(RawEvent::Net {
            pid: brave_pid,
            bytes: 40_000,
            received: true,
            local_len: 4,
            local: ipv4_padded([192, 168, 1, 20]),
            remote_len: 4,
            remote: ipv4_padded([192, 168, 1, 99]),
        });
        // CGNAT (100.64.0.0/10): 20_000 B per step (LAN when treat_cgnat_as_lan=true)
        counters.apply(RawEvent::Net {
            pid: brave_pid,
            bytes: 20_000,
            received: true,
            local_len: 4,
            local: ipv4_padded([192, 168, 1, 20]),
            remote_len: 4,
            remote: ipv4_padded([100, 64, 10, 2]),
        });
        // Custom CIDR (172.30.0.0/16): 15_000 B per step (LAN)
        counters.apply(RawEvent::Net {
            pid: brave_pid,
            bytes: 15_000,
            received: true,
            local_len: 4,
            local: ipv4_padded([192, 168, 1, 20]),
            remote_len: 4,
            remote: ipv4_padded([172, 30, 5, 9]),
        });
        // VPN inner WAN upload on vpn_luid: 30_000 B per step; WireGuard outer carrier on wlan_luid: 32_000 B
        counters.apply(RawEvent::Net {
            pid: brave_pid,
            bytes: 30_000,
            received: false,
            local_len: 4,
            local: ipv4_padded([10, 8, 0, 2]),
            remote_len: 4,
            remote: ipv4_padded([1, 1, 1, 1]),
        });
        counters.apply(RawEvent::Net {
            pid: vpn_pid,
            bytes: 32_000,
            received: false,
            local_len: 4,
            local: ipv4_padded([192, 168, 1, 20]),
            remote_len: 4,
            remote: ipv4_padded([198, 51, 100, 10]),
        });
        // 30 DXGI frames @ ~16.67ms (60 Hz) during the 500ms step
        for _ in 0..30 {
            frame_ts_us += 16_666;
            counters.apply(RawEvent::Present {
                pid: brave_pid,
                timestamp_us: frame_ts_us,
                swapchain: 0,
            });
        }

        let updated = m1_ts * 1000 + (step as i64) * 500;
        counters.publish_with_clock(&mut publisher, &shared, updated, mono_step(step));
        assert_eq!(
            publisher.generation(),
            1001,
            "generation must stay constant across consecutive publishes"
        );

        let delta = tracker.tick_with_vpn(&Connection::All, &[wlan_luid], &[vpn_luid], false);
        assert!(delta.wan_rates.is_some());
        if let Some(fps) = delta.fps_by_pid.get(&brave_pid) {
            last_fps = Some(*fps);
        }
        assert!(
            !delta
                .history
                .iter()
                .any(|row| row.key.contains("wireguard.exe")),
            "step {step}: wireguard outer carrier flow should be suppressed while VPN inner flows are active"
        );

        m1_record.wan_rx += delta.wan_bytes.rx;
        m1_record.wan_tx += delta.wan_bytes.tx;
        m1_record.sample_count += 1;
        m1_record.wan_samples += 1;
        for row in delta.history {
            m1_record.rx += row.rx;
            m1_record.tx += row.tx;
            let entry = m1_apps.entry(row.key.clone()).or_insert_with(|| AppDelta {
                key: row.key.clone(),
                name: row.name.clone(),
                file: row.file.clone(),
                ..Default::default()
            });
            entry.rx += row.rx;
            entry.tx += row.tx;
            entry.wan_rx += row.wan_rx;
            entry.wan_tx += row.wan_tx;
        }
    }

    let fps_measured = last_fps.expect("DXGI Present metrics should propagate into AppTracker");
    assert!(fps_measured.fps > 40.0 && fps_measured.fps < 80.0);
    assert!(fps_measured.fps_1pct_low.is_finite());

    writer
        .send(WriteMsg::Bucket(
            m1_record.clone(),
            AppMinute {
                hour: h10_ts,
                day: day_str.clone(),
                rows: m1_apps.into_values().collect(),
            },
        ))
        .expect("enqueue minute 1");
    flush_writer(&writer);

    let ro = open_readonly(&db_path).expect("open telemetry.db");
    // Expected for Brave over 3 steps:
    // total rx = 3 * (120k WAN + 40k LAN + 20k CGNAT + 15k CIDR) = 585_000
    // wan_rx   = 3 * 120_000 = 360_000
    // wire tx  = 3 * 30_000 (VPN inner) + wire carrier on step 1 BEFORE step 1 seeded vpn prev_flow? Wait: step 0 had vpn baseline only on carrier!
    // Check: step 1 sees `prev` on vpn_luid absent until step 1 inserts it! On step 2 & 3 `dedup_vpn_inner` suppresses wireguard.exe.
    let apps_hour = apps_for_hour(&ro, h10_ts, h10_ts);
    let brave_hour = apps_hour
        .iter()
        .find(|a| a.file.to_ascii_lowercase().contains("brave.exe"))
        .expect("brave.exe row in app_hour");
    assert_eq!(brave_hour.rx, 585_000);
    assert_eq!(brave_hour.wan_rx, 360_000);
    assert_eq!(brave_hour.wan_tx, 90_000);

    let (day_rx, _day_tx) = day_totals(&ro, &day_str);
    assert_eq!(day_rx, 585_000);
    let hours = hours_of_day(&ro, day_date);
    assert_eq!(hours.len(), 24);
    let active_hours: Vec<_> = hours.iter().filter(|h| h.rx > 0 || h.tx > 0).collect();
    assert_eq!(active_hours.len(), 1);
    assert_eq!(active_hours[0].wan_rx, 360_000);

    // Simulated service restart (new Publisher with generation = 2002) starts counters at large prior values.
    let mut publisher_2 =
        Publisher::create_local_for_test(&map_name_2, &lock_name, session_id, 2002)
            .expect("create local publisher 2");
    let wide_map_2 = HSTRING::from(&map_name_2);
    let reader_2 = ServiceReader::open_named(PCWSTR(wide_map_2.as_ptr())).expect("open reader 2");
    tracker.replace_reader(reader_2);

    let mut counters_2 = Counters::new_isolated();
    counters_2.register_ipv4_adapter([192, 168, 1, 20], 24, wlan_luid);
    counters_2.apply(RawEvent::ProcSeen {
        pid: brave_pid,
        created: created_ft,
        session: session_id,
        image: r"C:\Apps\Brave\brave.exe".into(),
    });
    counters_2.apply(RawEvent::Net {
        pid: brave_pid,
        bytes: 500_000,
        received: true,
        local_len: 4,
        local: ipv4_padded([192, 168, 1, 20]),
        remote_len: 4,
        remote: ipv4_padded([93, 184, 216, 34]),
    });
    counters_2.publish_with_clock(&mut publisher_2, &shared, m2_ts * 1000, mono_step(4));
    let restart_tick = tracker.tick_with_vpn(&Connection::All, &[wlan_luid], &[vpn_luid], false);
    assert!(
        restart_tick.history.is_empty(),
        "generation transition must re-seed without double counting pre-restart offset"
    );
    assert_eq!(restart_tick.wan_bytes.rx, 0);

    counters_2.apply(RawEvent::Net {
        pid: brave_pid,
        bytes: 80_000,
        received: true,
        local_len: 4,
        local: ipv4_padded([192, 168, 1, 20]),
        remote_len: 4,
        remote: ipv4_padded([93, 184, 216, 34]),
    });
    counters_2.publish_with_clock(&mut publisher_2, &shared, m2_ts * 1000 + 500, mono_step(5));
    let resumed_tick = tracker.tick_with_vpn(&Connection::All, &[wlan_luid], &[vpn_luid], false);
    assert_eq!(resumed_tick.wan_bytes.rx, 80_000);

    writer
        .send(WriteMsg::Bucket(
            MinuteRecord {
                ts: m2_ts,
                day: day_str.clone(),
                rx: 80_000,
                wan_rx: 80_000,
                sample_count: 1,
                wan_samples: 1,
                ..Default::default()
            },
            AppMinute {
                hour: h10_ts,
                day: day_str.clone(),
                rows: resumed_tick.history,
            },
        ))
        .expect("enqueue minute 2");
    flush_writer(&writer);
    drop(ro);

    let ro2 = open_readonly(&db_path).expect("reopen telemetry.db");
    let day_apps = apps_between(&ro2, &day_str, &day_str);
    let brave_day = day_apps
        .iter()
        .find(|a| a.file.to_ascii_lowercase().contains("brave.exe"))
        .expect("brave.exe day row");
    assert_eq!(brave_day.wan_rx, 360_000 + 80_000);
    assert_eq!(writer.status(), 0);
}

#[test]
fn storage_soak_wal_checkpoint_and_aggregation_stability() {
    let dir = TempDir::new("omnimeter-soak");
    let db_path = dir.path().join("soak.db");
    let pending_dir = db_path.with_extension("pending");
    let wal_path = dir.path().join("soak.db-wal");

    let base_day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
    let day_str = base_day.format("%Y-%m-%d").to_string();
    let start_ts = Local
        .from_local_datetime(&base_day.and_hms_opt(8, 0, 0).unwrap())
        .unwrap()
        .timestamp();

    {
        let writer = spawn_writer(db_path.clone());
        // Stream 180 consecutive minute traffic + wellbeing batches across 3 hours.
        for i in 0..180i64 {
            let ts = start_ts + i * 60;
            let hour = (ts / 3600) * 3600;
            let rec = MinuteRecord {
                ts,
                day: day_str.clone(),
                rx: 100_000,
                tx: 25_000,
                wan_rx: 80_000,
                wan_tx: 20_000,
                peak_rx: 50_000.0,
                cpu_avg: 18.0,
                cpu_peak: 35.0,
                sample_count: 60,
                cpu_sample_count: 60,
                wan_samples: 60,
                network_key: "wifi:SoakNet".into(),
                network_is_wifi: true,
                ..Default::default()
            };
            let apps = AppMinute {
                hour,
                day: day_str.clone(),
                rows: vec![
                    AppDelta {
                        key: r"c:\apps\code.exe".into(),
                        name: "VS Code".into(),
                        file: r"C:\Apps\Code.exe".into(),
                        rx: 60_000,
                        tx: 15_000,
                        wan_rx: 50_000,
                        wan_tx: 12_000,
                        ..Default::default()
                    },
                    AppDelta {
                        key: r"c:\apps\brave.exe".into(),
                        name: "Brave".into(),
                        file: r"C:\Apps\Brave.exe".into(),
                        rx: 40_000,
                        tx: 10_000,
                        wan_rx: 30_000,
                        wan_tx: 8_000,
                        ..Default::default()
                    },
                ],
            };
            writer.send(WriteMsg::Bucket(rec, apps)).expect("bucket");
            writer
                .send(WriteMsg::Focus(FocusMinute {
                    hour,
                    day: day_str.clone(),
                    active_secs: 45,
                    visible_secs: 15,
                    bg_work_secs: 10,
                    switches: 2,
                    apps: vec![FocusAppDelta {
                        key: r"c:\apps\code.exe".into(),
                        name: "VS Code".into(),
                        file: r"C:\Apps\Code.exe".into(),
                        active_secs: 45,
                        visible_secs: 15,
                        ..Default::default()
                    }],
                    contexts: vec![FocusContextDelta {
                        app_key: r"c:\apps\code.exe".into(),
                        app_name: "VS Code".into(),
                        app_file: r"C:\Apps\Code.exe".into(),
                        context: "omnimeter".into(),
                        active_secs: 45,
                        ..Default::default()
                    }],
                    ..Default::default()
                }))
                .expect("focus");
        }
        flush_writer(&writer);
        assert_eq!(writer.status(), 0, "writer must remain healthy under soak");

        // Flush with no readers open truncates the WAL cleanly back to 0 bytes.
        let wal_len = std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
        assert_eq!(wal_len, 0, "flush must truncate unblocked WAL to 0");
        let pending_left = std::fs::read_dir(&pending_dir)
            .map(|it| it.count())
            .unwrap_or(0);
        assert_eq!(pending_left, 0, "all staged pending buckets must drain");
    }

    let conn = omnimeter_storage::open_writer(&db_path).expect("reopen soak db");
    let (rx, tx) = day_totals(&conn, &day_str);
    assert_eq!((rx, tx), (180 * 100_000, 180 * 25_000));
    let hours = hours_of_day(&conn, base_day);
    assert_eq!(hours.iter().map(|h| h.rx).sum::<u64>(), rx);
    assert_eq!(hours.iter().map(|h| h.wan_rx).sum::<u64>(), 180 * 80_000);
    let apps = apps_between(&conn, &day_str, &day_str);
    assert_eq!(apps.iter().map(|a| a.rx).sum::<u64>(), rx);

    // Pruning with ample retention must leave today's soak aggregates intact.
    prune(&conn, 30, 365, Some(30)).expect("prune");
    let (after_rx, _) = day_totals(&conn, &day_str);
    assert_eq!(after_rx, rx);
    let _ = (base_day.year(), base_day.month());
}
