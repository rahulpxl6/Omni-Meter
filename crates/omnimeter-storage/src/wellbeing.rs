use crate::models::{
    AppFocusRow, AppFocusTrendDay, ContextFocusRow, DigestPeriodStats, FocusDayTotals,
    FocusPeriodRow, FocusWeeklyDigest,
};
use crate::queries::{day_key, history_app_ids, month_bounds};
use chrono::{Local, NaiveDate, TimeZone, Timelike};
use rusqlite::{params, Connection};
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
        "SELECT active_secs, visible_secs, bg_work_secs, idle_secs, battery_secs, late_secs, remote_secs, switches, longest_streak_secs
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
                remote_secs: r.get::<_, i64>(6)?.max(0) as u64,
                switches: r.get::<_, i64>(7)?.max(0) as u32,
                longest_streak_secs: r.get::<_, i64>(8)?.max(0) as u64,
            })
        },
    )
    .unwrap_or_default()
}

pub fn focus_hours_of_day(c: &Connection, date: NaiveDate) -> Vec<FocusPeriodRow> {
    focus_hours_of_logical_day(c, date, 0)
}

pub fn focus_hours_of_logical_day(
    c: &Connection,
    date: NaiveDate,
    rollover_hour: u8,
) -> Vec<FocusPeriodRow> {
    let r_hr = u32::from(rollover_hour.min(12));
    let from = Local
        .from_local_datetime(&date.and_hms_opt(r_hr, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0);
    let to = date
        .succ_opt()
        .and_then(|next| next.and_hms_opt(r_hr, 0, 0))
        .and_then(|next| Local.from_local_datetime(&next).earliest())
        .map_or(from + 86_400, |t| t.timestamp());
    let mut out: Vec<FocusPeriodRow> = (0..24)
        .map(|offset| {
            let h = (r_hr + offset) % 24;
            FocusPeriodRow {
                key: format!("{h:02}"),
                ..Default::default()
            }
        })
        .collect();
    let Ok(mut st) = c.prepare(
        "SELECT ts, active_secs, visible_secs, bg_work_secs, battery_secs, remote_secs, switches FROM focus_hour WHERE ts >= ?1 AND ts < ?2 ORDER BY ts",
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
            r.get::<_, i64>(5)?.max(0) as u64,
            r.get::<_, i64>(6)?.max(0) as u32,
        ))
    }) {
        for (ts, active, vis, bg_w, bat, rem, sw) in rows.flatten() {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                let wall_hr = dt.with_timezone(&Local).hour();
                let slot = ((wall_hr + 24 - r_hr) % 24) as usize;
                let hr = &mut out[slot];
                hr.active_secs = hr.active_secs.saturating_add(active);
                hr.visible_secs = hr.visible_secs.saturating_add(vis);
                hr.bg_work_secs = hr.bg_work_secs.saturating_add(bg_w);
                hr.battery_secs = hr.battery_secs.saturating_add(bat);
                hr.remote_secs = hr.remote_secs.saturating_add(rem);
                hr.switches = hr.switches.saturating_add(sw);
            }
        }
    }
    out
}

