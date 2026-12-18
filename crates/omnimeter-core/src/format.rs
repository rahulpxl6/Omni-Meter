//! Human-readable formatting for speeds, byte totals, temperatures, clocks,
//! latencies, and power draw.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitMode {
    Bytes,
    Bits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decimals {
    Auto,
    One,
    Two,
}

pub const BYTE_UNITS: [&str; 4] = ["KiB/s", "MiB/s", "GiB/s", "TiB/s"];
pub const DECIMAL_BYTE_UNITS: [&str; 4] = ["KB/s", "MB/s", "GB/s", "TB/s"];
pub const BIT_UNITS: [&str; 4] = ["Kbps", "Mbps", "Gbps", "Tbps"];

#[derive(Clone, Debug, PartialEq)]
pub struct Speed {
    pub value: String,
    pub unit: &'static str,
}

impl std::fmt::Display for Speed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.unit.is_empty() {
            f.write_str(&self.value)
        } else {
            write!(f, "{} {}", self.value, self.unit)
        }
    }
}

fn number(v: f64, decimals: Decimals) -> String {
    match decimals {
        Decimals::Auto => {
            if v < 9.995 {
                format!("{v:.2}")
            } else if v < 99.95 {
                format!("{v:.1}")
            } else {
                format!("{v:.0}")
            }
        }
        Decimals::One => format!("{v:.1}"),
        Decimals::Two => format!("{v:.2}"),
    }
}

pub fn speed(bytes_per_sec: f64, mode: UnitMode, decimals: Decimals) -> Speed {
    speed_with_base(bytes_per_sec, mode, decimals, true)
}

pub fn speed_with_base(
    bytes_per_sec: f64,
    mode: UnitMode,
    decimals: Decimals,
    decimal_gb: bool,
) -> Speed {
    if !bytes_per_sec.is_finite() {
        return Speed {
            value: "—".into(),
            unit: "",
        };
    }
    let bps = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 {
        bytes_per_sec
    } else {
        0.0
    };
    let (mut v, base, units) = match mode {
        UnitMode::Bytes if decimal_gb => (bps / 1000.0, 1000.0, &DECIMAL_BYTE_UNITS),
        UnitMode::Bytes => (bps / 1024.0, 1024.0, &BYTE_UNITS),
        UnitMode::Bits => (bps * 8.0 / 1000.0, 1000.0, &BIT_UNITS),
    };
    let mut i = 0;
    while i < units.len() - 1 && v >= 999.5 {
        v /= base;
        i += 1;
    }
    Speed {
        value: number(v, decimals),
        unit: units[i],
    }
}

pub fn widest_values(decimals: Decimals) -> &'static [&'static str] {
    match decimals {
        Decimals::Auto => &["8.88", "88.8", "888"],
        Decimals::One => &["888.8"],
        Decimals::Two => &["888.88"],
    }
}

pub fn units(mode: UnitMode) -> &'static [&'static str] {
    units_with_base(mode, true)
}

pub fn units_with_base(mode: UnitMode, decimal_gb: bool) -> &'static [&'static str] {
    match mode {
        UnitMode::Bytes if decimal_gb => &DECIMAL_BYTE_UNITS[..3],
        UnitMode::Bytes => &BYTE_UNITS[..3],
        UnitMode::Bits => &BIT_UNITS[..3],
    }
}

fn bytes_parts_with_base(n: u64, base: f64, units: [&'static str; 6]) -> (String, &'static str) {
    let mut v = n as f64;
    let mut i = 0;
    while i < units.len() - 1 && v >= 999.5 {
        v /= base;
        i += 1;
    }
    let s = if i == 0 {
        format!("{v:.0}")
    } else if v < 99.995 {
        format!("{v:.2}")
    } else {
        format!("{v:.1}")
    };
    (s, units[i])
}

pub fn bytes_parts(n: u64) -> (String, &'static str) {
    bytes_parts_with_base(n, 1024.0, ["B", "KiB", "MiB", "GiB", "TiB", "PiB"])
}

pub fn bytes_parts_decimal(n: u64) -> (String, &'static str) {
    bytes_parts_with_base(n, 1000.0, ["B", "KB", "MB", "GB", "TB", "PB"])
}

pub fn sensor_bytes(n: u64) -> String {
    sensor_bytes_with_unit(n, true)
}

pub fn bytes(n: u64) -> String {
    bytes_decimal(n)
}

pub fn bytes_binary(n: u64) -> String {
    let (v, u) = bytes_parts(n);
    format!("{v} {u}")
}

pub fn bytes_decimal(n: u64) -> String {
    let (v, u) = bytes_parts_decimal(n);
    format!("{v} {u}")
}

pub fn bytes_with_unit(n: u64, decimal_gb: bool) -> String {
    if decimal_gb {
        bytes_decimal(n)
    } else {
        bytes_binary(n)
    }
}

pub fn sensor_bytes_with_unit(n: u64, decimal_gb: bool) -> String {
    if n == u64::MAX {
        "—".into()
    } else {
        bytes_with_unit(n, decimal_gb)
    }
}

pub fn gigabytes_value(bytes: u64, decimal_gb: bool) -> f64 {
    let base = if decimal_gb {
        1_000_000_000.0
    } else {
        1_073_741_824.0
    };
    bytes as f64 / base
}

pub fn gigabytes_unit(decimal_gb: bool) -> &'static str {
    if decimal_gb {
        "GB"
    } else {
        "GiB"
    }
}

