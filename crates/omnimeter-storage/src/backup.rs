use crate::models::io_error;
use crate::schema::{open_readonly, table_has_column};
use chrono::Local;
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

/// A merge imports whole missing local days. Existing days win as a unit, including
/// days whose detailed rows have expired but whose rollup remains.
/// Automatically writes a verified pre-restore safety snapshot before mutating an on-disk target DB.
pub fn restore_from_path(
    dst: &mut Connection,
    src_path: &Path,
    replace_existing: bool,
) -> rusqlite::Result<RestoreSummary> {
    restore_archive(dst, src_path, replace_existing, false)
}

/// Restores either a plain SQLite backup or an encrypted `.ombak` (passphrase or Windows DPAPI).
pub fn restore_encrypted_from_path(
    dst: &mut Connection,
    src_path: &Path,
    passphrase: Option<&str>,
    replace_existing: bool,
) -> rusqlite::Result<RestoreSummary> {
    let raw = std::fs::read(src_path).map_err(io_error)?;
    if !omnimeter_core::security::is_encrypted_backup_header(&raw) {
        return restore_from_path(dst, src_path, replace_existing);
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
    restore_from_path(dst, &path, replace_existing)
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
    let _ = create_pre_restore_snapshot(dst)?;
    let tx = dst.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if replace_existing {
        tx.execute_batch(
            "DELETE FROM minute; DELETE FROM minute_samples; DELETE FROM day; DELETE FROM app_hour; DELETE FROM app_day;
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
         UNION SELECT date(sleep_ts,'unixepoch','localtime') FROM battery_sleep_sessions
         UNION SELECT day FROM srum_app_day"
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
            ",wan_rx,wan_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms,loss_pct,dns_avg_ms",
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
        let verb = if table == "focus_completion" || !replace_existing {
            "INSERT OR IGNORE"
        } else {
            "INSERT"
        };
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
pub(crate) fn import_legacy_from_path(
    dst: &mut Connection,
    src_path: &Path,
) -> rusqlite::Result<bool> {
    if !src_path.exists() {
        return Ok(false);
    }
    restore_archive(dst, src_path, false, true).map(|_| true)
}
