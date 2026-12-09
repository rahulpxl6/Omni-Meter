//! OmniMeter SQLite TSDB v2 (`telemetry.db`).
//!
//! Improvements over SpeedMeter's `history.db`:
//! * Stores multi-metric snapshots (wire RX/TX, WAN RX/TX, peak speeds, CPU avg/peak,
//!   RAM peak, GPU peak, thermal peaks, and Ping P50/P95).
//! * Uses B-tree range predicates (`day >= ?1 AND day <= ?2`) instead of `substr()` full scans.
//! * Uses prepared statement caching (`prepare_cached`) inside minute batches.
//! * Separates read-only opens (`open_readonly`) from schema initialization.

use chrono::{Local, NaiveDate, TimeZone, Timelike};
use rusqlite::OptionalExtension;
use rusqlite::{OpenFlags, params};
pub use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MinuteRecord {
    pub ts: i64,
    pub day: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub peak_rx: f64,
    pub peak_tx: f64,
    pub cpu_avg: f32,
    pub sample_count: u32,
    #[serde(default)]
    pub cpu_sample_count: u32,
    pub wan_samples: u32,
    pub ping_samples: Vec<f32>,
    pub cpu_peak: f32,
    pub ram_peak_bytes: u64,
    pub gpu_peak: f32,
    pub max_temp_c: f32,
    pub ping_avg_ms: f32,
    pub ping_p95_ms: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppDelta {
    pub key: String,
    pub name: String,
    pub file: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppMinute {
    pub hour: i64,
    pub day: String,
    pub rows: Vec<AppDelta>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PeriodRow {
    pub key: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub peak_rx: f64,
    pub peak_tx: f64,
    pub cpu_peak: f32,
    pub gpu_peak: f32,
    pub max_temp_c: f32,
}

impl PeriodRow {
    pub fn total(&self) -> u64 {
        self.rx + self.tx
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AppHistoryRow {
    pub key: String,
    pub name: String,
    pub file: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

impl AppHistoryRow {
    pub fn total(&self) -> u64 {
        self.rx + self.tx
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AlertEventRow {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub pid: u32,
    pub app: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusAppDelta {
    pub key: String,
    pub name: String,
    pub file: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusContextDelta {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_audio_secs: u64,
    pub switches: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusMinute {
    pub hour: i64,
    pub day: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
    pub apps: Vec<FocusAppDelta>,
    pub contexts: Vec<FocusContextDelta>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FocusDayTotals {
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FocusPeriodRow {
    pub key: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AppFocusRow {
    pub key: String,
    pub name: String,
    pub file: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
    pub net_rx: u64,
    pub net_tx: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ContextFocusRow {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_audio_secs: u64,
    pub foreground_secs: u64,
    pub switches: u32,
}

pub enum WriteMsg {
    Bucket(MinuteRecord, AppMinute),
    Focus(FocusMinute),
    Alert(AlertEventRow),
    Prune {
        keep_days: u32,
        context_days: Option<u32>,
    },
    ClearHistory {
        titles_only: bool,
        ack: mpsc::Sender<Result<(), String>>,
    },
    Flush(mpsc::Sender<()>),
}

pub fn open_writer(path: &Path) -> rusqlite::Result<Connection> {
    let mut c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    c.execute_batch(
        "PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS minute(
            ts INTEGER PRIMARY KEY,
            rx INTEGER NOT NULL DEFAULT 0,
            tx INTEGER NOT NULL DEFAULT 0,
            wan_rx INTEGER NOT NULL DEFAULT 0,
            wan_tx INTEGER NOT NULL DEFAULT 0,
            peak_rx REAL NOT NULL DEFAULT 0,
            peak_tx REAL NOT NULL DEFAULT 0,
            cpu_avg REAL NOT NULL DEFAULT 0,
            cpu_peak REAL NOT NULL DEFAULT 0,
            ram_peak_bytes INTEGER NOT NULL DEFAULT 0,
            gpu_peak REAL NOT NULL DEFAULT 0,
            max_temp_c REAL NOT NULL DEFAULT 0,
            ping_avg_ms REAL NOT NULL DEFAULT 0,
            ping_p95_ms REAL NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS day(
            day TEXT PRIMARY KEY,
            rx INTEGER NOT NULL DEFAULT 0,
            tx INTEGER NOT NULL DEFAULT 0,
            wan_rx INTEGER NOT NULL DEFAULT 0,
            wan_tx INTEGER NOT NULL DEFAULT 0,
            peak_rx REAL NOT NULL DEFAULT 0,
            peak_tx REAL NOT NULL DEFAULT 0,
            cpu_peak REAL NOT NULL DEFAULT 0,
            gpu_peak REAL NOT NULL DEFAULT 0,
            max_temp_c REAL NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS app(
            id INTEGER PRIMARY KEY,
            key TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            file TEXT NOT NULL DEFAULT '');
         CREATE INDEX IF NOT EXISTS idx_app_name_file ON app(name, file);
         CREATE TABLE IF NOT EXISTS app_day(
            day TEXT NOT NULL,
            app INTEGER NOT NULL,
            rx INTEGER NOT NULL DEFAULT 0,
            tx INTEGER NOT NULL DEFAULT 0,
            wan_rx INTEGER NOT NULL DEFAULT 0,
            wan_tx INTEGER NOT NULL DEFAULT 0,
            disk_read INTEGER NOT NULL DEFAULT 0,
            disk_write INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, app)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS app_hour(
            ts INTEGER NOT NULL,
            app INTEGER NOT NULL,
            rx INTEGER NOT NULL DEFAULT 0,
            tx INTEGER NOT NULL DEFAULT 0,
            wan_rx INTEGER NOT NULL DEFAULT 0,
            wan_tx INTEGER NOT NULL DEFAULT 0,
            disk_read INTEGER NOT NULL DEFAULT 0,
            disk_write INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(ts, app)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS minute_samples(
            ts INTEGER PRIMARY KEY, day TEXT NOT NULL, samples INTEGER NOT NULL,
            cpu_samples INTEGER NOT NULL DEFAULT 0,
            wan_samples INTEGER NOT NULL, cpu_sum REAL NOT NULL, replies BLOB NOT NULL);
         CREATE TRIGGER IF NOT EXISTS minute_samples_delete AFTER DELETE ON minute
            BEGIN DELETE FROM minute_samples WHERE ts=old.ts; END;
         CREATE TABLE IF NOT EXISTS committed_bucket(id TEXT PRIMARY KEY, ts INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS alert_events(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            kind TEXT NOT NULL,
            severity TEXT NOT NULL,
            title TEXT NOT NULL,
            detail TEXT NOT NULL DEFAULT '',
            pid INTEGER NOT NULL DEFAULT 0,
            app TEXT NOT NULL DEFAULT '');
         CREATE INDEX IF NOT EXISTS idx_alert_events_ts ON alert_events(ts DESC);
         CREATE TABLE IF NOT EXISTS focus_completion(ts INTEGER PRIMARY KEY);
         CREATE TRIGGER IF NOT EXISTS record_focus_completion
         AFTER INSERT ON alert_events WHEN NEW.kind = 'focus_done'
         BEGIN INSERT OR IGNORE INTO focus_completion(ts) VALUES (NEW.ts); END;
         CREATE TABLE IF NOT EXISTS focus_day(
            day TEXT PRIMARY KEY,
            active_secs INTEGER NOT NULL DEFAULT 0,
            idle_secs INTEGER NOT NULL DEFAULT 0,
            battery_secs INTEGER NOT NULL DEFAULT 0,
            late_secs INTEGER NOT NULL DEFAULT 0,
            switches INTEGER NOT NULL DEFAULT 0,
            longest_streak_secs INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS focus_hour(
            ts INTEGER PRIMARY KEY,
            day TEXT NOT NULL,
            active_secs INTEGER NOT NULL DEFAULT 0,
            battery_secs INTEGER NOT NULL DEFAULT 0,
            switches INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS idx_focus_hour_day ON focus_hour(day);
         CREATE TABLE IF NOT EXISTS app_focus_day(
            day TEXT NOT NULL,
            app INTEGER NOT NULL,
            active_secs INTEGER NOT NULL DEFAULT 0,
            battery_secs INTEGER NOT NULL DEFAULT 0,
            late_secs INTEGER NOT NULL DEFAULT 0,
            switches INTEGER NOT NULL DEFAULT 0,
            longest_streak_secs INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, app)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS app_focus_hour(
            ts INTEGER NOT NULL,
            app INTEGER NOT NULL,
            active_secs INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(ts, app)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS context_focus_day(
            day TEXT NOT NULL,
            app INTEGER NOT NULL,
            context TEXT NOT NULL,
            active_secs INTEGER NOT NULL DEFAULT 0,
            switches INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, app, context)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS context_focus_hour(
            ts INTEGER NOT NULL,
            app INTEGER NOT NULL,
            context TEXT NOT NULL,
            active_secs INTEGER NOT NULL DEFAULT 0,
            switches INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(ts, app, context)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS meta(
            k TEXT PRIMARY KEY,
            v TEXT NOT NULL);",
    )?;
    c.execute(
        "INSERT OR IGNORE INTO focus_completion(ts) SELECT ts FROM alert_events WHERE kind='focus_done'",
        [],
    )?;
    if !table_has_column(&c, "minute_samples", "cpu_samples") {
        c.execute_batch(
            "ALTER TABLE minute_samples ADD COLUMN cpu_samples INTEGER NOT NULL DEFAULT 0;
            UPDATE minute_samples SET cpu_samples=samples;",
        )?;
    }
    for (tbl, col) in [
        ("focus_day", "visible_secs"),
        ("focus_day", "bg_work_secs"),
        ("focus_hour", "visible_secs"),
        ("focus_hour", "bg_work_secs"),
        ("app_focus_day", "visible_secs"),
        ("app_focus_day", "bg_work_secs"),
        ("app_focus_day", "minimized_secs"),
        ("app_focus_hour", "visible_secs"),
        ("app_focus_hour", "bg_work_secs"),
        ("app_focus_hour", "minimized_secs"),
        ("context_focus_day", "visible_secs"),
        ("context_focus_day", "bg_audio_secs"),
        ("context_focus_day", "foreground_secs"),
        ("context_focus_hour", "visible_secs"),
        ("context_focus_hour", "bg_audio_secs"),
        ("context_focus_hour", "foreground_secs"),
    ] {
        if !table_has_column(&c, tbl, col) {
            c.execute(&format!("ALTER TABLE {tbl} ADD COLUMN {col} INTEGER NOT NULL DEFAULT 0"), [])?;
        }
    }
    let has_device_rows: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM app WHERE key LIKE '\\device\\%' OR key LIKE '\\??\\%' LIMIT 1)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    let already_deduped: bool = c
        .query_row("SELECT v = '1' FROM meta WHERE k = 'app_dedup_v1'", [], |r| r.get(0))
        .unwrap_or(false);
    if has_device_rows || !already_deduped {
        merge_duplicate_apps_with(&mut c, omnimeter_core::sys::canonical_app_key)?;
        let _ = c.execute(
            "INSERT OR REPLACE INTO meta(k, v) VALUES('app_dedup_v1', '1')",
            [],
        );
    }
    Ok(c)
}

fn is_raw_exe_name(name: &str) -> bool {
    name.is_empty()
        || name.starts_with('\\')
        || name.to_ascii_lowercase().ends_with(".exe")
}

fn merge_app_ids(tx: &Connection, src_id: i64, dst_id: i64) -> rusqlite::Result<()> {
    if src_id == dst_id {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO app_hour(ts,app,rx,tx,wan_rx,wan_tx,disk_read,disk_write)
         SELECT ts,?1,rx,tx,wan_rx,wan_tx,disk_read,disk_write FROM app_hour WHERE app=?2
         ON CONFLICT(ts,app) DO UPDATE SET
           rx=rx+excluded.rx, tx=tx+excluded.tx,
           wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
           disk_read=disk_read+excluded.disk_read, disk_write=disk_write+excluded.disk_write",
        params![dst_id, src_id],
    )?;
    tx.execute(
        "INSERT INTO app_day(day,app,rx,tx,wan_rx,wan_tx,disk_read,disk_write)
         SELECT day,?1,rx,tx,wan_rx,wan_tx,disk_read,disk_write FROM app_day WHERE app=?2
         ON CONFLICT(day,app) DO UPDATE SET
           rx=rx+excluded.rx, tx=tx+excluded.tx,
           wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
           disk_read=disk_read+excluded.disk_read, disk_write=disk_write+excluded.disk_write",
        params![dst_id, src_id],
    )?;
    if let Ok(((src_name, src_file), (dst_name, dst_file))) = tx
        .query_row("SELECT name, file FROM app WHERE id=?1", [src_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .and_then(|s| {
            tx.query_row("SELECT name, file FROM app WHERE id=?1", [dst_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map(|d| (s, d))
        })
    {
        let better_name = if is_raw_exe_name(&dst_name) && !is_raw_exe_name(&src_name) {
            &src_name
        } else {
            &dst_name
        };
        let better_file = if (dst_file.is_empty() || dst_file.starts_with('\\')) && !src_file.starts_with('\\') && !src_file.is_empty() {
            &src_file
        } else {
            &dst_file
        };
        if better_name != &dst_name || better_file != &dst_file {
            let _ = tx.execute(
                "UPDATE app SET name=?1, file=?2 WHERE id=?3",
                params![better_name, better_file, dst_id],
            );
        }
    }
    tx.execute("DELETE FROM app_hour WHERE app=?1", [src_id])?;
    tx.execute("DELETE FROM app_day WHERE app=?1", [src_id])?;
    tx.execute(
        "INSERT INTO app_focus_hour(ts,app,active_secs,visible_secs,bg_work_secs,minimized_secs)
         SELECT ts,?1,active_secs,visible_secs,bg_work_secs,minimized_secs FROM app_focus_hour WHERE app=?2
         ON CONFLICT(ts,app) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           minimized_secs=minimized_secs+excluded.minimized_secs",
        params![dst_id, src_id],
    )?;
    tx.execute(
        "INSERT INTO app_focus_day(day,app,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,switches,longest_streak_secs)
         SELECT day,?1,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,switches,longest_streak_secs FROM app_focus_day WHERE app=?2
         ON CONFLICT(day,app) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           minimized_secs=minimized_secs+excluded.minimized_secs,
           battery_secs=battery_secs+excluded.battery_secs,
           late_secs=late_secs+excluded.late_secs,
           switches=switches+excluded.switches,
           longest_streak_secs=max(longest_streak_secs,excluded.longest_streak_secs)",
        params![dst_id, src_id],
    )?;
    tx.execute(
        "INSERT INTO context_focus_day(day,app,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs)
         SELECT day,?1,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs FROM context_focus_day WHERE app=?2
         ON CONFLICT(day,app,context) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           switches=switches+excluded.switches,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_audio_secs=bg_audio_secs+excluded.bg_audio_secs,
               foreground_secs=foreground_secs+excluded.foreground_secs",
        params![dst_id, src_id],
    )?;
    tx.execute(
        "INSERT INTO context_focus_hour(ts,app,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs)
         SELECT ts,?1,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs FROM context_focus_hour WHERE app=?2
         ON CONFLICT(ts,app,context) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           switches=switches+excluded.switches,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_audio_secs=bg_audio_secs+excluded.bg_audio_secs,
               foreground_secs=foreground_secs+excluded.foreground_secs",
        params![dst_id, src_id],
    )?;
    tx.execute("DELETE FROM app_focus_hour WHERE app=?1", [src_id])?;
    tx.execute("DELETE FROM app_focus_day WHERE app=?1", [src_id])?;
    tx.execute("DELETE FROM context_focus_day WHERE app=?1", [src_id])?;
    tx.execute("DELETE FROM context_focus_hour WHERE app=?1", [src_id])?;
    tx.execute("DELETE FROM app WHERE id=?1", [src_id])?;
    Ok(())
}

/// Merges NT `\Device\HarddiskVolume...` / `\??\...` duplicate rows and unambiguous
/// bare `foo.exe` fallback rows into their canonical Win32 path entries.
pub fn merge_duplicate_apps_with(
    c: &mut Connection,
    translate: impl Fn(&str) -> String,
) -> rusqlite::Result<usize> {
    let tx = c.transaction()?;
    let mut merged = 0usize;

    let rows: Vec<(i64, String, String, String)> = {
        let mut st = tx.prepare("SELECT id, key, name, file FROM app ORDER BY id ASC")?;
        let out = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .filter_map(Result::ok)
            .collect();
        out
    };

    for (id, key, name, file) in &rows {
        let low = key.to_ascii_lowercase();
        if !low.starts_with(r"\device\") && !low.starts_with(r"\??\") {
            continue;
        }
        let canon = translate(&low);
        if canon.is_empty() || canon == low {
            continue;
        }
        if let Ok(dst_id) = tx.query_row("SELECT id FROM app WHERE key=?1", [&canon], |r| r.get::<_, i64>(0)) {
            merge_app_ids(&tx, *id, dst_id)?;
            merged += 1;
        } else {
            let new_file = if file.starts_with('\\') || file.is_empty() {
                canon.clone()
            } else {
                file.clone()
            };
            let new_name = if name.starts_with('\\') || name.contains('\\') {
                Path::new(&new_file)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(name)
                    .to_string()
            } else {
                name.clone()
            };
            tx.execute(
                "UPDATE app SET key=?1, name=?2, file=?3 WHERE id=?4",
                params![canon, new_name, new_file, id],
            )?;
            merged += 1;
        }
    }

    // Second pass: merge bare `foo.exe` fallback keys when there is a single unambiguous canonical path ending in `\foo.exe`.
    let current_rows: Vec<(i64, String)> = {
        let mut st = tx.prepare("SELECT id, key FROM app ORDER BY id ASC")?;
        let out = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(Result::ok)
            .collect();
        out
    };
    let mut by_exe: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
    for (id, key) in &current_rows {
        if key.contains('\\') && key.to_ascii_lowercase().ends_with(".exe") {
            if let Some(fname) = key.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()) {
                by_exe.entry(fname.to_ascii_lowercase()).or_default().push(*id);
            }
        }
    }
    for (id, key) in &current_rows {
        if !key.contains('\\') && !key.contains('/') && !key.contains(':') && key.to_ascii_lowercase().ends_with(".exe") {
            if let Some(targets) = by_exe.get(&key.to_ascii_lowercase()) {
                if targets.len() == 1 {
                    merge_app_ids(&tx, *id, targets[0])?;
                    merged += 1;
                }
            }
        }
    }

    tx.commit()?;
    Ok(merged)
}

/// Opens an existing database without executing DDL or switching journal modes.
pub fn open_readonly(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_secs(3))?;
    Ok(c)
}

pub fn write_minute(c: &mut Connection, r: &MinuteRecord) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    write_minute_rows(&tx, r)?;
    tx.commit()
}

fn write_minute_rows(tx: &Connection, r: &MinuteRecord) -> rusqlite::Result<()> {
    {
        let mut st_m = tx.prepare_cached(
            "INSERT INTO minute(ts,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
             ON CONFLICT(ts) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               peak_rx=max(peak_rx,excluded.peak_rx), peak_tx=max(peak_tx,excluded.peak_tx),
               cpu_avg=excluded.cpu_avg, cpu_peak=max(cpu_peak,excluded.cpu_peak),
               ram_peak_bytes=max(ram_peak_bytes,excluded.ram_peak_bytes),
               gpu_peak=max(gpu_peak,excluded.gpu_peak), max_temp_c=max(max_temp_c,excluded.max_temp_c),
               ping_avg_ms=excluded.ping_avg_ms, ping_p95_ms=max(ping_p95_ms,excluded.ping_p95_ms)",
        )?;
        st_m.execute(params![
            r.ts,
            r.rx as i64,
            r.tx as i64,
            r.wan_rx as i64,
            r.wan_tx as i64,
            r.peak_rx,
            r.peak_tx,
            r.cpu_avg,
            r.cpu_peak,
            r.ram_peak_bytes as i64,
            r.gpu_peak,
            r.max_temp_c,
            r.ping_avg_ms,
            r.ping_p95_ms,
        ])?;

        if r.sample_count > 0 {
            // A restart may split one minute across two commits. Keep enough information to
            // recompute its weighted mean and percentile when the second part arrives.
            let mut replies: Vec<u8> = tx
                .query_row(
                    "SELECT replies FROM minute_samples WHERE ts=?1",
                    [r.ts],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or_default();
            for &value in &r.ping_samples {
                if value.is_finite() {
                    replies.extend_from_slice(&value.to_le_bytes());
                }
            }
            tx.execute(
                "INSERT INTO minute_samples(ts,day,samples,wan_samples,cpu_sum,replies,cpu_samples)
                VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(ts) DO UPDATE SET
                samples=samples+excluded.samples, cpu_samples=cpu_samples+excluded.cpu_samples, wan_samples=wan_samples+excluded.wan_samples,
                cpu_sum=cpu_sum+excluded.cpu_sum,replies=excluded.replies",
                params![
                    r.ts,
                    r.day,
                    r.sample_count,
                    r.wan_samples,
                    r.cpu_avg as f64 * r.cpu_sample_count as f64,
                    replies,
                    r.cpu_sample_count
                ],
            )?;
            let mut values: Vec<f32> = replies
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            values.sort_by(f32::total_cmp);
            let (mean, p95) = if values.is_empty() {
                (0.0, 0.0)
            } else {
                (
                    values.iter().sum::<f32>() / values.len() as f32,
                    values[(values.len() * 95).div_ceil(100) - 1],
                )
            };
            tx.execute("UPDATE minute SET cpu_avg=(SELECT CASE WHEN cpu_samples>0 THEN cpu_sum/cpu_samples ELSE 0 END FROM minute_samples WHERE ts=?1),
                ping_avg_ms=?2,ping_p95_ms=?3 WHERE ts=?1", params![r.ts,mean,p95])?;
        }

        let mut st_d = tx.prepare_cached(
            "INSERT INTO day(day,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_peak,gpu_peak,max_temp_c)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(day) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               peak_rx=max(peak_rx,excluded.peak_rx), peak_tx=max(peak_tx,excluded.peak_tx),
               cpu_peak=max(cpu_peak,excluded.cpu_peak), gpu_peak=max(gpu_peak,excluded.gpu_peak),
               max_temp_c=max(max_temp_c,excluded.max_temp_c)",
        )?;
        st_d.execute(params![
            r.day,
            r.rx as i64,
            r.tx as i64,
            r.wan_rx as i64,
            r.wan_tx as i64,
            r.peak_rx,
            r.peak_tx,
            r.cpu_peak,
            r.gpu_peak,
            r.max_temp_c,
        ])?;
    }
    Ok(())
}

fn resolve_app_id(
    st_find: &mut rusqlite::CachedStatement<'_>,
    st_ins: &mut rusqlite::CachedStatement<'_>,
    raw_key: &str,
    name: &str,
    raw_file: &str,
) -> rusqlite::Result<i64> {
    let key = if raw_key.starts_with('\\') {
        omnimeter_core::sys::canonical_app_key(raw_key)
    } else {
        raw_key.to_string()
    };
    let file = if raw_file.starts_with('\\') {
        omnimeter_core::sys::dos_device_path(raw_file).unwrap_or_else(|| raw_file.to_string())
    } else {
        raw_file.to_string()
    };
    match st_find.query_row(params![key], |row| row.get(0)) {
        Ok(id) => Ok(id),
        Err(_) => {
            st_ins.execute(params![key, name, file])?;
            st_find.query_row(params![key], |row| row.get(0))
        }
    }
}

pub fn write_apps(c: &mut Connection, m: &AppMinute) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    write_app_rows(&tx, m)?;
    tx.commit()
}

fn write_app_rows(tx: &Connection, m: &AppMinute) -> rusqlite::Result<()> {
    {
        let mut st_find = tx.prepare_cached("SELECT id FROM app WHERE key=?1")?;
        let mut st_ins =
            tx.prepare_cached("INSERT OR IGNORE INTO app(key,name,file) VALUES(?1,?2,?3)")?;
        let mut st_hour = tx.prepare_cached(
            "INSERT INTO app_hour(ts,app,rx,tx,wan_rx,wan_tx,disk_read,disk_write)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(ts,app) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               disk_read=disk_read+excluded.disk_read, disk_write=disk_write+excluded.disk_write",
        )?;
        let mut st_day = tx.prepare_cached(
            "INSERT INTO app_day(day,app,rx,tx,wan_rx,wan_tx,disk_read,disk_write)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(day,app) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               disk_read=disk_read+excluded.disk_read, disk_write=disk_write+excluded.disk_write",
        )?;

        for r in m
            .rows
            .iter()
            .filter(|r| r.rx + r.tx + r.disk_read + r.disk_write > 0)
        {
            let id = resolve_app_id(&mut st_find, &mut st_ins, &r.key, &r.name, &r.file)?;
            st_hour.execute(params![
                m.hour,
                id,
                r.rx as i64,
                r.tx as i64,
                r.wan_rx as i64,
                r.wan_tx as i64,
                r.disk_read as i64,
                r.disk_write as i64
            ])?;
            st_day.execute(params![
                m.day,
                id,
                r.rx as i64,
                r.tx as i64,
                r.wan_rx as i64,
                r.wan_tx as i64,
                r.disk_read as i64,
                r.disk_write as i64
            ])?;
        }
    }
    Ok(())
}

pub fn write_focus(c: &mut Connection, f: &FocusMinute) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    write_focus_rows(&tx, f)?;
    tx.commit()
}

fn write_focus_rows(tx: &Connection, f: &FocusMinute) -> rusqlite::Result<()> {
    if f.active_secs == 0 && f.idle_secs == 0 && f.switches == 0 && f.apps.is_empty() && f.contexts.is_empty() {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO focus_day(day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(day) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           idle_secs=idle_secs+excluded.idle_secs,
           battery_secs=battery_secs+excluded.battery_secs,
           late_secs=late_secs+excluded.late_secs,
           switches=switches+excluded.switches,
           longest_streak_secs=max(longest_streak_secs,excluded.longest_streak_secs)",
        params![
            f.day,
            f.active_secs as i64,
            f.visible_secs as i64,
            f.bg_work_secs as i64,
            f.idle_secs as i64,
            f.battery_secs as i64,
            f.late_secs as i64,
            f.switches as i64,
            f.longest_streak_secs as i64,
        ],
    )?;
    if f.active_secs > 0 || f.visible_secs > 0 || f.bg_work_secs > 0 || f.switches > 0 {
        tx.execute(
            "INSERT INTO focus_hour(ts,day,active_secs,visible_secs,bg_work_secs,battery_secs,switches)
             VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(ts) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_work_secs=bg_work_secs+excluded.bg_work_secs,
               battery_secs=battery_secs+excluded.battery_secs,
               switches=switches+excluded.switches",
            params![
                f.hour,
                f.day,
                f.active_secs as i64,
                f.visible_secs as i64,
                f.bg_work_secs as i64,
                f.battery_secs as i64,
                f.switches as i64,
            ],
        )?;
    }
    {
        let mut st_find = tx.prepare_cached("SELECT id FROM app WHERE key=?1")?;
        let mut st_ins =
            tx.prepare_cached("INSERT OR IGNORE INTO app(key,name,file) VALUES(?1,?2,?3)")?;
        let mut st_afh = tx.prepare_cached(
            "INSERT INTO app_focus_hour(ts,app,active_secs,visible_secs,bg_work_secs,minimized_secs) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(ts,app) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_work_secs=bg_work_secs+excluded.bg_work_secs,
               minimized_secs=minimized_secs+excluded.minimized_secs",
        )?;
        let mut st_afd = tx.prepare_cached(
            "INSERT INTO app_focus_day(day,app,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,switches,longest_streak_secs)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(day,app) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_work_secs=bg_work_secs+excluded.bg_work_secs,
               minimized_secs=minimized_secs+excluded.minimized_secs,
               battery_secs=battery_secs+excluded.battery_secs,
               late_secs=late_secs+excluded.late_secs,
               switches=switches+excluded.switches,
               longest_streak_secs=max(longest_streak_secs,excluded.longest_streak_secs)",
        )?;
        let mut st_cfd = tx.prepare_cached(
            "INSERT INTO context_focus_day(day,app,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?4)
             ON CONFLICT(day,app,context) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               switches=switches+excluded.switches,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_audio_secs=bg_audio_secs+excluded.bg_audio_secs,
               foreground_secs=foreground_secs+excluded.foreground_secs",
        )?;
        let mut st_cfh = tx.prepare_cached(
            "INSERT INTO context_focus_hour(ts,app,context,active_secs,switches,visible_secs,bg_audio_secs,foreground_secs)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?4)
             ON CONFLICT(ts,app,context) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               switches=switches+excluded.switches,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_audio_secs=bg_audio_secs+excluded.bg_audio_secs,
               foreground_secs=foreground_secs+excluded.foreground_secs",
        )?;
        for a in f.apps.iter().filter(|a| {
            a.active_secs > 0
                || a.visible_secs > 0
                || a.bg_work_secs > 0
                || a.minimized_secs > 0
                || a.switches > 0
        }) {
            let id = resolve_app_id(&mut st_find, &mut st_ins, &a.key, &a.name, &a.file)?;
            if a.active_secs > 0 || a.visible_secs > 0 || a.bg_work_secs > 0 || a.minimized_secs > 0
            {
                st_afh.execute(params![
                    f.hour,
                    id,
                    a.active_secs as i64,
                    a.visible_secs as i64,
                    a.bg_work_secs as i64,
                    a.minimized_secs as i64,
                ])?;
            }
            st_afd.execute(params![
                f.day,
                id,
                a.active_secs as i64,
                a.visible_secs as i64,
                a.bg_work_secs as i64,
                a.minimized_secs as i64,
                a.battery_secs as i64,
                a.late_secs as i64,
                a.switches as i64,
                a.longest_streak_secs as i64,
            ])?;
        }
        for c in f.contexts.iter().filter(|c| {
            !c.context.is_empty()
                && (c.active_secs > 0
                    || c.visible_secs > 0
                    || c.bg_audio_secs > 0
                    || c.switches > 0)
        }) {
            let id = resolve_app_id(
                &mut st_find,
                &mut st_ins,
                &c.app_key,
                &c.app_name,
                &c.app_file,
            )?;
            st_cfd.execute(params![
                f.day,
                id,
                &c.context,
                c.active_secs as i64,
                c.switches as i64,
                c.visible_secs as i64,
                c.bg_audio_secs as i64,
            ])?;
            st_cfh.execute(params![
                f.hour,
                id,
                &c.context,
                c.active_secs as i64,
                c.switches as i64,
                c.visible_secs as i64,
                c.bg_audio_secs as i64,
            ])?;
        }
    }
    Ok(())
}

#[cfg(test)]
fn write_bucket(
    conn: &mut Connection,
    minute: &MinuteRecord,
    apps: &AppMinute,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    write_minute_rows(&tx, minute)?;
    write_app_rows(&tx, apps)?;
    tx.commit()
}

pub fn prune(c: &Connection, keep_days: u32, context_days: Option<u32>) -> rusqlite::Result<usize> {
    let cutoff = Local::now().timestamp() - keep_days as i64 * 86_400;
    let day_keep = keep_days.max(365).saturating_mul(3);
    let cutoff_day = day_key(
        Local::now().date_naive() - chrono::Duration::days(day_keep as i64),
    );
    let mut removed = c.execute(
        "DELETE FROM committed_bucket WHERE ts < ?1",
        params![cutoff],
    )?;
    removed += c.execute("DELETE FROM app_hour WHERE ts < ?1", params![cutoff])?;
    removed += c.execute("DELETE FROM alert_events WHERE ts < ?1", params![cutoff])?;
    removed += c.execute("DELETE FROM minute WHERE ts < ?1", params![cutoff])?;
    removed += c.execute("DELETE FROM day WHERE day < ?1", params![cutoff_day])?;
    removed += c.execute("DELETE FROM app_day WHERE day < ?1", params![cutoff_day])?;
    removed += c.execute("DELETE FROM focus_hour WHERE ts < ?1", params![cutoff])?;
    removed += c.execute("DELETE FROM app_focus_hour WHERE ts < ?1", params![cutoff])?;
    removed += c.execute("DELETE FROM focus_day WHERE day < ?1", params![cutoff_day])?;
    removed += c.execute(
        "DELETE FROM focus_completion WHERE date(ts,'unixepoch','localtime') < ?1",
        params![cutoff_day],
    )?;
    removed += c.execute(
        "DELETE FROM app_focus_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    if let Some(context_days) = context_days {
        removed += prune_context_history(c, context_days)?;
    } else {
        // Existing profiles keep the retention policy they already had until a separate
        // title-history duration is selected.
        removed += c.execute(
            "DELETE FROM context_focus_day WHERE day < ?1",
            params![cutoff_day],
        )?;
        removed += c.execute(
            "DELETE FROM context_focus_hour WHERE ts < ?1",
            params![cutoff],
        )?;
    }
    let _ = c.execute(
        "DELETE FROM app WHERE id NOT IN (
            SELECT DISTINCT app FROM app_day
            UNION
            SELECT DISTINCT app FROM app_hour
            UNION
            SELECT DISTINCT app FROM app_focus_day
            UNION
            SELECT DISTINCT app FROM app_focus_hour
            UNION
            SELECT DISTINCT app FROM context_focus_day
            UNION
            SELECT DISTINCT app FROM context_focus_hour
        )",
        [],
    );
    Ok(removed)
}

pub fn prune_context_history(c: &Connection, keep_days: u32) -> rusqlite::Result<usize> {
    let first_day =
        Local::now().date_naive() - chrono::Duration::days(i64::from(keep_days.saturating_sub(1)));
    let cutoff = day_key(first_day);
    let tx = c.unchecked_transaction()?;
    let daily = tx.execute("DELETE FROM context_focus_day WHERE day < ?1", [&cutoff])?;
    let hourly = tx.execute(
        "DELETE FROM context_focus_hour WHERE date(ts,'unixepoch','localtime') < ?1",
        [&cutoff],
    )?;
    tx.commit()?;
    Ok(daily + hourly)
}

pub fn clear_context_history(c: &Connection) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute_batch("DELETE FROM context_focus_hour; DELETE FROM context_focus_day;")?;
    tx.commit()
}

pub fn clear_history_offline(path: &Path, titles_only: bool) -> rusqlite::Result<()> {
    if !path.exists() && !path.with_extension("pending").exists() {
        return Ok(());
    }
    let mut db = open_writer(path)?;
    drain_buckets(&mut db, &path.with_extension("pending"))?;
    if titles_only {
        clear_context_history(&db)
    } else {
        clear_history(&db)
    }
}

/// Clears all recorded traffic and screen-time history while preserving schema metadata.
pub fn clear_history(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "BEGIN;
         DELETE FROM minute;
         DELETE FROM day;
         DELETE FROM app_hour;
         DELETE FROM app_day;
         DELETE FROM focus_hour;
         DELETE FROM focus_day;
         DELETE FROM focus_completion;
         DELETE FROM minute_samples;
         DELETE FROM app_focus_hour;
         DELETE FROM app_focus_day;
         DELETE FROM context_focus_day;
         DELETE FROM context_focus_hour;
         DELETE FROM app;
         DELETE FROM committed_bucket;
         DELETE FROM alert_events;
         COMMIT;",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreSource {
    OmniMeterBackup,
    SpeedMeterLegacy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreSummary {
    pub source: RestoreSource,
    pub days_imported: usize,
    pub apps_imported: usize,
}

fn table_has_column(c: &Connection, table: &str, column: &str) -> bool {
    let sql = format!("PRAGMA table_info({table})");
    let Ok(mut st) = c.prepare(&sql) else {
        return false;
    };
    st.query_map([], |r| r.get::<_, String>(1))
        .map(|rows| rows.flatten().any(|col| col == column))
        .unwrap_or(false)
}

fn io_error(err: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(err.into())
}

pub fn backup_to_path(src_db: &Path, dst_path: &Path) -> rusqlite::Result<()> {
    let src = open_readonly(src_db)?;
    if dst_path.exists() && same_file::is_same_file(src_db, dst_path).map_err(io_error)? {
        return Err(io_error(
            "Choose a backup file separate from the active database",
        ));
    }
    let parent = dst_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(io_error)?;
    let temp = tempfile::Builder::new()
        .prefix(".omnimeter-backup-")
        .tempfile_in(parent)
        .map_err(io_error)?;
    let staged = temp.into_temp_path();
    src.execute("VACUUM INTO ?1", [staged.to_string_lossy().as_ref()])?;
    {
        let check = open_readonly(&staged)?;
        verify_integrity(&check)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(&staged)
        .and_then(|f| f.sync_all())
        .map_err(io_error)?;
    staged.persist(dst_path).map_err(io_error)?;
    Ok(())
}

fn verify_integrity(db: &Connection) -> rusqlite::Result<()> {
    let result: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if result != "ok" {
        return Err(io_error(format!("Database validation failed: {result}")));
    }
    Ok(())
}

/// A merge imports whole missing local days. Existing days win as a unit, including
/// days whose detailed rows have expired but whose rollup remains.
pub fn restore_from_path(
    dst: &mut Connection,
    src_path: &Path,
    replace_existing: bool,
) -> rusqlite::Result<RestoreSummary> {
    restore_archive(dst, src_path, replace_existing, false)
}

fn restore_archive(
    dst: &mut Connection,
    src_path: &Path,
    replace_existing: bool,
    allow_legacy: bool,
) -> rusqlite::Result<RestoreSummary> {
    if let Some(path) = dst.path().filter(|p| !p.is_empty()) {
        if same_file::is_same_file(path, src_path).map_err(io_error)? {
            return Err(io_error("Choose a different database to restore"));
        }
    }
    let mut source_db = open_readonly(src_path)?;
    let src = source_db.transaction()?;
    verify_integrity(&src)?;
    let v2 = table_has_column(&src, "day", "wan_rx");
    if !v2 && !allow_legacy {
        return Err(io_error("Choose a backup created by OmniMeter"));
    }
    let kind = if v2 {
        RestoreSource::OmniMeterBackup
    } else {
        RestoreSource::SpeedMeterLegacy
    };
    let tx = dst.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if replace_existing {
        tx.execute_batch(
            "DELETE FROM minute; DELETE FROM minute_samples; DELETE FROM day; DELETE FROM app_hour; DELETE FROM app_day;
             DELETE FROM alert_events; DELETE FROM focus_completion; DELETE FROM focus_hour; DELETE FROM focus_day; DELETE FROM app_focus_hour;
             DELETE FROM app_focus_day; DELETE FROM context_focus_day; DELETE FROM context_focus_hour; DELETE FROM app;",
        )?;
    }
    let occupied: std::collections::HashSet<String> = tx.prepare(
        "SELECT day FROM day UNION SELECT day FROM app_day UNION SELECT COALESCE(q.day,date(m.ts,'unixepoch','localtime')) FROM minute m LEFT JOIN minute_samples q USING(ts) UNION SELECT day FROM minute_samples UNION SELECT day FROM focus_day UNION
         SELECT date(ts,'unixepoch','localtime') FROM alert_events UNION
         SELECT date(ts,'unixepoch','localtime') FROM focus_completion"
    )?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut id_map = std::collections::HashMap::new();
    let mut apps_imported = 0;
    let has_apps: bool = src.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app')",
        [],
        |r| r.get(0),
    )?;
    if v2 || has_apps {
        let mut stmt = src.prepare("SELECT id,key,name,file FROM app")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(1)?;
            apps_imported += tx.execute(
                "INSERT INTO app(key,name,file) VALUES(?1,?2,?3) ON CONFLICT(key) DO NOTHING",
                params![key, row.get::<_, String>(2)?, row.get::<_, String>(3)?],
            )?;
            let new_id: i64 =
                tx.query_row("SELECT id FROM app WHERE key=?1", [key], |r| r.get(0))?;
            id_map.insert(row.get::<_, i64>(0)?, new_id);
        }
    }
    let mut imported_days = std::collections::HashSet::new();
    let extended = table_has_column(&src, "minute_samples", "replies");
    for (table, basic, extra) in [
        (
            "minute_samples",
            "ts,day,samples,wan_samples,cpu_sum,replies,cpu_samples",
            "",
        ),
        (
            "day",
            "day,rx,tx,peak_rx,peak_tx",
            ",wan_rx,wan_tx,cpu_peak,gpu_peak,max_temp_c",
        ),
        (
            "minute",
            "ts,rx,tx,peak_rx,peak_tx",
            ",wan_rx,wan_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms",
        ),
        (
            "app_day",
            "day,app,rx,tx",
            ",wan_rx,wan_tx,disk_read,disk_write",
        ),
        (
            "app_hour",
            "ts,app,rx,tx",
            ",wan_rx,wan_tx,disk_read,disk_write",
        ),
        (
            "alert_events",
            "ts,kind,severity,title,detail,pid,app",
            "",
        ),
        (
            "focus_completion",
            "ts",
            "",
        ),
        (
            "focus_day",
            "day,active_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs",
            ",visible_secs,bg_work_secs",
        ),
        (
            "focus_hour",
            "ts,day,active_secs,battery_secs,switches",
            ",visible_secs,bg_work_secs",
        ),
        (
            "app_focus_day",
            "day,app,active_secs,battery_secs,late_secs,switches,longest_streak_secs",
            ",visible_secs,bg_work_secs,minimized_secs",
        ),
        (
            "app_focus_hour",
            "ts,app,active_secs",
            ",visible_secs,bg_work_secs,minimized_secs",
        ),
        (
            "context_focus_day",
            "day,app,context,active_secs,switches",
            ",visible_secs,bg_audio_secs,foreground_secs",
        ),
        (
            "context_focus_hour",
            "ts,app,context,active_secs,switches",
            ",visible_secs,bg_audio_secs,foreground_secs",
        ),
    ] {
        if table == "minute_samples" && !extended {
            continue;
        }
        let table_exists: bool = src
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                [table],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !table_exists {
            continue;
        }
        let app_table = table.starts_with("app_") || table.starts_with("context_focus_");
        if app_table && !has_apps && !v2 {
            continue;
        }
        let columns = if v2 && (table.contains("focus_")) {
            // Earlier OmniMeter backups predate some activity counters.
            let available = extra
                .split(',')
                .filter(|col| !col.is_empty() && table_has_column(&src, table, col))
                .collect::<Vec<_>>();
            if available.is_empty() {
                basic.to_owned()
            } else {
                format!("{basic},{}", available.join(","))
            }
        } else {
            format!("{basic}{}", if v2 { extra } else { "" })
        };
        let date = if table == "minute_samples" {
            "day"
        } else if extended && table == "minute" {
            "COALESCE((SELECT q.day FROM minute_samples q WHERE q.ts=minute.ts),date(ts,'unixepoch','localtime'))"
        } else if basic == "ts" || basic.starts_with("ts,") {
            "date(ts,'unixepoch','localtime')"
        } else {
            "day"
        };
        let projection = if table == "minute_samples"
            && !table_has_column(&src, "minute_samples", "cpu_samples")
        {
            columns.replace("cpu_samples", "samples AS cpu_samples")
        } else {
            columns.clone()
        };
        let mut read = src.prepare(&format!("SELECT {date},{projection} FROM {table}"))?;
        let count = read.column_count() - 1;
        let placeholders = vec!["?"; count].join(",");
        let verb = if table == "focus_completion" { "INSERT OR IGNORE" } else { "INSERT" };
        let mut write = tx.prepare(&format!(
            "{verb} INTO {table}({columns}) VALUES({placeholders})"
        ))?;
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            let day: String = row.get(0)?;
            if occupied.contains(&day) {
                continue;
            }
            let mut values = (1..=count)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if app_table {
                let id = row.get::<_, i64>(2)?;
                values[1] = (*id_map
                    .get(&id)
                    .ok_or_else(|| io_error("Backup contains an unknown app identity"))?)
                .into();
            }
            write.execute(rusqlite::params_from_iter(values))?;
            imported_days.insert(day);
        }
    }
    if !v2 {
        tx.execute(
            "INSERT OR REPLACE INTO meta(k,v) VALUES('migrated_speedmeter','imported')",
            [],
        )?;
    }
    tx.commit()?;
    Ok(RestoreSummary {
        source: kind,
        days_imported: imported_days.len(),
        apps_imported,
    })
}

/// Imports SpeedMeter v0.4 `history.db` tables into OmniMeter TSDB v2 while
/// cleanly remapping `app.id` foreign keys by unique `app.key`.
#[cfg(test)]
fn import_legacy_from_path(dst: &mut Connection, src_path: &Path) -> rusqlite::Result<bool> {
    if !src_path.exists() {
        return Ok(false);
    }
    restore_archive(dst, src_path, false, true).map(|_| true)
}

/// The writer retains failed records on disk. The bounded RAM queue is used only
/// while the filesystem itself cannot accept a journal record.
pub struct HistoryWriter {
    sender: mpsc::SyncSender<WriteMsg>,
    status: std::sync::Arc<std::sync::atomic::AtomicU32>,
}
impl HistoryWriter {
    pub fn send(&self, msg: WriteMsg) -> Result<(), Box<mpsc::SendError<WriteMsg>>> {
        self.sender.send(msg).map_err(Box::new)
    }
    pub fn try_send(&self, msg: WriteMsg) {
        let _ = self.sender.try_send(msg);
    }
    pub fn status(&self) -> u32 {
        self.status.load(std::sync::atomic::Ordering::Acquire)
    }
}

// The untagged traffic tuple remains compatible with journals made by older releases.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PendingBucket<'a> {
    Traffic(
        std::borrow::Cow<'a, MinuteRecord>,
        std::borrow::Cow<'a, AppMinute>,
    ),
    Focus(std::borrow::Cow<'a, FocusMinute>),
}

fn stage_bucket(directory: &Path, bucket: &PendingBucket<'_>) -> rusqlite::Result<()> {
    std::fs::create_dir_all(directory).map_err(io_error)?;
    let mut file = tempfile::Builder::new()
        .prefix("bucket-")
        .suffix(".tmp")
        .tempfile_in(directory)
        .map_err(io_error)?;
    serde_json::to_writer(&mut file, bucket).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    let final_path = file.path().with_extension("json");
    file.persist(final_path).map_err(io_error)?;
    Ok(())
}

fn drain_buckets(conn: &mut Connection, directory: &Path) -> rusqlite::Result<usize> {
    if !directory.exists() {
        return Ok(0);
    }
    let mut damaged = 0;
    for entry in std::fs::read_dir(directory).map_err(io_error)? {
        let path = entry.map_err(io_error)?.path();
        if path.extension().is_some_and(|e| e == "invalid") {
            damaged += 1;
            continue;
        }
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let id = path
            .file_name()
            .ok_or_else(|| io_error("Invalid journal identity"))?
            .to_string_lossy();
        let committed: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM committed_bucket WHERE id=?1)",
            [id.as_ref()],
            |r| r.get(0),
        )?;
        if committed {
            std::fs::remove_file(&path).map_err(io_error)?;
            continue;
        }
        let file = std::fs::File::open(&path).map_err(io_error)?;
        let bucket: PendingBucket = match serde_json::from_reader(file) {
            Ok(bucket) => bucket,
            Err(error) => {
                // Preserve the original bytes for recovery, and allow other records to commit.
                let quarantine = path.with_extension("invalid");
                if quarantine.exists() {
                    return Err(io_error("Recovery file already exists"));
                }
                std::fs::rename(&path, &quarantine).map_err(io_error)?;
                omnimeter_core::sys::log(&format!(
                    "History record needs recovery {}: {error}",
                    quarantine.display()
                ));
                damaged += 1;
                continue;
            }
        };
        let ts = match &bucket {
            PendingBucket::Traffic(minute, _) => minute.ts,
            PendingBucket::Focus(focus) => focus.hour,
        };
        let tx = conn.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO committed_bucket(id,ts) VALUES(?1,?2)",
            params![id, ts],
        )?;
        if inserted != 0 {
            match bucket {
                PendingBucket::Traffic(minute, apps) => {
                    write_minute_rows(&tx, &minute)?;
                    write_app_rows(&tx, &apps)?;
                }
                PendingBucket::Focus(focus) => write_focus_rows(&tx, &focus)?,
            }
        }
        tx.commit()?;
        // A crash before deletion is safe. The receipt prevents a second increment.
        std::fs::remove_file(path).map_err(io_error)?;
    }
    Ok(damaged)
}

pub fn spawn_writer(path: PathBuf) -> HistoryWriter {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (tx, rx) = mpsc::sync_channel::<WriteMsg>(8);
    let status = std::sync::Arc::new(AtomicU32::new(0));
    let health = status.clone();
    std::thread::Builder::new()
        .name("omnimeter-tsdb".into())
        .spawn(move || {
            let directory = path.with_extension("pending");
            let mut conn = None;
            let mut unsaved = std::collections::VecDeque::new();
            let mut pending_focus = std::collections::VecDeque::new();
            let mut pending_alerts = std::collections::VecDeque::new();
            let mut retention = None;
            let mut acknowledgements = Vec::new();
            let mut history_clears = Vec::new();
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(WriteMsg::Bucket(minute, apps)) => unsaved.push_back((minute, apps)),
                    Ok(WriteMsg::Focus(focus)) => pending_focus.push_back(focus),
                    Ok(WriteMsg::Alert(ev)) => pending_alerts.push_back(ev),
                    Ok(WriteMsg::Prune {
                        keep_days,
                        context_days,
                    }) => retention = Some((keep_days, context_days)),
                    Ok(WriteMsg::ClearHistory { titles_only, ack }) => {
                        history_clears.push((titles_only, ack))
                    }
                    Ok(WriteMsg::Flush(ack)) => acknowledgements.push(ack),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                while let Ok(extra) = rx.try_recv() {
                    match extra {
                        WriteMsg::Bucket(minute, apps) => unsaved.push_back((minute, apps)),
                        WriteMsg::Focus(focus) => pending_focus.push_back(focus),
                        WriteMsg::Alert(ev) => pending_alerts.push_back(ev),
                        WriteMsg::Prune {
                            keep_days,
                            context_days,
                        } => retention = Some((keep_days, context_days)),
                        WriteMsg::ClearHistory { titles_only, ack } => {
                            history_clears.push((titles_only, ack))
                        }
                        WriteMsg::Flush(ack) => acknowledgements.push(ack),
                    }
                }
                loop {
                    let result = (|| -> rusqlite::Result<usize> {
                        while let Some((minute, apps)) = unsaved.front() {
                            stage_bucket(
                                &directory,
                                &PendingBucket::Traffic(
                                    std::borrow::Cow::Borrowed(minute),
                                    std::borrow::Cow::Borrowed(apps),
                                ),
                            )?;
                            unsaved.pop_front();
                        }
                        while let Some(focus) = pending_focus.front() {
                            stage_bucket(
                                &directory,
                                &PendingBucket::Focus(std::borrow::Cow::Borrowed(focus)),
                            )?;
                            pending_focus.pop_front();
                        }
                        if conn.is_none() {
                            conn = Some(open_writer(&path)?);
                        }
                        let db = conn.as_mut().expect("connection initialized");
                        let damaged = drain_buckets(db, &directory)?;
                        while let Some(ev) = pending_alerts.front() {
                            insert_alert_event(db, ev)?;
                            pending_alerts.pop_front();
                        }
                        if let Some((days, context_days)) = retention {
                            prune(db, days, context_days)?;
                            retention = None;
                        }
                        for (titles_only, ack) in history_clears.drain(..) {
                            let result = if titles_only {
                                clear_context_history(db)
                            } else {
                                clear_history(db)
                            };
                            let _ = ack.send(result.map_err(|error| error.to_string()));
                        }
                        Ok(damaged)
                    })();
                    match result {
                        Ok(damaged) => {
                            health.store(if damaged == 0 { 0 } else { 3 }, Ordering::Release);
                            for ack in acknowledgements.drain(..) {
                                let _ = ack.send(());
                            }
                        }
                        Err(err) => {
                            for (_, ack) in history_clears.drain(..) {
                                let _ = ack.send(Err(err.to_string()));
                            }
                            health.store(
                                if unsaved.len() + pending_focus.len() >= 120 {
                                    2
                                } else {
                                    1
                                },
                                Ordering::Release,
                            );
                            omnimeter_core::sys::log(&format!("History pending: {err}"));
                            conn = None;
                        }
                    }
                    if unsaved.len() + pending_focus.len() < 120 {
                        break;
                    }
                    // Filesystem unavailable. Apply backpressure instead of dropping minutes or
                    // allowing the in-memory backlog to grow without a bound.
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        })
        .expect("spawn omnimeter-tsdb");
    HistoryWriter { sender: tx, status }
}

pub fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn month_bounds(year: i32, month: u32) -> (String, String) {
    let start = format!("{year:04}-{month:02}-01");
    let end = format!("{year:04}-{month:02}-31");
    (start, end)
}

pub fn day_totals(c: &Connection, day: &str) -> (u64, u64) {
    c.query_row("SELECT rx, tx FROM day WHERE day=?1", params![day], |r| {
        Ok((
            r.get::<_, i64>(0)?.max(0) as u64,
            r.get::<_, i64>(1)?.max(0) as u64,
        ))
    })
    .unwrap_or((0, 0))
}

pub fn month_totals(c: &Connection, year: i32, month: u32) -> (u64, u64) {
    let (a, b) = month_bounds(year, month);
    c.query_row(
        "SELECT COALESCE(SUM(rx),0), COALESCE(SUM(tx),0) FROM day WHERE day >= ?1 AND day <= ?2",
        params![a, b],
        |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u64,
                r.get::<_, i64>(1)?.max(0) as u64,
            ))
        },
    )
    .unwrap_or((0, 0))
}

pub fn sum_days(c: &Connection, from: &str, to: &str) -> (u64, u64) {
    c.query_row(
        "SELECT COALESCE(SUM(rx),0), COALESCE(SUM(tx),0) FROM day WHERE day >= ?1 AND day < ?2",
        params![from, to],
        |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u64,
                r.get::<_, i64>(1)?.max(0) as u64,
            ))
        },
    )
    .unwrap_or((0, 0))
}

/// Returns up to `limit` most recent 1-minute buckets from `minute` in chronological order.
pub fn recent_minutes(c: &Connection, limit: usize) -> Vec<MinuteRecord> {
    let lim = (limit.clamp(1, 240)) as i64;
    let Ok(mut st) = c.prepare(
        "SELECT ts,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms,COALESCE(samples,0),COALESCE(wan_samples,0),COALESCE(cpu_samples,0)
         FROM minute LEFT JOIN minute_samples USING(ts) ORDER BY ts DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let mut out: Vec<MinuteRecord> = st
        .query_map(params![lim], |r| {
            Ok(MinuteRecord {
                ts: r.get(0)?,
                day: String::new(),
                rx: r.get::<_, i64>(1)?.max(0) as u64,
                tx: r.get::<_, i64>(2)?.max(0) as u64,
                wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
                wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
                peak_rx: r.get::<_, f64>(5)?.max(0.0),
                peak_tx: r.get::<_, f64>(6)?.max(0.0),
                cpu_avg: r.get(7)?,
                cpu_peak: r.get(8)?,
                ram_peak_bytes: r.get::<_, i64>(9)?.max(0) as u64,
                gpu_peak: r.get(10)?,
                max_temp_c: r.get(11)?,
                ping_avg_ms: r.get(12)?,
                ping_p95_ms: r.get(13)?,
                sample_count: r.get(14)?,
                cpu_sample_count: r.get(16)?,
                wan_samples: r.get(15)?,
                ping_samples: Vec::new(),
            })
        })
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    out.reverse();
    out
}

pub fn days_of_month(c: &Connection, year: i32, month: u32) -> Vec<PeriodRow> {
    let (a, b) = month_bounds(year, month);
    let Ok(mut st) = c.prepare(
        "SELECT day, rx, tx, wan_rx, wan_tx, peak_rx, peak_tx, cpu_peak, gpu_peak, max_temp_c
         FROM day WHERE day >= ?1 AND day <= ?2 ORDER BY day",
    ) else {
        return Vec::new();
    };
    st.query_map(params![a, b], |r| {
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak: r.get(8)?,
            max_temp_c: r.get(9)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn months_of_year(c: &Connection, year: i32) -> Vec<PeriodRow> {
    let a = format!("{year:04}-01-01");
    let b = format!("{year:04}-12-31");
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,7) m, SUM(rx), SUM(tx), SUM(wan_rx), SUM(wan_tx), MAX(peak_rx), MAX(peak_tx), MAX(cpu_peak), MAX(gpu_peak), MAX(max_temp_c)
         FROM day WHERE day >= ?1 AND day <= ?2 GROUP BY m ORDER BY m",
    ) else {
        return Vec::new();
    };
    st.query_map(params![a, b], |r| {
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak: r.get(8)?,
            max_temp_c: r.get(9)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn years_summary(c: &Connection) -> Vec<PeriodRow> {
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,4) y, SUM(rx), SUM(tx), SUM(wan_rx), SUM(wan_tx), MAX(peak_rx), MAX(peak_tx), MAX(cpu_peak), MAX(gpu_peak), MAX(max_temp_c)
         FROM day GROUP BY y ORDER BY y",
    ) else {
        return Vec::new();
    };
    st.query_map([], |r| {
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak: r.get(8)?,
            max_temp_c: r.get(9)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn hours_of_day(c: &Connection, date: NaiveDate) -> Vec<PeriodRow> {
    let from = Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0);
    let to = date
        .succ_opt()
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .and_then(|next| Local.from_local_datetime(&next).earliest())
        .map_or(from + 86_400, |t| t.timestamp());
    let mut out: Vec<PeriodRow> = (0..24)
        .map(|h| PeriodRow {
            key: format!("{h:02}"),
            ..Default::default()
        })
        .collect();
    let Ok(mut st) = c.prepare(
        "SELECT ts, rx, tx, wan_rx, wan_tx, peak_rx, peak_tx, cpu_peak, gpu_peak, max_temp_c
         FROM minute WHERE ts >= ?1 AND ts < ?2 ORDER BY ts",
    ) else {
        return out;
    };
    if let Ok(rows) = st.query_map(params![from, to], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?.max(0) as u64,
            r.get::<_, i64>(2)?.max(0) as u64,
            r.get::<_, i64>(3)?.max(0) as u64,
            r.get::<_, i64>(4)?.max(0) as u64,
            r.get::<_, f64>(5)?,
            r.get::<_, f64>(6)?,
            r.get::<_, f32>(7)?,
            r.get::<_, f32>(8)?,
            r.get::<_, f32>(9)?,
        ))
    }) {
        for (ts, rx, tx, wan_rx, wan_tx, prx, ptx, cpup, gpup, temp) in rows.flatten() {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                let t = dt.with_timezone(&Local);
                let h = &mut out[t.hour() as usize];
                h.rx += rx;
                h.tx += tx;
                h.wan_rx += wan_rx;
                h.wan_tx += wan_tx;
                h.peak_rx = h.peak_rx.max(prx);
                h.peak_tx = h.peak_tx.max(ptx);
                h.cpu_peak = h.cpu_peak.max(cpup);
                h.gpu_peak = h.gpu_peak.max(gpup);
                h.max_temp_c = h.max_temp_c.max(temp);
            }
        }
    }
    out
}

pub fn apps_for_hour(c: &Connection, first_hour_ts: i64, last_hour_ts: i64) -> Vec<AppHistoryRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.name, a.file, a.key, SUM(h.rx), SUM(h.tx), SUM(h.wan_rx), SUM(h.wan_tx), SUM(h.disk_read), SUM(h.disk_write)
         FROM app_hour h JOIN app a ON a.id = h.app
         WHERE h.ts IN (?1, ?2) GROUP BY a.id",
    ) else {
        return Vec::new();
    };
    let mut rows: Vec<AppHistoryRow> = st
        .query_map(params![first_hour_ts, last_hour_ts], |r| {
            Ok(AppHistoryRow {
                name: r.get(0)?,
                file: r.get(1)?,
                key: r.get(2)?,
                rx: r.get::<_, i64>(3)?.max(0) as u64,
                tx: r.get::<_, i64>(4)?.max(0) as u64,
                wan_rx: r.get::<_, i64>(5)?.max(0) as u64,
                wan_tx: r.get::<_, i64>(6)?.max(0) as u64,
                disk_read: r.get::<_, i64>(7)?.max(0) as u64,
                disk_write: r.get::<_, i64>(8)?.max(0) as u64,
            })
        })
        .map(|it| it.filter_map(Result::ok).filter(|r| r.total() > 0).collect())
        .unwrap_or_default();
    rows.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| a.name.cmp(&b.name)));
    rows
}

fn history_app_ids(c: &Connection, key: &str) -> rusqlite::Result<String> {
    let mut query = c.prepare("SELECT id,key,file,name FROM app")?;
    let apps = query
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some((_, key, file, name)) = apps
        .iter()
        .find(|(_, app_key, _, _)| app_key.eq_ignore_ascii_case(key))
    else {
        return Ok("[]".into());
    };
    let identity = omnimeter_core::config::app_history_identity(key, file, name);
    let ids = apps
        .iter()
        .filter(|(_, k, f, n)| omnimeter_core::config::app_history_identity(k, f, n) == identity)
        .map(|(id, _, _, _)| *id)
        .collect::<Vec<_>>();
    serde_json::to_string(&ids).map_err(io_error)
}

pub fn app_history_series(
    c: &Connection,
    app_key: &str,
    days: u32,
) -> Vec<(String, u64, u64, u64, u64)> {
    let Ok(app_ids) = history_app_ids(c, app_key) else {
        return Vec::new();
    };
    let cutoff =
        day_key(Local::now().date_naive() - chrono::Duration::days(days.saturating_sub(1) as i64));
    let Ok(mut st) = c.prepare(
        "SELECT d.day, SUM(d.rx), SUM(d.tx), SUM(d.disk_read), SUM(d.disk_write)
         FROM app_day d JOIN app a ON a.id = d.app
         WHERE d.app IN (SELECT value FROM json_each(?1)) AND d.day >= ?2
         GROUP BY d.day ORDER BY d.day ASC",
    ) else {
        return Vec::new();
    };
    st.query_map(params![app_ids, cutoff], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?.max(0) as u64,
            r.get::<_, i64>(2)?.max(0) as u64,
            r.get::<_, i64>(3)?.max(0) as u64,
            r.get::<_, i64>(4)?.max(0) as u64,
        ))
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn insert_alert_event(c: &Connection, ev: &AlertEventRow) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO alert_events(ts,kind,severity,title,detail,pid,app) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            ev.ts,
            &ev.kind,
            &ev.severity,
            &ev.title,
            &ev.detail,
            ev.pid as i64,
            &ev.app,
        ],
    )?;
    Ok(())
}

pub fn recent_alert_events(c: &Connection, limit: usize) -> Vec<AlertEventRow> {
    let Ok(mut st) = c.prepare(
        "SELECT id, ts, kind, severity, title, detail, pid, app
         FROM alert_events ORDER BY ts DESC, id DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    st.query_map(params![limit as i64], |r| {
        Ok(AlertEventRow {
            id: r.get(0)?,
            ts: r.get(1)?,
            kind: r.get(2)?,
            severity: r.get(3)?,
            title: r.get(4)?,
            detail: r.get(5)?,
            pid: r.get::<_, i64>(6)?.max(0) as u32,
            app: r.get(7)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn clear_alert_events(c: &Connection) -> rusqlite::Result<()> {
    c.execute("DELETE FROM alert_events", [])?;
    Ok(())
}

pub fn apps_between(c: &Connection, from_day: &str, to_day: &str) -> Vec<AppHistoryRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.name, a.file, a.key, MAX(a.id), SUM(d.rx), SUM(d.tx), SUM(d.wan_rx), SUM(d.wan_tx), SUM(d.disk_read), SUM(d.disk_write)
         FROM app_day d JOIN app a ON a.id = d.app
         WHERE d.day >= ?1 AND d.day <= ?2
         GROUP BY a.id",
    ) else {
        return Vec::new();
    };
    let mut rows: Vec<AppHistoryRow> = st
        .query_map(params![from_day, to_day], |r| {
            Ok(AppHistoryRow {
                name: r.get(0)?,
                file: r.get(1)?,
                key: r.get(2)?,
                rx: r.get::<_, i64>(4)?.max(0) as u64,
                tx: r.get::<_, i64>(5)?.max(0) as u64,
                wan_rx: r.get::<_, i64>(6)?.max(0) as u64,
                wan_tx: r.get::<_, i64>(7)?.max(0) as u64,
                disk_read: r.get::<_, i64>(8)?.max(0) as u64,
                disk_write: r.get::<_, i64>(9)?.max(0) as u64,
            })
        })
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|r| r.total() > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| a.name.cmp(&b.name)));
    rows
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn export_days_csv(c: &Connection, out_path: &Path) -> std::io::Result<usize> {
    export_range_csv(c, out_path, "0000-00-00", "9999-99-99")
}

pub fn export_range_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let mut st = c
        .prepare("SELECT day,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_peak,gpu_peak,max_temp_c FROM day WHERE day >= ?1 AND day <= ?2 ORDER BY day")
        .map_err(std::io::Error::other)?;
    let mut csv = String::from(
        "day,rx_bytes,tx_bytes,wan_rx_bytes,wan_tx_bytes,peak_rx_bps,peak_tx_bps,cpu_peak_pct,gpu_peak_pct,max_temp_c\n",
    );
    let mut count = 0usize;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(format!(
                "{},{},{},{},{},{:.2},{:.2},{:.1},{:.1},{:.1}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, f32>(7)?,
                r.get::<_, f32>(8)?,
                r.get::<_, f32>(9)?,
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows.flatten() {
        csv.push_str(&line);
        count += 1;
    }
    std::fs::write(out_path, csv)?;
    Ok(count)
}

pub fn export_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let apps = apps_between(c, from_day, to_day);
    let mut csv = String::from(
        "app_name,exe_path,rx_bytes,tx_bytes,wan_rx_bytes,wan_tx_bytes,process_read_bytes,process_write_bytes\n",
    );
    for a in &apps {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(&a.name),
            csv_escape(&a.file),
            a.rx,
            a.tx,
            a.wan_rx,
            a.wan_tx,
            a.disk_read,
            a.disk_write,
        ));
    }
    std::fs::write(out_path, csv)?;
    Ok(apps.len())
}

pub fn focus_completions_between(c: &Connection, start: i64, end: i64) -> u32 {
    c.query_row(
        "SELECT count(*) FROM focus_completion WHERE ts>=?1 AND ts<?2",
        params![start, end],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub fn focus_day_totals(c: &Connection, day: &str) -> FocusDayTotals {
    c.query_row(
        "SELECT active_secs, visible_secs, bg_work_secs, idle_secs, battery_secs, late_secs, switches, longest_streak_secs
         FROM focus_day WHERE day=?1",
        [day],
        |r| {
            Ok(FocusDayTotals {
                active_secs: r.get::<_, i64>(0)?.max(0) as u64,
                visible_secs: r.get::<_, i64>(1)?.max(0) as u64,
                bg_work_secs: r.get::<_, i64>(2)?.max(0) as u64,
                idle_secs: r.get::<_, i64>(3)?.max(0) as u64,
                battery_secs: r.get::<_, i64>(4)?.max(0) as u64,
                late_secs: r.get::<_, i64>(5)?.max(0) as u64,
                switches: r.get::<_, i64>(6)?.max(0) as u32,
                longest_streak_secs: r.get::<_, i64>(7)?.max(0) as u64,
            })
        },
    )
    .unwrap_or_default()
}

pub fn focus_hours_of_day(c: &Connection, date: NaiveDate) -> Vec<FocusPeriodRow> {
    let from = Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0);
    let to = date
        .succ_opt()
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .and_then(|next| Local.from_local_datetime(&next).earliest())
        .map_or(from + 86_400, |t| t.timestamp());
    let mut out: Vec<FocusPeriodRow> = (0..24)
        .map(|h| FocusPeriodRow {
            key: format!("{h:02}"),
            ..Default::default()
        })
        .collect();
    let Ok(mut st) = c.prepare(
        "SELECT ts, active_secs, visible_secs, bg_work_secs, battery_secs, switches FROM focus_hour WHERE ts >= ?1 AND ts < ?2 ORDER BY ts",
    ) else {
        return out;
    };
    if let Ok(rows) = st.query_map(params![from, to], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?.max(0) as u64,
            r.get::<_, i64>(2)?.max(0) as u64,
            r.get::<_, i64>(3)?.max(0) as u64,
            r.get::<_, i64>(4)?.max(0) as u64,
            r.get::<_, i64>(5)?.max(0) as u32,
        ))
    }) {
        for (ts, active, vis, bg_w, bat, sw) in rows.flatten() {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                let hr = &mut out[dt.with_timezone(&Local).hour() as usize];
                hr.active_secs = hr.active_secs.saturating_add(active);
                hr.visible_secs = hr.visible_secs.saturating_add(vis);
                hr.bg_work_secs = hr.bg_work_secs.saturating_add(bg_w);
                hr.battery_secs = hr.battery_secs.saturating_add(bat);
                hr.switches = hr.switches.saturating_add(sw);
            }
        }
    }
    out
}

pub fn focus_days_of_month(c: &Connection, year: i32, month: u32) -> Vec<FocusPeriodRow> {
    let (a, b) = month_bounds(year, month);
    let Ok(mut st) = c.prepare(
        "SELECT day, active_secs, visible_secs, bg_work_secs, idle_secs, battery_secs, late_secs, switches, longest_streak_secs
         FROM focus_day WHERE day >= ?1 AND day <= ?2 ORDER BY day",
    ) else {
        return Vec::new();
    };
    st.query_map(params![a, b], |r| {
        Ok(FocusPeriodRow {
            key: r.get(0)?,
            active_secs: r.get::<_, i64>(1)?.max(0) as u64,
            visible_secs: r.get::<_, i64>(2)?.max(0) as u64,
            bg_work_secs: r.get::<_, i64>(3)?.max(0) as u64,
            idle_secs: r.get::<_, i64>(4)?.max(0) as u64,
            battery_secs: r.get::<_, i64>(5)?.max(0) as u64,
            late_secs: r.get::<_, i64>(6)?.max(0) as u64,
            switches: r.get::<_, i64>(7)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(8)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_months_of_year(c: &Connection, year: i32) -> Vec<FocusPeriodRow> {
    let a = format!("{year:04}-01-01");
    let b = format!("{year:04}-12-31");
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,7) m, SUM(active_secs), SUM(visible_secs), SUM(bg_work_secs), SUM(idle_secs), SUM(battery_secs), SUM(late_secs), SUM(switches), MAX(longest_streak_secs)
         FROM focus_day WHERE day >= ?1 AND day <= ?2 GROUP BY m ORDER BY m",
    ) else {
        return Vec::new();
    };
    st.query_map(params![a, b], |r| {
        Ok(FocusPeriodRow {
            key: r.get(0)?,
            active_secs: r.get::<_, i64>(1)?.max(0) as u64,
            visible_secs: r.get::<_, i64>(2)?.max(0) as u64,
            bg_work_secs: r.get::<_, i64>(3)?.max(0) as u64,
            idle_secs: r.get::<_, i64>(4)?.max(0) as u64,
            battery_secs: r.get::<_, i64>(5)?.max(0) as u64,
            late_secs: r.get::<_, i64>(6)?.max(0) as u64,
            switches: r.get::<_, i64>(7)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(8)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_years_summary(c: &Connection) -> Vec<FocusPeriodRow> {
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,4) y, SUM(active_secs), SUM(visible_secs), SUM(bg_work_secs), SUM(idle_secs), SUM(battery_secs), SUM(late_secs), SUM(switches), MAX(longest_streak_secs)
         FROM focus_day GROUP BY y ORDER BY y",
    ) else {
        return Vec::new();
    };
    st.query_map([], |r| {
        Ok(FocusPeriodRow {
            key: r.get(0)?,
            active_secs: r.get::<_, i64>(1)?.max(0) as u64,
            visible_secs: r.get::<_, i64>(2)?.max(0) as u64,
            bg_work_secs: r.get::<_, i64>(3)?.max(0) as u64,
            idle_secs: r.get::<_, i64>(4)?.max(0) as u64,
            battery_secs: r.get::<_, i64>(5)?.max(0) as u64,
            late_secs: r.get::<_, i64>(6)?.max(0) as u64,
            switches: r.get::<_, i64>(7)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(8)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_apps_between(c: &Connection, from_day: &str, to_day: &str) -> Vec<AppFocusRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.key, a.name, a.file,
                SUM(f.active_secs), SUM(f.visible_secs), SUM(f.bg_work_secs), SUM(f.minimized_secs),
                SUM(f.battery_secs), SUM(f.late_secs),
                SUM(f.switches), MAX(f.longest_streak_secs),
                COALESCE(n.rx, 0), COALESCE(n.tx, 0)
         FROM app_focus_day f
         JOIN app a ON a.id = f.app
         LEFT JOIN (
             SELECT app, SUM(rx) AS rx, SUM(tx) AS tx
             FROM app_day WHERE day >= ?1 AND day <= ?2 GROUP BY app
         ) n ON n.app = f.app
         WHERE f.day >= ?1 AND f.day <= ?2
         GROUP BY f.app",
    ) else {
        return Vec::new();
    };
    let mut rows: Vec<AppFocusRow> = st
        .query_map(params![from_day, to_day], |r| {
            Ok(AppFocusRow {
                key: r.get(0)?,
                name: r.get(1)?,
                file: r.get(2)?,
                active_secs: r.get::<_, i64>(3)?.max(0) as u64,
                visible_secs: r.get::<_, i64>(4)?.max(0) as u64,
                bg_work_secs: r.get::<_, i64>(5)?.max(0) as u64,
                minimized_secs: r.get::<_, i64>(6)?.max(0) as u64,
                battery_secs: r.get::<_, i64>(7)?.max(0) as u64,
                late_secs: r.get::<_, i64>(8)?.max(0) as u64,
                switches: r.get::<_, i64>(9)?.max(0) as u32,
                longest_streak_secs: r.get::<_, i64>(10)?.max(0) as u64,
                net_rx: r.get::<_, i64>(11)?.max(0) as u64,
                net_tx: r.get::<_, i64>(12)?.max(0) as u64,
            })
        })
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|r| r.active_secs + r.visible_secs + r.bg_work_secs + r.minimized_secs > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        b.active_secs
            .cmp(&a.active_secs)
            .then_with(|| (b.bg_work_secs + b.visible_secs).cmp(&(a.bg_work_secs + a.visible_secs)))
            .then_with(|| b.minimized_secs.cmp(&a.minimized_secs))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub fn focus_apps_for_hour(c: &Connection, first_hour_ts: i64, last_hour_ts: i64) -> Vec<AppFocusRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.key, a.name, a.file, SUM(h.active_secs), SUM(h.visible_secs), SUM(h.bg_work_secs), SUM(h.minimized_secs)
         FROM app_focus_hour h JOIN app a ON a.id = h.app
         WHERE h.ts >= ?1 AND h.ts <= ?2 GROUP BY a.id",
    ) else {
        return Vec::new();
    };
    let mut rows: Vec<AppFocusRow> = st
        .query_map(params![first_hour_ts, last_hour_ts], |r| {
            Ok(AppFocusRow {
                key: r.get(0)?,
                name: r.get(1)?,
                file: r.get(2)?,
                active_secs: r.get::<_, i64>(3)?.max(0) as u64,
                visible_secs: r.get::<_, i64>(4)?.max(0) as u64,
                bg_work_secs: r.get::<_, i64>(5)?.max(0) as u64,
                minimized_secs: r.get::<_, i64>(6)?.max(0) as u64,
                ..Default::default()
            })
        })
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|r| r.active_secs + r.visible_secs + r.bg_work_secs + r.minimized_secs > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        b.active_secs
            .cmp(&a.active_secs)
            .then_with(|| (b.bg_work_secs + b.visible_secs).cmp(&(a.bg_work_secs + a.visible_secs)))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

fn collect_context_focus_rows(
    c: &Connection,
    sql: &str,
    bind: impl rusqlite::Params,
) -> Vec<ContextFocusRow> {
    let Ok(mut st) = c.prepare(sql) else {
        return Vec::new();
    };
    let mut rows: Vec<ContextFocusRow> = st
        .query_map(bind, |r| {
            Ok(ContextFocusRow {
                app_key: r.get(0)?,
                app_name: r.get(1)?,
                app_file: r.get(2)?,
                context: r.get(3)?,
                active_secs: r.get::<_, i64>(4)?.max(0) as u64,
                switches: r.get::<_, i64>(5)?.max(0) as u32,
                visible_secs: r.get::<_, i64>(6)?.max(0) as u64,
                bg_audio_secs: r.get::<_, i64>(7)?.max(0) as u64,
                foreground_secs: r.get::<_, i64>(8)?.max(0) as u64,
            })
        })
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|r| r.active_secs > 0 || r.visible_secs > 0 || r.bg_audio_secs > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| b.active_secs.cmp(&a.active_secs).then_with(|| a.context.cmp(&b.context)));
    rows
}

pub fn focus_contexts_between(c: &Connection, from_day: &str, to_day: &str) -> Vec<ContextFocusRow> {
    collect_context_focus_rows(
        c,
        "SELECT a.key, a.name, a.file, c.context, SUM(c.active_secs), SUM(c.switches), SUM(c.visible_secs), SUM(c.bg_audio_secs), SUM(c.foreground_secs)
         FROM context_focus_day c JOIN app a ON a.id = c.app
         WHERE c.day >= ?1 AND c.day <= ?2
         GROUP BY c.app, c.context",
        params![from_day, to_day],
    )
}

pub fn focus_contexts_for_hour(c: &Connection, first_hour_ts: i64, last_hour_ts: i64) -> Vec<ContextFocusRow> {
    collect_context_focus_rows(
        c,
        "SELECT a.key, a.name, a.file, c.context, SUM(c.active_secs), SUM(c.switches), SUM(c.visible_secs), SUM(c.bg_audio_secs), SUM(c.foreground_secs)
         FROM context_focus_hour c JOIN app a ON a.id = c.app
         WHERE c.ts >= ?1 AND c.ts <= ?2
         GROUP BY c.app, c.context",
        params![first_hour_ts, last_hour_ts],
    )
}

/// Returns daily `(day, active_secs, battery_secs, net_rx, net_tx)` for one app over recent days.
#[derive(Clone, Debug, Default)]
pub struct AppFocusTrendDay {
    pub day: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub net_rx: u64,
    pub net_tx: u64,
}

pub fn focus_app_history_series(
    c: &Connection,
    app_key: &str,
    days: usize,
) -> Vec<AppFocusTrendDay> {
    let Ok(app_ids) = history_app_ids(c, app_key) else {
        return Vec::new();
    };
    let since =
        day_key(Local::now().date_naive() - chrono::Duration::days(days.saturating_sub(1) as i64));
    let Ok(mut st) = c.prepare(
        "SELECT f.day, SUM(f.active_secs), SUM(f.visible_secs), SUM(f.bg_work_secs), SUM(f.minimized_secs),
                SUM(COALESCE(d.rx, 0)), SUM(COALESCE(d.tx, 0))
         FROM app_focus_day f
         JOIN app a ON a.id = f.app
         LEFT JOIN app_day d ON d.day = f.day AND d.app = f.app
         WHERE f.app IN (SELECT value FROM json_each(?1)) AND f.day >= ?2
         GROUP BY f.day ORDER BY f.day ASC",
    ) else {
        return Vec::new();
    };
    st.query_map(params![app_ids, since], |r| {
        Ok(AppFocusTrendDay {
            day: r.get(0)?,
            active_secs: r.get::<_, i64>(1)?.max(0) as u64,
            visible_secs: r.get::<_, i64>(2)?.max(0) as u64,
            bg_work_secs: r.get::<_, i64>(3)?.max(0) as u64,
            minimized_secs: r.get::<_, i64>(4)?.max(0) as u64,
            net_rx: r.get::<_, i64>(5)?.max(0) as u64,
            net_tx: r.get::<_, i64>(6)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn today_app_focus_map(c: &Connection, day: &str) -> std::collections::HashMap<String, u64> {
    let mut map = std::collections::HashMap::new();
    let Ok(mut st) = c.prepare(
        "SELECT a.key, a.file, f.active_secs
         FROM app_focus_day f JOIN app a ON a.id = f.app
         WHERE f.day = ?1",
    ) else {
        return map;
    };
    if let Ok(rows) = st.query_map([day], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?.max(0) as u64,
        ))
    }) {
        for (key, file, secs) in rows.flatten() {
            if secs == 0 {
                continue;
            }
            map.insert(key.to_ascii_lowercase(), secs);
            if !file.is_empty() {
                map.entry(file.to_ascii_lowercase()).or_insert(secs);
            }
        }
    }
    map
}

pub fn export_focus_range_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let mut st = c
        .prepare("SELECT day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs FROM focus_day WHERE day >= ?1 AND day <= ?2 ORDER BY day")
        .map_err(std::io::Error::other)?;
    let mut csv = String::from(
        "day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs\n",
    );
    let mut count = 0usize;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(format!(
                "{},{},{},{},{},{},{},{},{}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows.flatten() {
        csv.push_str(&line);
        count += 1;
    }
    std::fs::write(out_path, csv)?;
    Ok(count)
}

pub fn export_focus_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let apps = focus_apps_between(c, from_day, to_day);
    let mut csv = String::from(
        "app_name,exe_path,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,switches,longest_streak_secs,net_rx_bytes,net_tx_bytes\n",
    );
    for a in &apps {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&a.name),
            csv_escape(&a.file),
            a.active_secs,
            a.visible_secs,
            a.bg_work_secs,
            a.minimized_secs,
            a.battery_secs,
            a.late_secs,
            a.switches,
            a.longest_streak_secs,
            a.net_rx,
            a.net_tx,
        ));
    }
    std::fs::write(out_path, csv)?;
    Ok(apps.len())
}

pub fn export_focus_contexts_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let rows = focus_contexts_between(c, from_day, to_day);
    let mut csv = String::from("host_app,context,exe_path,foreground_secs,split_secs,background_audio_secs,legacy_activity_secs,switches\n");
    for r in &rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(&r.app_name),
            csv_escape(&r.context),
            csv_escape(&r.app_file),
            r.foreground_secs,
            r.visible_secs,
            r.bg_audio_secs,
            r.active_secs.saturating_sub(r.foreground_secs),
            r.switches,
        ));
    }
    std::fs::write(out_path, csv)?;
    Ok(rows.len())
}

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
}
