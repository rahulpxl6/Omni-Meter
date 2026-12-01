//! Human-readable formatting for speeds, byte totals, temperatures, clocks,
//! latencies, and power draw.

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
pub const BIT_UNITS: [&str; 4] = ["Kbps", "Mbps", "Gbps", "Tbps"];

#[derive(Clone, Debug, PartialEq)]
pub struct Speed {
    pub value: String,
    pub unit: &'static str,
}

impl std::fmt::Display for Speed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.unit.is_empty() { f.write_str(&self.value) } else { write!(f, "{} {}", self.value, self.unit) }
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
    if !bytes_per_sec.is_finite() {
        return Speed { value: "—".into(), unit: "" };
    }
    let bps = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 { bytes_per_sec } else { 0.0 };
    let (mut v, base, units) = match mode {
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
    match mode {
        UnitMode::Bytes => &BYTE_UNITS[..3],
        UnitMode::Bits => &BIT_UNITS[..3],
    }
}

pub fn bytes_parts(n: u64) -> (String, &'static str) {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = n as f64;
    let mut i = 0;
    while i < UNITS.len() - 1 && v >= 999.95 {
        v /= 1024.0;
        i += 1;
    }
    let s = if i == 0 {
        format!("{v:.0}")
    } else if v < 99.995 {
        format!("{v:.2}")
    } else {
        format!("{v:.1}")
    };
    (s, UNITS[i])
}

pub fn sensor_bytes(n: u64) -> String {
    if n == u64::MAX { "—".into() } else { bytes(n) }
}

pub fn bytes(n: u64) -> String {
    let (v, u) = bytes_parts(n);
    format!("{v} {u}")
}

pub fn speed_short(bytes_per_sec: f64, mode: UnitMode) -> String {
    let s = speed(bytes_per_sec, mode, Decimals::Auto);
    let Ok(v) = s.value.parse::<f64>() else { return s.value; };
    let value = if v >= 10.0 || v == v.trunc() { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{value} {}", s.unit)
}

/// Windows ICMP reports round-trip time at whole-millisecond resolution.
pub fn percent(value: f32) -> String {
    if value.is_finite() { format!("{value:.0}%") } else { "—".into() }
}

pub fn latency(ms: f32) -> String {
    if !ms.is_finite() || ms < 0.0 { return "—".into(); }
    if ms < 1.0 { return "<1 ms".into(); }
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
    if count == 0 { "Cycles unavailable".into() } else { format!("{count} cycles") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_speeds_and_hardware() {
        assert_eq!(speed(12_500_000.0, UnitMode::Bits, Decimals::Auto).to_string(), "100 Mbps");
        assert_eq!(bytes(4_520_000_000), "4.21 GiB");
        assert_eq!(ghz(4850.0), "4.85 GHz");
        assert_eq!(temp_c(62.4), "62°C");
    }
}
