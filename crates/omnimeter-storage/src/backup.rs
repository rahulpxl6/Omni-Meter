use crate::models::io_error;
use crate::schema::{open_readonly, table_has_column};
use chrono::{Local, Timelike};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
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

pub fn is_encrypted_backup_file(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 8];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    omnimeter_core::security::is_encrypted_backup_header(&head)
}

pub fn is_passphrase_backup_file(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 8];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    omnimeter_core::security::is_passphrase_backup_header(&head)
}

/// Creates an encrypted `.ombak` backup using either AES-256-GCM (when `Some(passphrase)`)
/// or current-user Windows DPAPI (`None`).
pub fn backup_encrypted_to_path(
    src_db: &Path,
    dst_path: &Path,
    passphrase: Option<&str>,
) -> rusqlite::Result<()> {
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
    let staged_plain = tempfile::Builder::new()
        .prefix(".omnimeter-plain-")
        .tempfile_in(parent)
        .map_err(io_error)?;
    let staged_path = staged_plain.path().to_path_buf();
    let _ = staged_plain.close();
    backup_to_path(src_db, &staged_path)?;
    let plain_bytes = std::fs::read(&staged_path).map_err(io_error);
    let _ = std::fs::remove_file(&staged_path);
    let plain_bytes = plain_bytes?;

    let cipher = match passphrase {
        Some(pass) => omnimeter_core::security::encrypt_with_passphrase(&plain_bytes, pass)
            .map_err(io_error)?,
        None => omnimeter_core::security::dpapi_protect(&plain_bytes).map_err(io_error)?,
    };

    use std::io::Write;
    let mut temp_enc = tempfile::Builder::new()
        .prefix(".omnimeter-enc-")
        .tempfile_in(parent)
        .map_err(io_error)?;
    temp_enc.write_all(&cipher).map_err(io_error)?;
    temp_enc.as_file().sync_all().map_err(io_error)?;
    temp_enc
        .into_temp_path()
        .persist(dst_path)
        .map_err(io_error)?;
    Ok(())
}

pub fn run_scheduled_backup(src_db: &Path, dir: &Path, keep: usize) -> rusqlite::Result<PathBuf> {
    run_scheduled_backup_with_opts(src_db, dir, keep, false)
}

pub fn run_scheduled_backup_with_opts(
    src_db: &Path,
    dir: &Path,
    keep: usize,
    encrypt_dpapi: bool,
) -> rusqlite::Result<PathBuf> {
    std::fs::create_dir_all(dir).map_err(io_error)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let ext = if encrypt_dpapi { "ombak" } else { "db" };
    let mut dst = dir.join(format!("omnimeter-backup-{stamp}.{ext}"));
    let mut seq = 1u32;
    while dst.exists() {
        dst = dir.join(format!("omnimeter-backup-{stamp}_{seq:02}.{ext}"));
        seq += 1;
    }
    if encrypt_dpapi {
        backup_encrypted_to_path(src_db, &dst, None)?;
    } else {
        backup_to_path(src_db, &dst)?;
    }
    let _ = prune_rotated_entries(dir, "omnimeter-backup-", Some(ext), false, keep.max(1));
    Ok(dst)
}

