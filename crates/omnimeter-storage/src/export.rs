use crate::backup::prune_rotated_entries;
use crate::models::{
    AlertEventRow, AppFocusRow, AppHistoryRow, ContextFocusRow, FocusPeriodRow, FocusWeeklyDigest,
};
use crate::queries::{apps_between, recent_alert_events};
use crate::schema::open_readonly;
use crate::wellbeing::{focus_apps_between, focus_contexts_between, focus_weekly_digest};
use chrono::{Local, NaiveDate};
use omnimeter_core::config::ExportFormat;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

fn check_cancel(cancel: &AtomicBool) -> std::io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "Export cancelled",
        ))
    } else {
        Ok(())
    }
}
fn write_atomic_text(path: &Path, text: &str) -> std::io::Result<()> {
    omnimeter_core::config::write_atomic(path, text)
}

fn clean_f64(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn opt_measured_csv(v: f32, decimals: usize) -> String {
    if v.is_finite() && v > 0.0 {
        format!("{v:.decimals$}")
    } else {
        String::new()
    }
}

fn opt_measured_json(v: f32) -> Option<f32> {
    (v.is_finite() && v > 0.0).then_some(v)
}

/// Escapes a CSV cell and neutralizes spreadsheet formula injection (`=`, `+`, `-`, `@`, `\t`, `\r`).
pub fn csv_cell(s: &str) -> String {
    let trimmed = s.trim_start();
    let needs_prefix = s.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || trimmed.starts_with(['=', '+', '-', '@']);
    let safe: std::borrow::Cow<'_, str> = if needs_prefix {
        std::borrow::Cow::Owned(format!("'{s}"))
    } else {
        std::borrow::Cow::Borrowed(s)
    };
    if safe.contains([',', '"', '\n', '\r', '\'']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe.into_owned()
    }
}

fn csv_escape(s: &str) -> String {
    csv_cell(s)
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
    let cancel = AtomicBool::new(false);
    export_range_csv_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

pub fn export_range_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let expected_days: usize = c
        .query_row(
            "SELECT COUNT(*) FROM day WHERE day >= ?1 AND day <= ?2",
            params![from_day, to_day],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as usize;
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
                "{},{},{},{},{},{:.2},{:.2},{},{},{}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                clean_f64(r.get::<_, f64>(5)?),
                clean_f64(r.get::<_, f64>(6)?),
                opt_measured_csv(r.get::<_, f32>(7)?, 1),
                opt_measured_csv(r.get::<_, f32>(8)?, 1),
                opt_measured_csv(r.get::<_, f32>(9)?, 1),
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows {
        if count.is_multiple_of(32) {
            check_cancel(cancel)?;
            on_progress(count, expected_days.max(count));
        }
        csv.push_str(&line.map_err(std::io::Error::other)?);
        count += 1;
    }
    check_cancel(cancel)?;
    on_progress(count, count);
    write_atomic_text(out_path, &csv)?;
    Ok(count)
}

pub fn export_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_apps_csv_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

pub fn export_apps_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let apps = apps_between(c, from_day, to_day);
    let total = apps.len();
    let mut csv = String::from(
        "app_name,exe_path,rx_bytes,tx_bytes,wan_rx_bytes,wan_tx_bytes,process_read_bytes,process_write_bytes\n",
    );
    for (idx, a) in apps.iter().enumerate() {
        if idx.is_multiple_of(32) {
            check_cancel(cancel)?;
            on_progress(idx, total);
        }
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
    check_cancel(cancel)?;
    on_progress(total, total);
    write_atomic_text(out_path, &csv)?;
    Ok(total)
}

pub fn export_focus_range_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_focus_range_csv_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

pub fn export_focus_range_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let expected_days: usize = c
        .query_row(
            "SELECT COUNT(*) FROM focus_day WHERE day >= ?1 AND day <= ?2",
            params![from_day, to_day],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as usize;
    let mut st = c
        .prepare("SELECT day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs FROM focus_day WHERE day >= ?1 AND day <= ?2 ORDER BY day")
        .map_err(std::io::Error::other)?;
    let mut csv = String::from(
        "day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs\n",
    );
    let mut count = 0usize;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(format!(
                "{},{},{},{},{},{},{},{},{},{}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows {
        if count.is_multiple_of(32) {
            check_cancel(cancel)?;
            on_progress(count, expected_days.max(count));
        }
        csv.push_str(&line.map_err(std::io::Error::other)?);
        count += 1;
    }
    check_cancel(cancel)?;
    on_progress(count, count);
    write_atomic_text(out_path, &csv)?;
    Ok(count)
}

pub fn export_focus_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_focus_apps_csv_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

pub fn export_focus_apps_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let apps = focus_apps_between(c, from_day, to_day);
    let total = apps.len();
    on_progress(0, total);
    let mut csv = String::from(
        "app_name,exe_path,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs,net_rx_bytes,net_tx_bytes\n",
    );
    for (idx, a) in apps.iter().enumerate() {
        if idx.is_multiple_of(32) {
            check_cancel(cancel)?;
            on_progress(idx, total);
        }
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&a.name),
            csv_escape(&a.file),
            a.active_secs,
            a.visible_secs,
            a.bg_work_secs,
            a.minimized_secs,
            a.battery_secs,
            a.late_secs,
            a.remote_secs,
            a.switches,
            a.longest_streak_secs,
            a.net_rx,
            a.net_tx,
        ));
    }
    check_cancel(cancel)?;
    on_progress(total, total);
    write_atomic_text(out_path, &csv)?;
    Ok(total)
}

