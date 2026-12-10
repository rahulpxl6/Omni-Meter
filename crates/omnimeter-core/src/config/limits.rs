use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub on: bool,
    pub gb: f64,
}

impl Default for Limit {
    fn default() -> Self {
        Self {
            on: false,
            gb: 100.0,
        }
    }
}

impl Limit {
    pub fn bytes(&self) -> Option<u64> {
        self.bytes_with_unit(true)
    }

    pub fn bytes_with_unit(&self, decimal_gb: bool) -> Option<u64> {
        let scale = if decimal_gb {
            1_000_000_000.0
        } else {
            1024.0 * 1024.0 * 1024.0
        };
        (self.on && self.gb > 0.0).then_some((self.gb * scale) as u64)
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
    pub decimal_gb: bool,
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
            weekly: Limit {
                on: false,
                gb: 25.0,
            },
            monthly: Limit {
                on: false,
                gb: 100.0,
            },
            month_starts: 1,
            download_only: false,
            decimal_gb: true,
            bar: true,
            bar_shows: BarShows::Closest,
            notify: false,
            profile_name: String::new(),
        }
    }
}

impl Limits {
    pub fn any(&self) -> bool {
        self.daily.bytes_with_unit(self.decimal_gb).is_some()
            || self.weekly.bytes_with_unit(self.decimal_gb).is_some()
            || self.monthly.bytes_with_unit(self.decimal_gb).is_some()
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
    pub battery_charge_alerts: bool,
    pub app_hourly_gb_limit: f64,
}

impl Default for AlertRules {
    fn default() -> Self {
        Self {
            enabled: false,
            cpu_temp_c: 90.0,
            gpu_temp_c: 85.0,
            nvme_temp_c: 70.0,
            high_ping_ms: 150.0,
            cpu_sustained_pct: 95.0,
            sustained_secs: 30,
            battery_charge_alerts: false,
            app_hourly_gb_limit: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitAction {
    #[default]
    Notify,
    Nudge,
    Minimize,
}

impl LimitAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Notify => "Notify once",
            Self::Nudge => "Repeat nudge (15m)",
            Self::Minimize => "Auto-minimize",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppLimitRule {
    pub daily_mins: u32,
    pub action: LimitAction,
}

impl Default for AppLimitRule {
    fn default() -> Self {
        Self {
            daily_mins: 60,
            action: LimitAction::Notify,
        }
    }
}