pub fn focus_days_of_month(c: &Connection, year: i32, month: u32) -> Vec<FocusPeriodRow> {
    let (a, b) = month_bounds(year, month);
    let Ok(mut st) = c.prepare(
        "SELECT day, active_secs, visible_secs, bg_work_secs, idle_secs, battery_secs, late_secs, remote_secs, switches, longest_streak_secs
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
            remote_secs: r.get::<_, i64>(7)?.max(0) as u64,
            switches: r.get::<_, i64>(8)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(9)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_months_of_year(c: &Connection, year: i32) -> Vec<FocusPeriodRow> {
    let a = format!("{year:04}-01-01");
    let b = format!("{year:04}-12-31");
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,7) m, SUM(active_secs), SUM(visible_secs), SUM(bg_work_secs), SUM(idle_secs), SUM(battery_secs), SUM(late_secs), SUM(remote_secs), SUM(switches), MAX(longest_streak_secs)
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
            remote_secs: r.get::<_, i64>(7)?.max(0) as u64,
            switches: r.get::<_, i64>(8)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(9)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_years_summary(c: &Connection) -> Vec<FocusPeriodRow> {
    let Ok(mut st) = c.prepare(
        "SELECT substr(day,1,4) y, SUM(active_secs), SUM(visible_secs), SUM(bg_work_secs), SUM(idle_secs), SUM(battery_secs), SUM(late_secs), SUM(remote_secs), SUM(switches), MAX(longest_streak_secs)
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
            remote_secs: r.get::<_, i64>(7)?.max(0) as u64,
            switches: r.get::<_, i64>(8)?.max(0) as u32,
            longest_streak_secs: r.get::<_, i64>(9)?.max(0) as u64,
        })
    })
    .map(|it| it.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

pub fn focus_apps_between(c: &Connection, from_day: &str, to_day: &str) -> Vec<AppFocusRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.key, a.name, a.file,
                SUM(f.active_secs), SUM(f.visible_secs), SUM(f.bg_work_secs), SUM(f.minimized_secs),
                SUM(f.battery_secs), SUM(f.late_secs), SUM(f.remote_secs),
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
                remote_secs: r.get::<_, i64>(9)?.max(0) as u64,
                switches: r.get::<_, i64>(10)?.max(0) as u32,
                longest_streak_secs: r.get::<_, i64>(11)?.max(0) as u64,
                net_rx: r.get::<_, i64>(12)?.max(0) as u64,
                net_tx: r.get::<_, i64>(13)?.max(0) as u64,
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

pub fn focus_apps_for_hour(
    c: &Connection,
    first_hour_ts: i64,
    last_hour_ts: i64,
) -> Vec<AppFocusRow> {
    let Ok(mut st) = c.prepare(
        "SELECT a.key, a.name, a.file, SUM(h.active_secs), SUM(h.visible_secs), SUM(h.bg_work_secs), SUM(h.minimized_secs), SUM(h.remote_secs)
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
                remote_secs: r.get::<_, i64>(7)?.max(0) as u64,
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
    rows.sort_by(|a, b| {
        b.active_secs
            .cmp(&a.active_secs)
            .then_with(|| a.context.cmp(&b.context))
    });
    rows
}

pub fn focus_contexts_between(
    c: &Connection,
    from_day: &str,
    to_day: &str,
) -> Vec<ContextFocusRow> {
    collect_context_focus_rows(
        c,
        "SELECT a.key, a.name, a.file, c.context, SUM(c.active_secs), SUM(c.switches), SUM(c.visible_secs), SUM(c.bg_audio_secs), SUM(c.foreground_secs)
         FROM context_focus_day c JOIN app a ON a.id = c.app
         WHERE c.day >= ?1 AND c.day <= ?2
         GROUP BY c.app, c.context",
        params![from_day, to_day],
    )
}

pub fn focus_contexts_for_hour(
    c: &Connection,
    first_hour_ts: i64,
    last_hour_ts: i64,
) -> Vec<ContextFocusRow> {
    collect_context_focus_rows(
        c,
        "SELECT a.key, a.name, a.file, c.context, SUM(c.active_secs), SUM(c.switches), SUM(c.visible_secs), SUM(c.bg_audio_secs), SUM(c.foreground_secs)
         FROM context_focus_hour c JOIN app a ON a.id = c.app
         WHERE c.ts >= ?1 AND c.ts <= ?2
         GROUP BY c.app, c.context",
        params![first_hour_ts, last_hour_ts],
    )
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
            let key_lc = key.to_ascii_lowercase();
            let file_lc = file.to_ascii_lowercase();
            *map.entry(key_lc.clone()).or_insert(0) += secs;
            if !file_lc.is_empty() && file_lc != key_lc {
                *map.entry(file_lc).or_insert(0) += secs;
            }
        }
    }
    map
}