pub fn export_focus_contexts_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_focus_contexts_csv_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

pub fn export_focus_contexts_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let rows = focus_contexts_between(c, from_day, to_day);
    let total = rows.len();
    on_progress(0, total);
    let mut csv = String::from("host_app,context,exe_path,foreground_secs,split_secs,background_audio_secs,legacy_activity_secs,switches\n");
    for (idx, r) in rows.iter().enumerate() {
        if idx.is_multiple_of(32) {
            check_cancel(cancel)?;
            on_progress(idx, total);
        }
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
    check_cancel(cancel)?;
    on_progress(total, total);
    write_atomic_text(out_path, &csv)?;
    Ok(total)
}

#[derive(Serialize)]
struct JsonExportDayRow {
    key: String,
    rx: u64,
    tx: u64,
    wan_rx: u64,
    wan_tx: u64,
    peak_rx: f64,
    peak_tx: f64,
    cpu_peak: Option<f32>,
    gpu_peak: Option<f32>,
    max_temp_c: Option<f32>,
}

#[derive(Serialize)]
struct JsonExportBundle {
    generated_at: String,
    from_day: String,
    to_day: String,
    days: Vec<JsonExportDayRow>,
    apps: Vec<AppHistoryRow>,
    focus_days: Vec<FocusPeriodRow>,
    focus_apps: Vec<AppFocusRow>,
    focus_contexts: Vec<ContextFocusRow>,
    alert_events: Vec<AlertEventRow>,
}

pub fn export_summary_json(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_summary_json_with_cancel(c, out_path, from_day, to_day, &cancel, &mut |_, _| {})
}

