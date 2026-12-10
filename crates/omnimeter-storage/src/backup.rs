use crate::models::io_error;
use crate::schema::{open_readonly, table_has_column};
use chrono::Local;
use rusqlite::{Connection, params};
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

pub fn run_scheduled_backup(
    src_db: &Path,
    dir: &Path,
    keep: usize,
) -> rusqlite::Result<PathBuf> {
    std::fs::create_dir_all(dir).map_err(io_error)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut dst = dir.join(format!("omnimeter-backup-{stamp}.db"));
    let mut seq = 1u32;
    while dst.exists() {
        dst = dir.join(format!("omnimeter-backup-{stamp}_{seq:02}.db"));
        seq += 1;
    }
    backup_to_path(src_db, &dst)?;
    let _ = prune_rotated_entries(dir, "omnimeter-backup-", Some("db"), false, keep.max(1));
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
        "SELECT day FROM day
         UNION SELECT day FROM app_day
         UNION SELECT date(ts,'unixepoch','localtime') FROM app_hour
         UNION SELECT COALESCE(q.day,date(m.ts,'unixepoch','localtime')) FROM minute m LEFT JOIN minute_samples q USING(ts)
         UNION SELECT day FROM minute_samples
         UNION SELECT day FROM focus_day
         UNION SELECT day FROM focus_hour
         UNION SELECT date(ts,'unixepoch','localtime') FROM app_focus_hour
         UNION SELECT day FROM context_focus_day
         UNION SELECT date(ts,'unixepoch','localtime') FROM context_focus_hour
         UNION SELECT date(ts,'unixepoch','localtime') FROM alert_events
         UNION SELECT date(ts,'unixepoch','localtime') FROM focus_completion"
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
pub(crate) fn import_legacy_from_path(dst: &mut Connection, src_path: &Path) -> rusqlite::Result<bool> {
    if !src_path.exists() {
        return Ok(false);
    }
    restore_archive(dst, src_path, false, true).map(|_| true)
}