pub fn ram_pair_text(used_bytes: u64, total_bytes: u64, decimal_gb: bool) -> String {
    let used = gigabytes_value(used_bytes, decimal_gb);
    let total = gigabytes_value(total_bytes, decimal_gb);
    format!("{used:.1} / {total:.1} {}", gigabytes_unit(decimal_gb))
}

/// Converts a binary-formatted SMBIOS RAM summary (e.g. `"16.00 GiB DDR4-3200 ..."`)
/// into decimal GB when `decimal_gb` is active.
pub fn ram_summary_with_unit(summary: &str, decimal_gb: bool) -> String {
    if !decimal_gb || summary.is_empty() {
        return summary.to_owned();
    }
    for (suffix, mult) in [
        (" TiB ", 1024.0_f64.powi(4)),
        (" GiB ", 1024.0_f64.powi(3)),
        (" MiB ", 1024.0_f64.powi(2)),
    ] {
        if let Some((num, rest)) = summary.split_once(suffix) {
            if let Ok(val) = num.trim().parse::<f64>() {
                let raw = (val * mult).round() as u64;
                return format!("{} {}", bytes_decimal(raw), rest);
            }
        }
    }
    summary.to_owned()
}

pub fn speed_short(bytes_per_sec: f64, mode: UnitMode) -> String {
    speed_short_with_base(bytes_per_sec, mode, true)
}

pub fn speed_short_with_base(bytes_per_sec: f64, mode: UnitMode, decimal_gb: bool) -> String {
    let s = speed_with_base(bytes_per_sec, mode, Decimals::Auto, decimal_gb);
    let Ok(v) = s.value.parse::<f64>() else {
        return s.value;
    };
    let value = if v >= 10.0 || v == v.trunc() {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    };
    format!("{value} {}", s.unit)
}

/// Formats a finite percentage rounded to whole percent without negative zero (`-0%`).
pub fn percent(value: f32) -> String {
    if value.is_finite() {
        let clamped = if value.abs() < 0.5 { 0.0 } else { value };
        format!("{clamped:.0}%")
    } else {
        "—".into()
    }
}

pub fn latency(ms: f32) -> String {
    if !ms.is_finite() || ms < 0.0 {
        return "—".into();
    }
    if ms < 1.0 {
        return "<1 ms".into();
    }
    format!("{ms:.0} ms")
}

pub fn ghz(mhz: f32) -> String {
    if !mhz.is_finite() || mhz <= 0.0 {
        "—".into()
    } else if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{:.0} MHz", mhz)
    }
}

pub fn temp_c(c: f32) -> String {
    if c > 0.0 && c.is_finite() {
        format!("{:.0}°C", c)
    } else {
        "—".into()
    }
}

pub fn battery_cycles(count: u32) -> String {
    if count == 0 {
        "Cycles unavailable".into()
    } else {
        format!("{count} cycles")
    }
}

pub fn duration_secs(secs: u64) -> String {
    if secs == 0 {
        return "0m".into();
    }
    if secs < 60 {
        return format!("{secs}s");
    }
    let total_mins = secs / 60;
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h == 0 {
        format!("{m}m")
    } else if m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h {m:02}m")
    }
}

pub fn duration_compact(secs: u64) -> String {
    if secs == 0 {
        return "0m".into();
    }
    if secs < 60 {
        return format!("{secs}s");
    }
    let total_mins = secs / 60;
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h == 0 {
        format!("{m}m")
    } else if m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h{m:02}")
    }
}

pub fn countdown_secs(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn hour_12_parts(hour: u32) -> (u32, &'static str) {
    let h = hour % 24;
    match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    }
}

pub fn clock_hour_short(hour: u32, use_24h: bool) -> String {
    let h = hour % 24;
    if use_24h {
        format!("{h:02}h")
    } else {
        let (h12, suf) = hour_12_parts(h);
        format!("{h12}{}", if suf == "AM" { "a" } else { "p" })
    }
}

