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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkQuotaRule {
    pub daily_gb: f64,
    pub monthly_gb: f64,
    /// Renewal day of month (`1..=28`; `0` inherits global `Limits.month_starts`).
    pub renewal_day: u32,
    pub metered: bool,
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
    /// Optional active Wi-Fi SSID / connection profile quota key.
    pub profile_name: String,
    /// Per-SSID / connection budgets keyed by SSID or interface name.
    pub per_network_quotas: std::collections::BTreeMap<String, NetworkQuotaRule>,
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
            per_network_quotas: std::collections::BTreeMap::new(),
        }
    }
}

impl Limits {
    pub fn any(&self) -> bool {
        self.daily.bytes_with_unit(self.decimal_gb).is_some()
            || self.weekly.bytes_with_unit(self.decimal_gb).is_some()
            || self.monthly.bytes_with_unit(self.decimal_gb).is_some()
            || !self.per_network_quotas.is_empty()
    }

    pub fn active_network_quota(&self, ssid: &str, iface: &str) -> Option<&NetworkQuotaRule> {
        let key = if !ssid.trim().is_empty() {
            ssid.trim()
        } else {
            iface.trim()
        };
        if key.is_empty() {
            return None;
        }
        self.per_network_quotas
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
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
    /// Alert threshold (MB/min) when unattended background apps spike traffic while idle (`0` = disabled).
    pub idle_bg_spike_mb_per_min: f64,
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
            idle_bg_spike_mb_per_min: 50.0,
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