fn export_summary_json_impl(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    on_progress(0, 6);
    let mut days = Vec::new();
    let mut st = c
        .prepare(
            "SELECT day,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_peak,gpu_peak,max_temp_c
             FROM day WHERE day >= ?1 AND day <= ?2 ORDER BY day",
        )
        .map_err(std::io::Error::other)?;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(JsonExportDayRow {
                key: r.get(0)?,
                rx: r.get::<_, i64>(1)?.max(0) as u64,
                tx: r.get::<_, i64>(2)?.max(0) as u64,
                wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
                wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
                peak_rx: clean_f64(r.get(5)?),
                peak_tx: clean_f64(r.get(6)?),
                cpu_peak: opt_measured_json(r.get(7)?),
                gpu_peak: opt_measured_json(r.get(8)?),
                max_temp_c: opt_measured_json(r.get(9)?),
            })
        })
        .map_err(std::io::Error::other)?;
    for row in rows {
        days.push(row.map_err(std::io::Error::other)?);
    }
    check_cancel(cancel)?;
    on_progress(1, 6);

    let mut focus_days = Vec::new();
    let mut st = c
        .prepare(
            "SELECT day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs
             FROM focus_day WHERE day >= ?1 AND day <= ?2 ORDER BY day",
        )
        .map_err(std::io::Error::other)?;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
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
        .map_err(std::io::Error::other)?;
    for row in rows {
        focus_days.push(row.map_err(std::io::Error::other)?);
    }
    check_cancel(cancel)?;
    on_progress(2, 6);

    let apps = apps_between(c, from_day, to_day);
    check_cancel(cancel)?;
    on_progress(3, 6);
    let focus_apps = focus_apps_between(c, from_day, to_day);
    check_cancel(cancel)?;
    on_progress(4, 6);
    let focus_contexts = focus_contexts_between(c, from_day, to_day);
    let alert_events = recent_alert_events(c, 250);
    let total_records = days.len() + apps.len() + focus_days.len() + focus_apps.len();
    check_cancel(cancel)?;
    on_progress(5, 6);

    let bundle = JsonExportBundle {
        generated_at: Local::now().to_rfc3339(),
        from_day: from_day.to_string(),
        to_day: to_day.to_string(),
        days,
        apps,
        focus_days,
        focus_apps,
        focus_contexts,
        alert_events,
    };
    let json = serde_json::to_string_pretty(&bundle).map_err(std::io::Error::other)?;
    check_cancel(cancel)?;
    write_atomic_text(out_path, &json)?;
    on_progress(6, 6);
    Ok(total_records)
}

pub fn export_weekly_digest_csv(
    c: &Connection,
    out_path: &Path,
    anchor_date: NaiveDate,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_weekly_digest_csv_with_cancel(c, out_path, anchor_date, &cancel, &mut |_, _| {})
}

