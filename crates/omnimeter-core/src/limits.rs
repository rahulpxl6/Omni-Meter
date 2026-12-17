//! Daily, weekly, and monthly data allowances with atomic persistence.

use crate::config::{data_dir, write_atomic, BarShows, Limit, Limits, NetworkQuotaRule};
use crate::format;
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    Day,
    Week,
    Month,
}

impl Period {
    pub fn name(self) -> &'static str {
        match self {
            Period::Day => "Daily",
            Period::Week => "Weekly",
            Period::Month => "Monthly",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Period::Day => "today's",
            Period::Week => "this week's",
            Period::Month => "this month's",
        }
    }
}

pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

fn with_day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day.clamp(1, 28))
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, month, 1).unwrap())
}

pub fn month_start(d: NaiveDate, start_day: u32) -> NaiveDate {
    let start_day = start_day.clamp(1, 28);
    if d.day() >= start_day {
        with_day(d.year(), d.month(), start_day)
    } else if d.month() == 1 {
        with_day(d.year() - 1, 12, start_day)
    } else {
        with_day(d.year(), d.month() - 1, start_day)
    }
}

pub fn next_start(period: Period, d: NaiveDate, start_day: u32) -> NaiveDate {
    let start_day = start_day.clamp(1, 28);
    match period {
        Period::Day => d + Duration::days(1),
        Period::Week => week_start(d) + Duration::days(7),
        Period::Month => {
            let s = month_start(d, start_day);
            if s.month() == 12 {
                with_day(s.year() + 1, 1, start_day)
            } else {
                with_day(s.year(), s.month() + 1, start_day)
            }
        }
    }
}

pub fn period_start(period: Period, d: NaiveDate, start_day: u32) -> NaiveDate {
    match period {
        Period::Day => d,
        Period::Week => week_start(d),
        Period::Month => month_start(d, start_day),
    }
}

pub fn limit_text(bytes: u64) -> String {
    limit_text_with_unit(bytes, true)
}

pub fn limit_text_with_unit(bytes: u64, decimal_gb: bool) -> String {
    if decimal_gb {
        const GB: u64 = 1_000_000_000;
        if bytes.is_multiple_of(GB) {
            format!("{} GB", bytes / GB)
        } else {
            format::bytes_decimal(bytes)
        }
    } else {
        const GIB: u64 = 1024 * 1024 * 1024;
        if bytes.is_multiple_of(GIB) {
            format!("{} GiB", bytes / GIB)
        } else {
            format::bytes_binary(bytes)
        }
    }
}

