use serde::{Deserialize, Serialize};
use std::sync::mpsc;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MinuteRecord {
    pub ts: i64,
    pub day: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub peak_rx: f64,
    pub peak_tx: f64,
    pub cpu_avg: f32,
    pub sample_count: u32,
    #[serde(default)]
    pub cpu_sample_count: u32,
    pub wan_samples: u32,
    pub ping_samples: Vec<f32>,
    #[serde(default)]
    pub valid_mask: u32,
    #[serde(default)]
    pub temp_sample_count: u32,
    #[serde(default)]
    pub ping_sample_count: u32,
    pub cpu_peak: f32,
    pub ram_peak_bytes: u64,
    pub gpu_peak: f32,
    pub max_temp_c: f32,
    pub ping_avg_ms: f32,
    pub ping_p95_ms: f32,
    #[serde(default)]
    pub network_key: String,
    #[serde(default)]
    pub network_is_wifi: bool,
    #[serde(default)]
    pub network_metered: bool,
    #[serde(default)]
    pub loss_pct: f32,
    #[serde(default)]
    pub dns_avg_ms: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppDelta {
    pub key: String,
    pub name: String,
    pub file: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppMinute {
    pub hour: i64,
    pub day: String,
    pub rows: Vec<AppDelta>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PeriodRow {
    pub key: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub peak_rx: f64,
    pub peak_tx: f64,
    pub cpu_peak: f32,
    pub gpu_peak: f32,
    pub max_temp_c: f32,
    #[serde(default)]
    pub coverage_minutes: u32,
    #[serde(default)]
    pub measured_temp: bool,
    #[serde(default)]
    pub measured_gpu: bool,
    #[serde(default)]
    pub ping_avg_ms: f32,
    #[serde(default)]
    pub loss_pct: f32,
    #[serde(default)]
    pub dns_avg_ms: f32,
    #[serde(default)]
    pub measured_ping: bool,
}

impl PeriodRow {
    pub fn total(&self) -> u64 {
        self.rx + self.tx
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AppHistoryRow {
    pub key: String,
    pub name: String,
    pub file: String,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

impl AppHistoryRow {
    pub fn total(&self) -> u64 {
        self.rx.saturating_add(self.tx)
    }

    pub fn disk_total(&self) -> u64 {
        self.disk_read.saturating_add(self.disk_write)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AlertEventRow {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub pid: u32,
    pub app: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusAppDelta {
    pub key: String,
    pub name: String,
    pub file: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusContextDelta {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_audio_secs: u64,
    pub switches: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FocusMinute {
    pub hour: i64,
    pub day: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
    pub apps: Vec<FocusAppDelta>,
    pub contexts: Vec<FocusContextDelta>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FocusDayTotals {
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FocusPeriodRow {
    pub key: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AppFocusRow {
    pub key: String,
    pub name: String,
    pub file: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
    pub net_rx: u64,
    pub net_tx: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DigestPeriodStats {
    pub from_day: String,
    pub to_day: String,
    pub active_days: u32,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub bg_audio_secs: u64,
    pub idle_secs: u64,
    pub battery_secs: u64,
    pub late_secs: u64,
    pub remote_secs: u64,
    pub switches: u32,
    pub longest_streak_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FocusWeeklyDigest {
    pub current: DigestPeriodStats,
    pub previous: DigestPeriodStats,
    pub focus_sessions_current: u32,
    pub focus_sessions_previous: u32,
    pub top_apps: Vec<AppFocusRow>,
    pub top_contexts: Vec<ContextFocusRow>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ContextFocusRow {
    pub app_key: String,
    pub app_name: String,
    pub app_file: String,
    pub context: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_audio_secs: u64,
    pub foreground_secs: u64,
    pub switches: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatterySample {
    pub day: String,
    pub health_pct: f32,
    pub full_mwh: u32,
    pub design_mwh: u32,
    pub cycles: u32,
    pub discharge_w: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatteryDayRow {
    pub day: String,
    pub min_health_pct: f32,
    pub avg_health_pct: f32,
    pub full_mwh: u32,
    pub design_mwh: u32,
    pub cycles: u32,
    pub avg_discharge_w: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NetworkDayRow {
    pub network_key: String,
    pub is_wifi: bool,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub metered_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OutageEventRow {
    pub id: i64,
    pub start_ts: i64,
    pub end_ts: i64,
    pub target: String,
    pub kind: String,
    pub loss_pct: f32,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatterySleepSessionRow {
    pub id: i64,
    pub sleep_ts: i64,
    pub wake_ts: i64,
    pub duration_secs: u64,
    pub start_mwh: u32,
    pub end_mwh: u32,
    pub start_pct: f32,
    pub end_pct: f32,
    pub avg_drain_w: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableBreakdownRow {
    pub table: &'static str,
    pub label: &'static str,
    pub rows: u64,
    pub est_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DbStats {
    pub size_bytes: u64,
    pub wal_bytes: u64,
    pub freelist_bytes: u64,
    pub minute_rows: u64,
    pub day_rows: u64,
    pub app_rows: u64,
    pub srum_rows: u64,
    pub battery_rows: u64,
    pub network_rows: u64,
    pub outage_rows: u64,
    pub table_breakdown: Vec<TableBreakdownRow>,
}

pub enum WriteMsg {
    Bucket(MinuteRecord, AppMinute),
    Focus(FocusMinute),
    Battery(BatterySample),
    SleepDrain(BatterySleepSessionRow),
    Outage(OutageEventRow),
    Alert(AlertEventRow),
    SetMeta(String, String),
    Prune {
        keep_days: u32,
        hourly_days: u32,
        context_days: Option<u32>,
    },
    ClearHistory {
        titles_only: bool,
        ack: mpsc::Sender<Result<(), String>>,
    },
    Flush(mpsc::Sender<()>),
}

/// Returns daily `(day, active_secs, battery_secs, net_rx, net_tx)` for one app over recent days.
#[derive(Clone, Debug, Default)]
pub struct AppFocusTrendDay {
    pub day: String,
    pub active_secs: u64,
    pub visible_secs: u64,
    pub bg_work_secs: u64,
    pub minimized_secs: u64,
    pub net_rx: u64,
    pub net_tx: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RangeSummary {
    pub from_day: String,
    pub to_day: String,
    pub active_days: u32,
    pub rx: u64,
    pub tx: u64,
    pub wan_rx: u64,
    pub wan_tx: u64,
    pub peak_rx: f64,
    pub peak_tx: f64,
}

impl RangeSummary {
    pub fn total(&self) -> u64 {
        self.rx.saturating_add(self.tx)
    }

    pub fn wan_total(&self) -> u64 {
        self.wan_rx.saturating_add(self.wan_tx)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RangeAppDelta {
    pub key: String,
    pub name: String,
    pub file: String,
    pub a_bytes: u64,
    pub b_bytes: u64,
    pub delta_bytes: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RangeComparison {
    pub a: RangeSummary,
    pub b: RangeSummary,
    pub top_apps: Vec<RangeAppDelta>,
}

pub(crate) fn io_error(
    err: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(err.into())
}