pub fn export_weekly_digest_csv_with_cancel(
    c: &Connection,
    out_path: &Path,
    anchor_date: NaiveDate,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    let digest = focus_weekly_digest(c, anchor_date);
    let expected = 3 + digest.top_apps.len() + digest.top_contexts.len();
    on_progress(0, expected.max(1));
    let mut csv = String::from(
        "section,name,detail,active_days,focused_secs,split_secs,bg_work_secs,media_audio_secs,idle_secs,battery_secs,late_secs,remote_secs,switches,longest_streak_secs,focus_sessions\n",
    );
    let cur = &digest.current;
    let prev = &digest.previous;
    csv.push_str(&format!(
        "summary,current_week,{}..{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
        csv_escape(&cur.from_day),
        csv_escape(&cur.to_day),
        cur.active_days,
        cur.active_secs,
        cur.visible_secs,
        cur.bg_work_secs,
        cur.bg_audio_secs,
        cur.idle_secs,
        cur.battery_secs,
        cur.late_secs,
        cur.remote_secs,
        cur.switches,
        cur.longest_streak_secs,
        digest.focus_sessions_current,
    ));
    csv.push_str(&format!(
        "summary,previous_week,{}..{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
        csv_escape(&prev.from_day),
        csv_escape(&prev.to_day),
        prev.active_days,
        prev.active_secs,
        prev.visible_secs,
        prev.bg_work_secs,
        prev.bg_audio_secs,
        prev.idle_secs,
        prev.battery_secs,
        prev.late_secs,
        prev.remote_secs,
        prev.switches,
        prev.longest_streak_secs,
        digest.focus_sessions_previous,
    ));
    csv.push_str(&format!(
        "summary,week_delta,vs_prior,{},{},{},{},{},{},{},{},{},{},{},{}\n",
        cur.active_days as i64 - prev.active_days as i64,
        cur.active_secs as i64 - prev.active_secs as i64,
        cur.visible_secs as i64 - prev.visible_secs as i64,
        cur.bg_work_secs as i64 - prev.bg_work_secs as i64,
        cur.bg_audio_secs as i64 - prev.bg_audio_secs as i64,
        cur.idle_secs as i64 - prev.idle_secs as i64,
        cur.battery_secs as i64 - prev.battery_secs as i64,
        cur.late_secs as i64 - prev.late_secs as i64,
        cur.remote_secs as i64 - prev.remote_secs as i64,
        cur.switches as i64 - prev.switches as i64,
        cur.longest_streak_secs as i64 - prev.longest_streak_secs as i64,
        digest.focus_sessions_current as i64 - digest.focus_sessions_previous as i64,
    ));
    let mut rows = 3usize;
    for app in &digest.top_apps {
        csv.push_str(&format!(
            "top_app,{},{},0,{},{},{},0,0,{},{},{},{},{},0\n",
            csv_escape(&app.name),
            csv_escape(&app.file),
            app.active_secs,
            app.visible_secs,
            app.bg_work_secs,
            app.battery_secs,
            app.late_secs,
            app.remote_secs,
            app.switches,
            app.longest_streak_secs,
        ));
        rows += 1;
    }
    for ctx in &digest.top_contexts {
        check_cancel(cancel)?;
        csv.push_str(&format!(
            "top_context,{},{},0,{},{},0,{},0,0,0,0,{},0,0\n",
            csv_escape(&ctx.context),
            csv_escape(&ctx.app_name),
            ctx.active_secs,
            ctx.visible_secs,
            ctx.bg_audio_secs,
            ctx.switches,
        ));
        rows += 1;
        on_progress(rows, expected.max(1));
    }
    check_cancel(cancel)?;
    write_atomic_text(out_path, &csv)?;
    on_progress(rows, rows);
    Ok(rows)
}

#[derive(Serialize)]
struct WeeklyDigestJsonBundle {
    generated_at: String,
    digest: FocusWeeklyDigest,
}

pub fn export_weekly_digest_json(
    c: &Connection,
    out_path: &Path,
    anchor_date: NaiveDate,
) -> std::io::Result<usize> {
    let cancel = AtomicBool::new(false);
    export_weekly_digest_json_with_cancel(c, out_path, anchor_date, &cancel, &mut |_, _| {})
}

pub fn export_weekly_digest_json_with_cancel(
    c: &Connection,
    out_path: &Path,
    anchor_date: NaiveDate,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    check_cancel(cancel)?;
    on_progress(0, 3);
    let digest = focus_weekly_digest(c, anchor_date);
    let rows = 2 + digest.top_apps.len() + digest.top_contexts.len();
    check_cancel(cancel)?;
    on_progress(1, 3);
    let bundle = WeeklyDigestJsonBundle {
        generated_at: Local::now().to_rfc3339(),
        digest,
    };
    let json = serde_json::to_string_pretty(&bundle).map_err(std::io::Error::other)?;
    check_cancel(cancel)?;
    on_progress(2, 3);
    write_atomic_text(out_path, &json)?;
    on_progress(3, 3);
    Ok(rows)
}

