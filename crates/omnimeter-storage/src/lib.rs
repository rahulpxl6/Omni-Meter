//! OmniMeter SQLite TSDB v2 (`telemetry.db`).
//!
//! Improvements over SpeedMeter's `history.db`:
//! * Stores multi-metric snapshots (wire RX/TX, WAN RX/TX, peak speeds, CPU avg/peak,
//!   RAM peak, GPU peak, thermal peaks, and Ping P50/P95).
//! * Uses B-tree range predicates (`day >= ?1 AND day <= ?2`) instead of `substr()` full scans.
//! * Uses prepared statement caching (`prepare_cached`) inside minute batches.
//! * Separates read-only opens (`open_readonly`) from schema initialization.

mod backup;
mod export;
mod models;
mod queries;
mod schema;
mod wellbeing;
mod writer;

pub use backup::{
    backup_encrypted_to_path, backup_to_path, is_encrypted_backup_file, is_passphrase_backup_file,
    restore_encrypted_from_path, restore_encrypted_from_path_with_options, restore_from_path,
    restore_from_path_with_options, run_scheduled_backup, run_scheduled_backup_with_opts,
    RestoreOptions, RestoreSource, RestoreSummary,
};
pub use export::{
    csv_cell, export_apps_csv, export_apps_csv_with_cancel, export_days_csv, export_focus_apps_csv,
    export_focus_apps_csv_with_cancel, export_focus_contexts_csv,
    export_focus_contexts_csv_with_cancel, export_focus_range_csv,
    export_focus_range_csv_with_cancel, export_range_csv, export_range_csv_with_cancel,
    export_summary_json, export_summary_json_with_cancel, export_weekly_digest_csv,
    export_weekly_digest_csv_with_cancel, export_weekly_digest_json,
    export_weekly_digest_json_with_cancel, run_scheduled_export, run_scheduled_export_with_cancel,
};
pub use models::{
    AlertEventRow, AppDelta, AppFocusRow, AppFocusTrendDay, AppHistoryRow, AppMinute,
    BatteryDayRow, BatterySample, BatterySleepSessionRow, ContextFocusRow, DbStats,
    DigestPeriodStats, FocusAppDelta, FocusContextDelta, FocusDayTotals, FocusMinute,
    FocusPeriodRow, FocusWeeklyDigest, MinuteRecord, NetworkDayRow, OutageEventRow, PeriodRow,
    RangeAppDelta, RangeComparison, RangeSummary, TableBreakdownRow, WriteMsg,
};
pub use queries::{
    app_history_series, apps_between, apps_for_hour, battery_history_days, battery_sleep_sessions,
    compare_ranges_summary, day_key, day_totals, days_of_month, db_stats, hours_of_day,
    month_bounds, month_totals, months_of_year, network_breakdown_for_range,
    network_totals_for_range, recent_alert_events, recent_daily_baseline_bytes, recent_minutes,
    recent_outages, srum_app_days, srum_totals_for_range, sum_days, try_apps_between,
    try_battery_history_days, try_day_totals, try_days_of_month, try_month_totals, try_sum_days,
    years_summary,
};
pub use rusqlite::Connection;
pub use schema::{get_meta, merge_duplicate_apps_with, open_readonly, open_writer, set_meta};
pub use wellbeing::{
    focus_app_history_series, focus_apps_between, focus_apps_for_hour, focus_completions_between,
    focus_contexts_between, focus_contexts_for_hour, focus_day_totals, focus_days_of_month,
    focus_hours_of_day, focus_hours_of_logical_day, focus_months_of_year, focus_weekly_digest,
    focus_years_summary, today_app_focus_map,
};
pub use writer::{
    clear_alert_events, clear_context_history, clear_history, clear_history_offline,
    clear_srum_history, insert_alert_event, insert_battery_sleep_session, insert_outage_event,
    prune, prune_context_history, spawn_writer, upsert_battery_day, upsert_srum_records,
    write_apps, write_focus, write_minute, HistoryWriter,
};