pub(crate) fn prune_rotated_entries(
    dir: &Path,
    prefix: &str,
    ext: Option<&str>,
    dirs_only: bool,
    keep: usize,
) -> std::io::Result<()> {
    let mut matches: Vec<(String, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let is_dir = path.is_dir();
            if is_dir != dirs_only {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            if !name.starts_with(prefix) {
                return None;
            }
            if let Some(expected_ext) = ext {
                if path.extension().and_then(|s| s.to_str()) != Some(expected_ext) {
                    return None;
                }
            }
            Some((name, path))
        })
        .collect();
    if matches.len() <= keep {
        return Ok(());
    }
    matches.sort_by(|a, b| a.0.cmp(&b.0));
    let drop_count = matches.len() - keep;
    for (_, path) in matches.into_iter().take(drop_count) {
        if dirs_only {
            let _ = std::fs::remove_dir_all(path);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

fn verify_integrity(db: &Connection) -> rusqlite::Result<()> {
    let result: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if result != "ok" {
        return Err(io_error(format!("Database validation failed: {result}")));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestoreOptions {
    pub replace_existing: bool,
    pub merge_missing_hours: bool,
}

/// A merge imports whole missing local days by default, or missing granular hour buckets when
/// `merge_missing_hours` is enabled. Automatically writes a pre-restore snapshot first.
pub fn restore_from_path(
    dst: &mut Connection,
    src_path: &Path,
    replace_existing: bool,
) -> rusqlite::Result<RestoreSummary> {
    restore_archive(
        dst,
        src_path,
        RestoreOptions {
            replace_existing,
            merge_missing_hours: false,
        },
        false,
    )
}

pub fn restore_from_path_with_options(
    dst: &mut Connection,
    src_path: &Path,
    opts: RestoreOptions,
) -> rusqlite::Result<RestoreSummary> {
    restore_archive(dst, src_path, opts, false)
}

/// Restores either a plain SQLite backup or an encrypted `.ombak` (passphrase or Windows DPAPI).
pub fn restore_encrypted_from_path(
    dst: &mut Connection,
    src_path: &Path,
    passphrase: Option<&str>,
    replace_existing: bool,
) -> rusqlite::Result<RestoreSummary> {
    restore_encrypted_from_path_with_options(
        dst,
        src_path,
        passphrase,
        RestoreOptions {
            replace_existing,
            merge_missing_hours: false,
        },
    )
}

pub fn restore_encrypted_from_path_with_options(
    dst: &mut Connection,
    src_path: &Path,
    passphrase: Option<&str>,
    opts: RestoreOptions,
) -> rusqlite::Result<RestoreSummary> {
    let raw = std::fs::read(src_path).map_err(io_error)?;
    if !omnimeter_core::security::is_encrypted_backup_header(&raw) {
        return restore_from_path_with_options(dst, src_path, opts);
    }
    let plain = if omnimeter_core::security::is_passphrase_backup_header(&raw) {
        let pass = passphrase.unwrap_or("");
        omnimeter_core::security::decrypt_with_passphrase(&raw, pass).map_err(io_error)?
    } else {
        omnimeter_core::security::dpapi_unprotect(&raw).map_err(io_error)?
    };
    use std::io::Write;
    let mut tmp = tempfile::Builder::new()
        .prefix(".omnimeter-dec-")
        .suffix(".db")
        .tempfile()
        .map_err(io_error)?;
    tmp.write_all(&plain).map_err(io_error)?;
    tmp.as_file().sync_all().map_err(io_error)?;
    let path = tmp.into_temp_path();
    restore_from_path_with_options(dst, &path, opts)
}

fn create_pre_restore_snapshot(dst: &Connection) -> rusqlite::Result<Option<PathBuf>> {
    let Some(dst_str) = dst.path().filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let dst_path = Path::new(dst_str);
    if !dst_path.exists() {
        return Ok(None);
    }
    let dir = dst_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .join("backups");
    std::fs::create_dir_all(&dir).map_err(io_error)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut safety = dir.join(format!("pre-restore-{stamp}.db"));
    let mut seq = 1u32;
    while safety.exists() {
        safety = dir.join(format!("pre-restore-{stamp}_{seq:02}.db"));
        seq += 1;
    }
    dst.execute("VACUUM INTO ?1", [safety.to_string_lossy().as_ref()])?;
    {
        let check = open_readonly(&safety)?;
        verify_integrity(&check)?;
    }
    let _ = prune_rotated_entries(&dir, "pre-restore-", Some("db"), false, 5);
    Ok(Some(safety))
}

fn local_hour_bucket(ts: i64) -> i64 {
    if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
        let loc = dt.with_timezone(&Local);
        return ts - i64::from(loc.minute()) * 60 - i64::from(loc.second());
    }
    ts.div_euclid(3600) * 3600
}

fn restore_archive(
    dst: &mut Connection,
    src_path: &Path,
    opts: RestoreOptions,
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
    let _ = create_pre_restore_snapshot(dst)?;
    let tx = dst.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if opts.replace_existing {
        tx.execute_batch(
            "DELETE FROM minute; DELETE FROM minute_samples; DELETE FROM committed_bucket; DELETE FROM day; DELETE FROM app_hour; DELETE FROM app_day;
             DELETE FROM alert_events; DELETE FROM focus_completion; DELETE FROM focus_hour; DELETE FROM focus_day; DELETE FROM app_focus_hour;
             DELETE FROM app_focus_day; DELETE FROM context_focus_day; DELETE FROM context_focus_hour; DELETE FROM app;
             DELETE FROM network_day; DELETE FROM outage_events; DELETE FROM battery_day; DELETE FROM battery_sleep_sessions; DELETE FROM srum_app_day;",
        )?;
    }
    let occupied: std::collections::HashSet<String> = tx.prepare(
        "SELECT day FROM day
         UNION SELECT day FROM app_day
         UNION SELECT day FROM network_day
         UNION SELECT day FROM battery_day
         UNION SELECT date(ts,'unixepoch','localtime') FROM app_hour
         UNION SELECT COALESCE(q.day,date(m.ts,'unixepoch','localtime')) FROM minute m LEFT JOIN minute_samples q USING(ts)
         UNION SELECT day FROM minute_samples
         UNION SELECT day FROM focus_day
         UNION SELECT day FROM focus_hour
         UNION SELECT date(ts,'unixepoch','localtime') FROM app_focus_hour
         UNION SELECT day FROM context_focus_day
         UNION SELECT date(ts,'unixepoch','localtime') FROM context_focus_hour
         UNION SELECT date(ts,'unixepoch','localtime') FROM alert_events
         UNION SELECT date(ts,'unixepoch','localtime') FROM focus_completion
         UNION SELECT date(start_ts,'unixepoch','localtime') FROM outage_events
         UNION SELECT date(sleep_ts,'unixepoch','localtime') FROM battery_sleep_sessions"
    )?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let merge_partial_days = opts.merge_missing_hours && !opts.replace_existing;
    let days_with_granular: std::collections::HashSet<String> = if merge_partial_days {
        tx.prepare(
            "SELECT COALESCE(q.day,date(m.ts,'unixepoch','localtime')) FROM minute m LEFT JOIN minute_samples q USING(ts)
             UNION SELECT date(ts,'unixepoch','localtime') FROM app_hour
             UNION SELECT day FROM focus_hour",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?
    } else {
        std::collections::HashSet::new()
    };
    let occupied_hours: std::collections::HashSet<i64> = if merge_partial_days {
        tx.prepare(
            "SELECT DISTINCT ts FROM minute
             UNION SELECT DISTINCT ts FROM app_hour
             UNION SELECT DISTINCT ts FROM focus_hour",
        )?
        .query_map([], |r| r.get::<_, i64>(0))?
        .filter_map(Result::ok)
        .map(local_hour_bucket)
        .collect()
    } else {
        std::collections::HashSet::new()
    };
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
    let mut partial_day_hours: std::collections::HashMap<String, std::collections::HashSet<i64>> =
        std::collections::HashMap::new();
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
            ",wan_rx,wan_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms,coverage_secs,temp_samples,ping_samples,valid_mask,loss_pct,dns_avg_ms",
        ),
        (
            "srum_app_day",
            "day,app_key,app_name,rx_bytes,tx_bytes,screen_secs,energy_mwh",
            "",
        ),
        (
            "network_day",
            "day,network_key,is_wifi,rx,tx,wan_rx,wan_tx,metered_secs",
            "",
        ),
        (
            "battery_day",
            "day,min_health_pct,avg_health_pct,full_mwh,design_mwh,max_cycles,avg_discharge_w,samples",
            "",
        ),
        (
            "outage_events",
            "start_ts,end_ts,target,kind,loss_pct,detail",
            "",
        ),
        (
            "battery_sleep_sessions",
            "sleep_ts,wake_ts,duration_secs,start_mwh,end_mwh,start_pct,end_pct,avg_drain_w",
            "",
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
            ",visible_secs,bg_work_secs,remote_secs",
        ),
        (
            "focus_hour",
            "ts,day,active_secs,battery_secs,switches",
            ",visible_secs,bg_work_secs,remote_secs",
        ),
        (
            "app_focus_day",
            "day,app,active_secs,battery_secs,late_secs,switches,longest_streak_secs",
            ",visible_secs,bg_work_secs,minimized_secs,remote_secs",
        ),
        (
            "app_focus_hour",
            "ts,app,active_secs",
            ",visible_secs,bg_work_secs,minimized_secs,remote_secs",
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
        let columns = if v2 {
            // Earlier OmniMeter backups may predate newer optional columns.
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
            basic.to_owned()
        };
        let date = if table == "minute_samples" {
            "day"
        } else if extended && table == "minute" {
            "COALESCE((SELECT q.day FROM minute_samples q WHERE q.ts=minute.ts),date(ts,'unixepoch','localtime'))"
        } else if table == "outage_events" {
            "date(start_ts,'unixepoch','localtime')"
        } else if table == "battery_sleep_sessions" {
            "date(sleep_ts,'unixepoch','localtime')"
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
        let verb = if table == "focus_completion" || !opts.replace_existing {
            "INSERT OR IGNORE"
        } else {
            "INSERT"
        };
        let mut write = tx.prepare(&format!(
            "{verb} INTO {table}({columns}) VALUES({placeholders})"
        ))?;
        let is_day_rollup_table = matches!(
            table,
            "day"
                | "network_day"
                | "battery_day"
                | "app_day"
                | "focus_day"
                | "app_focus_day"
                | "context_focus_day"
                | "srum_app_day"
        );
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            let day: String = row.get(0)?;
            let is_partial_merge = if occupied.contains(&day) {
                if merge_partial_days
                    && !is_day_rollup_table
                    && days_with_granular.contains(&day)
                {
                    true
                } else {
                    continue;
                }
            } else {
                false
            };
            let mut values = (1..=count)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut row_hour_ts = None;
            if is_partial_merge {
                if let Some(rusqlite::types::Value::Integer(ts)) = values.first() {
                    let hour_ts = local_hour_bucket(*ts);
                    if occupied_hours.contains(&hour_ts) {
                        continue;
                    }
                    row_hour_ts = Some(hour_ts);
                } else {
                    continue;
                }
            }
            if app_table {
                let id = row.get::<_, i64>(2)?;
                values[1] = (*id_map
                    .get(&id)
                    .ok_or_else(|| io_error("Backup contains an unknown app identity"))?)
                .into();
            }
            let written = write.execute(rusqlite::params_from_iter(values))?;
            if written > 0 {
                if let Some(hour_ts) = row_hour_ts {
                    partial_day_hours
                        .entry(day.clone())
                        .or_default()
                        .insert(hour_ts);
                }
                imported_days.insert(day);
            }
        }
    }
    if merge_partial_days && !partial_day_hours.is_empty() {
        for (day, hours) in &partial_day_hours {
            for &h_ts in hours {
                let h_end = h_ts + 3600;
                tx.execute(
                    "INSERT INTO day(day,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_peak,gpu_peak,max_temp_c)
                     SELECT ?1, COALESCE(SUM(rx),0), COALESCE(SUM(tx),0), COALESCE(SUM(wan_rx),0), COALESCE(SUM(wan_tx),0),
                            COALESCE(MAX(peak_rx),0.0), COALESCE(MAX(peak_tx),0.0), COALESCE(MAX(cpu_peak),0.0),
                            COALESCE(MAX(gpu_peak),0.0), COALESCE(MAX(max_temp_c),0.0)
                     FROM minute WHERE ts >= ?2 AND ts < ?3 HAVING COUNT(*) > 0
                     ON CONFLICT(day) DO UPDATE SET
                       rx = day.rx + excluded.rx,
                       tx = day.tx + excluded.tx,
                       wan_rx = day.wan_rx + excluded.wan_rx,
                       wan_tx = day.wan_tx + excluded.wan_tx,
                       peak_rx = max(day.peak_rx, excluded.peak_rx),
                       peak_tx = max(day.peak_tx, excluded.peak_tx),
                       cpu_peak = max(day.cpu_peak, excluded.cpu_peak),
                       gpu_peak = max(day.gpu_peak, excluded.gpu_peak),
                       max_temp_c = max(day.max_temp_c, excluded.max_temp_c)",
                    params![day, h_ts, h_end],
                )?;
                tx.execute(
                    "INSERT INTO app_day(day,app,rx,tx,wan_rx,wan_tx,disk_read,disk_write)
                     SELECT ?1, app, SUM(rx), SUM(tx), SUM(wan_rx), SUM(wan_tx), SUM(disk_read), SUM(disk_write)
                     FROM app_hour WHERE ts >= ?2 AND ts < ?3
                     GROUP BY app
                     ON CONFLICT(day, app) DO UPDATE SET
                       rx = app_day.rx + excluded.rx,
                       tx = app_day.tx + excluded.tx,
                       wan_rx = app_day.wan_rx + excluded.wan_rx,
                       wan_tx = app_day.wan_tx + excluded.wan_tx,
                       disk_read = app_day.disk_read + excluded.disk_read,
                       disk_write = app_day.disk_write + excluded.disk_write",
                    params![day, h_ts, h_end],
                )?;
                tx.execute(
                    "INSERT INTO focus_day(day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs)
                     SELECT ?1, COALESCE(SUM(active_secs),0), COALESCE(SUM(visible_secs),0), COALESCE(SUM(bg_work_secs),0), 0, COALESCE(SUM(battery_secs),0), 0, COALESCE(SUM(remote_secs),0), COALESCE(SUM(switches),0), COALESCE(MAX(active_secs),0)
                     FROM focus_hour WHERE ts >= ?2 AND ts < ?3 HAVING COUNT(*) > 0
                     ON CONFLICT(day) DO UPDATE SET
                       active_secs = focus_day.active_secs + excluded.active_secs,
                       visible_secs = focus_day.visible_secs + excluded.visible_secs,
                       bg_work_secs = focus_day.bg_work_secs + excluded.bg_work_secs,
                       battery_secs = focus_day.battery_secs + excluded.battery_secs,
                       remote_secs = focus_day.remote_secs + excluded.remote_secs,
                       switches = focus_day.switches + excluded.switches",
                    params![day, h_ts, h_end],
                )?;
                tx.execute(
                    "INSERT INTO app_focus_day(day,app,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs)
                     SELECT ?1, app, SUM(active_secs), SUM(visible_secs), SUM(bg_work_secs), SUM(minimized_secs), 0, 0, SUM(remote_secs), 0, MAX(active_secs)
                     FROM app_focus_hour WHERE ts >= ?2 AND ts < ?3
                     GROUP BY app
                     ON CONFLICT(day, app) DO UPDATE SET
                       active_secs = app_focus_day.active_secs + excluded.active_secs,
                       visible_secs = app_focus_day.visible_secs + excluded.visible_secs,
                       bg_work_secs = app_focus_day.bg_work_secs + excluded.bg_work_secs,
                       minimized_secs = app_focus_day.minimized_secs + excluded.minimized_secs,
                       remote_secs = app_focus_day.remote_secs + excluded.remote_secs",
                    params![day, h_ts, h_end],
                )?;
                tx.execute(
                    "INSERT INTO context_focus_day(day,app,context,active_secs,visible_secs,bg_audio_secs,foreground_secs,switches)
                     SELECT ?1, app, context, SUM(active_secs), SUM(visible_secs), SUM(bg_audio_secs), SUM(foreground_secs), SUM(switches)
                     FROM context_focus_hour WHERE ts >= ?2 AND ts < ?3
                     GROUP BY app, context
                     ON CONFLICT(day, app, context) DO UPDATE SET
                       active_secs = context_focus_day.active_secs + excluded.active_secs,
                       visible_secs = context_focus_day.visible_secs + excluded.visible_secs,
                       bg_audio_secs = context_focus_day.bg_audio_secs + excluded.bg_audio_secs,
                       foreground_secs = context_focus_day.foreground_secs + excluded.foreground_secs,
                       switches = context_focus_day.switches + excluded.switches",
                    params![day, h_ts, h_end],
                )?;
            }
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
pub(crate) fn import_legacy_from_path(
    dst: &mut Connection,
    src_path: &Path,
) -> rusqlite::Result<bool> {
    if !src_path.exists() {
        return Ok(false);
    }
    restore_archive(
        dst,
        src_path,
        RestoreOptions {
            replace_existing: false,
            merge_missing_hours: false,
        },
        true,
    )
    .map(|_| true)
}
