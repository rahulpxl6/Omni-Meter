//! Windows SRUM (`powercfg /srumutil /csv`) importer & parser.
//! Parses historical per-app energy/network/screen-time data without mixing its estimation
//! methodology into live ETW measurements; consumers label records as `OS SRUM Baseline`.

use crate::config::friendly_app_name;
use crate::sys::canonical_app_key;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SrumAppDayRecord {
    pub date: String,
    pub app_key: String,
    pub app_name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub screen_secs: u64,
    pub energy_mwh: u64,
}

fn split_csv_row(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                let _ = chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == ',' && !in_quotes {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn normalize_srum_date(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.len() >= 10 && t.is_char_boundary(10) && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-'
    {
        let prefix = &t[..10];
        if chrono::NaiveDate::parse_from_str(prefix, "%Y-%m-%d").is_ok() {
            return Some(prefix.to_string());
        }
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%m/%d/%Y %I:%M:%S %p",
        "%m/%d/%Y %H:%M:%S",
        "%d/%m/%Y %H:%M:%S",
    ] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, fmt) {
            return Some(dt.date().format("%Y-%m-%d").to_string());
        }
    }
    None
}

fn clean_srum_app_id(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.eq_ignore_ascii_case("system")
    {
        return None;
    }
    // Many SRUM AppIds take `!AppId` package suffix or NT device paths (`\Device\HarddiskVolume3\...`).
    let stripped_bang = trimmed.split('!').next().unwrap_or(trimmed).trim();
    let normalized =
        crate::sys::dos_device_path(stripped_bang).unwrap_or_else(|| stripped_bang.to_string());
    let key = canonical_app_key(&normalized);
    if key.is_empty() {
        return None;
    }
    let name = friendly_app_name(&normalized, "");
    Some((key, name))
}

fn parse_u64_cell(raw: Option<&String>) -> u64 {
    raw.and_then(|s| s.trim().replace(',', "").parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v as u64)
        .unwrap_or(0)
}

/// Parses CSV produced by `powercfg /srumutil /output <path> /csv` into daily app summaries.
pub fn parse_srumutil_csv(csv_text: &str) -> Result<Vec<SrumAppDayRecord>, String> {
    let text = csv_text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| "SRUM CSV file is empty".to_string())?;
    let headers: Vec<String> = split_csv_row(header_line)
        .into_iter()
        .map(|h| h.to_ascii_lowercase().replace([' ', '_', '-'], ""))
        .collect();

    let find_exact = |candidates: &[&str]| -> Option<usize> {
        headers
            .iter()
            .position(|h| candidates.iter().any(|c| h == c))
    };
    let find_col = |candidates: &[&str]| -> Option<usize> {
        find_exact(candidates).or_else(|| {
            headers
                .iter()
                .position(|h| candidates.iter().any(|c| h.contains(c)))
        })
    };

    let app_col = find_col(&["appid", "appname", "application"])
        .ok_or_else(|| "Missing `AppId` column in SRUM CSV".to_string())?;
    let ts_col = find_exact(&["timestamp", "date", "time", "datetime", "eventtime"]);

    let col_fg_rx = find_col(&[
        "foregroundbytesread",
        "networkbytesreceived",
        "bytesreceived",
        "bytesrecvd",
    ]);
    let col_bg_rx = find_col(&["backgroundbytesread"]);
    let col_fg_tx = find_col(&["foregroundbyteswritten", "networkbytessent", "bytessent"]);
    let col_bg_tx = find_col(&["backgroundbyteswritten"]);
    let col_face = find_col(&["facetime", "foregroundduration", "screensecs"]);
    let col_energy = find_col(&[
        "totalenergyconsumption",
        "energyloss",
        "cpuenergyconsumption",
        "energymwh",
    ]);
    let energy_is_mj = col_energy
        .and_then(|i| headers.get(i))
        .is_some_and(|h| !h.contains("mwh"));

    let mut by_key: BTreeMap<(String, String), SrumAppDayRecord> = BTreeMap::new();

    for line in lines {
        let cells = split_csv_row(line);
        let Some(raw_app) = cells.get(app_col) else {
            continue;
        };
        let Some((app_key, app_name)) = clean_srum_app_id(raw_app) else {
            continue;
        };
        let Some(date) = ts_col
            .and_then(|i| cells.get(i))
            .and_then(|s| normalize_srum_date(s))
        else {
            // Skip rows without a valid timestamp rather than misattributing them to today.
            continue;
        };

        let rx_bytes = parse_u64_cell(col_fg_rx.and_then(|i| cells.get(i)))
            .saturating_add(parse_u64_cell(col_bg_rx.and_then(|i| cells.get(i))));
        let tx_bytes = parse_u64_cell(col_fg_tx.and_then(|i| cells.get(i)))
            .saturating_add(parse_u64_cell(col_bg_tx.and_then(|i| cells.get(i))));
        let screen_secs = parse_u64_cell(col_face.and_then(|i| cells.get(i)));
        let raw_energy = parse_u64_cell(col_energy.and_then(|i| cells.get(i)));
        // `powercfg /srumutil` reports energy in millijoules (1 mWh = 3,600 mJ).
        let energy_mwh = if energy_is_mj {
            (raw_energy as f64 / 3600.0).round() as u64
        } else {
            raw_energy
        };
        if rx_bytes == 0 && tx_bytes == 0 && screen_secs == 0 && energy_mwh == 0 {
            continue;
        }
        let rec = by_key
            .entry((date.clone(), app_key.clone()))
            .or_insert_with(|| SrumAppDayRecord {
                date,
                app_key,
                app_name,
                rx_bytes: 0,
                tx_bytes: 0,
                screen_secs: 0,
                energy_mwh: 0,
            });
        rec.rx_bytes = rec.rx_bytes.saturating_add(rx_bytes);
        rec.tx_bytes = rec.tx_bytes.saturating_add(tx_bytes);
        rec.screen_secs = rec.screen_secs.saturating_add(screen_secs);
        rec.energy_mwh = rec.energy_mwh.saturating_add(energy_mwh);
    }

    Ok(by_key.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_powercfg_srumutil_csv_and_aggregates_per_day_app() {
        // TotalEnergyConsumption in powercfg /srumutil is in millijoules (1 mWh = 3,600 mJ).
        let csv = "\u{feff}AppId,UserId,TimeStamp,FaceTime,BytesReceived,BytesSent,TotalEnergyConsumption\n\
\"C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe\",S-1-5-21-1,2026-12-09 14:22:00,320,1048576,262144,1476000\n\
\"C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe\",S-1-5-21-1,2026-12-09 15:01:00,180,2097152,131072,792000\n\
\"C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe\",S-1-5-21-1,bad-date,99,1,1,3600\n\
\"Unknown\",S-1-5-18,2026-12-09 16:00:00,0,0,0,50\n";

        let rows = parse_srumutil_csv(csv).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].date, "2026-12-09");
        assert_eq!(rows[0].screen_secs, 500);
        assert_eq!(rows[0].rx_bytes, 3_145_728);
        assert_eq!(rows[0].tx_bytes, 393_216);
        assert_eq!(rows[0].energy_mwh, 630);
        // Non-ASCII multi-byte character crossing byte index 10 must never panic.
        assert_eq!(normalize_srum_date("2026-01-é"), None);
    }
}
