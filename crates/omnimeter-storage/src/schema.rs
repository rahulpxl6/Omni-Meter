use rusqlite::{params, Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

pub(crate) fn table_has_column(c: &Connection, table: &str, column: &str) -> bool {
    let sql = format!("PRAGMA table_info({table})");
    let Ok(mut st) = c.prepare(&sql) else {
        return false;
    };
    st.query_map([], |r| r.get::<_, String>(1))
        .map(|rows| rows.flatten().any(|col| col == column))
        .unwrap_or(false)
}
const CURRENT_SCHEMA_VERSION: i32 = 6;

pub fn open_writer(path: &Path) -> rusqlite::Result<Connection> {
    let mut c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    c.execute_batch("PRAGMA synchronous=NORMAL;")?;
    let user_ver: i32 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if user_ver >= CURRENT_SCHEMA_VERSION {
        return Ok(c);
    }
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS minute(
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
            v TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS srum_app_day(
            day TEXT NOT NULL,
            app_key TEXT NOT NULL,
            app_name TEXT NOT NULL,
            rx_bytes INTEGER NOT NULL DEFAULT 0,
            tx_bytes INTEGER NOT NULL DEFAULT 0,
            screen_secs INTEGER NOT NULL DEFAULT 0,
            energy_mwh INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, app_key)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS battery_day(
            day TEXT PRIMARY KEY,
            min_health_pct REAL NOT NULL DEFAULT 0,
            avg_health_pct REAL NOT NULL DEFAULT 0,
            full_mwh INTEGER NOT NULL DEFAULT 0,
            design_mwh INTEGER NOT NULL DEFAULT 0,
            max_cycles INTEGER NOT NULL DEFAULT 0,
            avg_discharge_w REAL NOT NULL DEFAULT 0,
            samples INTEGER NOT NULL DEFAULT 0,
            discharge_samples INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS network_day(
            day TEXT NOT NULL,
            network_key TEXT NOT NULL,
            is_wifi INTEGER NOT NULL DEFAULT 0,
            rx INTEGER NOT NULL DEFAULT 0,
            tx INTEGER NOT NULL DEFAULT 0,
            wan_rx INTEGER NOT NULL DEFAULT 0,
            wan_tx INTEGER NOT NULL DEFAULT 0,
            metered_secs INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, network_key)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS outage_events(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            start_ts INTEGER NOT NULL,
            end_ts INTEGER NOT NULL DEFAULT 0,
            target TEXT NOT NULL,
            kind TEXT NOT NULL,
            loss_pct REAL NOT NULL DEFAULT 0,
            detail TEXT NOT NULL DEFAULT '');
         CREATE INDEX IF NOT EXISTS idx_outage_events_ts ON outage_events(start_ts DESC);
         CREATE INDEX IF NOT EXISTS idx_minute_samples_day ON minute_samples(day);
         CREATE TABLE IF NOT EXISTS battery_sleep_sessions(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            sleep_ts INTEGER NOT NULL,
            wake_ts INTEGER NOT NULL,
            duration_secs INTEGER NOT NULL DEFAULT 0,
            start_mwh INTEGER NOT NULL DEFAULT 0,
            end_mwh INTEGER NOT NULL DEFAULT 0,
            start_pct REAL NOT NULL DEFAULT 0,
            end_pct REAL NOT NULL DEFAULT 0,
            avg_drain_w REAL NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS idx_battery_sleep_ts ON battery_sleep_sessions(sleep_ts DESC);",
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
        ("minute", "coverage_secs"),
        ("minute", "temp_samples"),
        ("minute", "ping_samples"),
        ("minute", "valid_mask"),
        ("battery_day", "discharge_samples"),
        ("focus_day", "visible_secs"),
        ("focus_day", "bg_work_secs"),
        ("focus_day", "remote_secs"),
        ("focus_hour", "visible_secs"),
        ("focus_hour", "bg_work_secs"),
        ("focus_hour", "remote_secs"),
        ("app_focus_day", "visible_secs"),
        ("app_focus_day", "bg_work_secs"),
        ("app_focus_day", "minimized_secs"),
        ("app_focus_day", "remote_secs"),
        ("app_focus_hour", "visible_secs"),
        ("app_focus_hour", "bg_work_secs"),
        ("app_focus_hour", "minimized_secs"),
        ("app_focus_hour", "remote_secs"),
        ("context_focus_day", "visible_secs"),
        ("context_focus_day", "bg_audio_secs"),
        ("context_focus_day", "foreground_secs"),
        ("context_focus_hour", "visible_secs"),
        ("context_focus_hour", "bg_audio_secs"),
        ("context_focus_hour", "foreground_secs"),
    ] {
        if !table_has_column(&c, tbl, col) {
            c.execute(
                &format!("ALTER TABLE {tbl} ADD COLUMN {col} INTEGER NOT NULL DEFAULT 0"),
                [],
            )?;
        }
    }
    for col in ["loss_pct", "dns_avg_ms"] {
        if !table_has_column(&c, "minute", col) {
            c.execute(
                &format!("ALTER TABLE minute ADD COLUMN {col} REAL NOT NULL DEFAULT 0"),
                [],
            )?;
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
        .query_row(
            "SELECT v = '1' FROM meta WHERE k = 'app_dedup_v1'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if has_device_rows || !already_deduped {
        merge_duplicate_apps_with(&mut c, omnimeter_core::sys::canonical_app_key)?;
        let _ = c.execute(
            "INSERT OR REPLACE INTO meta(k, v) VALUES('app_dedup_v1', '1')",
            [],
        );
    }
    if table_has_column(&c, "minute", "coverage_secs")
        && !c
            .query_row(
                "SELECT v = '1' FROM meta WHERE k = 'minute_cov_v3'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
    {
        let _ = c.execute_batch(
            "UPDATE minute SET
                coverage_secs = COALESCE((SELECT samples FROM minute_samples WHERE ts=minute.ts), 0),
                temp_samples = CASE WHEN max_temp_c > 0 THEN COALESCE((SELECT samples FROM minute_samples WHERE ts=minute.ts), 1) ELSE 0 END,
                ping_samples = CASE WHEN ping_avg_ms > 0 THEN 1 ELSE 0 END
             WHERE coverage_secs = 0;
             INSERT OR REPLACE INTO meta(k, v) VALUES('minute_cov_v3', '1');",
        );
    }
    if table_has_column(&c, "battery_day", "discharge_samples")
        && !c
            .query_row(
                "SELECT v = '1' FROM meta WHERE k = 'battery_discharge_samples_v6'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
    {
        let _ = c.execute_batch(
            "UPDATE battery_day SET
                discharge_samples = CASE WHEN avg_discharge_w > 0 THEN samples ELSE 0 END
             WHERE discharge_samples = 0;
             INSERT OR REPLACE INTO meta(k, v) VALUES('battery_discharge_samples_v6', '1');",
        );
    }
    let _ = c.execute_batch(&format!("PRAGMA user_version={CURRENT_SCHEMA_VERSION};"));
    Ok(c)
}

fn is_raw_exe_name(name: &str) -> bool {
    name.is_empty() || name.starts_with('\\') || name.to_ascii_lowercase().ends_with(".exe")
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
        let better_file = if (dst_file.is_empty() || dst_file.starts_with('\\'))
            && !src_file.starts_with('\\')
            && !src_file.is_empty()
        {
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
        "INSERT INTO app_focus_hour(ts,app,active_secs,visible_secs,bg_work_secs,minimized_secs,remote_secs)
         SELECT ts,?1,active_secs,visible_secs,bg_work_secs,minimized_secs,remote_secs FROM app_focus_hour WHERE app=?2
         ON CONFLICT(ts,app) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           minimized_secs=minimized_secs+excluded.minimized_secs,
           remote_secs=remote_secs+excluded.remote_secs",
        params![dst_id, src_id],
    )?;
    tx.execute(
        "INSERT INTO app_focus_day(day,app,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs)
         SELECT day,?1,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs FROM app_focus_day WHERE app=?2
         ON CONFLICT(day,app) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           minimized_secs=minimized_secs+excluded.minimized_secs,
           battery_secs=battery_secs+excluded.battery_secs,
           late_secs=late_secs+excluded.late_secs,
           remote_secs=remote_secs+excluded.remote_secs,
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
        if let Ok(dst_id) = tx.query_row(
            "SELECT id FROM app WHERE lower(key)=lower(?1) AND id != ?2 LIMIT 1",
            params![canon, id],
            |r| r.get::<_, i64>(0),
        ) {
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
                by_exe
                    .entry(fname.to_ascii_lowercase())
                    .or_default()
                    .push(*id);
            }
        }
    }
    for (id, key) in &current_rows {
        if !key.contains('\\')
            && !key.contains('/')
            && !key.contains(':')
            && key.to_ascii_lowercase().ends_with(".exe")
        {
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

pub fn get_meta(c: &Connection, key: &str) -> Option<String> {
    c.query_row("SELECT v FROM meta WHERE k = ?1", [key], |r| r.get(0))
        .ok()
}

pub fn set_meta(c: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO meta(k, v) VALUES(?1, ?2)",
        params![key, value],
    )?;
    Ok(())
}
