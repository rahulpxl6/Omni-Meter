use crate::models::{
    io_error, AlertEventRow, AppMinute, BatterySample, BatterySleepSessionRow, FocusMinute,
    MinuteRecord, OutageEventRow, WriteMsg,
};
use crate::queries::day_key;
use crate::schema::open_writer;
use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
fn finite_non_neg_f64(v: f64) -> f64 {
    if v.is_finite() && v >= 0.0 {
        v
    } else {
        0.0
    }
}

fn finite_non_neg_f32(v: f32) -> f32 {
    if v.is_finite() && v >= 0.0 {
        v
    } else {
        0.0
    }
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
    let loss_pct = finite_non_neg_f32(r.loss_pct).min(100.0);
    let dns_avg_ms = finite_non_neg_f32(r.dns_avg_ms);
    {
        let mut st_m = tx.prepare_cached(
            "INSERT INTO minute(ts,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms,coverage_secs,temp_samples,ping_samples,valid_mask,loss_pct,dns_avg_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
             ON CONFLICT(ts) DO UPDATE SET
               rx=rx+excluded.rx, tx=tx+excluded.tx,
               wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
               peak_rx=max(peak_rx,excluded.peak_rx), peak_tx=max(peak_tx,excluded.peak_tx),
               cpu_peak=max(cpu_peak,excluded.cpu_peak),
               ram_peak_bytes=max(ram_peak_bytes,excluded.ram_peak_bytes),
               gpu_peak=max(gpu_peak,excluded.gpu_peak), max_temp_c=max(max_temp_c,excluded.max_temp_c),
               ping_p95_ms=max(ping_p95_ms,excluded.ping_p95_ms),
               coverage_secs=coverage_secs+excluded.coverage_secs,
               temp_samples=temp_samples+excluded.temp_samples,
               ping_samples=ping_samples+excluded.ping_samples,
               valid_mask=valid_mask|excluded.valid_mask,
               loss_pct=CASE WHEN excluded.ping_samples > 0 THEN (loss_pct * ping_samples + excluded.loss_pct * excluded.ping_samples) / (ping_samples + excluded.ping_samples) ELSE loss_pct END,
               dns_avg_ms=CASE WHEN excluded.dns_avg_ms > 0 AND dns_avg_ms > 0 THEN (dns_avg_ms + excluded.dns_avg_ms) * 0.5 WHEN excluded.dns_avg_ms > 0 THEN excluded.dns_avg_ms ELSE dns_avg_ms END",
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
            r.sample_count as i64,
            r.temp_sample_count as i64,
            r.ping_sample_count as i64,
            r.valid_mask as i64,
            loss_pct,
            dns_avg_ms,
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

        let net_key = r.network_key.trim();
        if !net_key.is_empty() && (r.rx + r.tx > 0 || r.network_metered) {
            let metered_secs = if r.network_metered {
                i64::from(r.sample_count)
            } else {
                0
            };
            let mut st_nd = tx.prepare_cached(
                "INSERT INTO network_day(day,network_key,is_wifi,rx,tx,wan_rx,wan_tx,metered_secs)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT(day,network_key) DO UPDATE SET
                   is_wifi=max(is_wifi,excluded.is_wifi),
                   rx=rx+excluded.rx, tx=tx+excluded.tx,
                   wan_rx=wan_rx+excluded.wan_rx, wan_tx=wan_tx+excluded.wan_tx,
                   metered_secs=metered_secs+excluded.metered_secs",
            )?;
            st_nd.execute(params![
                r.day,
                net_key,
                i32::from(r.network_is_wifi),
                r.rx as i64,
                r.tx as i64,
                r.wan_rx as i64,
                r.wan_tx as i64,
                metered_secs,
            ])?;
        }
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
    if f.active_secs == 0
        && f.idle_secs == 0
        && f.switches == 0
        && f.apps.is_empty()
        && f.contexts.is_empty()
    {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO focus_day(day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
         ON CONFLICT(day) DO UPDATE SET
           active_secs=active_secs+excluded.active_secs,
           visible_secs=visible_secs+excluded.visible_secs,
           bg_work_secs=bg_work_secs+excluded.bg_work_secs,
           idle_secs=idle_secs+excluded.idle_secs,
           battery_secs=battery_secs+excluded.battery_secs,
           late_secs=late_secs+excluded.late_secs,
           remote_secs=remote_secs+excluded.remote_secs,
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
            f.remote_secs as i64,
            f.switches as i64,
            f.longest_streak_secs as i64,
        ],
    )?;
    if f.active_secs > 0
        || f.visible_secs > 0
        || f.bg_work_secs > 0
        || f.remote_secs > 0
        || f.switches > 0
    {
        tx.execute(
            "INSERT INTO focus_hour(ts,day,active_secs,visible_secs,bg_work_secs,battery_secs,remote_secs,switches)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(ts) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_work_secs=bg_work_secs+excluded.bg_work_secs,
               battery_secs=battery_secs+excluded.battery_secs,
               remote_secs=remote_secs+excluded.remote_secs,
               switches=switches+excluded.switches",
            params![
                f.hour,
                f.day,
                f.active_secs as i64,
                f.visible_secs as i64,
                f.bg_work_secs as i64,
                f.battery_secs as i64,
                f.remote_secs as i64,
                f.switches as i64,
            ],
        )?;
    }
    {
        let mut st_find = tx.prepare_cached("SELECT id FROM app WHERE key=?1")?;
        let mut st_ins =
            tx.prepare_cached("INSERT OR IGNORE INTO app(key,name,file) VALUES(?1,?2,?3)")?;
        let mut st_afh = tx.prepare_cached(
            "INSERT INTO app_focus_hour(ts,app,active_secs,visible_secs,bg_work_secs,minimized_secs,remote_secs) VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(ts,app) DO UPDATE SET
               active_secs=active_secs+excluded.active_secs,
               visible_secs=visible_secs+excluded.visible_secs,
               bg_work_secs=bg_work_secs+excluded.bg_work_secs,
               minimized_secs=minimized_secs+excluded.minimized_secs,
               remote_secs=remote_secs+excluded.remote_secs",
        )?;
        let mut st_afd = tx.prepare_cached(
            "INSERT INTO app_focus_day(day,app,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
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
                || a.remote_secs > 0
                || a.switches > 0
        }) {
            let id = resolve_app_id(&mut st_find, &mut st_ins, &a.key, &a.name, &a.file)?;
            if a.active_secs > 0
                || a.visible_secs > 0
                || a.bg_work_secs > 0
                || a.minimized_secs > 0
                || a.remote_secs > 0
            {
                st_afh.execute(params![
                    f.hour,
                    id,
                    a.active_secs as i64,
                    a.visible_secs as i64,
                    a.bg_work_secs as i64,
                    a.minimized_secs as i64,
                    a.remote_secs as i64,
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
                a.remote_secs as i64,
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

pub fn prune(
    c: &Connection,
    keep_days: u32,
    hourly_days: u32,
    context_days: Option<u32>,
) -> rusqlite::Result<usize> {
    let now = Local::now();
    let cutoff = now.timestamp() - keep_days as i64 * 86_400;
    let hourly_keep = hourly_days.max(keep_days);
    let hourly_cutoff = now.timestamp() - hourly_keep as i64 * 86_400;
    let day_keep = hourly_keep.max(365).saturating_mul(3);
    let cutoff_day = day_key(now.date_naive() - chrono::Duration::days(day_keep as i64));
    let tx = c.unchecked_transaction()?;
    let mut removed = tx.execute(
        "DELETE FROM committed_bucket WHERE ts < ?1",
        params![cutoff],
    )?;
    removed += tx.execute("DELETE FROM app_hour WHERE ts < ?1", params![hourly_cutoff])?;
    removed += tx.execute(
        "DELETE FROM alert_events WHERE ts < ?1",
        params![hourly_cutoff],
    )?;
    removed += tx.execute("DELETE FROM minute WHERE ts < ?1", params![cutoff])?;
    removed += tx.execute("DELETE FROM day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute("DELETE FROM app_day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute(
        "DELETE FROM srum_app_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM focus_hour WHERE ts < ?1",
        params![hourly_cutoff],
    )?;
    removed += tx.execute(
        "DELETE FROM app_focus_hour WHERE ts < ?1",
        params![hourly_cutoff],
    )?;
    removed += tx.execute("DELETE FROM focus_day WHERE day < ?1", params![cutoff_day])?;
    removed += tx.execute(
        "DELETE FROM focus_completion WHERE date(ts,'unixepoch','localtime') < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM app_focus_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM battery_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM network_day WHERE day < ?1",
        params![cutoff_day],
    )?;
    removed += tx.execute(
        "DELETE FROM outage_events WHERE start_ts < ?1",
        params![hourly_cutoff],
    )?;
    removed += tx.execute(
        "DELETE FROM battery_sleep_sessions WHERE sleep_ts < ?1",
        params![hourly_cutoff],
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
            params![hourly_cutoff],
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
         DELETE FROM srum_app_day;
         DELETE FROM battery_day;
         DELETE FROM network_day;
         DELETE FROM outage_events;
         DELETE FROM battery_sleep_sessions;
         COMMIT;",
    )
}

pub fn clear_srum_history(c: &Connection) -> rusqlite::Result<()> {
    c.execute("DELETE FROM srum_app_day", [])?;
    Ok(())
}

pub fn upsert_srum_records(
    c: &mut Connection,
    rows: &[omnimeter_core::srum::SrumAppDayRecord],
) -> rusqlite::Result<usize> {
    let tx = c.transaction()?;
    let mut written = 0usize;
    {
        let mut st = tx.prepare_cached(
            "INSERT INTO srum_app_day(day,app_key,app_name,rx_bytes,tx_bytes,screen_secs,energy_mwh)
             VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(day,app_key) DO UPDATE SET
               app_name=excluded.app_name,
               rx_bytes=max(rx_bytes, excluded.rx_bytes),
               tx_bytes=max(tx_bytes, excluded.tx_bytes),
               screen_secs=max(screen_secs, excluded.screen_secs),
               energy_mwh=max(energy_mwh, excluded.energy_mwh)",
        )?;
        for r in rows {
            written += st.execute(params![
                r.date,
                r.app_key,
                r.app_name,
                r.rx_bytes as i64,
                r.tx_bytes as i64,
                r.screen_secs as i64,
                r.energy_mwh as i64,
            ])?;
        }
    }
    tx.commit()?;
    Ok(written)
}

pub fn upsert_battery_day(c: &Connection, b: &BatterySample) -> rusqlite::Result<()> {
    if b.day.trim().is_empty() || !b.health_pct.is_finite() || b.health_pct <= 0.0 {
        return Ok(());
    }
    let discharge = finite_non_neg_f32(b.discharge_w) as f64;
    let health = finite_non_neg_f32(b.health_pct) as f64;
    let discharge_n: i64 = if discharge > 0.0 { 1 } else { 0 };
    c.execute(
        "INSERT INTO battery_day(day,min_health_pct,avg_health_pct,full_mwh,design_mwh,max_cycles,avg_discharge_w,samples,discharge_samples)
         VALUES(?1,?2,?2,?3,?4,?5,?6,1,?7)
         ON CONFLICT(day) DO UPDATE SET
           min_health_pct = min(min_health_pct, excluded.min_health_pct),
           avg_health_pct = (avg_health_pct * samples + excluded.avg_health_pct) / (samples + 1),
           full_mwh = CASE WHEN excluded.full_mwh > 0 THEN excluded.full_mwh ELSE full_mwh END,
           design_mwh = CASE WHEN excluded.design_mwh > 0 THEN excluded.design_mwh ELSE design_mwh END,
           max_cycles = max(max_cycles, excluded.max_cycles),
           avg_discharge_w = CASE WHEN excluded.avg_discharge_w > 0 THEN (avg_discharge_w * discharge_samples + excluded.avg_discharge_w) / (discharge_samples + 1) ELSE avg_discharge_w END,
           discharge_samples = discharge_samples + excluded.discharge_samples,
           samples = samples + 1",
        params![
            b.day,
            health,
            b.full_mwh as i64,
            b.design_mwh as i64,
            b.cycles as i64,
            discharge,
            discharge_n,
        ],
    )?;
    Ok(())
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
    pub fn try_send_msg(
        &self,
        msg: WriteMsg,
    ) -> std::result::Result<(), Box<mpsc::TrySendError<WriteMsg>>> {
        self.sender.try_send(msg).map_err(Box::new)
    }
    pub fn status(&self) -> u32 {
        self.status.load(std::sync::atomic::Ordering::Acquire)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "pending_kind", rename_all = "snake_case")]
pub(crate) enum PendingAux<'a> {
    Battery {
        payload: std::borrow::Cow<'a, BatterySample>,
    },
    Sleep {
        payload: std::borrow::Cow<'a, BatterySleepSessionRow>,
    },
    Outage {
        payload: std::borrow::Cow<'a, OutageEventRow>,
    },
    Alert {
        payload: std::borrow::Cow<'a, AlertEventRow>,
    },
    Meta {
        key: std::borrow::Cow<'a, str>,
        val: std::borrow::Cow<'a, str>,
    },
}

// The untagged traffic tuple remains compatible with journals made by older releases.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum PendingBucket<'a> {
    Aux(PendingAux<'a>),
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
    let mut committed_paths: Vec<PathBuf> = Vec::new();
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
                // Preserve the original bytes for recovery; disambiguate if `.invalid` already exists so draining never stalls.
                let mut quarantine = path.with_extension("invalid");
                if quarantine.exists() {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("bucket");
                    let stamp = Local::now().timestamp_millis();
                    let mut seq = 1u32;
                    loop {
                        let cand = directory.join(format!("{stem}.{stamp}.{seq}.invalid"));
                        if !cand.exists() {
                            quarantine = cand;
                            break;
                        }
                        seq += 1;
                    }
                }
                std::fs::rename(&path, &quarantine).map_err(io_error)?;
                log_writer_diagnostic(
                    &quarantine,
                    &format!(
                        "History record needs recovery {}: {error}",
                        quarantine.display()
                    ),
                );
                damaged += 1;
                continue;
            }
        };
        let ts = match &bucket {
            PendingBucket::Traffic(minute, _) => minute.ts,
            PendingBucket::Focus(focus) => focus.hour,
            PendingBucket::Aux(aux) => match aux {
                PendingAux::Sleep { payload } => payload.sleep_ts,
                PendingAux::Outage { payload } => payload.start_ts,
                PendingAux::Alert { payload } => payload.ts,
                PendingAux::Battery { .. } | PendingAux::Meta { .. } => Local::now().timestamp(),
            },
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
                PendingBucket::Aux(aux) => match aux {
                    PendingAux::Battery { payload } => upsert_battery_day(&tx, &payload)?,
                    PendingAux::Sleep { payload } => insert_battery_sleep_session(&tx, &payload)?,
                    PendingAux::Outage { payload } => insert_outage_event(&tx, &payload)?,
                    PendingAux::Alert { payload } => insert_alert_event(&tx, &payload)?,
                    PendingAux::Meta { key, val } => crate::schema::set_meta(&tx, &key, &val)?,
                },
            }
        }
        tx.commit()?;
        committed_paths.push(path);
    }
    if !committed_paths.is_empty() {
        // Flush WAL frames cleanly to disk before removing pending `.json` journals (`synchronous=NORMAL` durability guarantee).
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")?;
        for path in committed_paths {
            std::fs::remove_file(path).map_err(io_error)?;
        }
    }
    Ok(damaged)
}

pub fn spawn_writer(path: PathBuf) -> HistoryWriter {
    use std::sync::atomic::{AtomicU32, Ordering};
    let log_scope = path.clone();
    let (tx, rx) = mpsc::sync_channel::<WriteMsg>(16);
    let status = std::sync::Arc::new(AtomicU32::new(0));
    let health = status.clone();
    let spawn_res = std::thread::Builder::new()
        .name("omnimeter-tsdb".into())
        .spawn(move || {
            const MAX_BACKLOG: usize = 1440;
            fn push_capped<T>(q: &mut std::collections::VecDeque<T>, item: T) {
                if q.len() >= MAX_BACKLOG {
                    q.pop_front();
                }
                q.push_back(item);
            }
            let directory = path.with_extension("pending");
            let mut conn = None;
            let mut unsaved = std::collections::VecDeque::new();
            let mut pending_focus = std::collections::VecDeque::new();
            let mut pending_battery = std::collections::VecDeque::new();
            let mut pending_sleep = std::collections::VecDeque::new();
            let mut pending_outages = std::collections::VecDeque::new();
            let mut pending_alerts = std::collections::VecDeque::new();
            let mut pending_meta: std::collections::VecDeque<(String, String)> =
                std::collections::VecDeque::new();
            let mut retention: Option<(u32, u32, Option<u32>)> = None;
            fn merge_retention(
                slot: &mut Option<(u32, u32, Option<u32>)>,
                keep_days: u32,
                hourly_days: u32,
                context_days: Option<u32>,
            ) {
                *slot = Some(match *slot {
                    Some(prev) => (
                        prev.0.min(keep_days),
                        prev.1.min(hourly_days),
                        match (prev.2, context_days) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        },
                    ),
                    None => (keep_days, hourly_days, context_days),
                });
            }
            let mut acknowledgements = Vec::new();
            let mut history_clears = Vec::new();
            let mut last_checkpoint = std::time::Instant::now();
            let mut disconnected = false;
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(WriteMsg::Bucket(minute, apps)) => {
                        push_capped(&mut unsaved, (minute, apps));
                    }
                    Ok(WriteMsg::Focus(focus)) => {
                        push_capped(&mut pending_focus, focus);
                    }
                    Ok(WriteMsg::Battery(b)) => push_capped(&mut pending_battery, b),
                    Ok(WriteMsg::SleepDrain(s)) => push_capped(&mut pending_sleep, s),
                    Ok(WriteMsg::Outage(o)) => push_capped(&mut pending_outages, o),
                    Ok(WriteMsg::Alert(ev)) => push_capped(&mut pending_alerts, ev),
                    Ok(WriteMsg::SetMeta(k, v)) => push_capped(&mut pending_meta, (k, v)),
                    Ok(WriteMsg::Prune {
                        keep_days,
                        hourly_days,
                        context_days,
                    }) => {
                        merge_retention(&mut retention, keep_days, hourly_days, context_days);
                    }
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
                        WriteMsg::Bucket(minute, apps) => {
                            push_capped(&mut unsaved, (minute, apps));
                        }
                        WriteMsg::Focus(focus) => {
                            push_capped(&mut pending_focus, focus);
                        }
                        WriteMsg::Battery(b) => push_capped(&mut pending_battery, b),
                        WriteMsg::SleepDrain(s) => push_capped(&mut pending_sleep, s),
                        WriteMsg::Outage(o) => push_capped(&mut pending_outages, o),
                        WriteMsg::Alert(ev) => push_capped(&mut pending_alerts, ev),
                        WriteMsg::SetMeta(k, v) => push_capped(&mut pending_meta, (k, v)),
                        WriteMsg::Prune {
                            keep_days,
                            hourly_days,
                            context_days,
                        } => {
                            merge_retention(&mut retention, keep_days, hourly_days, context_days);
                        }
                        WriteMsg::ClearHistory { titles_only, ack } => {
                            history_clears.push((titles_only, ack))
                        }
                        WriteMsg::Flush(ack) => acknowledgements.push(ack),
                    }
                }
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
                    while let Some(bat) = pending_battery.front() {
                        stage_bucket(
                            &directory,
                            &PendingBucket::Aux(PendingAux::Battery {
                                payload: std::borrow::Cow::Borrowed(bat),
                            }),
                        )?;
                        pending_battery.pop_front();
                    }
                    while let Some(sd) = pending_sleep.front() {
                        stage_bucket(
                            &directory,
                            &PendingBucket::Aux(PendingAux::Sleep {
                                payload: std::borrow::Cow::Borrowed(sd),
                            }),
                        )?;
                        pending_sleep.pop_front();
                    }
                    while let Some(out) = pending_outages.front() {
                        stage_bucket(
                            &directory,
                            &PendingBucket::Aux(PendingAux::Outage {
                                payload: std::borrow::Cow::Borrowed(out),
                            }),
                        )?;
                        pending_outages.pop_front();
                    }
                    while let Some(ev) = pending_alerts.front() {
                        stage_bucket(
                            &directory,
                            &PendingBucket::Aux(PendingAux::Alert {
                                payload: std::borrow::Cow::Borrowed(ev),
                            }),
                        )?;
                        pending_alerts.pop_front();
                    }
                    while let Some((k, v)) = pending_meta.front() {
                        stage_bucket(
                            &directory,
                            &PendingBucket::Aux(PendingAux::Meta {
                                key: std::borrow::Cow::Borrowed(k.as_str()),
                                val: std::borrow::Cow::Borrowed(v.as_str()),
                            }),
                        )?;
                        pending_meta.pop_front();
                    }
                    if conn.is_none() {
                        conn = Some(open_writer(&path)?);
                    }
                    let db = conn
                        .as_mut()
                        .ok_or_else(|| io_error("writer connection lost"))?;
                    let damaged = drain_buckets(db, &directory)?;
                    if let Some((days, hourly_days, context_days)) = retention {
                        prune(db, days, hourly_days, context_days)?;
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
                    if disconnected {
                        let _ = db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                        last_checkpoint = std::time::Instant::now();
                    } else if !acknowledgements.is_empty()
                        || last_checkpoint.elapsed() >= Duration::from_secs(300)
                    {
                        if let Ok((busy, log_frames, _)) =
                            db.query_row("PRAGMA wal_checkpoint(PASSIVE);", [], |r| {
                                Ok((
                                    r.get::<_, i32>(0)?,
                                    r.get::<_, i32>(1)?,
                                    r.get::<_, i32>(2)?,
                                ))
                            })
                        {
                            let threshold = if acknowledgements.is_empty() { 256 } else { 1 };
                            if busy == 0 && log_frames >= threshold {
                                let _ = db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                            }
                        }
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
                        log_writer_diagnostic(&path, &format!("History pending: {err}"));
                        conn = None;
                    }
                }
                if disconnected {
                    for ack in acknowledgements.drain(..) {
                        let _ = ack.send(());
                    }
                    break;
                }
            }
        });
    if let Err(err) = spawn_res {
        log_writer_diagnostic(
            &log_scope,
            &format!("Failed to spawn omnimeter-tsdb thread: {err}"),
        );
        status.store(2, Ordering::Release);
    }
    HistoryWriter { sender: tx, status }
}

