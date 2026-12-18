use crate::apps;
use crate::scene::ink;
use crate::tray::ToastStyle;
use crate::wellbeing::{local_hour_start, resolve_effective_category};
use crate::Agent;
use chrono::{Local, Timelike};
use omnimeter_core::config::{self, OsdShortcut, PaletteShortcut};
use omnimeter_core::{format, i18n, limits, sys};
use omnimeter_ipc::shm::{
    PublishPayload, StudioPage, TelemetrySample, NET_FLAG_METERED_RULE, VALID_BATTERY,
    VALID_BATTERY_POWER, VALID_DNS_PING, VALID_GPU, VALID_PING,
};
use omnimeter_sensors::network::NetReading;
use omnimeter_storage::{
    self as tsdb, AlertEventRow, BatterySample, BatterySleepSessionRow, MinuteRecord,
    OutageEventRow, WriteMsg,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) struct Totals {
    pub(crate) day: String,
    pub(crate) month: String,
    pub(crate) today: (u64, u64),
    pub(crate) this_month: (u64, u64),
    pub(crate) week_before: (u64, u64),
    pub(crate) period_before: (u64, u64),
}

impl Agent {
    pub(crate) fn drain_pending_writes(&mut self) {
        while let Some(msg) = self.pending_writes.pop_front() {
            if let Err(err) = self.writer.try_send_msg(msg) {
                if let std::sync::mpsc::TrySendError::Full(back) = *err {
                    self.pending_writes.push_front(back);
                }
                break;
            }
        }
    }

    pub(crate) fn enqueue_write(&mut self, msg: WriteMsg) {
        self.drain_pending_writes();
        if self.pending_writes.is_empty() {
            match self.writer.try_send_msg(msg) {
                Ok(()) => return,
                Err(err) => {
                    if let std::sync::mpsc::TrySendError::Full(back) = *err {
                        self.pending_writes.push_back(back);
                    }
                    return;
                }
            }
        }
        if self.pending_writes.len() >= 64 {
            self.pending_writes.pop_front();
        }
        self.pending_writes.push_back(msg);
    }

