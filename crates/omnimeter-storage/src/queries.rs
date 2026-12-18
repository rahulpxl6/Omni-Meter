use crate::models::{
    io_error, AlertEventRow, AppHistoryRow, BatteryDayRow, DbStats, MinuteRecord, PeriodRow,
    RangeAppDelta, RangeComparison, RangeSummary,
};
use chrono::{Local, NaiveDate, TimeZone, Timelike};
use omnimeter_core::srum::SrumAppDayRecord;
use rusqlite::{params, Connection};
use std::path::Path;
pub fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn month_bounds(year: i32, month: u32) -> (String, String) {
    let start = format!("{year:04}-{month:02}-01");
    let end = format!("{year:04}-{month:02}-31");
    (start, end)
}

fn month_epoch_bounds(year: i32, month: u32) -> (i64, i64) {
    let Some(start_date) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return (0, i64::MAX);
    };
    let (ny, nm) = if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let next_date = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(start_date);
    let pad = 86_400i64;
    let start_ts = start_date
        .and_hms_opt(0, 0, 0)
        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
        .map(|dt| dt.timestamp().saturating_sub(pad))
        .unwrap_or(0);
    let end_ts = next_date
        .and_hms_opt(0, 0, 0)
        .and_then(|dt| Local.from_local_datetime(&dt).latest())
        .map(|dt| dt.timestamp().saturating_add(pad))
        .unwrap_or(i64::MAX);
    (start_ts, end_ts)
}

pub fn try_day_totals(c: &Connection, day: &str) -> rusqlite::Result<(u64, u64)> {
    match c.query_row("SELECT rx, tx FROM day WHERE day=?1", params![day], |r| {
        Ok((
            r.get::<_, i64>(0)?.max(0) as u64,
            r.get::<_, i64>(1)?.max(0) as u64,
        ))
    }) {
        Ok(totals) => Ok(totals),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok((0, 0)),
        Err(e) => Err(e),
    }
}

pub fn day_totals(c: &Connection, day: &str) -> (u64, u64) {
    try_day_totals(c, day).unwrap_or((0, 0))
}

pub fn try_month_totals(c: &Connection, year: i32, month: u32) -> rusqlite::Result<(u64, u64)> {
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
}

pub fn month_totals(c: &Connection, year: i32, month: u32) -> (u64, u64) {
    try_month_totals(c, year, month).unwrap_or((0, 0))
}

pub fn try_sum_days(c: &Connection, from: &str, to: &str) -> rusqlite::Result<(u64, u64)> {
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
}

pub fn sum_days(c: &Connection, from: &str, to: &str) -> (u64, u64) {
    try_sum_days(c, from, to).unwrap_or((0, 0))
}

/// Returns up to `limit` most recent 1-minute buckets from `minute` in chronological order.
pub fn recent_minutes(c: &Connection, limit: usize) -> Vec<MinuteRecord> {
    let lim = (limit.clamp(1, 240)) as i64;
    let Ok(mut st) = c.prepare(
        "SELECT ts,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_avg,cpu_peak,ram_peak_bytes,gpu_peak,max_temp_c,ping_avg_ms,ping_p95_ms,COALESCE(samples,coverage_secs),COALESCE(wan_samples,0),COALESCE(cpu_samples,0),valid_mask,temp_samples,ping_samples,loss_pct,dns_avg_ms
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
                sample_count: r.get::<_, i64>(14).unwrap_or(0).max(0) as u32,
                cpu_sample_count: r.get::<_, i64>(16).unwrap_or(0).max(0) as u32,
                valid_mask: r.get::<_, i64>(17).unwrap_or(0).max(0) as u32,
                temp_sample_count: r.get::<_, i64>(18).unwrap_or(0).max(0) as u32,
                ping_sample_count: r.get::<_, i64>(19).unwrap_or(0).max(0) as u32,
                wan_samples: r.get::<_, i64>(15).unwrap_or(0).max(0) as u32,
                ping_samples: Vec::new(),
                loss_pct: r.get(20).unwrap_or(0.0),
                dns_avg_ms: r.get(21).unwrap_or(0.0),
                ..Default::default()
            })
        })
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    out.reverse();
    out
}