fn log_writer_diagnostic(scope_path: &Path, msg: &str) {
    let isolated_temp = scope_path.starts_with(std::env::temp_dir())
        && std::env::var_os("OMNIMETER_DATA_DIR").is_none();
    if cfg!(test) || isolated_temp {
        let _ = msg;
    } else {
        omnimeter_core::sys::log(msg);
    }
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

pub fn insert_outage_event(c: &Connection, o: &OutageEventRow) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO outage_events(start_ts,end_ts,target,kind,loss_pct,detail) VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            o.start_ts,
            o.end_ts,
            &o.target,
            &o.kind,
            finite_non_neg_f32(o.loss_pct).min(100.0) as f64,
            &o.detail,
        ],
    )?;
    Ok(())
}

pub fn insert_battery_sleep_session(
    c: &Connection,
    s: &BatterySleepSessionRow,
) -> rusqlite::Result<()> {
    if s.wake_ts <= s.sleep_ts {
        return Ok(());
    }
    c.execute(
        "INSERT INTO battery_sleep_sessions(sleep_ts,wake_ts,duration_secs,start_mwh,end_mwh,start_pct,end_pct,avg_drain_w)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            s.sleep_ts,
            s.wake_ts,
            s.duration_secs as i64,
            s.start_mwh as i64,
            s.end_mwh as i64,
            s.start_pct as f64,
            s.end_pct as f64,
            finite_non_neg_f32(s.avg_drain_w) as f64,
        ],
    )?;
    Ok(())
}
