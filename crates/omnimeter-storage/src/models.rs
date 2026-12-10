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
    pub cpu_peak: f32,
    pub ram_peak_bytes: u64,
    pub gpu_peak: f32,
    pub max_temp_c: f32,
    pub ping_avg_ms: f32,
    pub ping_p95_ms: f32,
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
    pub switches: u32,
    pub longest_streak_secs: u64,
    pub net_rx: u64,
    pub net_tx: u64,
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

pub enum WriteMsg {
    Bucket(MinuteRecord, AppMinute),
    Focus(FocusMinute),
    Alert(AlertEventRow),
    SetMeta(String, String),
    Prune {
        keep_days: u32,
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


pub(crate) fn io_error(err: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(err.into())
}