pub fn try_days_of_month(
    c: &Connection,
    year: i32,
    month: u32,
) -> rusqlite::Result<Vec<PeriodRow>> {
    let (a, b) = month_bounds(year, month);
    let (ts_start, ts_end) = month_epoch_bounds(year, month);
    let mut st = c.prepare(
        "SELECT d.day, d.rx, d.tx, d.wan_rx, d.wan_tx, d.peak_rx, d.peak_tx, d.cpu_peak, d.gpu_peak, d.max_temp_c,
                COALESCE(ms.mins, 0), COALESCE(nq.ping_avg, 0.0), COALESCE(nq.loss_max, 0.0), COALESCE(nq.dns_avg, 0.0), COALESCE(nq.has_ping, 0)
         FROM day d
         LEFT JOIN (
             SELECT day, COUNT(*) AS mins
             FROM minute_samples
             WHERE day >= ?1 AND day <= ?2
             GROUP BY day
         ) ms ON ms.day = d.day
         LEFT JOIN (
             SELECT COALESCE(q.day, date(m.ts,'unixepoch','localtime')) AS day,
                    AVG(CASE WHEN m.ping_samples > 0 THEN m.ping_avg_ms END) AS ping_avg,
                    MAX(COALESCE(m.loss_pct, 0.0)) AS loss_max,
                    AVG(CASE WHEN m.dns_avg_ms > 0 THEN m.dns_avg_ms END) AS dns_avg,
                    MAX(CASE WHEN m.ping_samples > 0 THEN 1 ELSE 0 END) AS has_ping
             FROM minute m LEFT JOIN minute_samples q USING(ts)
             WHERE m.ts >= ?3 AND m.ts < ?4
             GROUP BY 1
         ) nq ON nq.day = d.day
         WHERE d.day >= ?1 AND d.day <= ?2 ORDER BY d.day",
    )?;
    let rows = st.query_map(params![a, b, ts_start, ts_end], |r| {
        let gpu_peak: f32 = r.get(8)?;
        let max_temp_c: f32 = r.get(9)?;
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak,
            max_temp_c,
            coverage_minutes: r.get::<_, i64>(10)?.max(0) as u32,
            measured_temp: max_temp_c > 0.0,
            measured_gpu: gpu_peak > 0.0,
            ping_avg_ms: r.get::<_, f32>(11).unwrap_or(0.0),
            loss_pct: r.get::<_, f32>(12).unwrap_or(0.0),
            dns_avg_ms: r.get::<_, f32>(13).unwrap_or(0.0),
            measured_ping: r.get::<_, i64>(14).unwrap_or(0) > 0,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn days_of_month(c: &Connection, year: i32, month: u32) -> Vec<PeriodRow> {
    try_days_of_month(c, year, month).unwrap_or_default()
}

pub fn months_of_year(c: &Connection, year: i32) -> Vec<PeriodRow> {
    let a = format!("{year:04}-01-01");
    let b = format!("{year:04}-12-31");
    let Ok(mut st) = c.prepare(
        "SELECT substr(d.day,1,7) m, SUM(d.rx), SUM(d.tx), SUM(d.wan_rx), SUM(d.wan_tx), MAX(d.peak_rx), MAX(d.peak_tx), MAX(d.cpu_peak), MAX(d.gpu_peak), MAX(d.max_temp_c),
                COALESCE(MAX(ms.mins), 0),
                COUNT(DISTINCT d.day)
         FROM day d
         LEFT JOIN (
             SELECT substr(day,1,7) m, COUNT(*) AS mins
             FROM minute_samples
             WHERE day >= ?1 AND day <= ?2
             GROUP BY 1
         ) ms ON ms.m = substr(d.day,1,7)
         WHERE d.day >= ?1 AND d.day <= ?2 GROUP BY 1 ORDER BY 1",
    ) else {
        return Vec::new();
    };
    st.query_map(params![a, b], |r| {
        let gpu_peak: f32 = r.get(8)?;
        let max_temp_c: f32 = r.get(9)?;
        let mins = r.get::<_, i64>(10).unwrap_or(0).max(0) as u32;
        let active_days = r.get::<_, i64>(11).unwrap_or(0).max(0) as u32;
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak,
            max_temp_c,
            coverage_minutes: if mins > 0 { mins } else { active_days },
            measured_temp: max_temp_c > 0.0,
            measured_gpu: gpu_peak > 0.0,
            ..Default::default()
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn years_summary(c: &Connection) -> Vec<PeriodRow> {
    let Ok(mut st) = c.prepare(
        "SELECT substr(d.day,1,4) y, SUM(d.rx), SUM(d.tx), SUM(d.wan_rx), SUM(d.wan_tx), MAX(d.peak_rx), MAX(d.peak_tx), MAX(d.cpu_peak), MAX(d.gpu_peak), MAX(d.max_temp_c),
                COALESCE(MAX(ms.mins), 0),
                COUNT(DISTINCT d.day)
         FROM day d
         LEFT JOIN (
             SELECT substr(day,1,4) y, COUNT(*) AS mins
             FROM minute_samples
             GROUP BY 1
         ) ms ON ms.y = substr(d.day,1,4)
         GROUP BY 1 ORDER BY 1",
    ) else {
        return Vec::new();
    };
    st.query_map([], |r| {
        let gpu_peak: f32 = r.get(8)?;
        let max_temp_c: f32 = r.get(9)?;
        let mins = r.get::<_, i64>(10).unwrap_or(0).max(0) as u32;
        let active_days = r.get::<_, i64>(11).unwrap_or(0).max(0) as u32;
        Ok(PeriodRow {
            key: r.get(0)?,
            rx: r.get::<_, i64>(1)?.max(0) as u64,
            tx: r.get::<_, i64>(2)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
            peak_rx: r.get(5)?,
            peak_tx: r.get(6)?,
            cpu_peak: r.get(7)?,
            gpu_peak,
            max_temp_c,
            coverage_minutes: if mins > 0 { mins } else { active_days },
            measured_temp: max_temp_c > 0.0,
            measured_gpu: gpu_peak > 0.0,
            ..Default::default()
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
    let mut ping_sums = [0f64; 24];
    let mut ping_counts = [0u32; 24];
    let mut dns_sums = [0f64; 24];
    let mut dns_counts = [0u32; 24];
    let Ok(mut st) = c.prepare(
        "SELECT ts, rx, tx, wan_rx, wan_tx, peak_rx, peak_tx, cpu_peak, gpu_peak, max_temp_c,
                ping_avg_ms, COALESCE(ping_samples, 0), COALESCE(loss_pct, 0.0), COALESCE(dns_avg_ms, 0.0)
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
            r.get::<_, f32>(10)?,
            r.get::<_, i64>(11)?.max(0) as u32,
            r.get::<_, f32>(12)?,
            r.get::<_, f32>(13)?,
        ))
    }) {
        for (
            ts,
            rx,
            tx,
            wan_rx,
            wan_tx,
            prx,
            ptx,
            cpup,
            gpup,
            temp,
            ping_ms,
            ping_n,
            loss,
            dns_ms,
        ) in rows.flatten()
        {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                let t = dt.with_timezone(&Local);
                let ix = t.hour() as usize;
                let h = &mut out[ix];
                h.rx += rx;
                h.tx += tx;
                h.wan_rx += wan_rx;
                h.wan_tx += wan_tx;
                h.peak_rx = h.peak_rx.max(prx);
                h.peak_tx = h.peak_tx.max(ptx);
                h.cpu_peak = h.cpu_peak.max(cpup);
                h.gpu_peak = h.gpu_peak.max(gpup);
                h.max_temp_c = h.max_temp_c.max(temp);
                h.loss_pct = h
                    .loss_pct
                    .max(if loss.is_finite() { loss.max(0.0) } else { 0.0 });
                h.coverage_minutes += 1;
                if temp > 0.0 {
                    h.measured_temp = true;
                }
                if gpup > 0.0 {
                    h.measured_gpu = true;
                }
                if ping_n > 0 && ping_ms.is_finite() && ping_ms > 0.0 {
                    ping_sums[ix] += f64::from(ping_ms);
                    ping_counts[ix] += 1;
                    h.measured_ping = true;
                }
                if dns_ms.is_finite() && dns_ms > 0.0 {
                    dns_sums[ix] += f64::from(dns_ms);
                    dns_counts[ix] += 1;
                }
            }
        }
    }
    for (ix, h) in out.iter_mut().enumerate() {
        if ping_counts[ix] > 0 {
            h.ping_avg_ms = (ping_sums[ix] / f64::from(ping_counts[ix])) as f32;
        }
        if dns_counts[ix] > 0 {
            h.dns_avg_ms = (dns_sums[ix] / f64::from(dns_counts[ix])) as f32;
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
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|r| r.total() > 0 || r.disk_total() > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        b.total()
            .cmp(&a.total())
            .then_with(|| b.disk_total().cmp(&a.disk_total()))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub(crate) fn history_app_ids(c: &Connection, key: &str) -> rusqlite::Result<String> {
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
                .filter(|r| r.total() > 0 || r.disk_total() > 0)
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        b.total()
            .cmp(&a.total())
            .then_with(|| b.disk_total().cmp(&a.disk_total()))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub fn try_apps_between(
    c: &Connection,
    from_day: &str,
    to_day: &str,
) -> rusqlite::Result<Vec<AppHistoryRow>> {
    let mut st = c.prepare(
        "SELECT a.name, a.file, a.key, MAX(a.id), SUM(d.rx), SUM(d.tx), SUM(d.wan_rx), SUM(d.wan_tx), SUM(d.disk_read), SUM(d.disk_write)
         FROM app_day d JOIN app a ON a.id = d.app
         WHERE d.day >= ?1 AND d.day <= ?2
         GROUP BY a.id",
    )?;
    let mapped = st.query_map(params![from_day, to_day], |r| {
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
    })?;
    let mut rows: Vec<AppHistoryRow> = mapped
        .filter_map(Result::ok)
        .filter(|r| r.total() > 0 || r.disk_total() > 0)
        .collect();
    rows.sort_by(|a, b| {
        b.total()
            .cmp(&a.total())
            .then_with(|| b.disk_total().cmp(&a.disk_total()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(rows)
}

pub fn srum_app_days(c: &Connection, from_day: &str, to_day: &str) -> Vec<SrumAppDayRecord> {
    let Ok(mut st) = c.prepare(
        "SELECT app_key, MIN(app_name), SUM(rx_bytes), SUM(tx_bytes), SUM(screen_secs), SUM(energy_mwh)
         FROM srum_app_day WHERE day >= ?1 AND day <= ?2 GROUP BY app_key
         ORDER BY SUM(rx_bytes) + SUM(tx_bytes) DESC, SUM(screen_secs) DESC",
    ) else {
        return Vec::new();
    };
    st.query_map(params![from_day, to_day], |r| {
        Ok(SrumAppDayRecord {
            date: format!("{from_day}..{to_day}"),
            app_key: r.get(0)?,
            app_name: r.get(1)?,
            rx_bytes: r.get::<_, i64>(2)?.max(0) as u64,
            tx_bytes: r.get::<_, i64>(3)?.max(0) as u64,
            screen_secs: r.get::<_, i64>(4)?.max(0) as u64,
            energy_mwh: r.get::<_, i64>(5)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn srum_totals_for_range(
    c: &Connection,
    from_day: &str,
    to_day: &str,
) -> (u64, u64, u64, usize) {
    c.query_row(
        "SELECT COALESCE(SUM(rx_bytes),0), COALESCE(SUM(tx_bytes),0), COALESCE(SUM(screen_secs),0), COUNT(DISTINCT app_key)
         FROM srum_app_day WHERE day >= ?1 AND day <= ?2",
        params![from_day, to_day],
        |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u64,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?.max(0) as u64,
                r.get::<_, i64>(3)?.max(0) as usize,
            ))
        },
    )
    .unwrap_or((0, 0, 0, 0))
}

pub fn try_battery_history_days(
    c: &Connection,
    limit: usize,
) -> rusqlite::Result<Vec<BatteryDayRow>> {
    let lim = limit.clamp(1, 365) as i64;
    let mut st = c.prepare(
        "SELECT day, min_health_pct, avg_health_pct, full_mwh, design_mwh, max_cycles, avg_discharge_w
         FROM battery_day ORDER BY day DESC LIMIT ?1",
    )?;
    let mut rows: Vec<BatteryDayRow> = st
        .query_map(params![lim], |r| {
            Ok(BatteryDayRow {
                day: r.get(0)?,
                min_health_pct: r.get(1)?,
                avg_health_pct: r.get(2)?,
                full_mwh: r.get::<_, i64>(3)?.max(0) as u32,
                design_mwh: r.get::<_, i64>(4)?.max(0) as u32,
                cycles: r.get::<_, i64>(5)?.max(0) as u32,
                avg_discharge_w: r.get(6)?,
            })
        })?
        .filter_map(Result::ok)
        .collect();
    rows.reverse();
    Ok(rows)
}

pub fn battery_history_days(c: &Connection, limit: usize) -> Vec<BatteryDayRow> {
    try_battery_history_days(c, limit).unwrap_or_default()
}

pub fn db_stats(c: &Connection, db_path: &Path) -> DbStats {
    let wal_bytes = std::fs::metadata(db_path.with_extension("db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);
    let file_bytes = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let page_size = c
        .query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))
        .unwrap_or(4096)
        .max(512) as u64;
    let freelist_pages = c
        .query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(0) as u64;
    let dbstat_sizes: std::collections::HashMap<String, u64> = c
        .prepare("SELECT name, SUM(pgsize) FROM dbstat GROUP BY name")
        .and_then(|mut st| {
            let rows = st.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as u64))
            })?;
            Ok(rows.filter_map(Result::ok).collect())
        })
        .unwrap_or_default();
    let count_tbl = |tbl: &str| -> u64 {
        c.query_row(&format!("SELECT COUNT(*) FROM {tbl}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0)
        .max(0) as u64
    };
    const SPEC: &[(&str, &str, u64)] = &[
        ("minute", "Minute telemetry", 144),
        ("minute_samples", "Minute sample counts", 56),
        ("app_hour", "Per-app hourly", 88),
        ("app_focus_hour", "App screen time (hourly)", 64),
        ("context_focus_hour", "Site/context (hourly)", 96),
        ("focus_hour", "Screen time hourly", 64),
        ("day", "Daily rollups", 96),
        ("app_day", "Per-app daily", 72),
        ("focus_day", "Screen time daily", 72),
        ("app_focus_day", "App screen time (daily)", 72),
        ("context_focus_day", "Site/context (daily)", 96),
        ("srum_app_day", "Imported Windows SRUM", 80),
        ("network_day", "Per-network daily", 72),
        ("battery_day", "Battery daily health", 64),
        ("alert_events", "Alert & quota log", 96),
        ("outage_events", "Connectivity outages", 88),
        ("app", "App catalog", 120),
    ];
    let mut table_breakdown: Vec<crate::models::TableBreakdownRow> = SPEC
        .iter()
        .map(|&(table, label, approx_row)| {
            let rows = count_tbl(table);
            let est_bytes = dbstat_sizes
                .get(table)
                .copied()
                .unwrap_or_else(|| rows.saturating_mul(approx_row));
            crate::models::TableBreakdownRow {
                table,
                label,
                rows,
                est_bytes,
            }
        })
        .collect();
    table_breakdown.sort_by(|a, b| b.est_bytes.cmp(&a.est_bytes).then(b.rows.cmp(&a.rows)));
    let row_of = |name: &str| {
        table_breakdown
            .iter()
            .find(|r| r.table == name)
            .map_or(0, |r| r.rows)
    };
    DbStats {
        size_bytes: file_bytes.saturating_add(wal_bytes),
        wal_bytes,
        freelist_bytes: freelist_pages.saturating_mul(page_size),
        minute_rows: row_of("minute"),
        day_rows: row_of("day"),
        app_rows: row_of("app"),
        srum_rows: row_of("srum_app_day"),
        battery_rows: row_of("battery_day"),
        network_rows: row_of("network_day"),
        outage_rows: row_of("outage_events"),
        table_breakdown,
    }
}

pub fn network_totals_for_range(
    c: &Connection,
    network_key: &str,
    from_day: &str,
    to_day: &str,
) -> (u64, u64) {
    let key = network_key.trim();
    if key.is_empty() {
        return (0, 0);
    }
    c.query_row(
        "SELECT COALESCE(SUM(rx),0), COALESCE(SUM(tx),0)
         FROM network_day WHERE day >= ?1 AND day <= ?2 AND lower(network_key)=lower(?3)",
        params![from_day, to_day, key],
        |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u64,
                r.get::<_, i64>(1)?.max(0) as u64,
            ))
        },
    )
    .unwrap_or((0, 0))
}

pub fn network_breakdown_for_range(
    c: &Connection,
    from_day: &str,
    to_day: &str,
    limit: usize,
) -> Vec<crate::models::NetworkDayRow> {
    let Ok(mut st) = c.prepare(
        "SELECT network_key, MAX(is_wifi), SUM(rx), SUM(tx), SUM(wan_rx), SUM(wan_tx), SUM(metered_secs)
         FROM network_day WHERE day >= ?1 AND day <= ?2
         GROUP BY lower(network_key)
         ORDER BY SUM(rx) + SUM(tx) DESC
         LIMIT ?3",
    ) else {
        return Vec::new();
    };
    st.query_map(params![from_day, to_day, limit.clamp(1, 32) as i64], |r| {
        Ok(crate::models::NetworkDayRow {
            network_key: r.get(0)?,
            is_wifi: r.get::<_, i64>(1)? != 0,
            rx: r.get::<_, i64>(2)?.max(0) as u64,
            tx: r.get::<_, i64>(3)?.max(0) as u64,
            wan_rx: r.get::<_, i64>(4)?.max(0) as u64,
            wan_tx: r.get::<_, i64>(5)?.max(0) as u64,
            metered_secs: r.get::<_, i64>(6)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn recent_outages(c: &Connection, limit: usize) -> Vec<crate::models::OutageEventRow> {
    let Ok(mut st) = c.prepare(
        "SELECT id, start_ts, end_ts, target, kind, loss_pct, detail
         FROM outage_events ORDER BY start_ts DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    st.query_map(params![limit.clamp(1, 100) as i64], |r| {
        Ok(crate::models::OutageEventRow {
            id: r.get(0)?,
            start_ts: r.get(1)?,
            end_ts: r.get(2)?,
            target: r.get(3)?,
            kind: r.get(4)?,
            loss_pct: r.get(5)?,
            detail: r.get(6)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn battery_sleep_sessions(
    c: &Connection,
    limit: usize,
) -> Vec<crate::models::BatterySleepSessionRow> {
    let Ok(mut st) = c.prepare(
        "SELECT id, sleep_ts, wake_ts, duration_secs, start_mwh, end_mwh, start_pct, end_pct, avg_drain_w
         FROM battery_sleep_sessions ORDER BY sleep_ts DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    st.query_map(params![limit.clamp(1, 60) as i64], |r| {
        Ok(crate::models::BatterySleepSessionRow {
            id: r.get(0)?,
            sleep_ts: r.get(1)?,
            wake_ts: r.get(2)?,
            duration_secs: r.get::<_, i64>(3)?.max(0) as u64,
            start_mwh: r.get::<_, i64>(4)?.max(0) as u32,
            end_mwh: r.get::<_, i64>(5)?.max(0) as u32,
            start_pct: r.get(6)?,
            end_pct: r.get(7)?,
            avg_drain_w: r.get(8)?,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

/// Returns median/average active-day total bytes over the past 7 days prior to `today`.
pub fn recent_daily_baseline_bytes(c: &Connection, today: &str) -> Option<(u64, usize)> {
    let Ok(mut st) =
        c.prepare("SELECT (rx + tx) FROM day WHERE day < ?1 ORDER BY day DESC LIMIT 7")
    else {
        return None;
    };
    let vals: Vec<u64> = st
        .query_map(params![today], |r| Ok(r.get::<_, i64>(0)?.max(0) as u64))
        .ok()?
        .filter_map(Result::ok)
        .filter(|&v| v > 0)
        .collect();
    if vals.is_empty() {
        return None;
    }
    let avg = vals.iter().sum::<u64>() / vals.len() as u64;
    Some((avg, vals.len()))
}

fn summarize_range(c: &Connection, from_day: &str, to_day: &str) -> RangeSummary {
    let mut summary = RangeSummary {
        from_day: from_day.to_string(),
        to_day: to_day.to_string(),
        ..Default::default()
    };
    if let Ok((days, rx, tx, wan_rx, wan_tx, prx, ptx)) = c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(rx),0), COALESCE(SUM(tx),0), COALESCE(SUM(wan_rx),0), COALESCE(SUM(wan_tx),0), COALESCE(MAX(peak_rx),0.0), COALESCE(MAX(peak_tx),0.0)
         FROM day WHERE day >= ?1 AND day <= ?2",
        params![from_day, to_day],
        |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u32,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?.max(0) as u64,
                r.get::<_, i64>(3)?.max(0) as u64,
                r.get::<_, i64>(4)?.max(0) as u64,
                r.get::<_, f64>(5)?.max(0.0),
                r.get::<_, f64>(6)?.max(0.0),
            ))
        },
    ) {
        summary.active_days = days;
        summary.rx = rx;
        summary.tx = tx;
        summary.wan_rx = wan_rx;
        summary.wan_tx = wan_tx;
        summary.peak_rx = prx;
        summary.peak_tx = ptx;
    }
    summary
}

/// Compares inclusive local-date ranges `[a_from, a_to]` and `[b_from, b_to]` across totals and top shifting apps.
pub fn compare_ranges_summary(
    c: &Connection,
    a_from: &str,
    a_to: &str,
    b_from: &str,
    b_to: &str,
) -> RangeComparison {
    let a = summarize_range(c, a_from, a_to);
    let b = summarize_range(c, b_from, b_to);
    let apps_a = apps_between(c, a_from, a_to);
    let apps_b = apps_between(c, b_from, b_to);

    let mut by_app: std::collections::HashMap<(String, String), RangeAppDelta> =
        std::collections::HashMap::new();
    for row in apps_a {
        let id = omnimeter_core::config::app_history_identity(&row.key, &row.file, &row.name);
        let entry = by_app.entry(id).or_insert_with(|| RangeAppDelta {
            key: row.key.clone(),
            name: row.name.clone(),
            file: row.file.clone(),
            a_bytes: 0,
            b_bytes: 0,
            delta_bytes: 0,
        });
        entry.a_bytes = entry.a_bytes.saturating_add(row.total());
    }
    for row in apps_b {
        let id = omnimeter_core::config::app_history_identity(&row.key, &row.file, &row.name);
        let entry = by_app.entry(id).or_insert_with(|| RangeAppDelta {
            key: row.key.clone(),
            name: row.name.clone(),
            file: row.file.clone(),
            a_bytes: 0,
            b_bytes: 0,
            delta_bytes: 0,
        });
        if entry.name.is_empty() && !row.name.is_empty() {
            entry.name = row.name.clone();
        }
        entry.b_bytes = entry.b_bytes.saturating_add(row.total());
    }
    let mut top_apps: Vec<RangeAppDelta> = by_app
        .into_values()
        .filter(|d| d.a_bytes > 0 || d.b_bytes > 0)
        .map(|mut d| {
            d.delta_bytes =
                d.a_bytes.min(i64::MAX as u64) as i64 - d.b_bytes.min(i64::MAX as u64) as i64;
            d
        })
        .collect();
    top_apps.sort_by(|x, y| {
        y.delta_bytes
            .unsigned_abs()
            .cmp(&x.delta_bytes.unsigned_abs())
            .then_with(|| y.a_bytes.cmp(&x.a_bytes))
    });
    top_apps.truncate(8);

    RangeComparison { a, b, top_apps }
}