pub fn clock_hour_point(hour: u32, use_24h: bool) -> String {
    let h = hour % 24;
    if use_24h {
        format!("{h:02}:00")
    } else {
        let (h12, suf) = hour_12_parts(h);
        format!("{h12}:00 {suf}")
    }
}

pub fn clock_hour_range(hour: u32, use_24h: bool) -> String {
    let h = hour % 24;
    if use_24h {
        format!("{h:02}:00 – {h:02}:59")
    } else {
        let (h12, suf) = hour_12_parts(h);
        format!("{h12}:00 – {h12}:59 {suf}")
    }
}

pub fn clock_window(start_hour: u32, end_hour: u32, use_24h: bool) -> String {
    format!(
        "{} – {}",
        clock_hour_point(start_hour, use_24h),
        clock_hour_point(end_hour, use_24h)
    )
}

pub fn clock_hm(dt: DateTime<Local>, use_24h: bool) -> String {
    if use_24h {
        dt.format("%H:%M").to_string()
    } else {
        let s = dt.format("%I:%M %p").to_string();
        s.strip_prefix('0').unwrap_or(&s).to_string()
    }
}

pub fn clock_hms(dt: DateTime<Local>, use_24h: bool) -> String {
    if use_24h {
        dt.format("%H:%M:%S").to_string()
    } else {
        let s = dt.format("%I:%M:%S %p").to_string();
        s.strip_prefix('0').unwrap_or(&s).to_string()
    }
}

pub fn clock_md_hms(dt: DateTime<Local>, use_24h: bool) -> String {
    format!("{} {}", dt.format("%b %d"), clock_hms(dt, use_24h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_speeds_and_hardware() {
        assert_eq!(
            speed(12_500_000.0, UnitMode::Bits, Decimals::Auto).to_string(),
            "100 Mbps"
        );
        assert_eq!(
            speed(1_000_000.0, UnitMode::Bytes, Decimals::Auto).to_string(),
            "1.00 MB/s"
        );
        assert_eq!(
            speed_with_base(1_000_000.0, UnitMode::Bytes, Decimals::Auto, false).to_string(),
            "977 KiB/s"
        );
        assert_eq!(
            speed_with_base(1_000_000.0, UnitMode::Bytes, Decimals::Auto, true).to_string(),
            "1.00 MB/s"
        );
        assert_eq!(units(UnitMode::Bytes), ["KB/s", "MB/s", "GB/s"]);
        assert_eq!(
            units_with_base(UnitMode::Bytes, false),
            ["KiB/s", "MiB/s", "GiB/s"]
        );
        assert_eq!(bytes(4_520_000_000), "4.52 GB");
        assert_eq!(bytes_binary(4_520_000_000), "4.21 GiB");
        assert_eq!(bytes_decimal(4_520_000_000), "4.52 GB");
        assert_eq!(bytes_with_unit(100_000_000_000, true), "100.0 GB");
        assert_eq!(
            ram_pair_text(8_589_934_592, 17_179_869_184, false),
            "8.0 / 16.0 GiB"
        );
        assert_eq!(
            ram_pair_text(8_589_934_592, 17_179_869_184, true),
            "8.6 / 17.2 GB"
        );
        assert_eq!(
            ram_summary_with_unit("16.00 GiB DDR4-3200 SODIMM · 2/2 slots", true),
            "17.18 GB DDR4-3200 SODIMM · 2/2 slots"
        );
        assert_eq!(ghz(4850.0), "4.85 GHz");
        assert_eq!(temp_c(62.4), "62°C");
        assert_eq!(duration_secs(0), "0m");
        assert_eq!(duration_secs(45), "45s");
        assert_eq!(duration_secs(600), "10m");
        assert_eq!(duration_secs(3600), "1h");
        assert_eq!(duration_secs(7500), "2h 05m");
        assert_eq!(duration_compact(7500), "2h05");
        assert_eq!(countdown_secs(125), "02:05");
        assert_eq!(countdown_secs(3665), "1:01:05");
        assert_eq!(clock_hour_short(0, false), "12a");
        assert_eq!(clock_hour_short(14, false), "2p");
        assert_eq!(clock_hour_short(14, true), "14h");
        assert_eq!(clock_hour_point(0, false), "12:00 AM");
        assert_eq!(clock_hour_point(14, false), "2:00 PM");
        assert_eq!(clock_hour_point(14, true), "14:00");
        assert_eq!(clock_hour_range(14, false), "2:00 – 2:59 PM");
        assert_eq!(clock_hour_range(14, true), "14:00 – 14:59");
        assert_eq!(clock_window(23, 7, false), "11:00 PM – 7:00 AM");
        assert_eq!(clock_window(23, 7, true), "23:00 – 07:00");
    }
}
