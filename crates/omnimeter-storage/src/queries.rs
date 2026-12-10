use crate::models::{io_error, AlertEventRow, AppHistoryRow, MinuteRecord, PeriodRow};
use chrono::{Local, NaiveDate, TimeZone, Timelike};
use rusqlite::{Connection, params};
pub fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn month_bounds(year: i32, month: u32) -> (String, String) {
    let start = format!("{year:04}-{month:02}-01");
    let end = format!("{year:04}-{month:02}-31");
    (start, end)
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