pub fn export_summary_json_with_cancel(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> std::io::Result<usize> {
    export_summary_json_impl(c, out_path, from_day, to_day, cancel, on_progress)
}

pub fn run_scheduled_export(
    db_path: &Path,
    dir: &Path,
    format: ExportFormat,
    keep: usize,
) -> std::io::Result<PathBuf> {
    let cancel = AtomicBool::new(false);
    run_scheduled_export_with_cancel(db_path, dir, format, keep, &cancel, &mut |_, _, _| {})
}

pub fn run_scheduled_export_with_cancel(
    db_path: &Path,
    dir: &Path,
    format: ExportFormat,
    keep: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize, &str),
) -> std::io::Result<PathBuf> {
    check_cancel(cancel)?;
    std::fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut batch_dir = dir.join(format!("omnimeter-export-{stamp}"));
    let mut seq = 1u32;
    while batch_dir.exists() {
        batch_dir = dir.join(format!("omnimeter-export-{stamp}_{seq:02}"));
        seq += 1;
    }
    std::fs::create_dir_all(&batch_dir)?;

    let run = (|| -> std::io::Result<()> {
        let conn = open_readonly(db_path).map_err(std::io::Error::other)?;
        let from = "0000-00-00";
        let to = "9999-99-99";
        let total_steps = match format {
            ExportFormat::Csv => 5,
            ExportFormat::Json => 1,
            ExportFormat::Both => 6,
        };
        let mut step = 0usize;
        if matches!(format, ExportFormat::Csv | ExportFormat::Both) {
            on_progress(step, total_steps, "Exporting traffic-days.csv");
            export_range_csv_with_cancel(
                &conn,
                &batch_dir.join("traffic-days.csv"),
                from,
                to,
                cancel,
                &mut |_, _| {},
            )?;
            step += 1;
            check_cancel(cancel)?;
            on_progress(step, total_steps, "Exporting apps-traffic.csv");
            export_apps_csv_with_cancel(
                &conn,
                &batch_dir.join("apps-traffic.csv"),
                from,
                to,
                cancel,
                &mut |_, _| {},
            )?;
            step += 1;
            check_cancel(cancel)?;
            on_progress(step, total_steps, "Exporting screen-time-days.csv");
            export_focus_range_csv(&conn, &batch_dir.join("screen-time-days.csv"), from, to)?;
            step += 1;
            check_cancel(cancel)?;
            on_progress(step, total_steps, "Exporting screen-time-apps.csv");
            export_focus_apps_csv(&conn, &batch_dir.join("screen-time-apps.csv"), from, to)?;
            step += 1;
            check_cancel(cancel)?;
            on_progress(step, total_steps, "Exporting sites-workspaces.csv");
            export_focus_contexts_csv(&conn, &batch_dir.join("sites-workspaces.csv"), from, to)?;
            step += 1;
        }
        if matches!(format, ExportFormat::Json | ExportFormat::Both) {
            check_cancel(cancel)?;
            on_progress(step, total_steps, "Exporting omnimeter-report.json");
            export_summary_json(&conn, &batch_dir.join("omnimeter-report.json"), from, to)?;
            step += 1;
        }
        on_progress(step, total_steps, "Finalizing");
        let _ = prune_rotated_entries(dir, "omnimeter-export-", None, true, keep.max(1));
        Ok(())
    })();
    if let Err(err) = run {
        let _ = std::fs::remove_dir_all(&batch_dir);
        return Err(err);
    }
    Ok(batch_dir)
}

#[cfg(test)]
mod tests {
    use super::csv_cell;

    #[test]
    fn csv_cell_neutralizes_formula_injection_and_quotes_delimiters() {
        assert_eq!(csv_cell("=CMD()"), "\"'=CMD()\"");
        assert_eq!(csv_cell("+1+2"), "\"'+1+2\"");
        assert_eq!(csv_cell("-2+3"), "\"'-2+3\"");
        assert_eq!(csv_cell("@SUM(A1)"), "\"'@SUM(A1)\"");
        assert_eq!(
            csv_cell("  =HYPERLINK(\"a\")"),
            "\"'  =HYPERLINK(\"\"a\"\")\""
        );
        assert_eq!(csv_cell("\t=1"), "\"'\t=1\"");
        assert_eq!(csv_cell("Brave Browser"), "Brave Browser");
        assert_eq!(csv_cell("Work, Docs"), "\"Work, Docs\"");
    }
}