    pub(crate) fn load_totals(&mut self) {
        self.drain_pending_writes();
        if !self.demo {
            let (tx, rx) = std::sync::mpsc::channel();
            if self.writer.send(WriteMsg::Flush(tx)).is_ok() {
                let _ = rx.recv_timeout(Duration::from_millis(150));
            }
        }
        let now = Local::now();
        let date = now.date_naive();
        let day = now.format("%Y-%m-%d").to_string();
        let wb_date = self.cfg.wellbeing.logical_day_of(now);
        let wb_day = wb_date.format("%Y-%m-%d").to_string();
        let same_day = self.totals.day == day;
        let same_month = self.totals.month == now.format("%Y-%m").to_string();
        let mut today = if same_day {
            self.totals.today
        } else {
            (self.bucket.rx, self.bucket.tx)
        };
        let mut this_month = if same_month {
            self.totals.this_month
        } else {
            (self.bucket.rx, self.bucket.tx)
        };
        let mut week_before = if same_day {
            self.totals.week_before
        } else {
            (0, 0)
        };
        let mut period_before = if same_day {
            self.totals.period_before
        } else {
            (0, 0)
        };
        if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
            if let Ok(t) = tsdb::try_day_totals(&c, &day) {
                today = (t.0 + self.bucket.rx, t.1 + self.bucket.tx);
            }
            if let Ok(m) = tsdb::try_month_totals(
                &c,
                chrono::Datelike::year(&date),
                chrono::Datelike::month(&date),
            ) {
                this_month = (m.0 + self.bucket.rx, m.1 + self.bucket.tx);
            }
            let week = tsdb::day_key(limits::week_start(date));
            let period = tsdb::day_key(limits::month_start(date, self.cfg.limits.month_starts));
            if let Ok(w) = tsdb::try_sum_days(&c, &week, &day) {
                week_before = w;
            }
            if let Ok(p) = tsdb::try_sum_days(&c, &period, &day) {
                period_before = p;
            }
            let focus_today = tsdb::focus_day_totals(&c, &wb_day);
            let focus_apps = tsdb::today_app_focus_map(&c, &wb_day);
            self.wellbeing.day = wb_day.clone();
            self.wellbeing.pending_focus.day = wb_day.clone();
            let rollover_hr = u32::from(self.cfg.wellbeing.day_rollover_hour.min(12));
            let day_start = wb_date
                .and_hms_opt(rollover_hr, 0, 0)
                .and_then(|dt| dt.and_local_timezone(Local).earliest())
                .map_or(
                    now.timestamp() - i64::from(now.num_seconds_from_midnight()),
                    |dt| dt.timestamp(),
                );
            self.wellbeing.focus_sessions_today =
                self.wellbeing
                    .focus_sessions_today
                    .max(tsdb::focus_completions_between(
                        &c,
                        day_start,
                        now.timestamp().saturating_add(1),
                    ));
            self.wellbeing.today_active_secs = focus_today
                .active_secs
                .saturating_add(self.wellbeing.pending_focus.active_secs);
            self.wellbeing.today_visible_secs = focus_today
                .visible_secs
                .saturating_add(self.wellbeing.pending_focus.visible_secs);
            self.wellbeing.today_bg_work_secs = focus_today
                .bg_work_secs
                .saturating_add(self.wellbeing.pending_focus.bg_work_secs);
            self.wellbeing.today_battery_secs = focus_today
                .battery_secs
                .saturating_add(self.wellbeing.pending_focus.battery_secs);
            self.wellbeing.today_remote_secs = focus_today
                .remote_secs
                .saturating_add(self.wellbeing.pending_focus.remote_secs);
            self.wellbeing.today_switches = focus_today
                .switches
                .saturating_add(self.wellbeing.pending_focus.switches);
            self.wellbeing.longest_streak_secs = focus_today
                .longest_streak_secs
                .max(self.wellbeing.longest_streak_secs);
            self.wellbeing.app_today_secs = focus_apps;
            for app in self.wellbeing.pending_apps.values() {
                *self
                    .wellbeing
                    .app_today_secs
                    .entry(app.key.clone())
                    .or_insert(0) += app.active_secs;
            }
            self.refresh_category_today_totals(&c, &wb_day);
        }
        self.totals = Totals {
            day,
            month: now.format("%Y-%m").to_string(),
            today,
            this_month,
            week_before,
            period_before,
        };
    }

    pub(crate) fn refresh_category_today_totals(&mut self, c: &tsdb::Connection, day: &str) {
        let mut totals: HashMap<config::AppCategory, u64> = HashMap::new();
        let smart_ctx =
            self.cfg.wellbeing.smart_context_categories && self.cfg.wellbeing.track_window_context;
        let db_apps = tsdb::focus_apps_between(c, day, day);
        let db_ctxs = if smart_ctx {
            tsdb::focus_contexts_between(c, day, day)
        } else {
            Vec::new()
        };
        let mut ctx_by_app: HashMap<String, Vec<(config::AppCategory, u64)>> = HashMap::new();
        for row in &db_ctxs {
            if row.foreground_secs == 0
                || self
                    .cfg
                    .wellbeing
                    .is_excluded_domain_or_context(&row.context)
            {
                continue;
            }
            let cat = resolve_effective_category(
                &self.cfg.wellbeing,
                &row.app_key,
                &row.app_name,
                &row.context,
            );
            ctx_by_app
                .entry(row.app_key.to_ascii_lowercase())
                .or_default()
                .push((cat, row.foreground_secs));
        }
        let add_app = |totals: &mut HashMap<config::AppCategory, u64>,
                       key: &str,
                       name: &str,
                       active_secs: u64,
                       ctxs: Option<&Vec<(config::AppCategory, u64)>>| {
            if active_secs == 0 {
                return;
            }
            let base = self.cfg.wellbeing.category_for(key, name);
            if smart_ctx
                && !self.cfg.wellbeing.has_category_override(key)
                && matches!(
                    base,
                    config::AppCategory::Browsers | config::AppCategory::Other
                )
            {
                if let Some(entries) = ctxs {
                    let sum: u64 = entries.iter().map(|(_, s)| *s).sum();
                    if sum > 0 {
                        let mut used = 0u64;
                        for &(cat, secs) in entries {
                            let scaled = if sum > active_secs {
                                (u128::from(secs) * u128::from(active_secs) / u128::from(sum))
                                    as u64
                            } else {
                                secs
                            };
                            *totals.entry(cat).or_insert(0) += scaled;
                            used = used.saturating_add(scaled);
                        }
                        let rem = active_secs.saturating_sub(used);
                        if rem > 0 {
                            *totals.entry(base).or_insert(0) += rem;
                        }
                        return;
                    }
                }
            }
            *totals.entry(base).or_insert(0) += active_secs;
        };
        for app in &db_apps {
            let low_key = app.key.to_ascii_lowercase();
            add_app(
                &mut totals,
                &app.key,
                &app.name,
                app.active_secs,
                ctx_by_app.get(&low_key),
            );
        }
        let mut pending_ctx_by_app: HashMap<String, Vec<(config::AppCategory, u64)>> =
            HashMap::new();
        if smart_ctx {
            for row in self.wellbeing.pending_contexts.values() {
                if row.active_secs == 0
                    || self
                        .cfg
                        .wellbeing
                        .is_excluded_domain_or_context(&row.context)
                {
                    continue;
                }
                let cat = resolve_effective_category(
                    &self.cfg.wellbeing,
                    &row.app_key,
                    &row.app_name,
                    &row.context,
                );
                pending_ctx_by_app
                    .entry(row.app_key.to_ascii_lowercase())
                    .or_default()
                    .push((cat, row.active_secs));
            }
        }
        for app in self.wellbeing.pending_apps.values() {
            let low_key = app.key.to_ascii_lowercase();
            add_app(
                &mut totals,
                &app.key,
                &app.name,
                app.active_secs,
                pending_ctx_by_app.get(&low_key),
            );
        }
        self.wellbeing.category_today_secs = totals;
    }

    pub(crate) fn reload_category_totals_and_prune_latches(&mut self) {
        self.flush_wellbeing();
        self.drain_pending_writes();
        let (tx, rx) = std::sync::mpsc::channel();
        if self.writer.send(WriteMsg::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(150));
        }
        let wb_date = self.cfg.wellbeing.logical_day_of(Local::now());
        let wb_day = wb_date.format("%Y-%m-%d").to_string();
        if self.wellbeing.day != wb_day {
            self.load_totals();
        } else if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
            self.refresh_category_today_totals(&c, &wb_day);
        }
        let daily_cap_mins = self.cfg.wellbeing.effective_daily_limit_mins(wb_date);
        if daily_cap_mins == 0 {
            self.wellbeing.daily_notified_80 = false;
            self.wellbeing.daily_notified_100 = false;
        } else {
            let cap_secs = u64::from(daily_cap_mins) * 60;
            if self.wellbeing.today_active_secs * 5 < cap_secs * 4 {
                self.wellbeing.daily_notified_80 = false;
            }
            if self.wellbeing.today_active_secs < cap_secs {
                self.wellbeing.daily_notified_100 = false;
            }
        }
        self.wellbeing.app_limit_80.retain(|k| {
            self.cfg.wellbeing.app_limit_for(k).is_some_and(|r| {
                let used = self.wellbeing.app_today_secs.get(k).copied().unwrap_or(0);
                used * 5 >= u64::from(r.daily_mins) * 60 * 4
            })
        });
        self.wellbeing.app_limit_100.retain(|k| {
            self.cfg.wellbeing.app_limit_for(k).is_some_and(|r| {
                let used = self.wellbeing.app_today_secs.get(k).copied().unwrap_or(0);
                used >= u64::from(r.daily_mins) * 60
            })
        });
        self.wellbeing.category_limit_80.retain(|cat| {
            self.cfg
                .wellbeing
                .category_limit_for(*cat)
                .is_some_and(|r| {
                    let used = self
                        .wellbeing
                        .category_today_secs
                        .get(cat)
                        .copied()
                        .unwrap_or(0);
                    used * 5 >= u64::from(r.daily_mins) * 60 * 4
                })
        });
        self.wellbeing.category_limit_100.retain(|cat| {
            self.cfg
                .wellbeing
                .category_limit_for(*cat)
                .is_some_and(|r| {
                    let used = self
                        .wellbeing
                        .category_today_secs
                        .get(cat)
                        .copied()
                        .unwrap_or(0);
                    used >= u64::from(r.daily_mins) * 60
                })
        });
    }

    pub(crate) fn record_alert(
        &mut self,
        kind: &'static str,
        severity: &'static str,
        title: &str,
        detail: &str,
        pid: u32,
        app: String,
    ) {
        if self.cfg.privacy_pause {
            return;
        }
        self.alert_active_until = Some(Instant::now() + Duration::from_secs(60));
        self.writer.try_send(WriteMsg::Alert(AlertEventRow {
            id: 0,
            ts: chrono::Utc::now().timestamp(),
            kind: kind.into(),
            severity: severity.into(),
            title: title.into(),
            detail: detail.into(),
            pid,
            app,
        }));
    }

    pub(crate) fn receive_sample(&mut self) {
        let Some(frame) = self.sampler.drain_latest() else {
            return;
        };
        let mut sample = frame.sample;
        sample.storage_status = self.writer.status();
        sample.pill_dock_no_space = u32::from(self.dock_no_space);
        sample.hotkey_status = if config::is_isolated_instance() {
            0
        } else {
            let mut hk = 0u32;
            if self.cfg.palette_shortcut != PaletteShortcut::Off
                && !self.palette_shortcut_registered
            {
                hk |= omnimeter_ipc::shm::HOTKEY_PALETTE_UNAVAILABLE;
            }
            if self.cfg.osd_shortcut != OsdShortcut::Off && !self.osd_shortcut_registered {
                hk |= omnimeter_ipc::shm::HOTKEY_OSD_UNAVAILABLE;
            }
            hk
        };
        let probe = frame.probe;
        let traffic = frame.traffic;
        let net_r = frame.net;
        let mem_r = frame.memory;
        self.label = frame.label;
        self.network_key = frame.network_key;
        self.os_metered = frame.os_metered;
        self.network_is_wifi = frame.network_is_wifi;
        self.oem_charge_limit_pct = frame.oem_charge_limit_pct;
        if frame.specs.chassis_kind != omnimeter_ipc::shm::ChassisKind::Unknown {
            self.chassis_kind = frame.specs.chassis_kind;
        }
        if self.sleep_resume_pending
            && (sample.valid_mask & VALID_BATTERY) != 0
            && sample.battery_remaining_mwh > 0
        {
            self.sleep_resume_pending = false;
            if let Some((sleep_ts, start_mwh, start_pct)) = self.sleep_snapshot.take() {
                let wake_ts = chrono::Utc::now().timestamp();
                let dur = wake_ts.saturating_sub(sleep_ts) as u64;
                if dur >= 300
                    && sample.battery_ac_online == 0
                    && start_mwh >= sample.battery_remaining_mwh
                {
                    let drain_mwh = (start_mwh - sample.battery_remaining_mwh) as f64;
                    let avg_drain_w = ((drain_mwh / 1000.0) / (dur as f64 / 3600.0)) as f32;
                    self.enqueue_write(WriteMsg::SleepDrain(BatterySleepSessionRow {
                        id: 0,
                        sleep_ts,
                        wake_ts,
                        duration_secs: dur,
                        start_mwh,
                        end_mwh: sample.battery_remaining_mwh,
                        start_pct,
                        end_pct: sample.battery_pct,
                        avg_drain_w,
                    }));
                }
            }
        }
        if !self.demo
            && !self.session_locked
            && !self.cfg.privacy_pause
            && !self.network_key.is_empty()
        {
            if net_r.measured
                && probe.attempt != 0
                && probe.attempt != self.last_outage_probe_attempt
            {
                self.last_outage_probe_attempt = probe.attempt;
                if (sample.valid_mask & VALID_PING) == 0 && !self.cfg.ping_target.trim().is_empty()
                {
                    let now_ts = chrono::Utc::now().timestamp();
                    if self.active_outage_miss_streak == 0 {
                        self.active_outage_start = None;
                    }
                    self.active_outage_miss_streak =
                        self.active_outage_miss_streak.saturating_add(1);
                    if self.active_outage_miss_streak == 1 {
                        self.active_outage_start = Some(now_ts);
                        self.active_outage_target = self.cfg.ping_target.clone();
                    }
                } else {
                    if self.active_outage_miss_streak >= 3 {
                        if let Some(start_ts) = self.active_outage_start.take() {
                            let end_ts = chrono::Utc::now().timestamp().max(start_ts + 1);
                            let target = if self.active_outage_target.is_empty() {
                                self.cfg.ping_target.clone()
                            } else {
                                std::mem::take(&mut self.active_outage_target)
                            };
                            self.enqueue_write(WriteMsg::Outage(OutageEventRow {
                                id: 0,
                                start_ts,
                                end_ts,
                                target,
                                kind: "Target Timeout".into(),
                                loss_pct: if probe.loss_pct.is_finite() {
                                    probe.loss_pct.clamp(0.0, 100.0)
                                } else {
                                    100.0
                                },
                                detail: format!(
                                    "{} missed probe replies before recovery",
                                    self.active_outage_miss_streak
                                ),
                            }));
                        }
                    } else {
                        self.active_outage_start = None;
                        self.active_outage_target.clear();
                    }
                    self.active_outage_miss_streak = 0;
                }
            }
        } else {
            self.active_outage_start = None;
            self.active_outage_miss_streak = 0;
        }
        if let Some(rtt) = sample.ping_for_target(&self.cfg.ping_target) {
            self.recent_ping = Some((sample.probe_target_id, sample.probe_attempt, rtt));
        } else if self.recent_ping.is_some_and(|(tid, att, _)| {
            tid != omnimeter_ipc::shm::ping_target_id(&self.cfg.ping_target)
                || sample.probe_attempt.saturating_sub(att) > 2
        }) {
            self.recent_ping = None;
        }
        self.last_sample = sample;
        if sample.fps.is_finite()
            && sample.fps > 0.1
            && sample.frametime_ms.is_finite()
            && sample.frametime_ms > 0.0
        {
            if self.osd_frametimes.len() >= 48 {
                self.osd_frametimes.pop_front();
            }
            self.osd_frametimes.push_back(sample.frametime_ms);
        } else {
            self.osd_frametimes.clear();
        }
        self.last_probe = probe.clone();
        self.last_live_apps.clone_from(&traffic.live);

        let today_date = Local::now().date_naive();
        let today_str = tsdb::day_key(today_date);
        let active_rule = self
            .cfg
            .limits
            .active_network_quota(&probe.wifi_ssid, &self.label.0)
            .cloned();
        let eff_rday = active_rule
            .as_ref()
            .filter(|r| r.renewal_day > 0)
            .map_or(self.cfg.limits.month_starts, |r| r.renewal_day)
            .clamp(1, 28);
        let desired_net_meta = (self.network_key.clone(), eff_rday, today_str.clone());
        if self.net_period_meta.as_ref() != Some(&desired_net_meta) && !self.network_key.is_empty()
        {
            if self.bucket.day != today_str
                && self.bucket.sample_count > 0
                && !self.demo
                && self.writer.status() != 2
            {
                self.flush_bucket();
                self.drain_pending_writes();
                let (tx, rx) = std::sync::mpsc::channel();
                if self.writer.send(WriteMsg::Flush(tx)).is_ok() {
                    let _ = rx.recv_timeout(Duration::from_millis(100));
                }
            }
            if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
                let p_start = tsdb::day_key(limits::month_start(today_date, eff_rday));
                let yesterday_k = tsdb::day_key(today_date - chrono::Duration::days(1));
                let mut t =
                    tsdb::network_totals_for_range(&c, &self.network_key, &today_str, &today_str);
                if self.bucket.day == today_str
                    && self
                        .bucket
                        .network_key
                        .eq_ignore_ascii_case(&self.network_key)
                {
                    t.0 += self.bucket.rx;
                    t.1 += self.bucket.tx;
                }
                self.net_today = t;
                self.net_period_before = if p_start < today_str {
                    tsdb::network_totals_for_range(&c, &self.network_key, &p_start, &yesterday_k)
                } else {
                    (0, 0)
                };
            } else {
                self.net_today = (0, 0);
                self.net_period_before = (0, 0);
            }
            self.net_period_meta = Some(desired_net_meta);
        } else if self.network_key.is_empty() {
            self.net_today = (0, 0);
            self.net_period_before = (0, 0);
        }

        if !self.demo && self.writer.status() != 2 {
            self.account_wellbeing(&frame.desktop, &traffic.live, &traffic.fps_by_pid, &sample);
            self.account_minute(&net_r, &sample, &traffic, probe.attempt);
        } else {
            self.account_wellbeing_demo(&frame.desktop);
        }

        if self.daily_baseline_day != self.totals.day && !self.demo {
            if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
                self.daily_baseline_bytes = tsdb::recent_daily_baseline_bytes(&c, &self.totals.day);
            }
            self.daily_baseline_day = self.totals.day.clone();
        }
        let net_month_total = (
            self.net_period_before.0.saturating_add(self.net_today.0),
            self.net_period_before.1.saturating_add(self.net_today.1),
        );
        let net_metered = (sample.net_flags & NET_FLAG_METERED_RULE) != 0 || self.os_metered;

        let speeds = sample.net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let live_down = speeds.map_or(f32::NAN, |rates| rates[0]);
        self.spark_down.push_back(live_down);
        if self.spark_down.len() > 24 {
            self.spark_down.pop_front();
        }

        let screen_snap = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let alert_active_count =
            u32::from(self.alert_active_until.is_some_and(|u| u > Instant::now()));
        if let Some(bus) = self.bus.as_mut() {
            bus.publish(&PublishPayload {
                sample,
                today_rx: self.totals.today.0,
                today_tx: self.totals.today.1,
                month_rx: self.totals.this_month.0,
                month_tx: self.totals.this_month.1,
                net_today_rx: self.net_today.0,
                net_today_tx: self.net_today.1,
                net_month_rx: net_month_total.0,
                net_month_tx: net_month_total.1,
                network_key: &self.network_key,
                network_metered: net_metered,
                iface_name: &self.label.0,
                iface_desc: &self.label.1,
                wifi_ssid: &probe.wifi_ssid,
                wifi_rssi_dbm: probe.wifi_rssi_dbm,
                wifi_link_mbps: probe.wifi_link_mbps,
                wifi_tx_mbps: probe.wifi_tx_mbps,
                wifi_channel: probe.wifi_channel,
                wifi_band_ghz: probe.wifi_band_ghz,
                wifi_phy: &probe.wifi_phy,
                gateway_ip: &probe.gateway_ip,
                oem_charge_limit_pct: self.oem_charge_limit_pct,
                alert_active_count,
                apps_state: frame.state,
                apps_exclude_lan: self.cfg.exclude_lan_from_live_speeds,
                operating_mode: self.cfg.operating_mode.as_u8(),
                etw_events_lost: frame.lost,
                truncated_apps: traffic.truncated_apps,
                truncated_windows: self.wellbeing.truncated_windows,
                truncated_flows: traffic.truncated_flows,
                truncated_adapters: traffic.truncated_adapters,
                ram_standby_bytes: mem_r.standby_bytes,
                ram_commit_bytes: mem_r.commit_bytes,
                ram_commit_limit_bytes: mem_r.commit_limit_bytes,
                ram_kernel_paged_bytes: mem_r.kernel_paged_bytes,
                ram_kernel_nonpaged_bytes: mem_r.kernel_nonpaged_bytes,
                ram_speed_mts: mem_r.speed_mts,
                ram_pages_per_sec: mem_r.pages_per_sec,
                ram_page_reads_per_sec: mem_r.page_reads_per_sec,
                system_fan_rpm: frame.system_fan_rpm,
                system_fan_label: &frame.system_fan_label,
                specs: &frame.specs,
                screen: &screen_snap,
                core_pcts: &frame.cores,
                core_mhzs: &frame.core_mhzs,
                core_kinds: &frame.core_kinds,
                displays: &frame.displays,
                gpus: &frame.gpus,
                disks: &frame.disks,
                apps: &traffic.live,
            });
        }

        if self.ticks.is_multiple_of(5) {
            self.dark = sys::taskbar_is_dark();
            self.apps_dark = sys::apps_are_dark();
            self.motion_ok = sys::windows_animations_enabled();
        }

        let scoped_usage: Vec<(bool, limits::Usage)> = if let Some(rule) = active_rule {
            let mut list: Vec<(bool, limits::Usage)> = limits::network_rule_usages(
                &self.cfg.limits,
                &rule,
                today_date,
                self.net_today,
                net_month_total,
            )
            .into_iter()
            .map(|u| (true, u))
            .collect();
            // Inherit global limits for any period not explicitly specified by the per-network rule.
            let global = limits::usages(
                &self.cfg.limits,
                today_date,
                self.totals.today,
                (
                    self.totals.week_before.0 + self.totals.today.0,
                    self.totals.week_before.1 + self.totals.today.1,
                ),
                (
                    self.totals.period_before.0 + self.totals.today.0,
                    self.totals.period_before.1 + self.totals.today.1,
                ),
            );
            for gu in global {
                if !list.iter().any(|(_, u)| u.period == gu.period) {
                    list.push((false, gu));
                }
            }
            list
        } else {
            limits::usages(
                &self.cfg.limits,
                today_date,
                self.totals.today,
                (
                    self.totals.week_before.0 + self.totals.today.0,
                    self.totals.week_before.1 + self.totals.today.1,
                ),
                (
                    self.totals.period_before.0 + self.totals.today.0,
                    self.totals.period_before.1 + self.totals.today.1,
                ),
            )
            .into_iter()
            .map(|u| (false, u))
            .collect()
        };
        let usage: Vec<limits::Usage> = scoped_usage.iter().map(|&(_, u)| u).collect();
        self.limit_bar = limits::for_bar(&self.cfg.limits, &usage).map(|u| u.fraction() as f32);
        self.tray.tidy(self.cfg.show_tray_icon);
        let tip_rates = sample.display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let tip_down = format::speed_short_with_base(
            tip_rates[0] as f64,
            self.cfg.unit,
            self.cfg.limits.decimal_gb,
        );
        let tip_up = format::speed_short_with_base(
            tip_rates[1] as f64,
            self.cfg.unit,
            self.cfg.limits.decimal_gb,
        );
        let cpu_lbl = i18n::tr("CPU");
        let screen = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let focus_suffix = if self.cfg.privacy_pause {
            " · Privacy Pause".into()
        } else if screen.focus_active {
            format!(
                " · Focus {}",
                format::countdown_secs(screen.focus_remaining_secs)
            )
        } else if self.cfg.wellbeing.enabled && !screen.tracking_paused && screen.today_secs > 0 {
            format!(" · Time {}", format::duration_compact(screen.today_secs))
        } else {
            String::new()
        };
        let cpu_val = if sample.cpu_pct.is_finite() {
            format!("{:.0}%", sample.cpu_pct.max(0.0))
        } else {
            "—".into()
        };
        let tip = if sample.cpu_temp_c > 0.0 && sample.cpu_temp_c.is_finite() {
            format!(
                "OmniMeter · ↓ {tip_down} ↑ {tip_up} · {cpu_lbl} {cpu_val} ({:.0}°C){focus_suffix}",
                sample.cpu_temp_c
            )
        } else {
            format!("OmniMeter · ↓ {tip_down} ↑ {tip_up} · {cpu_lbl} {cpu_val}{focus_suffix}")
        };
        self.tray.update_tooltip(&tip);
        self.sync_tray_icon();
        if self.cfg.limits.notify {
            for (u, lvl) in self
                .notified
                .due_for_scoped(&self.network_key, &scoped_usage)
            {
                let (title, msg) = limits::message_with_unit(&u, lvl, self.cfg.limits.decimal_gb);
                self.record_alert(
                    "quota",
                    if lvl >= 100 { "crit" } else { "warn" },
                    &title,
                    &msg,
                    0,
                    String::new(),
                );
                self.tray.notify_card(
                    &title,
                    &msg,
                    "",
                    "Data Quota · Usage Limit",
                    "Open Quotas",
                    (
                        if lvl >= 100 {
                            ToastStyle::Warning
                        } else {
                            ToastStyle::Telemetry
                        },
                        (StudioPage::Settings, Some("quotas")),
                    ),
                );
            }
        }

        let alert_dt = self
            .last_alert_tick
            .replace(Instant::now())
            .map_or(1u32, |prev| prev.elapsed().as_secs().clamp(1, 5) as u32);
        if self.cfg.alerts.enabled && !self.cfg.privacy_pause {
            if sample.cpu_pct >= self.cfg.alerts.cpu_sustained_pct {
                self.high_cpu_secs = self.high_cpu_secs.saturating_add(alert_dt);
            } else {
                self.high_cpu_secs = 0;
            }
            let cooldown_ready = |map: &HashMap<&'static str, Instant>, key: &'static str| {
                map.get(key)
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
            };
            let nvme_max = frame.disks.iter().map(|d| d.temp_c).fold(0.0f32, f32::max);
            struct AlertCandidate {
                key: &'static str,
                sev: &'static str,
                title: String,
                msg: String,
                target: (StudioPage, Option<&'static str>),
                pid: u32,
                app: String,
            }
            let mut candidates: Vec<AlertCandidate> = Vec::new();
            if sample.cpu_temp_c > 0.0
                && sample.cpu_temp_c >= self.cfg.alerts.cpu_temp_c
                && cooldown_ready(&self.alert_cooldowns, "cpu_temp")
            {
                candidates.push(AlertCandidate {
                    key: "cpu_temp",
                    sev: "crit",
                    title: i18n::tr("CPU Thermal Alert"),
                    msg: format!(
                        "Package {:.0}°C >= {:.0}°C",
                        sample.cpu_temp_c, self.cfg.alerts.cpu_temp_c
                    ),
                    target: (StudioPage::Hardware, None),
                    pid: 0,
                    app: String::new(),
                });
            }
            if sample.gpu_temp_c > 0.0
                && sample.gpu_temp_c >= self.cfg.alerts.gpu_temp_c
                && cooldown_ready(&self.alert_cooldowns, "gpu_temp")
            {
                candidates.push(AlertCandidate {
                    key: "gpu_temp",
                    sev: "crit",
                    title: i18n::tr("GPU Thermal Alert"),
                    msg: format!(
                        "Graphics core {:.0}°C >= {:.0}°C",
                        sample.gpu_temp_c, self.cfg.alerts.gpu_temp_c
                    ),
                    target: (StudioPage::Hardware, None),
                    pid: 0,
                    app: String::new(),
                });
            }
            if nvme_max > 0.0
                && nvme_max >= self.cfg.alerts.nvme_temp_c
                && cooldown_ready(&self.alert_cooldowns, "nvme_temp")
            {
                candidates.push(AlertCandidate {
                    key: "nvme_temp",
                    sev: "warn",
                    title: i18n::tr("Storage Thermal Alert"),
                    msg: format!(
                        "Drive {:.0}°C >= {:.0}°C",
                        nvme_max, self.cfg.alerts.nvme_temp_c
                    ),
                    target: (StudioPage::Hardware, None),
                    pid: 0,
                    app: String::new(),
                });
            }
            if sample.ping_ms.is_finite()
                && sample.ping_ms >= self.cfg.alerts.high_ping_ms
                && cooldown_ready(&self.alert_cooldowns, "high_ping")
            {
                candidates.push(AlertCandidate {
                    key: "high_ping",
                    sev: "warn",
                    title: i18n::tr("Network Latency Spike"),
                    msg: format!(
                        "{}: {:.0} ms (>= {:.0} ms)",
                        self.cfg.ping_target, sample.ping_ms, self.cfg.alerts.high_ping_ms
                    ),
                    target: (StudioPage::Diagnostics, None),
                    pid: 0,
                    app: String::new(),
                });
            }
            if self.high_cpu_secs >= self.cfg.alerts.sustained_secs
                && cooldown_ready(&self.alert_cooldowns, "cpu_sustained")
            {
                let top = pick_top_cpu_app(&traffic.live);
                let (hog_pid, hog_name, detail) = match top {
                    Some((pid, name, pct)) => (
                        pid,
                        name.clone(),
                        format!(
                            "CPU >= {:.0}% for {}s · {name} ({pct:.0}% · PID {pid})",
                            self.cfg.alerts.cpu_sustained_pct, self.high_cpu_secs
                        ),
                    ),
                    None => (
                        0,
                        String::new(),
                        format!(
                            "CPU >= {:.0}% for {}s",
                            self.cfg.alerts.cpu_sustained_pct, self.high_cpu_secs
                        ),
                    ),
                };
                candidates.push(AlertCandidate {
                    key: "cpu_sustained",
                    sev: "warn",
                    title: i18n::tr("Sustained CPU Utilization"),
                    msg: detail,
                    target: (StudioPage::Activity, None),
                    pid: hog_pid,
                    app: hog_name,
                });
            }
            for AlertCandidate {
                key,
                sev,
                title,
                msg,
                target,
                pid,
                app,
            } in candidates
            {
                self.alert_cooldowns.insert(key, Instant::now());
                self.record_alert(key, sev, &title, &msg, pid, app);
                self.tray.notify_card(
                    &title,
                    &msg,
                    "",
                    "System Alert · Threshold Exceeded",
                    "Open Studio",
                    (ToastStyle::Warning, target),
                );
            }
            if self.cfg.alerts.battery_charge_alerts
                && (sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0
            {
                if sample.battery_ac_online != 0
                    && sample.battery_charging != 0
                    && sample.battery_pct >= 80.0
                    && self.oem_charge_limit_pct == 0
                    && !self.battery_high_latched
                {
                    self.battery_high_latched = true;
                    let title = i18n::tr("Battery at 80% on AC");
                    let body = i18n::tr("Unplug charger to reduce Li-Ion wear if you don't use an OEM charge limit.");
                    self.record_alert("battery_high", "info", &title, &body, 0, String::new());
                    self.tray.notify_card(
                        &title,
                        &format!(
                            "Battery reached {:.0}% while plugged in.",
                            sample.battery_pct
                        ),
                        &body,
                        "System Health · Battery Care",
                        "Open System",
                        (ToastStyle::Telemetry, (StudioPage::Hardware, None)),
                    );
                } else if sample.battery_pct <= 75.0 || sample.battery_ac_online == 0 {
                    self.battery_high_latched = false;
                }

                if sample.battery_ac_online == 0
                    && sample.battery_pct <= 20.0
                    && !self.battery_low_latched
                {
                    self.battery_low_latched = true;
                    let title = i18n::tr("Low Battery (20%)");
                    let body = i18n::tr("Plug in charger soon to avoid deep discharge cycles.");
                    self.record_alert("battery_low", "warn", &title, &body, 0, String::new());
                    self.tray.notify_card(
                        &title,
                        &format!("Remaining charge {:.0}% on battery.", sample.battery_pct),
                        &body,
                        "System Health · Battery Alert",
                        "Open System",
                        (ToastStyle::Warning, (StudioPage::Hardware, None)),
                    );
                } else if sample.battery_pct >= 25.0 || sample.battery_ac_online != 0 {
                    self.battery_low_latched = false;
                }
            }
            if self.cfg.alerts.app_hourly_gb_limit > 0.0 {
                let hour_key = local_hour_start(Local::now());
                if hour_key != self.app_hour_key {
                    self.app_hour_key = hour_key;
                    self.app_hour_totals.clear();
                    self.app_hour_alerted.clear();
                }
                let gb_scale = if self.cfg.limits.decimal_gb {
                    1_000_000_000.0
                } else {
                    1_073_741_824.0
                };
                let limit_bytes = (self.cfg.alerts.app_hourly_gb_limit * gb_scale) as u64;
                for app in &traffic.history {
                    if self.cfg.wellbeing.is_excluded_app(&app.key, &app.name) {
                        continue;
                    }
                    let bytes = app.rx.saturating_add(app.tx);
                    if bytes == 0 {
                        continue;
                    }
                    let total = self.app_hour_totals.entry(app.key.clone()).or_insert(0);
                    *total = total.saturating_add(bytes);
                    if *total >= limit_bytes && self.app_hour_alerted.insert(app.key.clone()) {
                        let name = app.key.rsplit(['\\', '/']).next().unwrap_or(&app.key);
                        let friendly = config::friendly_app_name(&app.key, name);
                        let title = i18n::tr("High Per-App Bandwidth");
                        let line1 = format!(
                            "{friendly} used {} this hour",
                            omnimeter_core::format::bytes_with_unit(
                                *total,
                                self.cfg.limits.decimal_gb
                            ),
                        );
                        let line2 = format!(
                            "Hourly threshold: {:.1} {}",
                            self.cfg.alerts.app_hourly_gb_limit,
                            omnimeter_core::format::gigabytes_unit(self.cfg.limits.decimal_gb),
                        );
                        let msg = format!("{line1} ({line2})");
                        self.record_alert("app_hourly", "warn", &title, &msg, 0, friendly);
                        self.tray.notify_card(
                            &title,
                            &line1,
                            &line2,
                            "Data Quota · Hourly Spike",
                            "Open Activity",
                            (ToastStyle::Warning, (StudioPage::Activity, None)),
                        );
                    }
                }
            }
            if self.cfg.alerts.idle_bg_spike_mb_per_min > 0.0 {
                let fg = &frame.desktop.foreground;
                let fg_video_active = fg.media_playing
                    || (fg.is_fullscreen
                        && traffic
                            .fps_by_pid
                            .get(&fg.pid)
                            .is_some_and(|m| m.fps >= 5.0));
                let unattended = self.session_locked
                    || (frame.hw_idle_secs >= self.cfg.wellbeing.idle_threshold_secs
                        && !(self.cfg.wellbeing.count_media_while_idle && fg_video_active));
                if !unattended {
                    self.idle_bg_secs = 0;
                    self.idle_bg_app_bytes.clear();
                } else {
                    self.idle_bg_secs = self.idle_bg_secs.saturating_add(alert_dt);
                    for app in &traffic.history {
                        if self.cfg.wellbeing.is_excluded_app(&app.key, &app.name) {
                            continue;
                        }
                        let bytes = app.rx.saturating_add(app.tx);
                        if bytes > 0 {
                            *self.idle_bg_app_bytes.entry(app.key.clone()).or_insert(0) += bytes;
                        }
                    }
                    let mb_scale = if self.cfg.limits.decimal_gb {
                        config::DECIMAL_MB
                    } else {
                        config::MB
                    };
                    let spike_limit = (self.cfg.alerts.idle_bg_spike_mb_per_min * mb_scale) as u64;
                    let total_idle_bytes: u64 = self.idle_bg_app_bytes.values().copied().sum();
                    if spike_limit > 0
                        && total_idle_bytes >= spike_limit
                        && self
                            .alert_cooldowns
                            .get("idle_bg_spike")
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
                    {
                        self.alert_cooldowns.insert("idle_bg_spike", Instant::now());
                        let top_app =
                            self.idle_bg_app_bytes
                                .iter()
                                .max_by_key(|(_, b)| **b)
                                .map(|(k, b)| {
                                    let name = k.rsplit(['\\', '/']).next().unwrap_or(k);
                                    (config::friendly_app_name(k, name), *b)
                                });
                        let (friendly, top_bytes) = top_app
                            .unwrap_or_else(|| ("Background process".into(), total_idle_bytes));
                        let title = i18n::tr("Idle Background Data Spike");
                        let line1 = format!(
                            "{friendly} used {} while PC was idle",
                            omnimeter_core::format::bytes_with_unit(
                                top_bytes,
                                self.cfg.limits.decimal_gb
                            ),
                        );
                        let line2 = format!(
                            "Total unattended window: {} in {}s",
                            omnimeter_core::format::bytes_with_unit(
                                total_idle_bytes,
                                self.cfg.limits.decimal_gb
                            ),
                            self.idle_bg_secs.max(1),
                        );
                        let msg = format!("{line1} ({line2})");
                        self.record_alert("idle_bg_spike", "warn", &title, &msg, 0, friendly);
                        self.tray.notify_card(
                            &title,
                            &line1,
                            &line2,
                            "Network Intelligence · Idle Alert",
                            "Open Activity",
                            (ToastStyle::Warning, (StudioPage::Activity, None)),
                        );
                        self.idle_bg_secs = 0;
                        self.idle_bg_app_bytes.clear();
                    } else if self.idle_bg_secs >= 60 {
                        self.idle_bg_secs = 0;
                        self.idle_bg_app_bytes.clear();
                    }
                }
            } else {
                self.idle_bg_secs = 0;
                self.idle_bg_app_bytes.clear();
            }
            if !self.demo && self.daily_anomaly_alerted_day != self.totals.day {
                if let Some((avg_bytes, days)) = self.daily_baseline_bytes {
                    let today_tot = self.totals.today.0.saturating_add(self.totals.today.1);
                    let threshold = ((avg_bytes as f64) * 2.5).max(2_000_000_000.0) as u64;
                    if days >= 3 && avg_bytes > 0 && today_tot >= threshold {
                        self.daily_anomaly_alerted_day = self.totals.day.clone();
                        let ratio = today_tot as f64 / avg_bytes as f64;
                        let title = i18n::tr("Unusual Daily Data Consumption");
                        let line1 = format!(
                            "Today's usage reached {} ({ratio:.1}x your {days}-day avg)",
                            format::bytes_with_unit(today_tot, self.cfg.limits.decimal_gb),
                        );
                        let line2 = format!(
                            "Rolling {days}-day baseline: {} / day",
                            format::bytes_with_unit(avg_bytes, self.cfg.limits.decimal_gb),
                        );
                        let msg = format!("{line1} · {line2}");
                        self.record_alert("daily_anomaly", "warn", &title, &msg, 0, String::new());
                        self.tray.notify_card(
                            &title,
                            &line1,
                            &line2,
                            "Network Intelligence · Baseline Spike",
                            "Open Network",
                            (ToastStyle::Warning, (StudioPage::Diagnostics, None)),
                        );
                    }
                }
            }
        }

        let eff_dark = self.pill_surface_dark();
        if self.cfg.animations && self.motion_ok {
            self.down.retarget(
                speeds.map_or(f64::NAN, |r| r[0].into()),
                &self.cfg.heat,
                eff_dark,
                ink(eff_dark),
            );
            self.up.retarget(
                speeds.map_or(f64::NAN, |r| r[1].into()),
                &self.cfg.heat,
                eff_dark,
                ink(eff_dark),
            );
            self.start_anim();
        } else {
            self.snap_motion();
        }
        self.render_all();
    }

    pub(crate) fn flush_battery(&mut self) {
        if let Some(mut bat) = self.bat_last_sample.take() {
            bat.discharge_w = if self.bat_discharge_samples > 0 {
                self.bat_discharge_sum_w / self.bat_discharge_samples as f32
            } else {
                0.0
            };
            self.enqueue_write(WriteMsg::Battery(bat));
        }
        self.bat_discharge_sum_w = 0.0;
        self.bat_discharge_samples = 0;
    }

    pub(crate) fn flush_bucket(&mut self) {
        self.flush_wellbeing();
        if self.bucket.sample_count == 0 {
            self.last_bucket_flush = Instant::now();
            return;
        }
        self.bucket.cpu_avg = if self.cpu_samples > 0 {
            self.cpu_sum / self.cpu_samples as f32
        } else {
            0.0
        };
        self.bucket.cpu_sample_count = self.cpu_samples;
        self.bucket.temp_sample_count = self.temp_samples;
        self.bucket.dns_avg_ms = if self.dns_samples > 0 {
            self.dns_sum / self.dns_samples as f32
        } else {
            0.0
        };
        self.bucket.loss_pct = if self.loss_samples > 0 {
            self.loss_sum / self.loss_samples as f32
        } else {
            0.0
        };
        self.bucket.ping_samples = std::mem::take(&mut self.ping_samples);
        self.bucket.ping_sample_count = self.bucket.ping_samples.len() as u32;
        let apps = tsdb::AppMinute {
            hour: chrono::DateTime::from_timestamp(self.bucket.ts, 0)
                .map(|t| local_hour_start(t.with_timezone(&Local)))
                .unwrap_or(self.bucket.ts),
            day: self.bucket.day.clone(),
            rows: self.minute_apps.drain().map(|(_, row)| row).collect(),
        };
        self.enqueue_write(WriteMsg::Bucket(self.bucket.clone(), apps));
        // Reset incremental accumulators so multiple commits within the same minute add cleanly without double-counting.
        self.bucket = MinuteRecord {
            ts: self.bucket.ts,
            day: self.bucket.day.clone(),
            network_key: self.network_key.clone(),
            network_is_wifi: self.network_is_wifi,
            network_metered: self.os_metered
                || (self.last_sample.net_flags & NET_FLAG_METERED_RULE) != 0,
            ..Default::default()
        };
        self.cpu_sum = 0.0;
        self.cpu_samples = 0;
        self.temp_samples = 0;
        self.dns_sum = 0.0;
        self.dns_samples = 0;
        self.loss_sum = 0.0;
        self.loss_samples = 0;
        self.ping_samples.clear();
        self.last_bucket_flush = Instant::now();
    }

    pub(crate) fn account_minute(
        &mut self,
        r: &NetReading,
        s: &TelemetrySample,
        traffic: &apps::AppTraffic,
        probe_attempt: u64,
    ) {
        let now = chrono::DateTime::from_timestamp_millis(s.timestamp_ms)
            .map(|t| t.with_timezone(&Local))
            .unwrap_or_else(Local::now);
        let minute = now.timestamp().div_euclid(60) * 60;
        let month_key = now.format("%Y-%m").to_string();
        if self.bucket.ts != minute {
            self.flush_battery();
            self.flush_bucket();
            self.bucket = MinuteRecord {
                ts: minute,
                day: now.format("%Y-%m-%d").to_string(),
                network_key: self.network_key.clone(),
                network_is_wifi: self.network_is_wifi,
                network_metered: self.os_metered || (s.net_flags & NET_FLAG_METERED_RULE) != 0,
                ..Default::default()
            };
            self.cpu_sum = 0.0;
            self.cpu_samples = 0;
            self.temp_samples = 0;
            self.dns_sum = 0.0;
            self.dns_samples = 0;
            self.loss_sum = 0.0;
            self.loss_samples = 0;
        } else if !self.network_key.is_empty() && self.bucket.network_key != self.network_key {
            if self.bucket.network_key.is_empty() {
                self.bucket.network_key = self.network_key.clone();
                self.bucket.network_is_wifi = self.network_is_wifi;
                self.bucket.network_metered =
                    self.os_metered || (s.net_flags & NET_FLAG_METERED_RULE) != 0;
            } else {
                // Network changed mid-minute: flush previous network's bucket before attributing new bytes.
                self.flush_bucket();
                self.bucket.network_key = self.network_key.clone();
                self.bucket.network_is_wifi = self.network_is_wifi;
                self.bucket.network_metered =
                    self.os_metered || (s.net_flags & NET_FLAG_METERED_RULE) != 0;
            }
        }
        self.bucket.sample_count += 1;
        self.bucket.valid_mask |= s.valid_mask;
        self.bucket.wan_samples += u32::from(traffic.wan_rates.is_some());
        self.bucket.wan_rx += traffic.wan_bytes.rx;
        self.bucket.wan_tx += traffic.wan_bytes.tx;
        if probe_attempt != self.last_probe_attempt {
            if s.valid_mask & VALID_PING != 0 {
                self.ping_samples.push(s.ping_ms);
            }
            if s.valid_mask & VALID_DNS_PING != 0 && s.dns_rtt_ms.is_finite() {
                self.dns_sum += s.dns_rtt_ms;
                self.dns_samples += 1;
            }
            if (s.valid_mask & VALID_PING) != 0 && s.packet_loss_pct.is_finite() {
                self.loss_sum += s.packet_loss_pct;
                self.loss_samples += 1;
            }
            self.last_probe_attempt = probe_attempt;
        }
        if !self.cfg.privacy_pause {
            for row in &traffic.history {
                if self.cfg.wellbeing.is_excluded_app(&row.key, &row.name) {
                    continue;
                }
                let stored =
                    self.minute_apps
                        .entry(row.key.clone())
                        .or_insert_with(|| tsdb::AppDelta {
                            key: row.key.clone(),
                            name: row.name.clone(),
                            file: row.file.clone(),
                            ..Default::default()
                        });
                stored.rx += row.rx;
                stored.tx += row.tx;
                stored.wan_rx += row.wan_rx;
                stored.wan_tx += row.wan_tx;
                stored.disk_read += row.disk_read;
                stored.disk_write += row.disk_write;
            }
        }
        self.bucket.rx += r.rx;
        self.bucket.tx += r.tx;
        self.bucket.peak_rx = self.bucket.peak_rx.max(r.down_bps);
        self.bucket.peak_tx = self.bucket.peak_tx.max(r.up_bps);
        self.bucket.cpu_peak = self.bucket.cpu_peak.max(s.cpu_pct);
        self.bucket.ram_peak_bytes = self.bucket.ram_peak_bytes.max(s.ram_used_bytes);
        if (s.valid_mask & VALID_GPU) != 0 && s.gpu_pct.is_finite() && s.gpu_pct >= 0.0 {
            self.bucket.gpu_peak = self.bucket.gpu_peak.max(s.gpu_pct);
        }
        let peak_temp = [s.cpu_temp_c, s.gpu_temp_c, s.nvme_max_temp_c]
            .into_iter()
            .filter(|t| t.is_finite() && *t > 0.0)
            .fold(0.0f32, f32::max);
        if peak_temp > 0.0 {
            self.bucket.max_temp_c = self.bucket.max_temp_c.max(peak_temp);
            self.temp_samples += 1;
        }
        if s.cpu_pct.is_finite() {
            self.cpu_sum += s.cpu_pct;
            self.cpu_samples += 1;
        }
        if (s.valid_mask & VALID_BATTERY) != 0 && s.battery_design_mwh > 0 && s.battery_full_mwh > 0
        {
            if s.battery_ac_online == 0
                && (s.valid_mask & VALID_BATTERY_POWER) != 0
                && s.battery_watts.is_finite()
                && s.battery_watts < 0.0
            {
                self.bat_discharge_sum_w += -s.battery_watts;
                self.bat_discharge_samples += 1;
            }
            self.bat_last_sample = Some(BatterySample {
                day: self.bucket.day.clone(),
                health_pct: s.battery_health_pct,
                full_mwh: s.battery_full_mwh,
                design_mwh: s.battery_design_mwh,
                cycles: s.battery_cycles,
                discharge_w: 0.0,
            });
        }

        if self.bucket.day != self.totals.day {
            if let Ok(previous) = chrono::NaiveDate::parse_from_str(&self.totals.day, "%Y-%m-%d") {
                let today = now.date_naive();
                for (same_period, prior) in [
                    (
                        limits::week_start(previous) == limits::week_start(today),
                        &mut self.totals.week_before,
                    ),
                    (
                        limits::month_start(previous, self.cfg.limits.month_starts)
                            == limits::month_start(today, self.cfg.limits.month_starts),
                        &mut self.totals.period_before,
                    ),
                ] {
                    *prior = if same_period {
                        (prior.0 + self.totals.today.0, prior.1 + self.totals.today.1)
                    } else {
                        (0, 0)
                    };
                }
            }
            let _ = self.writer.send(WriteMsg::Prune {
                keep_days: self.cfg.keep_minutes_days,
                hourly_days: self.cfg.hourly_retention_days,
                context_days: self.cfg.wellbeing.context_retention_days,
            });
            self.totals.day = self.bucket.day.clone();
            self.totals.today = (0, 0);
            self.net_today = (0, 0);
            self.net_period_meta = None;
        }
        if month_key != self.totals.month {
            self.totals.month = month_key;
            self.totals.this_month = (0, 0);
        }
        self.totals.today.0 += r.rx;
        self.totals.today.1 += r.tx;
        self.totals.this_month.0 += r.rx;
        self.totals.this_month.1 += r.tx;
        self.net_today.0 += r.rx;
        self.net_today.1 += r.tx;

        let active_traffic =
            self.bucket.rx + self.bucket.tx + self.bucket.wan_rx + self.bucket.wan_tx > 0
                || !self.minute_apps.is_empty();
        let elapsed = self.last_bucket_flush.elapsed();
        if (active_traffic && elapsed >= Duration::from_secs(2))
            || elapsed >= Duration::from_secs(5)
        {
            self.flush_bucket();
        }
    }
}

pub(crate) fn pick_top_cpu_app(live: &[omnimeter_ipc::shm::LiveApp]) -> Option<(u32, String, f32)> {
    live.iter()
        .filter(|a| a.cpu_pct.is_finite() && a.cpu_pct >= 0.5)
        .max_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct))
        .map(|a| {
            let name = a
                .key
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&a.key)
                .to_string();
            (a.pid, name, a.cpu_pct)
        })
}
