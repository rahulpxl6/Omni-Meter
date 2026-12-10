use crate::models::{io_error, AlertEventRow, AppMinute, FocusMinute, MinuteRecord, WriteMsg};
use crate::queries::day_key;
use crate::schema::open_writer;
use chrono::Local;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
fn finite_non_neg_f64(v: f64) -> f64 {
    if v.is_finite() && v >= 0.0 { v } else { 0.0 }
}

fn finite_non_neg_f32(v: f32) -> f32 {
    if v.is_finite() && v >= 0.0 { v } else { 0.0 }
}

pub fn write_minute(c: &mut Connection, r: &MinuteRecord) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    write_minute_rows(&tx, r)?;
    tx.commit()
}

pub(crate) fn write_minute_rows(tx: &Connection, r: &MinuteRecord) -> rusqlite::Result<()> {
    let peak_rx = finite_non_neg_f64(r.peak_rx);
    let peak_tx = finite_non_neg_f64(r.peak_tx);
    let cpu_avg = finite_non_neg_f32(r.cpu_avg);
    let cpu_peak = finite_non_neg_f32(r.cpu_peak);
    let gpu_peak = finite_non_neg_f32(r.gpu_peak);
    let max_temp_c = finite_non_neg_f32(r.max_temp_c);
    let ping_avg_ms = finite_non_neg_f32(r.ping_avg_ms);
    let ping_p95_ms = finite_non_neg_f32(r.ping_p95_ms);
    {
        let mut st_m = tx.prepare_cached(
            "INSERT INTO minute(ts,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
             ON CONFLICT(ts) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               peak_rx=max(peak_rx,excluded.peak_rx), peak_tx=max(peak_tx,excluded.peak_tx),
               cpu_peak=max(cpu_peak,excluded.cpu_peak),
               ram_peak_bytes=max(ram_peak_bytes,excluded.ram_peak_bytes),
               gpu_peak=max(gpu_peak,excluded.gpu_peak), max_temp_c=max(max_temp_c,excluded.max_temp_c),
               ping_p95_ms=max(ping_p95_ms,excluded.ping_p95_ms)",
        )?;
        st_m.execute(params![
            r.ts,
            r.rx as i64,
            r.tx as i64,
            r.wan_rx as i64,
            r.wan_tx as i64,
            peak_rx,
            peak_tx,
            cpu_avg,
            cpu_peak,
            r.ram_peak_bytes as i64,
            gpu_peak,
            max_temp_c,
            ping_avg_ms,
            ping_p95_ms,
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
                    f64::from(cpu_avg) * f64::from(r.cpu_sample_count),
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
            tx.execute(
                "UPDATE minute SET cpu_avg=(SELECT CASE WHEN cpu_samples>0 THEN cpu_sum/cpu_samples ELSE 0 END FROM minute_samples WHERE ts=?1),
                 ping_avg_ms=?2,ping_p95_ms=?3 WHERE ts=?1",
                params![r.ts, finite_non_neg_f32(mean), finite_non_neg_f32(p95)],
            )?;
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
            peak_rx,
            peak_tx,
            cpu_peak,
            gpu_peak,
            max_temp_c,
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

pub(crate) fn write_app_rows(tx: &Connection, m: &AppMinute) -> rusqlite::Result<()> {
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

pub(crate) fn write_focus_rows(tx: &Connection, f: &FocusMinute) -> rusqlite::Result<()> {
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
pub(crate) fn write_bucket(
    conn: &mut Connection,
    minute: &MinuteRecord,
    apps: &AppMinute,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    write_minute_rows(&tx, minute)?;
    write_app_rows(&tx, apps)?;
    tx.commit()
}

fn prune_context_history_in(c: &Connection, keep_days: u32) -> rusqlite::Result<usize> {
    let first_day =
        Local::now().date_naive() - chrono::Duration::days(i64::from(keep_days.saturating_sub(1)));
    let cutoff = day_key(first_day);
    let daily = c.execute("DELETE FROM context_focus_day WHERE day < ?1", [&cutoff])?;
    let hourly = c.execute(
        "DELETE FROM context_focus_hour WHERE date(ts,'unixepoch','localtime') < ?1",
        [&cutoff],
    )?;
    Ok(daily + hourly)
}

pub fn prune(c: &Connection, keep_days: u32, context_days: Option<u32>) -> rusqlite::Result<usize> {
    let cutoff = Local::now().timestamp() - keep_days as i64 * 86_400;
    let day_keep = keep_days.max(365).saturating_mul(3);
    let cutoff_day = day_key(
        Local::now().date_naive() - chrono::Duration::days(day_keep as i64),
    );
    let tx = c.unchecked_transaction()?;
    let mut removed = tx.execute(
        "DELETE FROM committed_bucket WHERE ts < ?1",
        params![cutoff],
    )?;
    removed += tx.execute("DELETE FROM app_hour WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM alert_events WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM minute WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute("DELETE FROM app_day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute("DELETE FROM focus_hour WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM app_focus_hour WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM focus_day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute(
        "DELETE FROM focus_completion WHERE date(ts,'unixepoch','localtime') < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM app_focus_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    if let Some(context_days) = context_days {
        removed += prune_context_history_in(&tx, context_days)?;
    } else {
        // Existing profiles keep the retention policy they already had until a separate
        // title-history duration is selected.
        removed += tx.execute(
            "DELETE FROM context_focus_day WHERE day < ?1",
            params![cutoff_day],
        )?;
        removed += tx.execute(
            "DELETE FROM context_focus_hour WHERE ts < ?1",
            params![cutoff],
        )?;
    }
    tx.execute(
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
    )?;
    tx.commit()?;
    let _ = c.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
    Ok(removed)
}

pub fn prune_context_history(c: &Connection, keep_days: u32) -> rusqlite::Result<usize> {
    let tx = c.unchecked_transaction()?;
    let removed = prune_context_history_in(&tx, keep_days)?;
    tx.commit()?;
    Ok(removed)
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

/// The writer retains failed records on disk. The bounded RAM queue is used only
/// while the filesystem itself cannot accept a journal record.
#[derive(Clone)]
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
    pub fn try_send_msg(&self, msg: WriteMsg) -> std::result::Result<(), Box<mpsc::TrySendError<WriteMsg>>> {
        self.sender.try_send(msg).map_err(Box::new)
    }
    pub fn status(&self) -> u32 {
        self.status.load(std::sync::atomic::Ordering::Acquire)
    }
}

// The untagged traffic tuple remains compatible with journals made by older releases.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum PendingBucket<'a> {
    Traffic(
        std::borrow::Cow<'a, MinuteRecord>,
        std::borrow::Cow<'a, AppMinute>,
    ),
    Focus(std::borrow::Cow<'a, FocusMinute>),
}

pub(crate) fn stage_bucket(directory: &Path, bucket: &PendingBucket<'_>) -> rusqlite::Result<()> {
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

pub(crate) fn drain_buckets(conn: &mut Connection, directory: &Path) -> rusqlite::Result<usize> {
    if !directory.exists() {
        return Ok(0);
    }
    let mut damaged = 0;
    for entry in std::fs::read_dir(directory).map_err(io_error)? {
        let path = entry.map_err(io_error)?.path();
        if path.extension().is_some_and(|e| e == "invalid") {
            let expired = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(14 * 86_400));
            if expired {
                let _ = std::fs::remove_file(&path);
            } else {
                damaged += 1;
            }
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
            let mut pending_meta: Vec<(String, String)> = Vec::new();
            let mut retention = None;
            let mut acknowledgements = Vec::new();
            let mut history_clears = Vec::new();
            let mut last_checkpoint = std::time::Instant::now();
            let mut disconnected = false;
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(WriteMsg::Bucket(minute, apps)) => unsaved.push_back((minute, apps)),
                    Ok(WriteMsg::Focus(focus)) => pending_focus.push_back(focus),
                    Ok(WriteMsg::Alert(ev)) => pending_alerts.push_back(ev),
                    Ok(WriteMsg::SetMeta(k, v)) => pending_meta.push((k, v)),
                    Ok(WriteMsg::Prune {
                        keep_days,
                        context_days,
                    }) => retention = Some((keep_days, context_days)),
                    Ok(WriteMsg::ClearHistory { titles_only, ack }) => {
                        history_clears.push((titles_only, ack))
                    }
                    Ok(WriteMsg::Flush(ack)) => acknowledgements.push(ack),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        disconnected = true;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                while let Ok(extra) = rx.try_recv() {
                    match extra {
                        WriteMsg::Bucket(minute, apps) => unsaved.push_back((minute, apps)),
                        WriteMsg::Focus(focus) => pending_focus.push_back(focus),
                        WriteMsg::Alert(ev) => pending_alerts.push_back(ev),
                        WriteMsg::SetMeta(k, v) => pending_meta.push((k, v)),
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
                        while let Some((k, v)) = pending_meta.first().cloned() {
                            crate::schema::set_meta(db, &k, &v)?;
                            pending_meta.remove(0);
                        }
                        if let Some((days, context_days)) = retention {
                            prune(db, days, context_days)?;
                            retention = None;
                            last_checkpoint = std::time::Instant::now();
                        }
                        for (titles_only, ack) in history_clears.drain(..) {
                            let result = if titles_only {
                                clear_context_history(db)
                            } else {
                                clear_history(db)
                            };
                            let _ = ack.send(result.map_err(|error| error.to_string()));
                        }
                        if disconnected || last_checkpoint.elapsed() >= Duration::from_secs(300) {
                            let mode = if disconnected {
                                "PRAGMA wal_checkpoint(TRUNCATE);"
                            } else {
                                "PRAGMA wal_checkpoint(PASSIVE);"
                            };
                            let _ = db.execute_batch(mode);
                            last_checkpoint = std::time::Instant::now();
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
                    if disconnected || unsaved.len() + pending_focus.len() < 120 {
                        break;
                    }
                    // Filesystem unavailable. Apply backpressure instead of dropping minutes or
                    // allowing the in-memory backlog to grow without a bound.
                    std::thread::sleep(Duration::from_secs(2));
                }
                if disconnected {
                    break;
                }
            }
        })
        .expect("spawn omnimeter-tsdb");
    HistoryWriter { sender: tx, status }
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
pub fn clear_alert_events(c: &Connection) -> rusqlite::Result<()> {
    c.execute("DELETE FROM alert_events", [])?;
    Ok(())
}

