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
    backup_to_path, restore_from_path, run_scheduled_backup, RestoreSource, RestoreSummary,
};
pub use export::{
    export_apps_csv, export_days_csv, export_focus_apps_csv, export_focus_contexts_csv,
    export_focus_range_csv, export_range_csv, export_summary_json, run_scheduled_export,
};
pub use models::{
    AlertEventRow, AppDelta, AppFocusRow, AppFocusTrendDay, AppHistoryRow, AppMinute,
    ContextFocusRow, FocusAppDelta, FocusContextDelta, FocusDayTotals, FocusMinute,
    FocusPeriodRow, MinuteRecord, PeriodRow, WriteMsg,
};
pub use queries::{
    app_history_series, apps_between, apps_for_hour, day_key, day_totals, days_of_month,
    hours_of_day, month_bounds, month_totals, months_of_year, recent_alert_events,
    recent_minutes, sum_days, try_day_totals, try_month_totals, try_sum_days, years_summary,
};
pub use rusqlite::Connection;
pub use schema::{get_meta, merge_duplicate_apps_with, open_readonly, open_writer, set_meta};
pub use wellbeing::{
    focus_app_history_series, focus_apps_between, focus_apps_for_hour, focus_completions_between,
    focus_contexts_between, focus_contexts_for_hour, focus_day_totals, focus_days_of_month,
    focus_hours_of_day, focus_months_of_year, focus_years_summary, today_app_focus_map,
};
pub use writer::{
    clear_alert_events, clear_context_history, clear_history, clear_history_offline,
    insert_alert_event, prune, prune_context_history, spawn_writer, write_apps, write_focus,
    write_minute, HistoryWriter,
};

#[cfg(test)]
use backup::import_legacy_from_path;
#[cfg(test)]
use writer::{drain_buckets, stage_bucket, write_bucket, PendingBucket};
#[cfg(test)]
use chrono::{Local, NaiveDate, TimeZone};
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
        ).unwrap();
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
        prune(&db, 1, Some(1)).unwrap();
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

        let merged = merge_duplicate_apps_with(&mut c, |raw| {
            raw.replace(r"\device\harddiskvolume3", "c:")
        })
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
            (dt.active_secs, dt.visible_secs, dt.bg_work_secs, dt.battery_secs, dt.switches, dt.longest_streak_secs),
            (900, 240, 180, 300, 4, 420)
        );

        let apps = focus_apps_between(&c, "2026-12-03", "2026-12-03");
        assert_eq!(apps.len(), 1);
        assert_eq!(
            (apps[0].active_secs, apps[0].visible_secs, apps[0].bg_work_secs, apps[0].minimized_secs, apps[0].net_rx, apps[0].net_tx),
            (900, 240, 180, 60, 50_000, 10_000)
        );

        let ctxs = focus_contexts_between(&c, "2026-12-03", "2026-12-03");
        assert_eq!(ctxs.len(), 2);
        assert_eq!((ctxs[0].context.as_str(), ctxs[0].active_secs), ("GitHub", 600));

        let hr_apps = focus_apps_for_hour(&c, hour, hour);
        assert_eq!(hr_apps.len(), 1);
        assert_eq!(hr_apps[0].active_secs, 900);

        let hr_ctxs = focus_contexts_for_hour(&c, hour, hour);
        assert_eq!(hr_ctxs.len(), 2);
        assert_eq!((hr_ctxs[0].context.as_str(), hr_ctxs[0].active_secs), ("GitHub", 600));
        assert!(focus_contexts_for_hour(&c, hour + 3600, hour + 3600).is_empty());

        let today_map = today_app_focus_map(&c, "2026-12-03");
        assert_eq!(today_map.get(r"c:\program files\brave\brave.exe"), Some(&900));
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
        assert!(e2.exists() && e3.join("omnimeter-report.json").exists() && e3.join("traffic-days.csv").exists());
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
        assert!(day_apps.iter().any(|a| a.name == "diskonly.exe" && a.disk_total() == 12288));
        let hour_apps = apps_for_hour(&db, 0, 3600);
        assert!(hour_apps.iter().any(|a| a.name == "diskonly.exe" && a.disk_total() == 12288));
    }
}
