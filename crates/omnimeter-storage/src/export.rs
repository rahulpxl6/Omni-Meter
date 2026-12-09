use crate::queries::apps_between;
use crate::wellbeing::{focus_apps_between, focus_contexts_between};
use rusqlite::{Connection, params};
use std::path::Path;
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
                r.get::<_, f64>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, f32>(7)?,
                r.get::<_, f32>(8)?,
                r.get::<_, f32>(9)?,
            ))
        })
        .map_err(std::io::Error::other)?;
    for line in rows.flatten() {
        csv.push_str(&line);
        count += 1;
    }
    std::fs::write(out_path, csv)?;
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
    std::fs::write(out_path, csv)?;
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
    for line in rows.flatten() {
        csv.push_str(&line);
        count += 1;
    }
    std::fs::write(out_path, csv)?;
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
    std::fs::write(out_path, csv)?;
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
    std::fs::write(out_path, csv)?;
    Ok(rows.len())
}