fn digest_period_stats(c: &Connection, from: NaiveDate, to: NaiveDate) -> DigestPeriodStats {
    let from_day = day_key(from);
    let to_day = day_key(to);
    let mut stats = c
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN active_secs + visible_secs + bg_work_secs > 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(active_secs), 0),
                COALESCE(SUM(visible_secs), 0),
                COALESCE(SUM(bg_work_secs), 0),
                COALESCE(SUM(idle_secs), 0),
                COALESCE(SUM(battery_secs), 0),
                COALESCE(SUM(late_secs), 0),
                COALESCE(SUM(remote_secs), 0),
                COALESCE(SUM(switches), 0),
                COALESCE(MAX(longest_streak_secs), 0)
             FROM focus_day WHERE day >= ?1 AND day <= ?2",
            params![&from_day, &to_day],
            |r| {
                Ok(DigestPeriodStats {
                    from_day: from_day.clone(),
                    to_day: to_day.clone(),
                    active_days: r.get::<_, i64>(0)?.max(0) as u32,
                    active_secs: r.get::<_, i64>(1)?.max(0) as u64,
                    visible_secs: r.get::<_, i64>(2)?.max(0) as u64,
                    bg_work_secs: r.get::<_, i64>(3)?.max(0) as u64,
                    bg_audio_secs: 0,
                    idle_secs: r.get::<_, i64>(4)?.max(0) as u64,
                    battery_secs: r.get::<_, i64>(5)?.max(0) as u64,
                    late_secs: r.get::<_, i64>(6)?.max(0) as u64,
                    remote_secs: r.get::<_, i64>(7)?.max(0) as u64,
                    switches: r.get::<_, i64>(8)?.max(0) as u32,
                    longest_streak_secs: r.get::<_, i64>(9)?.max(0) as u64,
                })
            },
        )
        .unwrap_or_else(|_| DigestPeriodStats {
            from_day: from_day.clone(),
            to_day: to_day.clone(),
            ..Default::default()
        });
    stats.bg_audio_secs = c
        .query_row(
            "SELECT COALESCE(SUM(bg_audio_secs), 0) FROM context_focus_day WHERE day >= ?1 AND day <= ?2",
            params![&from_day, &to_day],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v.max(0) as u64)
        .unwrap_or(0);
    stats
}

fn day_range_timestamps(from: NaiveDate, to: NaiveDate) -> (i64, i64) {
    let start = Local
        .from_local_datetime(&from.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0);
    let end = to
        .succ_opt()
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .and_then(|next| Local.from_local_datetime(&next).earliest())
        .map_or(start + 7 * 86_400, |t| t.timestamp());
    (start, end)
}

pub fn focus_weekly_digest(c: &Connection, anchor_date: NaiveDate) -> FocusWeeklyDigest {
    let cur_to = anchor_date;
    let cur_from = anchor_date - chrono::Duration::days(6);
    let prev_to = cur_from - chrono::Duration::days(1);
    let prev_from = prev_to - chrono::Duration::days(6);

    let current = digest_period_stats(c, cur_from, cur_to);
    let previous = digest_period_stats(c, prev_from, prev_to);

    let (cur_start_ts, cur_end_ts) = day_range_timestamps(cur_from, cur_to);
    let (prev_start_ts, prev_end_ts) = day_range_timestamps(prev_from, prev_to);
    let focus_sessions_current = focus_completions_between(c, cur_start_ts, cur_end_ts);
    let focus_sessions_previous = focus_completions_between(c, prev_start_ts, prev_end_ts);

    let mut top_apps = focus_apps_between(c, &current.from_day, &current.to_day);
    top_apps.truncate(8);
    let mut top_contexts = focus_contexts_between(c, &current.from_day, &current.to_day);
    top_contexts.truncate(8);

    FocusWeeklyDigest {
        current,
        previous,
        focus_sessions_current,
        focus_sessions_previous,
        top_apps,
        top_contexts,
    }
}
