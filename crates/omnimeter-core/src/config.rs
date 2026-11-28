//! User configuration stored atomically in `%LOCALAPPDATA%\OmniMeter\config.json`.

use crate::format::{Decimals, UnitMode};
use omnimeter_ipc::instance_suffix;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Connection {
    /// Follow the active internet interface (IPv4 + IPv6 route probe, including VPN tunnels).
    Auto,
    /// Sum of all connected physical/tunnel interfaces (excluding loopback).
    All,
    /// Specific adapter identified by GUID.
    Adapter { id: String, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    TaskbarRight,
    TaskbarLeft,
    Floating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiMonitorMode {
    PrimaryOnly,
    AllTaskbars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterLayout {
    Stacked,
    Inline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillGrouping {
    #[default]
    Unified,
    Separate,
}

/// Metric chips displayed inside the taskbar pill / desktop gadget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricChip {
    Net,
    Ping,
    Cpu,
    Ram,
    Gpu,
    Disk,
    Battery,
}

impl MetricChip {
    pub fn key(self) -> &'static str {
        match self {
            Self::Net => "net",
            Self::Ping => "ping",
            Self::Cpu => "cpu",
            Self::Ram => "ram",
            Self::Gpu => "gpu",
            Self::Disk => "disk",
            Self::Battery => "battery",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Net => "Network",
            Self::Ping => "Latency",
            Self::Cpu => "CPU",
            Self::Ram => "Memory",
            Self::Gpu => "GPU",
            Self::Disk => "Disk I/O",
            Self::Battery => "Battery",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    System,
    ObsidianDither,
    CyberHud,
    AuroraTeal,
    CobaltDusk,
    FluentDark,
    FluentLight,
}

impl ThemePreset {
    /// Resolves whether the selected theme renders on a dark surface given OS taskbar appearance.
    pub fn is_dark(self, os_dark: bool) -> bool {
        match self {
            Self::FluentLight => false,
            Self::System => os_dark,
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heat {
    pub enabled: bool,
    pub busy: f64,
    pub heavy: f64,
    pub extreme: f64,
}

impl Default for Heat {
    fn default() -> Self {
        Self {
            enabled: true,
            busy: 1.0 * MB,
            heavy: 10.0 * MB,
            extreme: 40.0 * MB,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub on: bool,
    pub gb: f64,
}

impl Default for Limit {
    fn default() -> Self {
        Self { on: false, gb: 100.0 }
    }
}

impl Limit {
    pub fn bytes(&self) -> Option<u64> {
        (self.on && self.gb > 0.0).then_some((self.gb * 1024.0 * 1024.0 * 1024.0) as u64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarShows {
    Closest,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub daily: Limit,
    pub weekly: Limit,
    pub monthly: Limit,
    pub month_starts: u32,
    pub download_only: bool,
    pub bar: bool,
    pub bar_shows: BarShows,
    pub notify: bool,
    /// Optional Wi-Fi SSID / connection profile quota overrides.
    pub profile_name: String,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            daily: Limit { on: false, gb: 5.0 },
            weekly: Limit { on: false, gb: 25.0 },
            monthly: Limit { on: false, gb: 100.0 },
            month_starts: 1,
            download_only: false,
            bar: true,
            bar_shows: BarShows::Closest,
            notify: true,
            profile_name: String::new(),
        }
    }
}

impl Limits {
    pub fn any(&self) -> bool {
        self.daily.bytes().is_some() || self.weekly.bytes().is_some() || self.monthly.bytes().is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertRules {
    pub enabled: bool,
    pub cpu_temp_c: f32,
    pub gpu_temp_c: f32,
    pub nvme_temp_c: f32,
    pub high_ping_ms: f32,
    pub cpu_sustained_pct: f32,
    pub sustained_secs: u32,
}

impl Default for AlertRules {
    fn default() -> Self {
        Self {
            enabled: true,
            cpu_temp_c: 90.0,
            gpu_temp_c: 85.0,
            nvme_temp_c: 70.0,
            high_ping_ms: 150.0,
            cpu_sustained_pct: 95.0,
            sustained_secs: 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub connection: Connection,
    pub exclude_lan_from_live_speeds: bool,
    pub exclude_lan_from_app_history: bool,
    pub placement: Placement,
    pub multi_monitor: MultiMonitorMode,
    pub offset: i32,
    pub floating_pos: Option<(i32, i32)>,
    pub layout: MeterLayout,
    pub pill_grouping: PillGrouping,
    pub separate_positions: BTreeMap<String, (i32, i32)>,
    pub chips: Vec<MetricChip>,
    pub show_sparkline_in_taskbar: bool,
    pub show_temps_in_pill: bool,
    pub upload_first: bool,
    pub font: String,
    pub font_size: f32,
    pub show_arrows: bool,
    pub animations: bool,
    pub dither_fx: bool,
    pub unit: UnitMode,
    pub decimals: Decimals,
    pub heat: Heat,
    pub start_with_windows: bool,
    pub show_tray_icon: bool,
    pub keep_background_on_close: bool,
    pub show_osd: bool,
    pub hud_hotkey: String,
    pub ping_target: String,
    pub enable_pawnio_sensors: bool,
    pub theme: ThemePreset,
    pub language: String,
    pub keep_minutes_days: u32,
    pub auto_update: bool,
    pub migrated_from_speedmeter: bool,
    pub limits: Limits,
    pub alerts: AlertRules,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            connection: Connection::Auto,
            exclude_lan_from_live_speeds: false,
            exclude_lan_from_app_history: false,
            placement: Placement::Floating,
            multi_monitor: MultiMonitorMode::AllTaskbars,
            offset: 0,
            floating_pos: None,
            layout: MeterLayout::Stacked,
            pill_grouping: PillGrouping::Unified,
            separate_positions: BTreeMap::new(),
            chips: vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Ram],
            show_sparkline_in_taskbar: true,
            show_temps_in_pill: true,
            upload_first: true,
            font: "Inter".into(),
            font_size: 10.5,
            show_arrows: true,
            animations: true,
            dither_fx: true,
            unit: UnitMode::Bytes,
            decimals: Decimals::Auto,
            heat: Heat::default(),
            start_with_windows: true,
            show_tray_icon: true,
            keep_background_on_close: true,
            show_osd: false,
            hud_hotkey: "Alt+Space".into(),
            ping_target: "1.1.1.1".into(),
            enable_pawnio_sensors: true,
            theme: ThemePreset::ObsidianDither,
            language: String::new(),
            keep_minutes_days: 90,
            auto_update: true,
            migrated_from_speedmeter: false,
            limits: Limits::default(),
            alerts: AlertRules::default(),
        }
    }
}

pub const FONT_CHOICES: [&str; 5] = [
    "Inter",
    "Inter + Mono",
    "JetBrains Mono",
    "Segoe UI",
    "Cascadia Mono",
];

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OMNIMETER_DATA_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("OmniMeter");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn legacy_speedmeter_db() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let p = base.join("SpeedMeter").join("history.db");
    p.exists().then_some(p)
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn db_path() -> PathBuf {
    data_dir().join("telemetry.db")
}

pub fn log_path() -> PathBuf {
    data_dir().join("omnimeter.log")
}

pub fn exists() -> bool {
    config_path().exists()
}

pub fn is_isolated_instance() -> bool {
    !instance_suffix().is_empty()
}

pub fn load() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .map(sanitize)
        .unwrap_or_default()
}

fn sanitize(mut c: Config) -> Config {
    c.font_size = c.font_size.clamp(8.5, 16.0);
    c.offset = c.offset.clamp(-2000, 2000);
    c.keep_minutes_days = c.keep_minutes_days.clamp(1, 3650);
    c.limits.month_starts = c.limits.month_starts.clamp(1, 28);
    for l in [&mut c.limits.daily, &mut c.limits.weekly, &mut c.limits.monthly] {
        l.gb = if l.gb.is_finite() { l.gb.clamp(0.1, 1_000_000.0) } else { 100.0 };
    }
    c.font = match c.font.trim() {
        "" | "Bahnschrift" | "Segoe UI Variable Text" => "Inter".into(),
        "Consolas" => "Inter + Mono".into(),
        other => other.to_string(),
    };
    let mut seen_chips = Vec::with_capacity(c.chips.len());
    c.chips.retain(|chip| {
        if seen_chips.contains(chip) {
            false
        } else {
            seen_chips.push(*chip);
            true
        }
    });
    if c.chips.is_empty() {
        c.chips.push(MetricChip::Net);
    }
    if c.ping_target.trim().is_empty() {
        c.ping_target = "1.1.1.1".into();
    }
    let h = &mut c.heat;
    h.busy = h.busy.max(1024.0);
    h.heavy = h.heavy.max(h.busy * 1.01);
    h.extreme = h.extreme.max(h.heavy * 1.01);
    c
}

/// Atomic file write with brief retry on Windows AV/reader sharing locks.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    for attempt in 0..5 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 4 => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
    Ok(())
}

pub fn save(c: &Config) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(c).map_err(std::io::Error::other)?;
    write_atomic(&config_path(), &text)
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_sanitize() {
        let c = Config {
            font_size: 99.0,
            font: "Consolas".into(),
            chips: vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Net],
            ..Default::default()
        };
        let s = sanitize(c);
        assert_eq!(s.font_size, 16.0);
        assert_eq!(s.font, "Inter + Mono");
        assert_eq!(s.chips, vec![MetricChip::Net, MetricChip::Cpu]);
        assert_eq!(s.theme, ThemePreset::ObsidianDither);
        assert_eq!(s.placement, Placement::Floating);
        assert!(s.show_temps_in_pill);

        let empty = Config {
            chips: Vec::new(),
            font: "Bahnschrift".into(),
            ..Default::default()
        };
        let s2 = sanitize(empty);
        assert_eq!(s2.chips, vec![MetricChip::Net]);
        assert_eq!(s2.font, "Inter");
    }
}