#[cfg(test)]
use backup::import_legacy_from_path;
#[cfg(test)]
use chrono::{Local, NaiveDate, TimeZone};
#[cfg(test)]
use writer::{drain_buckets, stage_bucket, write_bucket, PendingBucket};
#[cfg(test)]
mod tests {
    #[test]
    fn repeated_hour_groups_both_occurrences_without_double_counting_single_hours() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE app(id INTEGER, name TEXT, file TEXT, key TEXT);
             CREATE TABLE app_hour(ts INTEGER, app INTEGER, rx INTEGER, tx INTEGER,
                 wan_rx INTEGER, wan_tx INTEGER, disk_read INTEGER, disk_write INTEGER);
             INSERT INTO app VALUES (1, 'Test', 'test.exe', 'test');
             INSERT INTO app_hour VALUES
                (3600, 1, 10, 20, 8, 16, 0, 0),
                (7200, 1, 30, 40, 24, 32, 0, 0),
                (10800, 1, 90, 90, 0, 0, 0, 0);",
        )
        .unwrap();
        let repeated = apps_for_hour(&db, 3600, 7200);
        assert_eq!(repeated.len(), 1);
        assert_eq!((repeated[0].rx, repeated[0].tx), (40, 60));
        assert_eq!((repeated[0].wan_rx, repeated[0].wan_tx), (32, 48));
        assert_eq!(apps_for_hour(&db, 3600, 3600)[0].total(), 30);
    }

    use super::*;

    #[test]
    fn tsdb_v2_round_trip_and_csv() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("tsdb.db");
        let csv_p = dir.path().join("tsdb.csv");

        let mut c = open_writer(&db_p).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let ts = Local
            .from_local_datetime(&day.and_hms_opt(12, 30, 0).unwrap())
            .unwrap()
            .timestamp();

        write_minute(
            &mut c,
            &MinuteRecord {
                ts,
                day: "2026-11-26".into(),
                rx: 1_000_000,
                tx: 250_000,
                wan_rx: 900_000,
                wan_tx: 200_000,
                peak_rx: 800_000.0,
                peak_tx: 120_000.0,
                cpu_avg: 18.5,
                cpu_peak: 42.0,
                ram_peak_bytes: 8 * 1024 * 1024 * 1024,
                gpu_peak: 31.0,
                max_temp_c: 64.0,
                ping_avg_ms: 14.2,
                ping_p95_ms: 19.0,
                ..Default::default()
            },
        )
        .unwrap();
        write_apps(
            &mut c,
            &AppMinute {
                hour: ts / 3600 * 3600,
                day: "2026-11-26".into(),
                rows: vec![AppDelta {
                    key: r"C:\Apps\firefox.exe".into(),
                    name: "Firefox".into(),
                    file: "firefox.exe".into(),
                    rx: 750_000,
                    tx: 125_000,
                    wan_rx: 700_000,
                    wan_tx: 120_000,
                    disk_read: 4096,
                    disk_write: 2048,
                }],
            },
        )
        .unwrap();

        assert_eq!(day_totals(&c, "2026-11-26"), (1_000_000, 250_000));
        assert_eq!(month_totals(&c, 2026, 11), (1_000_000, 250_000));
        assert_eq!(days_of_month(&c, 2026, 11).len(), 1);
        assert_eq!(months_of_year(&c, 2026).len(), 1);
        assert_eq!(years_summary(&c).len(), 1);
        let apps = apps_between(&c, "2026-11-01", "2026-11-30");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "Firefox");
        assert_eq!(export_days_csv(&c, &csv_p).unwrap(), 1);
    }

    #[test]
    fn legacy_speedmeter_migration_remaps_app_ids() {
        let dir = tempfile::tempdir().unwrap();
        let src_p = dir.path().join("legacy-sm.db");
        let dst_p = dir.path().join("dst-om.db");

        let src = Connection::open(&src_p).unwrap();
        src.execute_batch(
            "CREATE TABLE minute(ts INTEGER PRIMARY KEY, rx INTEGER, tx INTEGER, peak_rx REAL, peak_tx REAL);
             CREATE TABLE day(day TEXT PRIMARY KEY, rx INTEGER, tx INTEGER, peak_rx REAL, peak_tx REAL);
             CREATE TABLE app(id INTEGER PRIMARY KEY, key TEXT UNIQUE, name TEXT, file TEXT);
             CREATE TABLE app_day(day TEXT, app INTEGER, rx INTEGER, tx INTEGER, PRIMARY KEY(day, app));
             CREATE TABLE app_hour(ts INTEGER, app INTEGER, rx INTEGER, tx INTEGER, PRIMARY KEY(ts, app));
             INSERT INTO day VALUES('2026-10-15', 5000, 1000, 500.0, 100.0);
             INSERT INTO app VALUES(1, 'legacy.exe', 'LegacyApp', 'legacy.exe');
             INSERT INTO app_day VALUES('2026-10-15', 1, 5000, 1000);",
        )
        .unwrap();
        drop(src);

        let mut dst = open_writer(&dst_p).unwrap();
        dst.execute("INSERT INTO app(id,key,name,file) VALUES(1,'existing.exe','ExistingApp','existing.exe')", [])
            .unwrap();
        assert!(restore_from_path(&mut dst, &src_p, false).is_err());
        assert!(import_legacy_from_path(&mut dst, &src_p).unwrap());
        assert_eq!(day_totals(&dst, "2026-10-15"), (5000, 1000));
        let apps = apps_between(&dst, "2026-10-01", "2026-10-31");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "LegacyApp");
    }

    #[test]
    fn clear_history_wipes_traffic_preserving_meta() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("clear-hist.db");
        let mut c = open_writer(&db_p).unwrap();
        let rec = MinuteRecord {
            ts: 1_700_000_000,
            day: "2026-11-26".into(),
            rx: 4096,
            tx: 2048,
            ..Default::default()
        };
        write_minute(&mut c, &rec).unwrap();
        assert_eq!(day_totals(&c, "2026-11-26"), (4096, 2048));
        clear_history(&c).unwrap();
        assert_eq!(day_totals(&c, "2026-11-26"), (0, 0));
    }

    #[test]
    fn backup_and_restore_tsdb_v2_and_legacy_speedmeter() {
        let dir = tempfile::tempdir().unwrap();
        let live_p = dir.path().join("live-src.db");
        let bak_p = dir.path().join("backup-snap.db");
        let rest_p = dir.path().join("restored-dst.db");

        let mut src = open_writer(&live_p).unwrap();
        let fixture_ts = Local
            .with_ymd_and_hms(2026, 11, 25, 15, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        write_minute(
            &mut src,
            &MinuteRecord {
                ts: fixture_ts,
                day: "2026-11-25".into(),
                rx: 12_000,
                tx: 3_000,
                wan_rx: 11_000,
                wan_tx: 2_500,
                cpu_avg: 22.0,
                cpu_peak: 55.0,
                ..Default::default()
            },
        )
        .unwrap();
        write_apps(
            &mut src,
            &AppMinute {
                hour: fixture_ts,
                day: "2026-11-25".into(),
                rows: vec![AppDelta {
                    key: r"C:\Apps\chrome.exe".into(),
                    name: "Chrome".into(),
                    file: "chrome.exe".into(),
                    rx: 10_000,
                    tx: 2_000,
                    ..Default::default()
                }],
            },
        )
        .unwrap();
        drop(src);

        backup_to_path(&live_p, &bak_p).unwrap();
        assert!(bak_p.exists());

        let mut dst = open_writer(&rest_p).unwrap();
        let summary = restore_from_path(&mut dst, &bak_p, true).unwrap();
        assert_eq!(summary.source, RestoreSource::OmniMeterBackup);
        assert_eq!(summary.days_imported, 1);
        assert_eq!(summary.apps_imported, 1);
        assert_eq!(day_totals(&dst, "2026-11-25"), (12_000, 3_000));
        let apps = apps_between(&dst, "2026-11-01", "2026-11-30");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "Chrome");
    }
    #[test]
    fn screen_time_archive_round_trips_concurrent_activity_and_completions() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live.db");
        let archive = dir.path().join("archive.db");
        let restored = dir.path().join("restored.db");
        let mut db = open_writer(&live).unwrap();
        let date = Local::now().date_naive();
        let day = day_key(date);
        let hour = date
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap()
            .timestamp();
        let key = "browser.exe".to_owned();
        write_focus(
            &mut db,
            &FocusMinute {
                hour,
                day: day.clone(),
                active_secs: 900,
                visible_secs: 120,
                bg_work_secs: 180,
                apps: vec![FocusAppDelta {
                    key: key.clone(),
                    active_secs: 900,
                    visible_secs: 120,
                    bg_work_secs: 180,
                    minimized_secs: 60,
                    ..Default::default()
                }],
                contexts: vec![FocusContextDelta {
                    app_key: key,
                    context: "Example".into(),
                    active_secs: 120,
                    visible_secs: 30,
                    bg_audio_secs: 45,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();
        insert_alert_event(
            &db,
            &AlertEventRow {
                ts: hour + 60,
                kind: "focus_done".into(),
                ..Default::default()
            },
        )
        .unwrap();
        clear_alert_events(&db).unwrap();
        drop(db);
        backup_to_path(&live, &archive).unwrap();

        let mut db = open_writer(&restored).unwrap();
        assert_eq!(
            restore_from_path(&mut db, &archive, false)
                .unwrap()
                .days_imported,
            1
        );
        let totals = focus_day_totals(&db, &day);
        assert_eq!(
            (totals.active_secs, totals.visible_secs, totals.bg_work_secs),
            (900, 120, 180)
        );
        let hours = focus_hours_of_day(&db, date);
        assert_eq!((hours[12].visible_secs, hours[12].bg_work_secs), (120, 180));
        let day_apps = focus_apps_between(&db, &day, &day);
        let hour_apps = focus_apps_for_hour(&db, hour, hour);
        for row in [&day_apps[0], &hour_apps[0]] {
            assert_eq!(
                (row.visible_secs, row.bg_work_secs, row.minimized_secs),
                (120, 180, 60)
            );
        }
        let contexts = focus_contexts_for_hour(&db, hour, hour);
        assert_eq!(
            (
                contexts[0].foreground_secs,
                contexts[0].visible_secs,
                contexts[0].bg_audio_secs
            ),
            (120, 30, 45)
        );
        assert_eq!(focus_completions_between(&db, hour, hour + 3600), 1);

        clear_context_history(&db).unwrap();
        assert!(focus_contexts_between(&db, &day, &day).is_empty());
        assert!(focus_contexts_for_hour(&db, hour, hour).is_empty());
        assert_eq!(focus_day_totals(&db, &day).active_secs, 900);
    }

    #[test]
    fn failed_focus_transaction_replays_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_writer(&dir.path().join("history.db")).unwrap();
        let journal = dir.path().join("pending");
        let focus = FocusMinute {
            hour: 7200,
            day: "2026-12-03".into(),
            active_secs: 120,
            ..Default::default()
        };
        stage_bucket(
            &journal,
            &PendingBucket::Focus(std::borrow::Cow::Borrowed(&focus)),
        )
        .unwrap();
        let staged = std::fs::read_dir(&journal)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let content = std::fs::read(&staged).unwrap();
        db.execute_batch(
            "CREATE TRIGGER fail_focus_hour BEFORE INSERT ON focus_hour
             BEGIN SELECT RAISE(ABORT, 'test rollback'); END;",
        )
        .unwrap();
        assert!(drain_buckets(&mut db, &journal).is_err());
        assert!(staged.exists());
        assert_eq!(focus_day_totals(&db, &focus.day).active_secs, 0);
        db.execute_batch("DROP TRIGGER fail_focus_hour;").unwrap();
        drain_buckets(&mut db, &journal).unwrap();
        std::fs::write(&staged, content).unwrap();
        drain_buckets(&mut db, &journal).unwrap();
        assert_eq!(focus_day_totals(&db, &focus.day).active_secs, 120);
        assert!(!staged.exists());
    }

    #[test]
    fn app_trend_combines_the_same_executables_as_the_grouped_history_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_writer(&dir.path().join("history.db")).unwrap();
        let day = day_key(Local::now().date_naive());
        let versions = [r"C:\Apps\old\chrome.exe", r"C:\Apps\new\chrome.exe"];
        write_apps(
            &mut db,
            &AppMinute {
                day,
                hour: 0,
                rows: versions
                    .iter()
                    .map(|key| AppDelta {
                        key: (*key).into(),
                        file: (*key).into(),
                        name: "Chrome".into(),
                        rx: 100,
                        tx: 20,
                        ..Default::default()
                    })
                    .collect(),
            },
        )
        .unwrap();
        let series = app_history_series(&db, versions[1], 30);
        assert_eq!(series.len(), 1);
        assert_eq!((series[0].1, series[0].2), (200, 40));
    }

    #[test]
    fn failed_backup_preserves_previous_snapshot_and_rejects_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("live.db");
        let backup = dir.path().join("safe.db");
        let db = open_writer(&source).unwrap();
        backup_to_path(&source, &backup).unwrap();
        let bytes = std::fs::read(&backup).unwrap();
        assert!(backup_to_path(&dir.path().join("absent.db"), &backup).is_err());
        assert_eq!(std::fs::read(&backup).unwrap(), bytes);
        assert!(backup_to_path(&source, &source).is_err());
        let alias = dir.path().join("hard-link.db");
        std::fs::hard_link(&source, &alias).unwrap();
        assert!(backup_to_path(&source, &alias).is_err());
        assert_eq!(
            db.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
    }

    #[test]
    fn older_backup_cannot_replace_part_of_a_local_day() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live.db");
        let backup = dir.path().join("snapshot.db");
        let mut db = open_writer(&live).unwrap();
        let ts = 1700000040;
        let day: String = db
            .query_row("SELECT date(?1,'unixepoch','localtime')", [ts], |r| {
                r.get(0)
            })
            .unwrap();
        let mut rec = MinuteRecord {
            ts,
            day: day.clone(),
            rx: 100,
            cpu_avg: 10.0,
            sample_count: 1,
            cpu_sample_count: 1,
            wan_samples: 1,
            ping_samples: vec![3.0],
            ..Default::default()
        };
        write_minute(&mut db, &rec).unwrap();
        backup_to_path(&live, &backup).unwrap();
        rec.rx = 900;
        rec.cpu_avg = 40.0;
        rec.sample_count = 2;
        rec.cpu_sample_count = 2;
        rec.ping_samples = vec![6.0, 9.0];
        write_minute(&mut db, &rec).unwrap();
        assert_eq!(
            restore_from_path(&mut db, &backup, false)
                .unwrap()
                .days_imported,
            0
        );
        assert_eq!(day_totals(&db, &day).0, 1000);
        let row = recent_minutes(&db, 1).pop().unwrap();
        assert_eq!((row.rx, row.sample_count, row.wan_samples), (1000, 3, 2));
        assert_eq!(
            (row.cpu_avg, row.ping_avg_ms, row.ping_p95_ms),
            (30.0, 6.0, 9.0)
        );
        let invalid = dir.path().join("unrelated.db");
        Connection::open(&invalid)
            .unwrap()
            .execute_batch("CREATE TABLE unrelated(id INTEGER)")
            .unwrap();
        assert!(restore_from_path(&mut db, &invalid, true).is_err());
        assert_eq!(day_totals(&db, &day).0, 1000);
    }

    #[test]
    fn app_failure_rolls_back_the_entire_bucket() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_writer(&dir.path().join("live.db")).unwrap();
        db.execute_batch("CREATE TRIGGER fail_app BEFORE INSERT ON app_day BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        let rec = MinuteRecord {
            ts: 120,
            day: "2000-05-10".into(),
            rx: 900,
            ..Default::default()
        };
        let apps = AppMinute {
            hour: 0,
            day: rec.day.clone(),
            rows: vec![AppDelta {
                key: "app".into(),
                rx: 800,
                ..Default::default()
            }],
        };
        assert!(write_bucket(&mut db, &rec, &apps).is_err());
        assert_eq!(day_totals(&db, &rec.day), (0, 0));
        assert!(recent_minutes(&db, 1).is_empty());
    }
    #[test]
    fn journal_replay_commits_each_bucket_once() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("pending");
        let mut db = open_writer(&dir.path().join("live.db")).unwrap();
        let rec = MinuteRecord {
            ts: 120,
            day: "2000-01-01".into(),
            rx: 321,
            sample_count: 2,
            ..Default::default()
        };
        let apps = AppMinute {
            hour: 0,
            day: rec.day.clone(),
            rows: vec![AppDelta {
                key: "example".into(),
                rx: 300,
                ..Default::default()
            }],
        };
        stage_bucket(
            &journal,
            &PendingBucket::Traffic(
                std::borrow::Cow::Borrowed(&rec),
                std::borrow::Cow::Borrowed(&apps),
            ),
        )
        .unwrap();
        let path = std::fs::read_dir(&journal)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let bytes = std::fs::read(&path).unwrap();
        drain_buckets(&mut db, &journal).unwrap();
        // Simulate the crash window after commit and before unlink.
        std::fs::write(&path, bytes).unwrap();
        drain_buckets(&mut db, &journal).unwrap();
        assert_eq!(day_totals(&db, &rec.day).0, 321);
        assert_eq!(apps_between(&db, &rec.day, &rec.day)[0].rx, 300);
        assert!(!path.exists());
        assert_eq!(recent_minutes(&db, 1)[0].cpu_sample_count, 0);
    }

    #[test]
    fn older_minute_sample_schema_migrates_without_losing_counts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE minute_samples(ts INTEGER PRIMARY KEY,day TEXT,samples INTEGER,wan_samples INTEGER,cpu_sum REAL,replies BLOB);
            INSERT INTO minute_samples VALUES(120,'2000-01-01',3,2,60,x'');").unwrap();
        drop(db);
        let db = open_writer(&path).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT cpu_samples FROM minute_samples WHERE ts=120",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            3
        );
    }
    #[test]
    fn damaged_journal_preserves_bytes_and_does_not_block_good_records() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("pending");
        std::fs::create_dir(&journal).unwrap();
        let bad = journal.join("interrupted.json");
        let broken = b"{unfinished record";
        std::fs::write(&bad, broken).unwrap();
        let rec = MinuteRecord {
            ts: 120,
            day: "2000-01-01".into(),
            rx: 789,
            ..Default::default()
        };
        let apps = AppMinute {
            hour: 0,
            day: rec.day.clone(),
            rows: vec![],
        };
        stage_bucket(
            &journal,
            &PendingBucket::Traffic(
                std::borrow::Cow::Borrowed(&rec),
                std::borrow::Cow::Borrowed(&apps),
            ),
        )
        .unwrap();
        let mut db = open_writer(&dir.path().join("live.db")).unwrap();
        assert_eq!(drain_buckets(&mut db, &journal).unwrap(), 1);
        assert_eq!(day_totals(&db, &rec.day).0, 789);
        assert_eq!(
            std::fs::read(bad.with_extension("invalid")).unwrap(),
            broken
        );
        assert_eq!(drain_buckets(&mut db, &journal).unwrap(), 1);
        assert_eq!(day_totals(&db, &rec.day).0, 789);
    }

    #[test]
    fn acknowledged_damaged_file_is_removed_using_its_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("pending");
        std::fs::create_dir(&journal).unwrap();
        std::fs::write(journal.join("committed.json"), b"incomplete").unwrap();
        let mut db = open_writer(&dir.path().join("live.db")).unwrap();
        db.execute(
            "INSERT INTO committed_bucket VALUES('committed.json',120)",
            [],
        )
        .unwrap();
        assert_eq!(drain_buckets(&mut db, &journal).unwrap(), 0);
        assert!(!journal.join("committed.json").exists());
        prune(&db, 1, 1, Some(1)).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM committed_bucket", [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn merges_device_path_and_unique_bare_app_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("dedup.db");
        let mut c = open_writer(&db_p).unwrap();
        c.execute_batch(
            "INSERT INTO app(id, key, name, file) VALUES
                (1, 'c:\\program files\\bravesoftware\\brave-browser\\application\\brave.exe', 'Brave Browser', 'brave.exe'),
                (2, '\\device\\harddiskvolume3\\program files\\bravesoftware\\brave-browser\\application\\brave.exe', 'brave.exe', '\\device\\harddiskvolume3\\program files\\bravesoftware\\brave-browser\\application\\brave.exe'),
                (3, 'c:\\program files (x86)\\bravesoftware\\update\\braveupdate.exe', 'BraveSoftware Update', 'BraveUpdate.exe'),
                (4, 'braveupdate.exe', 'braveupdate.exe', 'BraveUpdate.exe'),
                (5, 'c:\\a\\tool.exe', 'tool.exe', 'C:\\a\\tool.exe'),
                (6, 'c:\\b\\tool.exe', 'tool.exe', 'C:\\b\\tool.exe'),
                (7, 'tool.exe', 'tool.exe', 'tool.exe');
             INSERT INTO app_day(day, app, rx, tx, wan_rx, wan_tx, disk_read, disk_write) VALUES
                ('2026-12-02', 1, 1000, 100, 900, 90, 0, 0),
                ('2026-12-02', 2, 500, 50, 400, 40, 0, 0),
                ('2026-12-02', 3, 200, 20, 200, 20, 0, 0),
                ('2026-12-02', 4, 80, 10, 80, 10, 0, 0);
             INSERT INTO app_hour(ts, app, rx, tx, wan_rx, wan_tx, disk_read, disk_write) VALUES
                (7200, 1, 1000, 100, 900, 90, 0, 0),
                (7200, 2, 500, 50, 400, 40, 0, 0);",
        )
        .unwrap();

        let merged =
            merge_duplicate_apps_with(&mut c, |raw| raw.replace(r"\device\harddiskvolume3", "c:"))
                .unwrap();
        assert_eq!(merged, 2);

        let apps = apps_between(&c, "2026-12-02", "2026-12-02");
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, "Brave Browser");
        assert_eq!((apps[0].rx, apps[0].tx), (1500, 150));
        assert_eq!(apps[1].name, "BraveSoftware Update");
        assert_eq!((apps[1].rx, apps[1].tx), (280, 30));

        let hour_apps = apps_for_hour(&c, 7200, 7200);
        assert_eq!(hour_apps.len(), 1);
        assert_eq!((hour_apps[0].rx, hour_apps[0].tx), (1500, 150));

        // Ambiguous bare key `tool.exe` must remain separate rather than picking arbitrarily.
        let tool_rows: usize = c
            .query_row("SELECT count(*) FROM app WHERE key IN ('c:\\a\\tool.exe','c:\\b\\tool.exe','tool.exe')", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tool_rows, 3);
    }

    #[test]
    fn focus_history_round_trip_joins_traffic_and_contexts() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("focus.db");
        let mut c = open_writer(&db_p).unwrap();

        let day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let hour = Local
            .from_local_datetime(&day.and_hms_opt(14, 0, 0).unwrap())
            .unwrap()
            .timestamp();

        write_apps(
            &mut c,
            &AppMinute {
                hour,
                day: "2026-12-03".into(),
                rows: vec![AppDelta {
                    key: r"c:\program files\brave\brave.exe".into(),
                    name: "Brave".into(),
                    file: r"C:\Program Files\Brave\brave.exe".into(),
                    rx: 50_000,
                    tx: 10_000,
                    ..Default::default()
                }],
            },
        )
        .unwrap();

        write_focus(
            &mut c,
            &FocusMinute {
                hour,
                day: "2026-12-03".into(),
                active_secs: 900,
                visible_secs: 240,
                bg_work_secs: 180,
                idle_secs: 30,
                battery_secs: 300,
                late_secs: 0,
                remote_secs: 0,
                switches: 4,
                longest_streak_secs: 420,
                apps: vec![FocusAppDelta {
                    key: r"c:\program files\brave\brave.exe".into(),
                    name: "Brave".into(),
                    file: r"C:\Program Files\Brave\brave.exe".into(),
                    active_secs: 900,
                    visible_secs: 240,
                    bg_work_secs: 180,
                    minimized_secs: 60,
                    battery_secs: 300,
                    late_secs: 0,
                    remote_secs: 0,
                    switches: 4,
                    longest_streak_secs: 420,
                }],
                contexts: vec![
                    FocusContextDelta {
                        app_key: r"c:\program files\brave\brave.exe".into(),
                        app_name: "Brave".into(),
                        app_file: r"C:\Program Files\Brave\brave.exe".into(),
                        context: "GitHub".into(),
                        active_secs: 600,
                        switches: 2,
                        ..Default::default()
                    },
                    FocusContextDelta {
                        app_key: r"c:\program files\brave\brave.exe".into(),
                        app_name: "Brave".into(),
                        app_file: r"C:\Program Files\Brave\brave.exe".into(),
                        context: "YouTube".into(),
                        active_secs: 300,
                        switches: 2,
                        ..Default::default()
                    },
                ],
            },
        )
        .unwrap();

        let dt = focus_day_totals(&c, "2026-12-03");
        assert_eq!(
            (
                dt.active_secs,
                dt.visible_secs,
                dt.bg_work_secs,
                dt.battery_secs,
                dt.switches,
                dt.longest_streak_secs
            ),
            (900, 240, 180, 300, 4, 420)
        );

        let apps = focus_apps_between(&c, "2026-12-03", "2026-12-03");
        assert_eq!(apps.len(), 1);
        assert_eq!(
            (
                apps[0].active_secs,
                apps[0].visible_secs,
                apps[0].bg_work_secs,
                apps[0].minimized_secs,
                apps[0].net_rx,
                apps[0].net_tx
            ),
            (900, 240, 180, 60, 50_000, 10_000)
        );

        let ctxs = focus_contexts_between(&c, "2026-12-03", "2026-12-03");
        assert_eq!(ctxs.len(), 2);
        assert_eq!(
            (ctxs[0].context.as_str(), ctxs[0].active_secs),
            ("GitHub", 600)
        );

        let hr_apps = focus_apps_for_hour(&c, hour, hour);
        assert_eq!(hr_apps.len(), 1);
        assert_eq!(hr_apps[0].active_secs, 900);

        let hr_ctxs = focus_contexts_for_hour(&c, hour, hour);
        assert_eq!(hr_ctxs.len(), 2);
        assert_eq!(
            (hr_ctxs[0].context.as_str(), hr_ctxs[0].active_secs),
            ("GitHub", 600)
        );
        assert!(focus_contexts_for_hour(&c, hour + 3600, hour + 3600).is_empty());

        let today_map = today_app_focus_map(&c, "2026-12-03");
        assert_eq!(
            today_map.get(r"c:\program files\brave\brave.exe"),
            Some(&900)
        );
    }

    #[test]
    fn scheduled_backup_and_export_rotate_and_write_meta() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("sched.db");
        let mut c = open_writer(&db_p).unwrap();
        let day = "2026-12-03";
        write_minute(
            &mut c,
            &MinuteRecord {
                ts: 1700000000,
                day: day.into(),
                rx: 4096,
                tx: 1024,
                ..Default::default()
            },
        )
        .unwrap();
        set_meta(&c, "auto_backup_last_ms", "1700000000000").unwrap();
        assert_eq!(
            get_meta(&c, "auto_backup_last_ms").as_deref(),
            Some("1700000000000")
        );
        drop(c);

        let backups = dir.path().join("backups");
        let b1 = run_scheduled_backup(&db_p, &backups, 2).unwrap();
        let b2 = run_scheduled_backup(&db_p, &backups, 2).unwrap();
        let b3 = run_scheduled_backup(&db_p, &backups, 2).unwrap();
        assert!(!b1.exists());
        assert!(b2.exists() && b3.exists());

        let exports = dir.path().join("exports");
        let e1 = run_scheduled_export(
            &db_p,
            &exports,
            omnimeter_core::config::ExportFormat::Both,
            2,
        )
        .unwrap();
        let e2 = run_scheduled_export(
            &db_p,
            &exports,
            omnimeter_core::config::ExportFormat::Both,
            2,
        )
        .unwrap();
        let e3 = run_scheduled_export(
            &db_p,
            &exports,
            omnimeter_core::config::ExportFormat::Both,
            2,
        )
        .unwrap();
        assert!(!e1.exists());
        assert!(
            e2.exists()
                && e3.join("omnimeter-report.json").exists()
                && e3.join("traffic-days.csv").exists()
        );
    }

    #[test]
    fn zero_sample_and_disk_only_rows_preserve_cpu_avg_and_app_totals() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_writer(&dir.path().join("reg.db")).unwrap();
        let rec1 = MinuteRecord {
            ts: 600,
            day: "2026-12-10".into(),
            rx: 1000,
            tx: 200,
            cpu_avg: 42.5,
            cpu_sample_count: 1,
            sample_count: 1,
            ..Default::default()
        };
        write_minute(&mut db, &rec1).unwrap();

        let rec0 = MinuteRecord {
            ts: 600,
            day: "2026-12-10".into(),
            rx: 500,
            tx: 0,
            peak_rx: f64::NAN,
            cpu_avg: 0.0,
            cpu_sample_count: 0,
            sample_count: 0,
            ..Default::default()
        };
        write_minute(&mut db, &rec0).unwrap();

        let loaded_cpu_avg: f64 = db
            .query_row("SELECT cpu_avg FROM minute WHERE ts=600", [], |r| r.get(0))
            .unwrap();
        assert!((loaded_cpu_avg - 42.5).abs() < 0.01);
        assert_eq!(day_totals(&db, "2026-12-10").0, 1500);

        write_bucket(
            &mut db,
            &rec0,
            &AppMinute {
                hour: 0,
                day: "2026-12-10".into(),
                rows: vec![AppDelta {
                    key: r"c:\tools\diskonly.exe".into(),
                    name: "diskonly.exe".into(),
                    file: r"C:\Tools\diskonly.exe".into(),
                    disk_read: 8192,
                    disk_write: 4096,
                    ..Default::default()
                }],
            },
        )
        .unwrap();

        let day_apps = apps_between(&db, "2026-12-10", "2026-12-10");
        assert!(day_apps
            .iter()
            .any(|a| a.name == "diskonly.exe" && a.disk_total() == 12288));
        let hour_apps = apps_for_hour(&db, 0, 3600);
        assert!(hour_apps
            .iter()
            .any(|a| a.name == "diskonly.exe" && a.disk_total() == 12288));
    }

    #[test]
    fn srum_battery_and_repeated_corrupt_journal_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("v3.db");
        let pending = db_p.with_extension("pending");
        std::fs::create_dir_all(&pending).unwrap();
        // Pre-seed an existing `.invalid` file plus two corrupted `.json` journals to verify no collision stall.
        std::fs::write(pending.join("bucket-bad.invalid"), b"{bad").unwrap();
        std::fs::write(pending.join("bucket-bad.json"), b"{bad2").unwrap();
        std::fs::write(pending.join("bucket-bad2.json"), b"{bad3").unwrap();

        let mut db = open_writer(&db_p).unwrap();
        let damaged = drain_buckets(&mut db, &pending).unwrap();
        assert!(damaged >= 3);
        assert!(!pending.join("bucket-bad.json").exists());
        assert!(!pending.join("bucket-bad2.json").exists());

        let rec = MinuteRecord {
            ts: 1200,
            day: "2026-12-10".into(),
            rx: 2048,
            tx: 1024,
            sample_count: 45,
            temp_sample_count: 10,
            ping_sample_count: 45,
            valid_mask: 7,
            ..Default::default()
        };
        write_minute(&mut db, &rec).unwrap();
        let recent = recent_minutes(&db, 10);
        assert_eq!(recent[0].sample_count, 45);
        assert_eq!(recent[0].temp_sample_count, 10);
        assert_eq!(recent[0].valid_mask, 7);

        upsert_battery_day(
            &db,
            &BatterySample {
                day: "2026-12-10".into(),
                health_pct: 91.5,
                full_mwh: 45000,
                design_mwh: 49180,
                cycles: 42,
                discharge_w: 11.4,
            },
        )
        .unwrap();
        let bat = battery_history_days(&db, 30);
        assert_eq!(bat.len(), 1);
        assert!((bat[0].avg_health_pct - 91.5).abs() < 0.01);

        let srum = vec![omnimeter_core::srum::SrumAppDayRecord {
            date: "2026-12-08".into(),
            app_key: r"c:\tools\app.exe".into(),
            app_name: "App".into(),
            rx_bytes: 5_000_000,
            tx_bytes: 1_000_000,
            screen_secs: 900,
            energy_mwh: 120,
        }];
        assert_eq!(upsert_srum_records(&mut db, &srum).unwrap(), 1);
        // Must stay isolated from live ETW `day` totals!
        assert_eq!(day_totals(&db, "2026-12-08"), (0, 0));
        assert_eq!(
            srum_totals_for_range(&db, "2026-12-01", "2026-12-31"),
            (5_000_000, 1_000_000, 900, 1)
        );
    }

    #[test]
    fn network_day_outages_sleep_drain_and_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open_writer(&dir.path().join("phase2.db")).unwrap();

        for (i, day) in ["2026-12-07", "2026-12-08", "2026-12-09"]
            .iter()
            .enumerate()
        {
            let rec = MinuteRecord {
                ts: 1_796_000_000 + (i as i64) * 86_400,
                day: (*day).into(),
                rx: 100_000 * (i as u64 + 1),
                tx: 50_000,
                wan_rx: 90_000,
                wan_tx: 40_000,
                network_key: if i == 1 {
                    "PhoneHotspot".into()
                } else {
                    "HomeWiFi".into()
                },
                network_is_wifi: true,
                network_metered: i == 1,
                loss_pct: if i == 1 { 12.5 } else { 0.0 },
                dns_avg_ms: 18.0 + i as f32,
                sample_count: 60,
                ..Default::default()
            };
            write_minute(&mut db, &rec).unwrap();
        }

        assert_eq!(
            network_totals_for_range(&db, "homewifi", "2026-12-07", "2026-12-10"),
            (400_000, 100_000)
        );
        let breakdown = network_breakdown_for_range(&db, "2026-12-07", "2026-12-10", 8);
        assert_eq!(breakdown.len(), 2);
        assert_eq!(breakdown[0].network_key, "HomeWiFi");
        assert_eq!(breakdown[1].network_key, "PhoneHotspot");
        assert_eq!(breakdown[1].metered_secs, 60);

        let (avg, count) = recent_daily_baseline_bytes(&db, "2026-12-10").unwrap();
        assert_eq!(count, 3);
        assert_eq!(avg, 250_000);

        insert_outage_event(
            &db,
            &OutageEventRow {
                start_ts: 1_796_100_000,
                end_ts: 1_796_100_045,
                target: "1.1.1.1".into(),
                kind: "Internet".into(),
                loss_pct: 100.0,
                detail: "3 consecutive probe timeouts".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let outages = recent_outages(&db, 10);
        assert_eq!(outages.len(), 1);
        assert_eq!(outages[0].target, "1.1.1.1");

        insert_battery_sleep_session(
            &db,
            &BatterySleepSessionRow {
                sleep_ts: 1_796_110_000,
                wake_ts: 1_796_138_800,
                duration_secs: 28_800,
                start_mwh: 45_000,
                end_mwh: 41_400,
                start_pct: 90.0,
                end_pct: 82.8,
                avg_drain_w: 0.45,
                ..Default::default()
            },
        )
        .unwrap();
        let sleeps = battery_sleep_sessions(&db, 10);
        assert_eq!(sleeps.len(), 1);
        assert_eq!(sleeps[0].duration_secs, 28_800);
        assert!((sleeps[0].avg_drain_w - 0.45).abs() < 0.01);

        let stats = db_stats(&db, &dir.path().join("phase2.db"));
        assert!(stats.network_rows >= 3);
        assert_eq!(stats.outage_rows, 1);
    }

    #[test]
    fn stores_remote_secs_logical_day_hours_and_weekly_digest() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("phase3.db");
        let mut db = open_writer(&db_path).unwrap();
        let anchor = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let prev_day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let late_hr = Local
            .from_local_datetime(&anchor.succ_opt().unwrap().and_hms_opt(1, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp();
        let early_hr = Local
            .from_local_datetime(&anchor.and_hms_opt(9, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp();
        let prev_hr = Local
            .from_local_datetime(&prev_day.and_hms_opt(14, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp();

        write_focus(
            &mut db,
            &FocusMinute {
                hour: prev_hr,
                day: "2026-12-03".into(),
                active_secs: 600,
                visible_secs: 120,
                remote_secs: 300,
                switches: 5,
                apps: vec![FocusAppDelta {
                    key: "code.exe".into(),
                    name: "VS Code".into(),
                    file: r"C:\VSCode\Code.exe".into(),
                    active_secs: 600,
                    remote_secs: 300,
                    switches: 5,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();
        write_focus(
            &mut db,
            &FocusMinute {
                hour: early_hr,
                day: "2026-12-11".into(),
                active_secs: 1200,
                visible_secs: 300,
                bg_work_secs: 240,
                remote_secs: 450,
                switches: 9,
                apps: vec![FocusAppDelta {
                    key: "code.exe".into(),
                    name: "VS Code".into(),
                    file: r"C:\VSCode\Code.exe".into(),
                    active_secs: 1200,
                    remote_secs: 450,
                    switches: 9,
                    ..Default::default()
                }],
                contexts: vec![FocusContextDelta {
                    app_key: "brave.exe".into(),
                    app_name: "Brave".into(),
                    app_file: r"C:\Brave\brave.exe".into(),
                    context: "=formula-site".into(),
                    active_secs: 400,
                    bg_audio_secs: 180,
                    switches: 3,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();
        write_focus(
            &mut db,
            &FocusMinute {
                hour: late_hr,
                day: "2026-12-11".into(),
                active_secs: 900,
                remote_secs: 900,
                switches: 4,
                ..Default::default()
            },
        )
        .unwrap();

        let totals = focus_day_totals(&db, "2026-12-11");
        assert_eq!(totals.active_secs, 2100);
        assert_eq!(totals.remote_secs, 1350);

        let logical_hours = focus_hours_of_logical_day(&db, anchor, 4);
        assert_eq!(logical_hours[0].key, "04");
        assert_eq!(logical_hours[21].key, "01");
        assert_eq!(logical_hours[21].remote_secs, 900);
        assert_eq!(logical_hours[5].key, "09");
        assert_eq!(logical_hours[5].active_secs, 1200);

        let digest = focus_weekly_digest(&db, anchor);
        assert_eq!(digest.current.active_secs, 2100);
        assert_eq!(digest.current.remote_secs, 1350);
        assert_eq!(digest.current.bg_audio_secs, 180);
        assert_eq!(digest.previous.active_secs, 600);
        assert_eq!(digest.previous.remote_secs, 300);

        let csv_path = dir.path().join("digest.csv");
        export_weekly_digest_csv(&db, &csv_path, anchor).unwrap();
        let csv_text = std::fs::read_to_string(&csv_path).unwrap();
        assert!(csv_text.contains("\"'=formula-site\""));
        assert!(csv_text.contains("current_week"));

        let json_path = dir.path().join("digest.json");
        export_weekly_digest_json(&db, &json_path, anchor).unwrap();
        let json_text = std::fs::read_to_string(&json_path).unwrap();
        assert!(json_text.contains("\"remote_secs\": 1350"));
    }

    #[test]
    fn encrypted_backups_pre_restore_snapshot_prune_hourly_and_cancellable_export() {
        let dir = tempfile::tempdir().unwrap();
        let live_p = dir.path().join("live.db");
        let mut live = open_writer(&live_p).unwrap();

        let today = Local::now().date_naive();
        let d_a = day_key(today - chrono::Duration::days(1));
        let d_b = day_key(today - chrono::Duration::days(2));
        write_minute(
            &mut live,
            &MinuteRecord {
                ts: Local::now().timestamp() - 86_400,
                day: d_a.clone(),
                rx: 5_000,
                tx: 2_000,
                sample_count: 1,
                ..Default::default()
            },
        )
        .unwrap();
        write_apps(
            &mut live,
            &AppMinute {
                hour: (Local::now().timestamp() - 86_400) / 3600 * 3600,
                day: d_a.clone(),
                rows: vec![AppDelta {
                    key: "brave.exe".into(),
                    name: "Brave".into(),
                    file: "brave.exe".into(),
                    rx: 5_000,
                    tx: 2_000,
                    ..Default::default()
                }],
            },
        )
        .unwrap();
        write_minute(
            &mut live,
            &MinuteRecord {
                ts: Local::now().timestamp() - 2 * 86_400,
                day: d_b.clone(),
                rx: 1_000,
                tx: 500,
                sample_count: 1,
                ..Default::default()
            },
        )
        .unwrap();

        // Range A vs B comparison
        let cmp = compare_ranges_summary(&live, &d_a, &d_a, &d_b, &d_b);
        assert_eq!(cmp.a.rx, 5_000);
        assert_eq!(cmp.b.rx, 1_000);
        assert!(!cmp.top_apps.is_empty());
        assert_eq!(cmp.top_apps[0].delta_bytes, 7_000);

        // Passphrase-encrypted backup & pre-restore safety snapshot
        let enc_p = dir.path().join("secret.ombak");
        backup_encrypted_to_path(&live_p, &enc_p, Some("my-secret-pass")).unwrap();
        assert!(is_encrypted_backup_file(&enc_p));
        assert!(is_passphrase_backup_file(&enc_p));

        let dst_p = dir.path().join("restored.db");
        let mut dst = open_writer(&dst_p).unwrap();
        assert!(restore_encrypted_from_path(&mut dst, &enc_p, Some("wrong"), false).is_err());
        let sum =
            restore_encrypted_from_path(&mut dst, &enc_p, Some("my-secret-pass"), false).unwrap();
        assert_eq!(sum.days_imported, 2);
        // Pre-restore snapshot created beside `dst_p` under `backups/`
        let snap_entries: Vec<_> = std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(snap_entries.len(), 1);

        // Cancelled export aborts cleanly without writing file
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let cancel_out = dir.path().join("cancelled.csv");
        let err = export_range_csv_with_cancel(
            &live,
            &cancel_out,
            "0000-00-00",
            "9999-99-99",
            &cancel,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
        assert!(!cancel_out.exists());

        // Hourly retention parameter works independently of minute retention
        let old_hr = Local::now().timestamp() - 40 * 86_400;
        let old_day = day_key(today - chrono::Duration::days(40));
        write_apps(
            &mut live,
            &AppMinute {
                hour: old_hr / 3600 * 3600,
                day: old_day,
                rows: vec![AppDelta {
                    key: "old.exe".into(),
                    name: "Old".into(),
                    file: "old.exe".into(),
                    rx: 100,
                    ..Default::default()
                }],
            },
        )
        .unwrap();
        let before_app_hr: i64 = live
            .query_row(
                "SELECT COUNT(*) FROM app_hour WHERE ts < ?1",
                [Local::now().timestamp() - 30 * 86_400],
                |r| r.get(0),
            )
            .unwrap();
        assert!(before_app_hr >= 1);
        prune(&live, 7, 14, Some(14)).unwrap();
        let after_app_hr: i64 = live
            .query_row(
                "SELECT COUNT(*) FROM app_hour WHERE ts < ?1",
                [Local::now().timestamp() - 30 * 86_400],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(after_app_hr, 0);
    }

    #[test]
    fn partial_day_hour_merge_combines_disjoint_hours_without_inflating_existing_hour() {
        let dir = tempfile::tempdir().unwrap();
        let morning_p = dir.path().join("morning.db");
        let afternoon_p = dir.path().join("afternoon.db");
        let mut morning = open_writer(&morning_p).unwrap();
        let mut afternoon = open_writer(&afternoon_p).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let h10 = Local
            .from_local_datetime(&day.and_hms_opt(10, 15, 0).unwrap())
            .unwrap()
            .timestamp();
        let h14 = Local
            .from_local_datetime(&day.and_hms_opt(14, 15, 0).unwrap())
            .unwrap()
            .timestamp();

        write_minute(
            &mut morning,
            &MinuteRecord {
                ts: h10,
                day: "2026-12-10".into(),
                rx: 400,
                tx: 100,
                ..Default::default()
            },
        )
        .unwrap();
        write_apps(
            &mut morning,
            &AppMinute {
                hour: (h10 / 3600) * 3600,
                day: "2026-12-10".into(),
                rows: vec![AppDelta {
                    key: "code.exe".into(),
                    name: "VS Code".into(),
                    file: "code.exe".into(),
                    rx: 400,
                    tx: 100,
                    ..Default::default()
                }],
            },
        )
        .unwrap();

        write_minute(
            &mut afternoon,
            &MinuteRecord {
                ts: h14,
                day: "2026-12-10".into(),
                rx: 900,
                tx: 200,
                ..Default::default()
            },
        )
        .unwrap();
        // Default whole-day merge still skips occupied day; explicit hour merge combines disjoint hours.
        assert_eq!(
            restore_from_path(&mut afternoon, &morning_p, false)
                .unwrap()
                .days_imported,
            0
        );
        let merged = restore_from_path_with_options(
            &mut afternoon,
            &morning_p,
            RestoreOptions {
                replace_existing: false,
                merge_missing_hours: true,
            },
        )
        .unwrap();
        assert_eq!(merged.days_imported, 1);
        assert_eq!(day_totals(&afternoon, "2026-12-10"), (1300, 300));
        let stats = db_stats(&afternoon, &afternoon_p);
        assert!(!stats.table_breakdown.is_empty());
    }

    #[test]
    fn csv_and_json_export_omit_zero_placeholders_for_unmeasured_temp_and_gpu() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("nulls.db");
        let csv_p = dir.path().join("nulls.csv");
        let json_p = dir.path().join("nulls.json");
        let mut c = open_writer(&db_p).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let ts = Local
            .from_local_datetime(&day.and_hms_opt(9, 0, 0).unwrap())
            .unwrap()
            .timestamp();
        write_minute(
            &mut c,
            &MinuteRecord {
                ts,
                day: "2026-12-11".into(),
                rx: 512,
                cpu_peak: 0.0,
                gpu_peak: 0.0,
                max_temp_c: 0.0,
                ..Default::default()
            },
        )
        .unwrap();
        export_range_csv(&c, &csv_p, "2026-12-11", "2026-12-11").unwrap();
        let csv = std::fs::read_to_string(&csv_p).unwrap();
        assert!(csv.trim_end().ends_with(",,,"));
        export_summary_json(&c, &json_p, "2026-12-11", "2026-12-11").unwrap();
        let json = std::fs::read_to_string(&json_p).unwrap();
        assert!(json.contains("\"max_temp_c\": null"));
        assert!(json.contains("\"gpu_peak\": null"));
    }

    #[test]
    fn bounded_month_and_year_queries_isolate_months_accurately() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("bounded_queries.db");
        let mut c = open_writer(&db_p).unwrap();

        let nov = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let nov_ts = Local
            .from_local_datetime(&nov.and_hms_opt(23, 30, 0).unwrap())
            .unwrap()
            .timestamp();
        write_minute(
            &mut c,
            &MinuteRecord {
                ts: nov_ts,
                day: "2026-11-30".into(),
                rx: 4_000,
                tx: 500,
                sample_count: 1,
                ping_avg_ms: 14.0,
                ping_sample_count: 2,
                ping_samples: vec![14.0],
                ..Default::default()
            },
        )
        .unwrap();

        let dec = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let dec_ts = Local
            .from_local_datetime(&dec.and_hms_opt(10, 0, 0).unwrap())
            .unwrap()
            .timestamp();
        write_minute(
            &mut c,
            &MinuteRecord {
                ts: dec_ts,
                day: "2026-12-01".into(),
                rx: 9_000,
                tx: 1_200,
                sample_count: 1,
                ping_avg_ms: 28.0,
                ping_sample_count: 4,
                ping_samples: vec![28.0],
                dns_avg_ms: 19.0,
                ..Default::default()
            },
        )
        .unwrap();

        let dec_rows = try_days_of_month(&c, 2026, 12).unwrap();
        assert_eq!(dec_rows.len(), 1);
        assert_eq!(dec_rows[0].key, "2026-12-01");
        assert_eq!(dec_rows[0].rx, 9_000);
        assert_eq!(dec_rows[0].coverage_minutes, 1);
        assert!((dec_rows[0].ping_avg_ms - 28.0).abs() < 0.01);

        let months = months_of_year(&c, 2026);
        assert_eq!(months.len(), 2);
        assert_eq!(months[0].key, "2026-11");
        assert_eq!(months[0].coverage_minutes, 1);
        assert_eq!(months[1].key, "2026-12");
        assert_eq!(months[1].coverage_minutes, 1);

        let years = years_summary(&c);
        assert_eq!(years.len(), 1);
        assert_eq!(years[0].key, "2026");
        assert_eq!(years[0].rx, 13_000);
        assert_eq!(years[0].coverage_minutes, 2);
    }

    #[test]
    fn upgrades_schema_v5_battery_day_and_preserves_discharge_average() {
        let dir = tempfile::tempdir().unwrap();
        let db_p = dir.path().join("legacy_v5.db");
        {
            let legacy = Connection::open(&db_p).unwrap();
            legacy
                .execute_batch(
                    "CREATE TABLE battery_day(
                        day TEXT PRIMARY KEY,
                        min_health_pct REAL NOT NULL DEFAULT 0,
                        avg_health_pct REAL NOT NULL DEFAULT 0,
                        full_mwh INTEGER NOT NULL DEFAULT 0,
                        design_mwh INTEGER NOT NULL DEFAULT 0,
                        max_cycles INTEGER NOT NULL DEFAULT 0,
                        avg_discharge_w REAL NOT NULL DEFAULT 0,
                        samples INTEGER NOT NULL DEFAULT 0);
                     CREATE TABLE app(
                        id INTEGER PRIMARY KEY,
                        key TEXT NOT NULL UNIQUE,
                        name TEXT NOT NULL,
                        file TEXT NOT NULL DEFAULT '');
                     CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
                     INSERT INTO meta(k, v) VALUES('app_dedup_v1', '1');
                     INSERT INTO meta(k, v) VALUES('minute_cov_v3', '1');
                     INSERT INTO battery_day(day, min_health_pct, avg_health_pct, full_mwh, design_mwh, max_cycles, avg_discharge_w, samples)
                     VALUES('2026-12-18', 68.0, 68.0, 34000, 50000, 135, 12.0, 3);
                     PRAGMA user_version=5;",
                )
                .unwrap();
        }
        let c = open_writer(&db_p).unwrap();
        let ver: i32 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 6);

        // AC idle (0 W) must succeed without diluting the backfilled 12.0 W discharge average.
        upsert_battery_day(
            &c,
            &BatterySample {
                day: "2026-12-18".into(),
                health_pct: 68.0,
                full_mwh: 34_000,
                design_mwh: 50_000,
                cycles: 135,
                discharge_w: 0.0,
            },
        )
        .unwrap();
        let (avg_w, n_tot, n_dis): (f64, i64, i64) = c
            .query_row(
                "SELECT avg_discharge_w, samples, discharge_samples FROM battery_day WHERE day='2026-12-18'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!((avg_w - 12.0).abs() < 0.001);
        assert_eq!((n_tot, n_dis), (4, 3));

        // Discharging sample (18 W) averages strictly across discharge_samples: (12*3 + 18) / 4 = 13.5 W.
        upsert_battery_day(
            &c,
            &BatterySample {
                day: "2026-12-18".into(),
                health_pct: 68.0,
                full_mwh: 34_000,
                design_mwh: 50_000,
                cycles: 135,
                discharge_w: 18.0,
            },
        )
        .unwrap();
        let (avg_w2, n_tot2, n_dis2): (f64, i64, i64) = c
            .query_row(
                "SELECT avg_discharge_w, samples, discharge_samples FROM battery_day WHERE day='2026-12-18'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!((avg_w2 - 13.5).abs() < 0.001);
        assert_eq!((n_tot2, n_dis2), (5, 4));
    }
}
