use crate::apps;
use crate::scene::ink;
use crate::tray::ToastStyle;
use crate::wellbeing::local_hour_start;
use crate::Agent;
use chrono::{Local, Timelike};
use omnimeter_core::config::{self, OsdShortcut, PaletteShortcut};
use omnimeter_core::{format, i18n, limits, sys};
use omnimeter_ipc::shm::{PublishPayload, StudioPage, TelemetrySample, VALID_PING};
use omnimeter_sensors::network::NetReading;
use omnimeter_storage::{self as tsdb, AlertEventRow, MinuteRecord, WriteMsg};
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
        let now = Local::now();
        let date = now.date_naive();
        let day = now.format("%Y-%m-%d").to_string();
        let same_day = self.totals.day == day;
        let same_month = self.totals.month == now.format("%Y-%m").to_string();
        let mut today = if same_day { self.totals.today } else { (self.bucket.rx, self.bucket.tx) };
        let mut this_month = if same_month { self.totals.this_month } else { (self.bucket.rx, self.bucket.tx) };
        let mut week_before = if same_day { self.totals.week_before } else { (0, 0) };
        let mut period_before = if same_day { self.totals.period_before } else { (0, 0) };
        if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
            if let Ok(t) = tsdb::try_day_totals(&c, &day) {
                today = (t.0 + self.bucket.rx, t.1 + self.bucket.tx);
            }
            if let Ok(m) = tsdb::try_month_totals(&c, chrono::Datelike::year(&date), chrono::Datelike::month(&date)) {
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
            let focus_today = tsdb::focus_day_totals(&c, &day);
            let focus_apps = tsdb::today_app_focus_map(&c, &day);
            self.wellbeing.day = day.clone();
            let day_start = date
                .and_hms_opt(0, 0, 0)
                .and_then(|midnight| midnight.and_local_timezone(Local).earliest())
                .map_or(
                    now.timestamp() - i64::from(now.num_seconds_from_midnight()),
                    |midnight| midnight.timestamp(),
                );
            self.wellbeing.focus_sessions_today =
                self.wellbeing
                    .focus_sessions_today
                    .max(tsdb::focus_completions_between(
                        &c,
                        day_start,
                        now.timestamp().saturating_add(1),
                    ));
            self.wellbeing.today_active_secs = focus_today.active_secs.saturating_add(self.wellbeing.pending_focus.active_secs);
            self.wellbeing.today_visible_secs = focus_today.visible_secs.saturating_add(self.wellbeing.pending_focus.visible_secs);
            self.wellbeing.today_bg_work_secs = focus_today.bg_work_secs.saturating_add(self.wellbeing.pending_focus.bg_work_secs);
            self.wellbeing.today_battery_secs = focus_today.battery_secs.saturating_add(self.wellbeing.pending_focus.battery_secs);
            self.wellbeing.today_switches = focus_today.switches.saturating_add(self.wellbeing.pending_focus.switches);
            self.wellbeing.longest_streak_secs = focus_today.longest_streak_secs.max(self.wellbeing.longest_streak_secs);
            self.wellbeing.app_today_secs = focus_apps;
            for app in self.wellbeing.pending_apps.values() {
                *self.wellbeing.app_today_secs.entry(app.key.clone()).or_insert(0) += app.active_secs;
            }
            self.refresh_category_today_totals(&c, &day);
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
        let smart_ctx = self.cfg.wellbeing.smart_context_categories && self.cfg.wellbeing.track_window_context;
        let db_apps = tsdb::focus_apps_between(c, day, day);
        let db_ctxs = if smart_ctx {
            tsdb::focus_contexts_between(c, day, day)
        } else {
            Vec::new()
        };
        let mut ctx_by_app: HashMap<String, Vec<(config::AppCategory, u64)>> = HashMap::new();
        for row in &db_ctxs {
            if row.foreground_secs == 0 {
                continue;
            }
            let cat = self.cfg.wellbeing.category_for_context(&row.context, &row.app_key, &row.app_name);
            ctx_by_app
                .entry(row.app_key.to_ascii_lowercase())
                .or_default()
                .push((cat, row.foreground_secs));
        }
        let add_app = |totals: &mut HashMap<config::AppCategory, u64>, key: &str, name: &str, active_secs: u64, ctxs: Option<&Vec<(config::AppCategory, u64)>>| {
            if active_secs == 0 {
                return;
            }
            let base = self.cfg.wellbeing.category_for(key, name);
            if smart_ctx
                && !self.cfg.wellbeing.has_category_override(key)
                && matches!(base, config::AppCategory::Browsers | config::AppCategory::Other)
            {
                if let Some(entries) = ctxs {
                    let sum: u64 = entries.iter().map(|(_, s)| *s).sum();
                    if sum > 0 {
                        let mut used = 0u64;
                        for &(cat, secs) in entries {
                            let scaled = if sum > active_secs {
                                (u128::from(secs) * u128::from(active_secs) / u128::from(sum)) as u64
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
            add_app(&mut totals, &app.key, &app.name, app.active_secs, ctx_by_app.get(&low_key));
        }
        let mut pending_ctx_by_app: HashMap<String, Vec<(config::AppCategory, u64)>> = HashMap::new();
        if smart_ctx {
            for row in self.wellbeing.pending_contexts.values() {
                if row.active_secs == 0 {
                    continue;
                }
                let cat = self.cfg.wellbeing.category_for_context(&row.context, &row.app_key, &row.app_name);
                pending_ctx_by_app
                    .entry(row.app_key.to_ascii_lowercase())
                    .or_default()
                    .push((cat, row.active_secs));
            }
        }
        for app in self.wellbeing.pending_apps.values() {
            let low_key = app.key.to_ascii_lowercase();
            add_app(&mut totals, &app.key, &app.name, app.active_secs, pending_ctx_by_app.get(&low_key));
        }
        self.wellbeing.category_today_secs = totals;
    }

    pub(crate) fn reload_category_totals_and_prune_latches(&mut self) {
        let day = self.wellbeing.day.clone();
        if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
            self.refresh_category_today_totals(&c, &day);
        }
        self.wellbeing.app_limit_80.retain(|k| {
            self.cfg
                .wellbeing
                .app_limit_for(k)
                .is_some_and(|r| {
                    let used = self.wellbeing.app_today_secs.get(k).copied().unwrap_or(0);
                    used * 5 >= u64::from(r.daily_mins) * 60 * 4
                })
        });
        self.wellbeing.app_limit_100.retain(|k| {
            self.cfg
                .wellbeing
                .app_limit_for(k)
                .is_some_and(|r| {
                    let used = self.wellbeing.app_today_secs.get(k).copied().unwrap_or(0);
                    used >= u64::from(r.daily_mins) * 60
                })
        });
        self.wellbeing.category_limit_80.retain(|cat| {
            self.cfg
                .wellbeing
                .category_limit_for(*cat)
                .is_some_and(|r| {
                    let used = self.wellbeing.category_today_secs.get(cat).copied().unwrap_or(0);
                    used * 5 >= u64::from(r.daily_mins) * 60 * 4
                })
        });
        self.wellbeing.category_limit_100.retain(|cat| {
            self.cfg
                .wellbeing
                .category_limit_for(*cat)
                .is_some_and(|r| {
                    let used = self.wellbeing.category_today_secs.get(cat).copied().unwrap_or(0);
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
        let Some(frame) = self.sampler.drain_latest() else { return; };
        let mut sample = frame.sample;
        sample.storage_status = self.writer.status();
        sample.pill_dock_no_space = u32::from(self.dock_no_space);
        sample.hotkey_status = if config::is_isolated_instance() {
            0
        } else {
            let mut hk = 0u32;
            if self.cfg.palette_shortcut != PaletteShortcut::Off && !self.palette_shortcut_registered {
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
        self.oem_charge_limit_pct = frame.oem_charge_limit_pct;
        if frame.specs.chassis_kind != omnimeter_ipc::shm::ChassisKind::Unknown {
            self.chassis_kind = frame.specs.chassis_kind;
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
        self.last_probe = probe.clone();
        self.last_live_apps.clone_from(&traffic.live);
        if !self.demo && self.writer.status() != 2 {
            self.account_wellbeing(&frame.desktop, &traffic.live, &sample);
            self.account_minute(&net_r, &sample, &traffic, probe.attempt);
        } else {
            self.account_wellbeing_demo(&frame.desktop);
        }

        let speeds = sample.net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let live_down = speeds.map_or(f32::NAN, |rates| rates[0]);
        self.spark_down.push_back(live_down);
        if self.spark_down.len() > 24 {
            self.spark_down.pop_front();
        }

        let screen_snap = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let alert_active_count = u32::from(self.alert_active_until.is_some_and(|u| u > Instant::now()));
        if let Some(bus) = self.bus.as_mut() {
            bus.publish(&PublishPayload {
                sample,
                today_rx: self.totals.today.0,
                today_tx: self.totals.today.1,
                month_rx: self.totals.this_month.0,
                month_tx: self.totals.this_month.1,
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
                etw_events_lost: frame.lost,
                ram_standby_bytes: mem_r.standby_bytes,
                ram_commit_bytes: mem_r.commit_bytes,
                ram_commit_limit_bytes: mem_r.commit_limit_bytes,
                ram_speed_mts: mem_r.speed_mts,
                specs: &frame.specs,
                screen: &screen_snap,
                core_pcts: &frame.cores,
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

        let usage = limits::usages(
            &self.cfg.limits,
            Local::now().date_naive(),
            self.totals.today,
            (self.totals.week_before.0 + self.totals.today.0, self.totals.week_before.1 + self.totals.today.1),
            (self.totals.period_before.0 + self.totals.today.0, self.totals.period_before.1 + self.totals.today.1),
        );
        self.limit_bar = limits::for_bar(&self.cfg.limits, &usage).map(|u| u.fraction() as f32);
        self.tray.tidy(self.cfg.show_tray_icon);
        let tip_rates = sample.display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let tip_down = format::speed_short_with_base(tip_rates[0] as f64, self.cfg.unit, self.cfg.limits.decimal_gb);
        let tip_up = format::speed_short_with_base(tip_rates[1] as f64, self.cfg.unit, self.cfg.limits.decimal_gb);
        let cpu_lbl = i18n::tr("CPU");
        let screen = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let focus_suffix = if screen.focus_active {
            format!(" · Focus {}", format::countdown_secs(screen.focus_remaining_secs))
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
            format!(
                "OmniMeter · ↓ {tip_down} ↑ {tip_up} · {cpu_lbl} {cpu_val}{focus_suffix}"
            )
        };
        self.tray.update_tooltip(&tip);
        if self.cfg.limits.notify {
            for (u, lvl) in self.notified.due(&usage) {
                let (title, msg) = limits::message_with_unit(&u, lvl, self.cfg.limits.decimal_gb);
                self.record_alert("quota", if lvl >= 100 { "crit" } else { "warn" }, &title, &msg, 0, String::new());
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

        if self.cfg.alerts.enabled {
            if sample.cpu_pct >= self.cfg.alerts.cpu_sustained_pct {
                self.high_cpu_secs += 1;
            } else {
                self.high_cpu_secs = 0;
            }
            let cooldown_ready = |map: &HashMap<&'static str, Instant>, key: &'static str| {
                map.get(key).is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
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
            if sample.cpu_temp_c > 0.0 && sample.cpu_temp_c >= self.cfg.alerts.cpu_temp_c && cooldown_ready(&self.alert_cooldowns, "cpu_temp") {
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
            if sample.gpu_temp_c > 0.0 && sample.gpu_temp_c >= self.cfg.alerts.gpu_temp_c && cooldown_ready(&self.alert_cooldowns, "gpu_temp") {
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
            if nvme_max > 0.0 && nvme_max >= self.cfg.alerts.nvme_temp_c && cooldown_ready(&self.alert_cooldowns, "nvme_temp") {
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
            if sample.ping_ms.is_finite() && sample.ping_ms >= self.cfg.alerts.high_ping_ms && cooldown_ready(&self.alert_cooldowns, "high_ping") {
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
            if self.high_cpu_secs >= self.cfg.alerts.sustained_secs && cooldown_ready(&self.alert_cooldowns, "cpu_sustained") {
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
            for AlertCandidate { key, sev, title, msg, target, pid, app } in candidates {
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
                let gb_scale = if self.cfg.limits.decimal_gb { 1_000_000_000.0 } else { 1_073_741_824.0 };
                let limit_bytes = (self.cfg.alerts.app_hourly_gb_limit * gb_scale) as u64;
                for app in &traffic.history {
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
                            omnimeter_core::format::bytes_with_unit(*total, self.cfg.limits.decimal_gb),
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
        }

        let eff_dark = self.pill_surface_dark();
        if self.cfg.animations && self.motion_ok {
            self.down.retarget(speeds.map_or(f64::NAN, |r| r[0].into()), &self.cfg.heat, eff_dark, ink(eff_dark));
            self.up.retarget(speeds.map_or(f64::NAN, |r| r[1].into()), &self.cfg.heat, eff_dark, ink(eff_dark));
            self.start_anim();
        } else {
            self.snap_motion();
        }
        self.render_all();
    }

    pub(crate) fn flush_bucket(&mut self) {
        self.flush_wellbeing();
        if self.bucket.sample_count == 0 {
            self.last_bucket_flush = Instant::now();
            return;
        }
        self.bucket.cpu_avg = if self.cpu_samples > 0 { self.cpu_sum / self.cpu_samples as f32 } else { 0.0 };
        self.bucket.cpu_sample_count = self.cpu_samples;
        self.bucket.ping_samples = std::mem::take(&mut self.ping_samples);
        let apps = tsdb::AppMinute {
            hour: chrono::DateTime::from_timestamp(self.bucket.ts, 0).map(|t| local_hour_start(t.with_timezone(&Local))).unwrap_or(self.bucket.ts), day: self.bucket.day.clone(),
            rows: self.minute_apps.drain().map(|(_, row)| row).collect(),
        };
        self.enqueue_write(WriteMsg::Bucket(self.bucket.clone(), apps));
        // Reset incremental accumulators so multiple commits within the same minute add cleanly without double-counting.
        self.bucket = MinuteRecord {
            ts: self.bucket.ts,
            day: self.bucket.day.clone(),
            ..Default::default()
        };
        self.cpu_sum = 0.0;
        self.cpu_samples = 0;
        self.ping_samples.clear();
        self.last_bucket_flush = Instant::now();
    }

    pub(crate) fn account_minute(&mut self, r: &NetReading, s: &TelemetrySample, traffic: &apps::AppTraffic, probe_attempt: u64) {
        let now = chrono::DateTime::from_timestamp_millis(s.timestamp_ms)
            .map(|t| t.with_timezone(&Local)).unwrap_or_else(Local::now);
        let minute = now.timestamp() / 60 * 60;
        let month_key = now.format("%Y-%m").to_string();
        if self.bucket.ts != minute {
            self.flush_bucket();
            self.bucket = MinuteRecord {
                ts: minute,
                day: now.format("%Y-%m-%d").to_string(),
                ..Default::default()
            };
            self.cpu_sum = 0.0;
            self.cpu_samples = 0;
        }
        self.bucket.sample_count += 1;
        self.bucket.wan_samples += u32::from(traffic.wan_rates.is_some());
        self.bucket.wan_rx += traffic.wan_bytes.rx;
        self.bucket.wan_tx += traffic.wan_bytes.tx;
        if probe_attempt != self.last_probe_attempt && s.valid_mask & VALID_PING != 0 {
            self.ping_samples.push(s.ping_ms);
            self.last_probe_attempt = probe_attempt;
        }
        for row in &traffic.history {
            let stored = self.minute_apps.entry(row.key.clone()).or_insert_with(|| tsdb::AppDelta {
                key: row.key.clone(), name: row.name.clone(), file: row.file.clone(), ..Default::default()
            });
            stored.rx += row.rx;
            stored.tx += row.tx;
            stored.wan_rx += row.wan_rx;
            stored.wan_tx += row.wan_tx;
            stored.disk_read += row.disk_read;
            stored.disk_write += row.disk_write;
        }
        self.bucket.rx += r.rx;
        self.bucket.tx += r.tx;
        self.bucket.peak_rx = self.bucket.peak_rx.max(r.down_bps);
        self.bucket.peak_tx = self.bucket.peak_tx.max(r.up_bps);
        self.bucket.cpu_peak = self.bucket.cpu_peak.max(s.cpu_pct);
        self.bucket.ram_peak_bytes = self.bucket.ram_peak_bytes.max(s.ram_used_bytes);
        self.bucket.gpu_peak = self.bucket.gpu_peak.max(s.gpu_pct);
        self.bucket.max_temp_c = self.bucket.max_temp_c.max(s.gpu_temp_c.max(s.cpu_temp_c));
        if s.cpu_pct.is_finite() { self.cpu_sum += s.cpu_pct; self.cpu_samples += 1; }

        if self.bucket.day != self.totals.day {
            if let Ok(previous) = chrono::NaiveDate::parse_from_str(&self.totals.day, "%Y-%m-%d") {
                let today = now.date_naive();
                for (same_period, prior) in [
                    (limits::week_start(previous) == limits::week_start(today), &mut self.totals.week_before),
                    (limits::month_start(previous,self.cfg.limits.month_starts) == limits::month_start(today,self.cfg.limits.month_starts), &mut self.totals.period_before)
                ] {
                    *prior = if same_period { (prior.0+self.totals.today.0,prior.1+self.totals.today.1) } else { (0,0) };
                }
            }
            let _ = self.writer.send(WriteMsg::Prune {
                keep_days: self.cfg.keep_minutes_days,
                context_days: self.cfg.wellbeing.context_retention_days,
            });
            self.totals.day = self.bucket.day.clone();
            self.totals.today = (0, 0);
        }
        if month_key != self.totals.month {
            self.totals.month = month_key;
            self.totals.this_month = (0, 0);
        }
        self.totals.today.0 += r.rx;
        self.totals.today.1 += r.tx;
        self.totals.this_month.0 += r.rx;
        self.totals.this_month.1 += r.tx;

        let active_traffic = self.bucket.rx + self.bucket.tx + self.bucket.wan_rx + self.bucket.wan_tx > 0
            || !self.minute_apps.is_empty();
        let elapsed = self.last_bucket_flush.elapsed();
        if (active_traffic && elapsed >= Duration::from_secs(2)) || elapsed >= Duration::from_secs(5) {
            self.flush_bucket();
        }
    }

}

pub(crate) fn pick_top_cpu_app(live: &[omnimeter_ipc::shm::LiveApp]) -> Option<(u32, String, f32)> {
    live.iter()
        .filter(|a| a.cpu_pct.is_finite() && a.cpu_pct >= 0.5)
        .max_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct))
        .map(|a| {
            let name = a.key.rsplit(['\\', '/']).next().unwrap_or(&a.key).to_string();
            (a.pid, name, a.cpu_pct)
        })
}
