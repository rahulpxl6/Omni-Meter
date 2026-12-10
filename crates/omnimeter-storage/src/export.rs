use crate::backup::prune_rotated_entries;
use crate::models::{AlertEventRow, AppFocusRow, AppHistoryRow, ContextFocusRow, FocusPeriodRow, PeriodRow};
use crate::queries::{apps_between, recent_alert_events};
use crate::schema::open_readonly;
use crate::wellbeing::{focus_apps_between, focus_contexts_between};
use chrono::Local;
use omnimeter_core::config::ExportFormat;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::{Path, PathBuf};
fn write_atomic_text(path: &Path, text: &str) -> std::io::Result<()> {
    omnimeter_core::config::write_atomic(path, text)
}

fn clean_f64(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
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
                "{},{},{},{},{},{:.2},{:.2},{:.1},{:.1},{:.1}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                clean_f64(r.get::<_, f64>(5)?),
                clean_f64(r.get::<_, f64>(6)?),
                clean_f32(r.get::<_, f32>(7)?),
                clean_f32(r.get::<_, f32>(8)?),
                clean_f32(r.get::<_, f32>(9)?),
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows {
        csv.push_str(&line.map_err(std::io::Error::other)?);
        count += 1;
    }
    write_atomic_text(out_path, &csv)?;
    Ok(count)
}

pub fn export_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let apps = apps_between(c, from_day, to_day);
    let mut csv = String::from(
        "app_name,exe_path,rx_bytes,tx_bytes,wan_rx_bytes,wan_tx_bytes,process_read_bytes,process_write_bytes\n",
    );
    for a in &apps {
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
    write_atomic_text(out_path, &csv)?;
    Ok(apps.len())
}

pub fn export_focus_range_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let mut st = c
        .prepare("SELECT day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs FROM focus_day WHERE day >= ?1 AND day <= ?2 ORDER BY day")
        .map_err(std::io::Error::other)?;
    let mut csv = String::from(
        "day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs\n",
    );
    let mut count = 0usize;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(format!(
                "{},{},{},{},{},{},{},{},{}\n",
                csv_escape(&r.get::<_, String>(0)?),
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows {
        csv.push_str(&line.map_err(std::io::Error::other)?);
        count += 1;
    }
    write_atomic_text(out_path, &csv)?;
    Ok(count)
}

pub fn export_focus_apps_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let apps = focus_apps_between(c, from_day, to_day);
    let mut csv = String::from(
        "app_name,exe_path,active_secs,visible_secs,bg_work_secs,minimized_secs,battery_secs,late_secs,switches,longest_streak_secs,net_rx_bytes,net_tx_bytes\n",
    );
    for a in &apps {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&a.name),
            csv_escape(&a.file),
            a.active_secs,
            a.visible_secs,
            a.bg_work_secs,
            a.minimized_secs,
            a.battery_secs,
            a.late_secs,
            a.switches,
            a.longest_streak_secs,
            a.net_rx,
            a.net_tx,
        ));
    }
    write_atomic_text(out_path, &csv)?;
    Ok(apps.len())
}

pub fn export_focus_contexts_csv(
    c: &Connection,
    out_path: &Path,
    from_day: &str,
    to_day: &str,
) -> std::io::Result<usize> {
    let rows = focus_contexts_between(c, from_day, to_day);
    let mut csv = String::from("host_app,context,exe_path,foreground_secs,split_secs,background_audio_secs,legacy_activity_secs,switches\n");
    for r in &rows {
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
    write_atomic_text(out_path, &csv)?;
    Ok(rows.len())
}

#[derive(Serialize)]
struct JsonExportBundle {
    generated_at: String,
    from_day: String,
    to_day: String,
    days: Vec<PeriodRow>,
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
    let mut days = Vec::new();
    let mut st = c
        .prepare(
            "SELECT day,rx,tx,wan_rx,wan_tx,peak_rx,peak_tx,cpu_peak,gpu_peak,max_temp_c
             FROM day WHERE day >= ?1 AND day <= ?2 ORDER BY day",
        )
        .map_err(std::io::Error::other)?;
    let rows = st
        .query_map(params![from_day, to_day], |r| {
            Ok(PeriodRow {
                key: r.get(0)?,
                rx: r.get::<_, i64>(1)?.max(0) as u64,
                tx: r.get::<_, i64>(2)?.max(0) as u64,
                wan_rx: r.get::<_, i64>(3)?.max(0) as u64,
                wan_tx: r.get::<_, i64>(4)?.max(0) as u64,
                peak_rx: clean_f64(r.get(5)?),
                peak_tx: clean_f64(r.get(6)?),
                cpu_peak: clean_f32(r.get(7)?),
                gpu_peak: clean_f32(r.get(8)?),
                max_temp_c: clean_f32(r.get(9)?),
            })
        })
        .map_err(std::io::Error::other)?;
    for row in rows {
        days.push(row.map_err(std::io::Error::other)?);
    }

    let mut focus_days = Vec::new();
    let mut st = c
        .prepare(
            "SELECT day,active_secs,visible_secs,bg_work_secs,idle_secs,battery_secs,late_secs,switches,longest_streak_secs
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
                switches: r.get::<_, i64>(7)?.max(0) as u32,
                longest_streak_secs: r.get::<_, i64>(8)?.max(0) as u64,
            })
        })
        .map_err(std::io::Error::other)?;
    for row in rows {
        focus_days.push(row.map_err(std::io::Error::other)?);
    }

    let apps = apps_between(c, from_day, to_day);
    let focus_apps = focus_apps_between(c, from_day, to_day);
    let focus_contexts = focus_contexts_between(c, from_day, to_day);
    let alert_events = recent_alert_events(c, 250);
    let total_records = days.len() + apps.len() + focus_days.len() + focus_apps.len();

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
    write_atomic_text(out_path, &json)?;
    Ok(total_records)
}

pub fn run_scheduled_export(
    db_path: &Path,
    dir: &Path,
    format: ExportFormat,
    keep: usize,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut batch_dir = dir.join(format!("omnimeter-export-{stamp}"));
    let mut seq = 1u32;
    while batch_dir.exists() {
        batch_dir = dir.join(format!("omnimeter-export-{stamp}_{seq:02}"));
        seq += 1;
    }
    std::fs::create_dir_all(&batch_dir)?;

    let conn = open_readonly(db_path).map_err(std::io::Error::other)?;
    let from = "0000-00-00";
    let to = "9999-99-99";
    if matches!(format, ExportFormat::Csv | ExportFormat::Both) {
        export_range_csv(&conn, &batch_dir.join("traffic-days.csv"), from, to)?;
        export_apps_csv(&conn, &batch_dir.join("apps-traffic.csv"), from, to)?;
        export_focus_range_csv(&conn, &batch_dir.join("screen-time-days.csv"), from, to)?;
        export_focus_apps_csv(&conn, &batch_dir.join("screen-time-apps.csv"), from, to)?;
        export_focus_contexts_csv(&conn, &batch_dir.join("sites-workspaces.csv"), from, to)?;
    }
    if matches!(format, ExportFormat::Json | ExportFormat::Both) {
        export_summary_json(&conn, &batch_dir.join("omnimeter-report.json"), from, to)?;
    }
    let _ = prune_rotated_entries(dir, "omnimeter-export-", None, true, keep.max(1));
    Ok(batch_dir)
}