pub fn counted(cfg: &Limits, (rx, tx): (u64, u64)) -> u64 {
    if cfg.download_only {
        rx
    } else {
        rx.saturating_add(tx)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    pub period: Period,
    pub used: u64,
    pub limit: u64,
    pub resets: NaiveDate,
    pub start: NaiveDate,
}

impl Usage {
    pub fn fraction(&self) -> f64 {
        self.used as f64 / self.limit.max(1) as f64
    }

    pub fn percent(&self) -> u32 {
        (self.fraction() * 100.0).floor() as u32
    }

    pub fn summary(&self) -> String {
        self.summary_with_unit(true)
    }

    pub fn summary_with_unit(&self, decimal_gb: bool) -> String {
        format!(
            "{} of {} ({}%)",
            format::bytes_with_unit(self.used, decimal_gb),
            limit_text_with_unit(self.limit, decimal_gb),
            self.percent()
        )
    }

    pub fn resets_text(&self) -> String {
        match self.period {
            Period::Day => "resets at midnight".into(),
            Period::Week => "resets on Monday".into(),
            Period::Month => format!("resets on {}", self.resets.format("%B %-d")),
        }
    }
}

pub fn usages(
    cfg: &Limits,
    today: NaiveDate,
    day: (u64, u64),
    week: (u64, u64),
    month: (u64, u64),
) -> Vec<Usage> {
    let mut out = Vec::new();
    for (period, limit, used) in [
        (Period::Day, cfg.daily, day),
        (Period::Week, cfg.weekly, week),
        (Period::Month, cfg.monthly, month),
    ] {
        if let Some(bytes) = limit.bytes_with_unit(cfg.decimal_gb) {
            out.push(Usage {
                period,
                used: counted(cfg, used),
                limit: bytes,
                resets: next_start(period, today, cfg.month_starts),
                start: period_start(period, today, cfg.month_starts),
            });
        }
    }
    out
}

pub fn network_rule_usages(
    cfg: &Limits,
    rule: &NetworkQuotaRule,
    today: NaiveDate,
    day: (u64, u64),
    month: (u64, u64),
) -> Vec<Usage> {
    let start_day = if rule.renewal_day > 0 {
        rule.renewal_day
    } else {
        cfg.month_starts
    };
    let mut out = Vec::new();
    for (period, gb, used) in [
        (Period::Day, rule.daily_gb, day),
        (Period::Month, rule.monthly_gb, month),
    ] {
        let lim = Limit { on: gb > 0.0, gb };
        if let Some(bytes) = lim.bytes_with_unit(cfg.decimal_gb) {
            out.push(Usage {
                period,
                used: counted(cfg, used),
                limit: bytes,
                resets: next_start(period, today, start_day),
                start: period_start(period, today, start_day),
            });
        }
    }
    out
}

/// Estimates seconds remaining until `limit_bytes` is reached at `bytes_per_sec`.
/// Returns `Some(0)` if already at/over quota, or `None` if rate is below 1 KB/s or invalid.
pub fn quota_eta_secs(used_bytes: u64, limit_bytes: u64, bytes_per_sec: f64) -> Option<u64> {
    if limit_bytes == 0 || !bytes_per_sec.is_finite() {
        return None;
    }
    if used_bytes >= limit_bytes {
        return Some(0);
    }
    if bytes_per_sec < 1024.0 {
        return None;
    }
    let secs = ((limit_bytes - used_bytes) as f64 / bytes_per_sec).round();
    if (0.0..=366.0 * 86_400.0).contains(&secs) {
        Some(secs as u64)
    } else {
        None
    }
}

pub fn format_eta(secs: u64) -> String {
    if secs == 0 {
        return "Quota reached".into();
    }
    if secs < 60 {
        return "< 1m left".into();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("~{mins}m left");
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if hours < 24 {
        return if rem_mins > 0 {
            format!("~{hours}h {rem_mins}m left")
        } else {
            format!("~{hours}h left")
        };
    }
    let days = hours / 24;
    let rem_hours = hours % 24;
    if rem_hours > 0 {
        format!("~{days}d {rem_hours}h left")
    } else {
        format!("~{days}d left")
    }
}

pub fn tightest(list: &[Usage]) -> Option<Usage> {
    list.iter()
        .copied()
        .max_by(|a, b| a.fraction().total_cmp(&b.fraction()))
}

pub fn for_bar(cfg: &Limits, list: &[Usage]) -> Option<Usage> {
    if !cfg.bar {
        return None;
    }
    let picked = match cfg.bar_shows {
        BarShows::Closest => None,
        BarShows::Daily => Some(Period::Day),
        BarShows::Weekly => Some(Period::Week),
        BarShows::Monthly => Some(Period::Month),
    };
    picked
        .and_then(|p| list.iter().find(|u| u.period == p).copied())
        .or_else(|| tightest(list))
}

pub fn level(fraction: f64) -> u32 {
    let p = (fraction * 100.0).floor() as u32;
    match p {
        0..=79 => 0,
        80..=99 => 80,
        _ => 100 + (p - 100) / 25 * 25,
    }
}

pub fn message(u: &Usage, level: u32) -> (String, String) {
    message_with_unit(u, level, true)
}

pub fn message_with_unit(u: &Usage, level: u32, decimal_gb: bool) -> (String, String) {
    let name = u.period.name().to_lowercase();
    let resets = u.resets_text();
    let resets = format!("{}{}.", resets[..1].to_uppercase(), &resets[1..]);
    let used_text = format::bytes_with_unit(u.used, decimal_gb);
    let limit_str = limit_text_with_unit(u.limit, decimal_gb);
    match level {
        80 => (
            format!("{}% of {} data used", u.percent(), u.period.noun()),
            format!("{used_text} of your {limit_str} {name} limit. {resets}"),
        ),
        100 => (
            format!("{} data limit reached", u.period.name()),
            format!("You've used {used_text} of {limit_str}. {resets}"),
        ),
        _ => (
            format!("{} data limit: {}% used", u.period.name(), u.percent()),
            format!(
                "{used_text} of {limit_str}, {} over. {resets}",
                format::bytes_with_unit(u.used.saturating_sub(u.limit), decimal_gb)
            ),
        ),
    }
}

#[derive(Default)]
pub struct Notified {
    levels: HashMap<String, u32>,
}

fn key(network_key: &str, u: &Usage) -> String {
    let net = network_key.trim();
    if net.is_empty() {
        format!("{:?}:{}", u.period, u.start)
    } else {
        format!("{net}|{:?}:{}", u.period, u.start)
    }
}

fn key_belongs_to_scope(k: &str, network_key: &str) -> bool {
    let net = network_key.trim();
    if net.is_empty() {
        !k.contains('|')
    } else {
        k.strip_prefix(net)
            .is_some_and(|rest| rest.starts_with('|'))
    }
}

fn key_start_date(k: &str) -> Option<NaiveDate> {
    let tail = k.rsplit(':').next()?;
    NaiveDate::parse_from_str(tail, "%Y-%m-%d").ok()
}

impl Notified {
    pub fn load() -> Self {
        let path = data_dir().join("alerts.json");
        let levels = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { levels }
    }

    fn save(&self) {
        let path = data_dir().join("alerts.json");
        if let Ok(text) = serde_json::to_string_pretty(&self.levels) {
            let _ = write_atomic(&path, &text);
        }
    }

    pub fn due(&mut self, list: &[Usage]) -> Vec<(Usage, u32)> {
        self.due_for_network("", list)
    }

    pub fn due_for_network(&mut self, network_key: &str, list: &[Usage]) -> Vec<(Usage, u32)> {
        let scoped: Vec<(bool, Usage)> = list
            .iter()
            .map(|&u| (!network_key.trim().is_empty(), u))
            .collect();
        self.due_for_scoped(network_key, &scoped)
    }

    /// Evaluates quota notification thresholds while keeping global periods (`scoped = false`)
    /// independent of the active network interface/SSID so global alerts never re-fire on switches.
    pub fn due_for_scoped(
        &mut self,
        network_key: &str,
        items: &[(bool, Usage)],
    ) -> Vec<(Usage, u32)> {
        let mut out = Vec::new();
        let current: Vec<String> = items
            .iter()
            .map(|&(scoped, ref u)| key(if scoped { network_key } else { "" }, u))
            .collect();
        let prune_cutoff = items
            .iter()
            .map(|(_, u)| u.start)
            .max()
            .unwrap_or_else(|| chrono::Local::now().date_naive())
            - Duration::days(45);
        let before = self.levels.len();
        self.levels.retain(|k, _| {
            if key_belongs_to_scope(k, network_key) || key_belongs_to_scope(k, "") {
                current.contains(k)
            } else {
                key_start_date(k).is_some_and(|d| d >= prune_cutoff)
            }
        });
        let mut changed = self.levels.len() != before;
        for (idx, &(_scoped, u)) in items.iter().enumerate() {
            let k = &current[idx];
            let lvl = level(u.fraction());
            let seen = self.levels.get(k).copied().unwrap_or(0);
            if lvl > seen {
                self.levels.insert(k.clone(), lvl);
                changed = true;
                out.push((u, lvl));
            }
        }
        if changed {
            self.save();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Limit;

    #[test]
    fn levels_and_periods() {
        let gb = 1024u64.pow(3);
        let cfg = Limits {
            monthly: Limit {
                on: true,
                gb: 100.0,
            },
            ..Default::default()
        };
        let d = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let list = usages(&cfg, d, (gb, 0), (0, 0), (105 * gb, 0));
        assert_eq!(level(list[0].fraction()), 100);
        assert_eq!(
            month_start(d, 28),
            NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
        );
    }

    #[test]
    fn decimal_gb_formats_consistently() {
        let dec_cfg = Limits {
            decimal_gb: true,
            monthly: Limit {
                on: true,
                gb: 100.0,
            },
            ..Default::default()
        };
        let d = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let list = usages(&dec_cfg, d, (0, 0), (0, 0), (45_000_000_000, 0));
        assert_eq!(limit_text_with_unit(list[0].limit, true), "100 GB");
        assert_eq!(list[0].summary_with_unit(true), "45.00 GB of 100 GB (45%)");
        let (_, body) = message_with_unit(&list[0], 80, true);
        assert!(
            body.contains("100 GB"),
            "expected decimal GB in message: {body}"
        );
    }

    #[test]
    fn quota_eta_and_network_rule_usages_behave_accurately() {
        let cfg = Limits {
            decimal_gb: true,
            ..Default::default()
        };
        let rule = NetworkQuotaRule {
            daily_gb: 2.0,
            monthly_gb: 30.0,
            renewal_day: 15,
            metered: true,
        };
        let d = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let list = network_rule_usages(&cfg, &rule, d, (1_000_000_000, 0), (15_000_000_000, 0));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].percent(), 50);
        assert_eq!(
            list[1].start,
            NaiveDate::from_ymd_opt(2026, 11, 15).unwrap()
        );
        assert_eq!(
            quota_eta_secs(1_000_000_000, 2_000_000_000, 1_000_000.0),
            Some(1000)
        );
        assert_eq!(
            quota_eta_secs(2_500_000_000, 2_000_000_000, 1_000_000.0),
            Some(0)
        );
        assert_eq!(quota_eta_secs(1_000_000_000, 2_000_000_000, 50.0), None);
        assert_eq!(format_eta(3660), "~1h 1m left");
    }

    #[test]
    fn per_network_quota_latches_survive_network_switching() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let hotspot = vec![Usage {
            period: Period::Day,
            used: 850_000_000,
            limit: 1_000_000_000,
            resets: d + Duration::days(1),
            start: d,
        }];
        let home_wifi = vec![Usage {
            period: Period::Month,
            used: 10_000_000_000,
            limit: 100_000_000_000,
            resets: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        }];

        let mut notified = Notified::default();
        let first = notified.due_for_network("wifi:Pixel5G", &hotspot);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1, 80);

        // Switch to unmetered Home Wi-Fi (no daily limit), then return to Pixel5G on the same day.
        assert!(notified.due_for_network("wifi:Home", &home_wifi).is_empty());
        assert!(
            notified
                .due_for_network("wifi:Pixel5G", &hotspot)
                .is_empty(),
            "returning to same network on same day must not re-fire 80% quota alert"
        );

        // Crossing 100% on Pixel5G still fires the 100% threshold cleanly.
        let hotspot_full = vec![Usage {
            used: 1_050_000_000,
            ..hotspot[0]
        }];
        let escalated = notified.due_for_network("wifi:Pixel5G", &hotspot_full);
        assert_eq!(escalated.len(), 1);
        assert_eq!(escalated[0].1, 100);

        // Global usages (`scoped = false`) must not re-fire when switching networks.
        let mut scoped_notified = Notified::default();
        let global_week = Usage {
            period: Period::Week,
            used: 850_000_000,
            limit: 1_000_000_000,
            resets: d + Duration::days(3),
            start: d,
        };
        assert_eq!(
            scoped_notified
                .due_for_scoped("wifi:NetA", &[(false, global_week)])
                .len(),
            1
        );
        assert!(scoped_notified
            .due_for_scoped("wifi:NetB", &[(false, global_week)])
            .is_empty());
    }
}
