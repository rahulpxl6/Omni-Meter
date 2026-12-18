use crate::hud::build_app_groups;
use crate::{pages, series, ActivityTabMode, HistScale, OmniStudio};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use gpui_kit::prelude::*;
use gpui_kit::Context;
use omnimeter_core::config::{self};
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::shm::{BusReader, StudioPage};
use omnimeter_sensors::processes::{self, ProcessEntry, ProcessMonitor};
use omnimeter_storage::{self as tsdb, AppHistoryRow};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

impl OmniStudio {
    pub(crate) fn refresh_history_icons(&self, cx: &mut Context<Self>) {
        cx.spawn(async |view, cx| {
            let paths = cx
                .background_spawn(async {
                    ProcessMonitor::default()
                        .sample(&[])
                        .into_iter()
                        .map(|process| process.path)
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                let changed = this.icon_cache.borrow_mut().set_running_paths(paths);
                if changed {
                    cx.notify();
                }
                if std::mem::take(&mut this.proc_refresh_pending) {
                    this.refresh_activity_snapshot(cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn refresh_activity_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(mut monitor) = self.proc_mon.take() else {
            self.proc_refresh_pending = true;
            return;
        };
        let capture_live = self.snap.is_fresh()
            && self.snap.apps_state == omnimeter_ipc::shm::AppsServiceState::Counting
            && self.snap.apps_exclude_lan == self.cfg.exclude_lan_from_live_speeds;
        let apps = if capture_live {
            self.snap.apps.clone()
        } else {
            Vec::new()
        };
        let measured_pids = apps.iter().map(|a| a.pid).collect();
        let include_services = self.activity_mode == ActivityTabMode::Services
            || self.palette_open
            || self.svc_snapshot.is_empty();
        let refresh_today = self.today_app_bytes.is_empty()
            || self
                .today_apps_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        let exclude_lan_hist = self.cfg.exclude_lan_from_app_history;
        let rollover_hr = self.cfg.wellbeing.day_rollover_hour;
        cx.spawn(async move |this, cx| {
            let (monitor, procs, services, groups, today_maps, warm_paths) = cx
                .background_spawn(async move {
                    let mut procs = monitor.sample(&apps);
                    procs.sort_by(|a, b| {
                        let active = |p: &ProcessEntry| p.down_bps + p.up_bps > 128.0;
                        active(b)
                            .cmp(&active(a))
                            .then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
                    });
                    let groups = build_app_groups(&procs);
                    let services = include_services.then(processes::list_services);
                    let warm_paths: Vec<String> = procs
                        .iter()
                        .map(|p| p.path.clone())
                        .chain(apps.iter().map(|a| a.key.clone()))
                        .collect();
                    let today_maps = refresh_today.then(|| {
                        (
                            load_today_app_map(exclude_lan_hist),
                            load_today_app_focus_map(rollover_hr),
                        )
                    });
                    (monitor, procs, services, groups, today_maps, warm_paths)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (monitor, procs, services, groups, today_maps, warm_paths) =
                    (monitor, procs, services, groups, today_maps, warm_paths);
                this.proc_mon = Some(monitor);
                if let Some(rows) = services {
                    this.svc_snapshot = rows;
                }
                if let Some((map, focus_map)) = today_maps {
                    this.today_app_bytes = map;
                    this.today_app_focus = focus_map;
                    this.today_apps_checked = Some(Instant::now());
                    this.hist_view_epoch = this.hist_view_epoch.wrapping_add(1);
                }
                this.app_groups = groups.clone();
                let mut live_pids = HashSet::with_capacity(procs.len());
                for p in &procs {
                    live_pids.insert(p.pid);
                    let entry = this.proc_sparklines.entry(p.pid).or_insert_with(|| {
                        (VecDeque::with_capacity(24), VecDeque::with_capacity(24))
                    });
                    if entry.0.len() >= 24 {
                        entry.0.pop_front();
                    }
                    entry.0.push_back(p.cpu_pct.max(0.0));
                    if entry.1.len() >= 24 {
                        entry.1.pop_front();
                    }
                    entry
                        .1
                        .push_back(f64::from((p.down_bps + p.up_bps).max(0.0)));
                }
                this.proc_sparklines
                    .retain(|pid, _| live_pids.contains(pid));
                this.proc_snapshot = procs.clone();
                if let Some(svc) = &this.selected_service {
                    if !this.svc_snapshot.iter().any(|s| s.name == *svc) {
                        this.selected_service = None;
                    }
                }
                if let Some(grp) = &this.selected_app_group {
                    if !this
                        .app_groups
                        .iter()
                        .any(|g| g.name.eq_ignore_ascii_case(grp))
                    {
                        this.selected_app_group = None;
                    }
                }
                if let Some(pid) = this.selected_pid {
                    let matched = this.proc_snapshot.iter().find(|p| {
                        p.pid == pid
                            && this
                                .selected_proc_snapshot
                                .as_ref()
                                .is_none_or(|prev| prev.name.eq_ignore_ascii_case(&p.name))
                    });
                    if let Some(live_p) = matched {
                        this.selected_proc_snapshot = Some(live_p.clone());
                        this.selected_proc_exited = false;
                    } else if let Some(grp) = this.selected_app_group.as_deref() {
                        if let Some(next_sib) = this
                            .proc_snapshot
                            .iter()
                            .filter(|p| p.name.eq_ignore_ascii_case(grp))
                            .max_by_key(|p| p.ram_bytes)
                        {
                            this.selected_pid = Some(next_sib.pid);
                            this.selected_proc_snapshot = Some(next_sib.clone());
                            this.selected_proc_exited = false;
                        } else {
                            this.selected_proc_exited = true;
                            this.pending_kill = None;
                        }
                    } else {
                        // Preserve exited PID/name context instead of retargeting or dropping silently (P31).
                        this.selected_proc_exited = true;
                        this.pending_kill = None;
                    }
                }
                let services = this.svc_snapshot.clone();
                let today_bytes = this.today_app_bytes.clone();
                let today_focus = this.today_app_focus.clone();
                this.activity_table.update(cx, |t, cx| {
                    let table = t.delegate_mut();
                    table.measured_pids = measured_pids;
                    table.capture_live = capture_live;
                    let fmt_changed = table.unit != this.cfg.unit
                        || table.decimals != this.cfg.decimals
                        || table.decimal_gb != this.cfg.limits.decimal_gb;
                    table.unit = this.cfg.unit;
                    table.decimals = this.cfg.decimals;
                    table.decimal_gb = this.cfg.limits.decimal_gb;
                    table.today_app_bytes = today_bytes;
                    table.today_app_focus = today_focus;
                    if fmt_changed {
                        table.auto_widths.clear();
                    }
                    if table.set_data(procs, groups, services) {
                        t.refresh(cx);
                    } else {
                        cx.notify();
                    }
                    let want_row = t.delegate().selection_row(
                        this.selected_pid,
                        this.selected_app_group.as_deref(),
                        this.selected_service.as_deref(),
                    );
                    match want_row {
                        Some(ix) if t.selected_row() != Some(ix) => t.set_selected_row(ix, cx),
                        None if t.selected_row().is_some() => t.clear_selection(cx),
                        _ => {}
                    }
                });
                cx.notify();
                this.warm_unseen_app_names_async(warm_paths, cx);
                if std::mem::take(&mut this.proc_refresh_pending) {
                    this.refresh_activity_snapshot(cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn reload_startup_items(&mut self, cx: &mut Context<Self>) {
        if self.startup_busy {
            return;
        }
        self.startup_busy = true;
        cx.spawn(async move |this, cx| {
            let items = cx
                .background_spawn(async { processes::list_startup_items() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.startup_busy = false;
                this.startup_items = items;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn toggle_startup_item(
        &mut self,
        entry: processes::StartupEntry,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.startup_busy {
            return;
        }
        self.startup_busy = true;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let toggle_res = processes::set_startup_enabled(&entry, enabled);
                    let items = processes::list_startup_items();
                    (toggle_res, items, entry.name)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.startup_busy = false;
                this.startup_items = res.1;
                match res.0 {
                    Ok(()) => {
                        this.status_is_err = false;
                        this.status_toast = Some(format!(
                            "{} startup item {}",
                            if enabled { "Enabled" } else { "Disabled" },
                            res.2
                        ));
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn reload_history_async(&mut self, cx: &mut Context<Self>) {
        if self.history_busy {
            self.history_reload_pending = true;
            return;
        }
        self.history_busy = true;
        self.history_reload_pending = false;
        let scale = self.hist_scale;
        let anchor = self.hist_anchor;
        let pinned_hour = (scale == HistScale::Day)
            .then_some(self.hist_pinned_hour)
            .flatten();
        let selected_app_key = self.hist_selected_app.as_ref().map(|(k, _)| k.clone());
        let exclude_lan = self.cfg.exclude_lan_from_app_history;
        let rollover_hr = self.cfg.wellbeing.day_rollover_hour;
        let selected_app_key_for_reply = selected_app_key.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let today = Local::now().date_naive();
                    let today_key_s = tsdb::day_key(today);
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let _ = db.execute_batch("BEGIN");
                    let today_db =
                        tsdb::try_day_totals(&db, &today_key_s).map_err(|e| e.to_string())?;
                    let day_total = if scale == HistScale::Day {
                        if tsdb::day_key(anchor) == today_key_s {
                            Some(today_db)
                        } else {
                            Some(
                                tsdb::try_day_totals(&db, &tsdb::day_key(anchor))
                                    .map_err(|e| e.to_string())?,
                            )
                        }
                    } else {
                        None
                    };
                    let rows = match scale {
                        HistScale::Day => tsdb::hours_of_day(&db, anchor),
                        HistScale::Month => {
                            tsdb::try_days_of_month(&db, anchor.year(), anchor.month())
                                .map_err(|e| e.to_string())?
                        }
                        HistScale::Year => tsdb::months_of_year(&db, anchor.year()),
                        HistScale::All => tsdb::years_summary(&db),
                    };
                    let (from, to) = match scale {
                        HistScale::Day => {
                            let k = tsdb::day_key(anchor);
                            (k.clone(), k)
                        }
                        HistScale::Month => tsdb::month_bounds(anchor.year(), anchor.month()),
                        HistScale::Year => (
                            format!("{:04}-01-01", anchor.year()),
                            format!("{:04}-12-31", anchor.year()),
                        ),
                        HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
                    };
                    let mut apps =
                        tsdb::try_apps_between(&db, &from, &to).map_err(|e| e.to_string())?;
                    if exclude_lan {
                        for app in &mut apps {
                            app.rx = app.wan_rx;
                            app.tx = app.wan_tx;
                        }
                        apps.retain(|app| {
                            app.total() > 0 || app.disk_read > 0 || app.disk_write > 0
                        });
                        apps.sort_by_key(|app| std::cmp::Reverse(app.total()));
                    }
                    let captured: u64 = apps.iter().map(|app| app.total()).sum();
                    let hour_apps = pinned_hour
                        .map(|hr| query_hour_apps_from_conn(&db, anchor, hr, exclude_lan));
                    let app_series = selected_app_key
                        .as_deref()
                        .map(|key| tsdb::app_history_series(&db, key, 30));
                    let focus_map = today_app_focus_map_from_conn(&db, rollover_hr);
                    let yesterday_key = tsdb::day_key(today - chrono::Duration::days(1));
                    let yest_db = tsdb::try_day_totals(&db, &yesterday_key).unwrap_or((0, 0));
                    let wk_start = omnimeter_core::limits::week_start(today);
                    let last_wk_start = wk_start - chrono::Duration::days(7);
                    let last_wk_db = tsdb::try_sum_days(
                        &db,
                        &tsdb::day_key(last_wk_start),
                        &tsdb::day_key(wk_start),
                    )
                    .unwrap_or((0, 0));
                    let mut srum_rows = tsdb::srum_app_days(&db, &from, &to);
                    srum_rows.truncate(32);
                    let srum_totals_full = tsdb::srum_totals_for_range(&db, &from, &to);
                    let srum_totals = (srum_totals_full.0, srum_totals_full.1);
                    let battery_history =
                        tsdb::try_battery_history_days(&db, 60).unwrap_or_default();
                    let battery_sleep_sessions = tsdb::battery_sleep_sessions(&db, 16);
                    let net_from = tsdb::day_key(today - chrono::Duration::days(29));
                    let net_breakdown =
                        tsdb::network_breakdown_for_range(&db, &net_from, &today_key_s, 16);
                    let recent_outages = tsdb::recent_outages(&db, 16);
                    let _ = db.execute_batch("COMMIT");
                    Ok::<_, String>((
                        day_total,
                        rows,
                        apps,
                        captured,
                        (today_key_s, today_db.0, today_db.1),
                        hour_apps,
                        app_series,
                        focus_map,
                        (yest_db.0 + yest_db.1, 0u64, last_wk_db.0, last_wk_db.1),
                        srum_rows,
                        srum_totals,
                        battery_history,
                        battery_sleep_sessions,
                        net_breakdown,
                        recent_outages,
                    ))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.history_busy = false;
                if this.hist_scale != scale
                    || this.hist_anchor != anchor
                    || std::mem::take(&mut this.history_reload_pending)
                {
                    this.reload_history_async(cx);
                    return;
                }
                let res = match res {
                    Ok(ok) => ok,
                    Err(err) => {
                        this.history_db_error = Some(err.clone());
                        if this.history_loaded_period.is_none() {
                            this.status_is_err = true;
                            this.status_toast = Some(format!("History database error: {err}"));
                        }
                        cx.notify();
                        return;
                    }
                };
                this.history_db_error = None;
                this.history_loaded_period = Some((scale, anchor));
                this.history_day_total = res.0;
                this.hist_rows = res.1;
                this.hist_apps = res.2;
                this.captured_period_bytes = res.3;
                this.hist_db_today = res.4;
                if let Some(hour_apps) = res.5.filter(|_| this.hist_pinned_hour == pinned_hour) {
                    this.hist_hour_apps = hour_apps;
                    this.hist_hour_loading = false;
                }
                if let Some(app_series) = res.6 {
                    if this.hist_selected_app.as_ref().map(|(key, _)| key)
                        == selected_app_key_for_reply.as_ref()
                    {
                        this.hist_app_series = app_series;
                    }
                }
                this.today_app_focus = res.7;
                this.hist_prev_comparison = Some(res.8);
                this.srum_rows = res.9;
                this.srum_totals = res.10;
                this.battery_history = res.11;
                this.battery_sleep_sessions = res.12;
                this.net_breakdown = res.13;
                this.recent_outages = res.14;
                this.hist_view_epoch = this.hist_view_epoch.wrapping_add(1);
                this.hist_refreshed_at = Instant::now();
                cx.notify();
                let mut warm_paths: Vec<String> =
                    this.hist_apps.iter().map(|a| a.key.clone()).collect();
                warm_paths.extend(this.hist_hour_apps.iter().map(|a| a.key.clone()));
                if let Some((ref k, _)) = this.hist_selected_app {
                    warm_paths.push(k.clone());
                }
                this.warm_unseen_app_names_async(warm_paths, cx);
            });
        })
        .detach();
    }

    pub(crate) fn on_screentime_bar_click(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(key) = self
            .st_bar_keys
            .borrow()
            .get(ix)
            .cloned()
            .or_else(|| self.st_rows.get(ix).map(|r| r.key.clone()))
        else {
            return;
        };
        match self.st_scale {
            HistScale::Day => {
                let tail = key.split_whitespace().last().unwrap_or(&key);
                if let Ok(hr) = tail.parse::<u32>() {
                    if self.st_pinned_hour == Some(hr) {
                        self.st_pinned_hour = None;
                        self.st_hour_loading = false;
                        self.st_hour_apps.clear();
                        self.st_hour_contexts.clear();
                    } else {
                        self.st_pinned_hour = Some(hr);
                        self.st_hour_apps.clear();
                        self.st_hour_contexts.clear();
                        self.load_st_hour_apps_async(self.st_anchor, hr, cx);
                    }
                    self.st_apps_scroll.reset();
                    cx.notify();
                }
            }
            HistScale::Month => {
                if let Ok(d) = NaiveDate::parse_from_str(&key, "%Y-%m-%d") {
                    self.st_anchor = d;
                    self.st_scale = HistScale::Day;
                    self.st_pinned_hour = None;
                    self.st_hour_loading = false;
                    self.st_hour_apps.clear();
                    self.st_hour_contexts.clear();
                    self.st_apps_scroll.reset();
                    self.reload_screentime_async(cx);
                    cx.notify();
                }
            }
            HistScale::Year => {
                if let Ok(d) = NaiveDate::parse_from_str(&format!("{key}-01"), "%Y-%m-%d") {
                    self.st_anchor = d;
                    self.st_scale = HistScale::Month;
                    self.st_pinned_hour = None;
                    self.st_hour_loading = false;
                    self.st_hour_apps.clear();
                    self.st_hour_contexts.clear();
                    self.st_apps_scroll.reset();
                    self.reload_screentime_async(cx);
                    cx.notify();
                }
            }
            HistScale::All => {
                if let Ok(yr) = key.trim().parse::<i32>() {
                    if let Some(d) = NaiveDate::from_ymd_opt(yr, 1, 1) {
                        self.st_anchor = d;
                        self.st_scale = HistScale::Year;
                        self.st_pinned_hour = None;
                        self.st_hour_loading = false;
                        self.st_hour_apps.clear();
                        self.st_hour_contexts.clear();
                        self.st_apps_scroll.reset();
                        self.reload_screentime_async(cx);
                        cx.notify();
                    }
                }
            }
        }
    }

    pub(crate) fn load_st_hour_apps_async(
        &mut self,
        day: NaiveDate,
        hour: u32,
        cx: &mut Context<Self>,
    ) {
        let rollover_hr = self.cfg.wellbeing.day_rollover_hour;
        let Some((first_ts, last_ts)) = logical_hour_bounds(day, hour, rollover_hr) else {
            self.st_hour_loading = false;
            return;
        };
        self.st_hour_loading = true;
        cx.spawn(async move |this, cx| {
            let (apps, ctxs) = cx
                .background_spawn(async move {
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| {
                            let apps = tsdb::focus_apps_for_hour(&db, first_ts, last_ts);
                            let ctxs = tsdb::focus_contexts_for_hour(&db, first_ts, last_ts);
                            (apps, ctxs)
                        })
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.st_scale == HistScale::Day
                    && this.st_anchor == day
                    && this.st_pinned_hour == Some(hour)
                {
                    let warm_paths: Vec<String> = apps
                        .iter()
                        .map(|a| a.key.clone())
                        .chain(ctxs.iter().map(|c| c.app_key.clone()))
                        .collect();
                    this.st_hour_apps = apps;
                    this.st_hour_contexts = ctxs;
                    this.st_hour_loading = false;
                    cx.notify();
                    this.warm_unseen_app_names_async(warm_paths, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn load_st_app_series_async(
        &mut self,
        app_key: String,
        app_name: String,
        cx: &mut Context<Self>,
    ) {
        self.screen_trend_loading = true;
        self.st_selected_app = Some((app_key.clone(), app_name));
        self.st_app_series.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let requested_key = app_key.clone();
            let series = cx
                .background_spawn(async move {
                    omnimeter_core::sys::warm_pe_friendly_app_names([&app_key]);
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| tsdb::focus_app_history_series(&db, &app_key, 30))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .st_selected_app
                    .as_ref()
                    .is_some_and(|(key, _)| key == &requested_key)
                {
                    this.screen_trend_loading = false;
                    this.st_app_series = series;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn jump_to_screentime_app(
        &mut self,
        app_key: String,
        app_name: String,
        cx: &mut Context<Self>,
    ) {
        self.st_scale = HistScale::Day;
        self.st_anchor = self.cfg.wellbeing.logical_day_of(Local::now());
        self.st_pinned_hour = None;
        self.st_hour_apps.clear();
        self.st_hour_contexts.clear();
        self.st_apps_tab = 0;
        self.navigate_to_page(StudioPage::ScreenTime, cx);
        self.load_st_app_series_async(app_key, app_name, cx);
    }

    pub(crate) fn send_wellbeing_control(
        &mut self,
        cmd: ControlCommand,
        toast: String,
        cx: &mut Context<Self>,
    ) {
        let prev_focus = (
            self.snap.screen.focus_active,
            self.snap.screen.focus_total_secs,
            self.snap.screen.focus_remaining_secs,
        );
        let prev_paused = (self.cfg.wellbeing.paused, self.snap.screen.tracking_paused);
        match &cmd {
            ControlCommand::StartFocus { minutes } => {
                self.snap.screen.focus_active = true;
                self.snap.screen.focus_total_secs = minutes.saturating_mul(60);
                self.snap.screen.focus_remaining_secs = self.snap.screen.focus_total_secs;
            }
            ControlCommand::StopFocus => {
                self.snap.screen.focus_active = false;
                self.snap.screen.focus_remaining_secs = 0;
            }
            ControlCommand::ToggleScreenTracking => {
                self.cfg.wellbeing.paused = !self.cfg.wellbeing.paused;
                self.snap.screen.tracking_paused = self.cfg.wellbeing.paused;
            }
            _ => {}
        }
        cx.notify();
        let cmd_kind = match &cmd {
            ControlCommand::StartFocus { .. } | ControlCommand::StopFocus => 1u8,
            ControlCommand::ToggleScreenTracking => 2u8,
            _ => 0u8,
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { control::send_command(&cmd) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let rollback = |this: &mut Self| match cmd_kind {
                    1 => {
                        this.snap.screen.focus_active = prev_focus.0;
                        this.snap.screen.focus_total_secs = prev_focus.1;
                        this.snap.screen.focus_remaining_secs = prev_focus.2;
                    }
                    2 => {
                        this.cfg.wellbeing.paused = prev_paused.0;
                        this.snap.screen.tracking_paused = prev_paused.1;
                    }
                    _ => {}
                };
                match res {
                    Ok(reply) if reply.ok => {
                        if cmd_kind == 2 {
                            this.saved_cfg.wellbeing.paused = this.cfg.wellbeing.paused;
                        }
                        this.status_is_err = false;
                        this.status_toast = Some(toast);
                    }
                    Ok(reply) => {
                        rollback(this);
                        this.status_is_err = true;
                        this.status_toast = Some(reply.message);
                    }
                    Err(e) => {
                        rollback(this);
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Agent command failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_screentime_async(
        &mut self,
        out: std::path::PathBuf,
        mode: u8,
        cx: &mut Context<Self>,
    ) {
        if self.export_busy {
            return;
        }
        let (from, to) = match self.st_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.st_anchor);
                (k.clone(), k)
            }
            HistScale::Month => tsdb::month_bounds(self.st_anchor.year(), self.st_anchor.month()),
            HistScale::Year => (
                format!("{:04}-01-01", self.st_anchor.year()),
                format!("{:04}-12-31", self.st_anchor.year()),
            ),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        let scale = self.st_scale;
        let anchor = self.st_anchor;
        let rollover_hr = self.cfg.wellbeing.day_rollover_hour;
        let digest_anchor = config::WellbeingConfig::logical_date(Local::now(), rollover_hr);
        let label_prefix = match mode {
            4 => "Weekly Digest CSV",
            5 => "Weekly Digest JSON",
            3 => "Screen Time JSON",
            1 => "Screen Time Apps CSV",
            2 => "Sites & Titles CSV",
            _ => "Screen Time CSV",
        };
        self.export_busy = true;
        self.export_progress_label = Some(format!("{label_prefix}…"));
        self.export_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = std::sync::Arc::clone(&self.export_cancel);
        let prog = std::sync::Arc::new((
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ));
        let prog_bg = std::sync::Arc::clone(&prog);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let poll_this = this.clone();
            let poll_prog = std::sync::Arc::clone(&prog);
            let poll_cancel = std::sync::Arc::clone(&cancel);
            cx.spawn(async move |cx| {
                loop {
                    smol::Timer::after(Duration::from_millis(80)).await;
                    let done = poll_prog.0.load(std::sync::atomic::Ordering::Acquire);
                    let tot = poll_prog.1.load(std::sync::atomic::Ordering::Acquire);
                    let mut keep = true;
                    let _ = poll_this.update(cx, |this, cx| {
                        keep = this.export_busy
                            && !poll_cancel.load(std::sync::atomic::Ordering::Acquire);
                        if keep && tot > 0 {
                            let pct = ((done as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                            this.export_progress_label =
                                Some(format!("{label_prefix} · {done}/{tot} ({pct:.0}%)"));
                            cx.notify();
                        }
                    });
                    if !keep {
                        break;
                    }
                }
            })
            .detach();
            let res = cx
                .background_spawn(async move {
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let db = db.unchecked_transaction().map_err(|e| e.to_string())?;
                    let mut report_progress = |done, tot| {
                        prog_bg.0.store(done, std::sync::atomic::Ordering::Release);
                        prog_bg.1.store(tot, std::sync::atomic::Ordering::Release);
                    };
                    let check_cancelled = || {
                        if cancel.load(std::sync::atomic::Ordering::Acquire) {
                            Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "Export cancelled",
                            ))
                        } else {
                            Ok(())
                        }
                    };
                    let count = match mode {
                        1 => tsdb::export_focus_apps_csv_with_cancel(
                            &db,
                            &out,
                            &from,
                            &to,
                            &cancel,
                            &mut report_progress,
                        ),
                        2 => tsdb::export_focus_contexts_csv_with_cancel(
                            &db,
                            &out,
                            &from,
                            &to,
                            &cancel,
                            &mut report_progress,
                        ),
                        3 => (|| -> std::io::Result<usize> {
                            check_cancelled()?;
                            report_progress(0, 4);
                            let (scale_name, buckets) = match scale {
                                HistScale::Day => ("day", tsdb::focus_hours_of_logical_day(&db, anchor, rollover_hr)),
                                HistScale::Month => ("month", tsdb::focus_days_of_month(&db, anchor.year(), anchor.month())),
                                HistScale::Year => ("year", tsdb::focus_months_of_year(&db, anchor.year())),
                                HistScale::All => ("all", tsdb::focus_years_summary(&db)),
                            };
                            check_cancelled()?;
                            report_progress(1, 4);
                            let day = (scale == HistScale::Day).then(|| tsdb::focus_day_totals(&db, &from));
                            let top_apps = tsdb::focus_apps_between(&db, &from, &to);
                            check_cancelled()?;
                            report_progress(2, 4);
                            let contexts = tsdb::focus_contexts_between(&db, &from, &to);
                            let payload = serde_json::json!({
                                "scale": scale_name,
                                "anchor": anchor.to_string(),
                                "source": "saved_history",
                                "total_active_secs": day.as_ref().map_or_else(
                                    || buckets.iter().map(|r| r.active_secs).sum(), |r| r.active_secs),
                                "total_battery_secs": day.as_ref().map_or_else(
                                    || buckets.iter().map(|r| r.battery_secs).sum(), |r| r.battery_secs),
                                "longest_streak_secs": day.as_ref().map_or_else(
                                    || buckets.iter().map(|r| r.longest_streak_secs).max().unwrap_or(0), |r| r.longest_streak_secs),
                                "buckets": buckets,
                                "top_apps": top_apps,
                                "contexts": contexts,
                            });
                            let json = serde_json::to_string_pretty(&payload)
                                .map_err(std::io::Error::other)?;
                            check_cancelled()?;
                            report_progress(3, 4);
                            config::write_atomic(&out, &json)?;
                            report_progress(4, 4);
                            Ok(buckets.len())
                        })(),
                        4 => tsdb::export_weekly_digest_csv_with_cancel(
                            &db,
                            &out,
                            digest_anchor,
                            &cancel,
                            &mut report_progress,
                        ),
                        5 => tsdb::export_weekly_digest_json_with_cancel(
                            &db,
                            &out,
                            digest_anchor,
                            &cancel,
                            &mut report_progress,
                        ),
                        _ => tsdb::export_focus_range_csv_with_cancel(
                            &db,
                            &out,
                            &from,
                            &to,
                            &cancel,
                            &mut report_progress,
                        ),
                    }
                    .map_err(|e| {
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            "Cancelled".to_string()
                        } else {
                            e.to_string()
                        }
                    })?;
                    Ok::<(usize, std::path::PathBuf), String>((count, out))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok((n, p)) => {
                        this.set_toast_folder(
                            format!(
                                "Exported {n} {} rows to {}",
                                if matches!(mode, 3 | 5) { "JSON" } else { "CSV" },
                                p.display()
                            ),
                            p,
                        );
                    }
                    Err(e) if e == "Cancelled" => {
                        this.status_is_err = false;
                        this.status_toast = Some("Screen Time export cancelled.".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Screen Time export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn reload_screentime_async(&mut self, cx: &mut Context<Self>) {
        struct ScreentimeReloadBundle {
            day_total: tsdb::FocusDayTotals,
            weekly_digest: tsdb::FocusWeeklyDigest,
            rows: Vec<tsdb::FocusPeriodRow>,
            apps: Vec<tsdb::AppFocusRow>,
            contexts: Vec<tsdb::ContextFocusRow>,
            today_apps: Vec<tsdb::AppFocusRow>,
            today_contexts: Vec<tsdb::ContextFocusRow>,
            db_today: (String, u64, u64, u64, u64),
            hour_pair: Option<(Vec<tsdb::AppFocusRow>, Vec<tsdb::ContextFocusRow>)>,
            app_series: Option<Vec<tsdb::AppFocusTrendDay>>,
        }
        if self.st_busy {
            self.st_reload_pending = true;
            return;
        }
        self.st_busy = true;
        self.st_reload_pending = false;
        let scale = self.st_scale;
        let anchor = self.st_anchor;
        let rollover_hr = self.cfg.wellbeing.day_rollover_hour;
        let pinned_hour = (scale == HistScale::Day)
            .then_some(self.st_pinned_hour)
            .flatten();
        let selected_app_key = self.st_selected_app.as_ref().map(|(k, _)| k.clone());
        let selected_app_key_for_reply = selected_app_key.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let logical_today =
                        config::WellbeingConfig::logical_date(Local::now(), rollover_hr);
                    let today_key_s = tsdb::day_key(logical_today);
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let today_db = tsdb::focus_day_totals(&db, &today_key_s);
                    let weekly_digest = tsdb::focus_weekly_digest(&db, logical_today);
                    let day_total = if scale == HistScale::Day {
                        if tsdb::day_key(anchor) == today_key_s {
                            today_db.clone()
                        } else {
                            tsdb::focus_day_totals(&db, &tsdb::day_key(anchor))
                        }
                    } else {
                        tsdb::FocusDayTotals::default()
                    };
                    let rows = match scale {
                        HistScale::Day => {
                            tsdb::focus_hours_of_logical_day(&db, anchor, rollover_hr)
                        }
                        HistScale::Month => {
                            tsdb::focus_days_of_month(&db, anchor.year(), anchor.month())
                        }
                        HistScale::Year => tsdb::focus_months_of_year(&db, anchor.year()),
                        HistScale::All => tsdb::focus_years_summary(&db),
                    };
                    let (from, to) = match scale {
                        HistScale::Day => {
                            let k = tsdb::day_key(anchor);
                            (k.clone(), k)
                        }
                        HistScale::Month => tsdb::month_bounds(anchor.year(), anchor.month()),
                        HistScale::Year => (
                            format!("{:04}-01-01", anchor.year()),
                            format!("{:04}-12-31", anchor.year()),
                        ),
                        HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
                    };
                    let apps = tsdb::focus_apps_between(&db, &from, &to);
                    let contexts = tsdb::focus_contexts_between(&db, &from, &to);
                    let today_apps = if scale == HistScale::Day && from == today_key_s {
                        apps.clone()
                    } else {
                        tsdb::focus_apps_between(&db, &today_key_s, &today_key_s)
                    };
                    let today_contexts = if scale == HistScale::Day && from == today_key_s {
                        contexts.clone()
                    } else {
                        tsdb::focus_contexts_between(&db, &today_key_s, &today_key_s)
                    };
                    let hour_pair = pinned_hour.and_then(|hr| {
                        let (first_ts, last_ts) = logical_hour_bounds(anchor, hr, rollover_hr)?;
                        Some((
                            tsdb::focus_apps_for_hour(&db, first_ts, last_ts),
                            tsdb::focus_contexts_for_hour(&db, first_ts, last_ts),
                        ))
                    });
                    let app_series = selected_app_key
                        .as_deref()
                        .map(|key| tsdb::focus_app_history_series(&db, key, 30));
                    Ok::<_, String>(ScreentimeReloadBundle {
                        day_total,
                        weekly_digest,
                        rows,
                        apps,
                        contexts,
                        today_apps,
                        today_contexts,
                        db_today: (
                            today_key_s,
                            today_db.active_secs,
                            today_db.battery_secs,
                            today_db.visible_secs,
                            today_db.bg_work_secs,
                        ),
                        hour_pair,
                        app_series,
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.st_busy = false;
                if this.st_scale != scale
                    || this.st_anchor != anchor
                    || std::mem::take(&mut this.st_reload_pending)
                {
                    this.reload_screentime_async(cx);
                    return;
                }
                let res = match res {
                    Ok(ok) => ok,
                    Err(err) => {
                        this.st_db_error = Some(err.clone());
                        if this.screen_loaded_period.is_none() {
                            this.status_is_err = true;
                            this.status_toast = Some(format!("Screen Time database error: {err}"));
                        }
                        cx.notify();
                        return;
                    }
                };
                this.st_db_error = None;
                this.screen_loaded_period = Some((scale, anchor));
                this.st_day_total = res.day_total;
                this.st_weekly_digest = res.weekly_digest;
                this.st_weekly_digest_loaded = true;
                this.st_rows = res.rows;
                this.st_apps = res.apps;
                this.st_contexts = res.contexts;
                this.st_today_apps = res.today_apps;
                this.st_today_contexts = res.today_contexts;
                this.st_db_today = res.db_today;
                if let Some((hour_apps, hour_ctxs)) =
                    res.hour_pair.filter(|_| this.st_pinned_hour == pinned_hour)
                {
                    this.st_hour_apps = hour_apps;
                    this.st_hour_contexts = hour_ctxs;
                    this.st_hour_loading = false;
                }
                if let Some(series) = res.app_series {
                    if this.st_selected_app.as_ref().map(|(key, _)| key)
                        == selected_app_key_for_reply.as_ref()
                    {
                        this.st_app_series = series;
                    }
                }
                this.st_refreshed_at = Instant::now();
                cx.notify();
                let mut warm_paths: Vec<String> = this
                    .st_apps
                    .iter()
                    .map(|a| a.key.clone())
                    .chain(this.st_contexts.iter().map(|c| c.app_key.clone()))
                    .chain(this.st_today_apps.iter().map(|a| a.key.clone()))
                    .chain(this.st_today_contexts.iter().map(|c| c.app_key.clone()))
                    .chain(this.st_hour_apps.iter().map(|a| a.key.clone()))
                    .chain(this.st_hour_contexts.iter().map(|c| c.app_key.clone()))
                    .collect();
                if let Some((ref k, _)) = this.st_selected_app {
                    warm_paths.push(k.clone());
                }
                this.warm_unseen_app_names_async(warm_paths, cx);
            });
        })
        .detach();
    }

    pub(crate) fn set_live_window(&mut self, sec: usize, cx: &mut Context<Self>) {
        let expanding_full = self.live_window_secs <= 300 && sec > 300;
        self.live_window_secs = sec;
        self.live_scrub_range = None;
        self.live_drag_anchor = None;
        self.live_crosshair_ix = None;
        if expanding_full {
            self.cursor = None;
        }
        if sec > 60 {
            self.maybe_reload_recent_minutes_async(false, cx);
        }
        self.poll_bus(cx);
        self.rebuild_live_points();
        cx.notify();
    }

    pub(crate) fn maybe_reload_recent_minutes_async(
        &mut self,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if self.db_minute_busy || (!force && self.db_minute_last.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        self.db_minute_busy = true;
        self.db_minute_last = Instant::now();
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_spawn(async {
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| tsdb::recent_minutes(&db, 65))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.db_minute_busy = false;
                if !rows.is_empty() {
                    this.db_minute_cache = rows;
                    if this.page == StudioPage::Overview && this.live_window_secs > 60 {
                        this.rebuild_live_points();
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn step_history(&mut self, delta: i32, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        let d = self.hist_anchor;
        let next = match self.hist_scale {
            HistScale::Day => d + chrono::Duration::days(delta as i64),
            HistScale::Month => {
                let total_m = d.year() * 12 + (d.month() as i32 - 1) + delta;
                let ny = total_m.div_euclid(12);
                let nm = (total_m.rem_euclid(12) + 1) as u32;
                let max_day = match nm {
                    2 => {
                        if NaiveDate::from_ymd_opt(ny, 2, 29).is_some() {
                            29
                        } else {
                            28
                        }
                    }
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                NaiveDate::from_ymd_opt(ny, nm, d.day().min(max_day)).unwrap_or(d)
            }
            HistScale::Year => NaiveDate::from_ymd_opt(d.year() + delta, d.month(), 1).unwrap_or(d),
            HistScale::All => d,
        };
        if delta > 0 {
            let allowed = match self.hist_scale {
                HistScale::Day => next <= today,
                HistScale::Month => (next.year(), next.month()) <= (today.year(), today.month()),
                HistScale::Year => next.year() <= today.year(),
                HistScale::All => false,
            };
            if !allowed {
                return;
            }
        }
        self.hist_anchor = next;
        self.reload_history_async(cx);
    }

    pub(crate) fn rebuild_live_points(&mut self) {
        self.points = series::live_series(
            &self.snap.samples,
            &self.db_minute_cache,
            self.live_window_secs,
            self.cfg.exclude_lan_from_live_speeds,
            self.cfg.use_24h_clock(),
        );
    }

    fn history_period_includes_today(&self, today: NaiveDate) -> bool {
        period_includes_today(self.hist_scale, self.hist_anchor, today)
    }

    fn screentime_period_includes_today(&self, logical_today: NaiveDate) -> bool {
        period_includes_today(self.st_scale, self.st_anchor, logical_today)
    }

    pub(crate) fn poll_bus(&mut self, cx: &mut Context<Self>) {
        let now_local = Local::now();
        let now_min = now_local.timestamp() / 60;
        let now_day = now_local.date_naive();
        let now_logical_day = self.cfg.wellbeing.logical_day_of(now_local);
        let hist_day_rolled = now_day != self.hist_last_date;
        let st_day_rolled = now_logical_day != self.st_last_logical_date;
        if now_min != self.hist_last_minute_key || hist_day_rolled || st_day_rolled {
            if hist_day_rolled && self.hist_anchor == self.hist_last_date {
                self.hist_anchor = now_day;
            }
            if st_day_rolled {
                if self.st_anchor == self.st_last_logical_date {
                    self.st_anchor = now_logical_day;
                }
                self.st_weekly_digest_loaded = false;
            }
            self.hist_last_minute_key = now_min;
            self.hist_last_date = now_day;
            self.st_last_logical_date = now_logical_day;
            self.hist_pending_refresh_at = Some(Instant::now() + Duration::from_secs(1));
        }
        let hist_needs_refresh = self.history_period_includes_today(now_day)
            || self.history_loaded_period != Some((self.hist_scale, self.hist_anchor));
        let st_needs_refresh = self.screentime_period_includes_today(now_logical_day)
            || self.screen_loaded_period != Some((self.st_scale, self.st_anchor));
        if self
            .hist_pending_refresh_at
            .is_some_and(|at| Instant::now() >= at)
        {
            self.hist_pending_refresh_at = None;
            if self.page == StudioPage::History && hist_needs_refresh {
                self.reload_history_async(cx);
                self.refresh_quota_usage(cx);
                cx.notify();
            } else if self.page == StudioPage::ScreenTime && st_needs_refresh {
                self.reload_screentime_async(cx);
                cx.notify();
            }
        }
        if self.page == StudioPage::History
            && hist_needs_refresh
            && !self.history_busy
            && self.hist_refreshed_at.elapsed() >= Duration::from_secs(2)
        {
            self.reload_history_async(cx);
        }
        if self.page == StudioPage::ScreenTime
            && st_needs_refresh
            && !self.st_busy
            && self.st_refreshed_at.elapsed() >= Duration::from_secs(2)
        {
            self.reload_screentime_async(cx);
        }
        if (self.page == StudioPage::Overview && self.live_window_secs > 60)
            || self.page == StudioPage::Diagnostics
        {
            self.maybe_reload_recent_minutes_async(false, cx);
        }
        if self.icon_cache.borrow_mut().drain_loaded() {
            cx.notify();
        }
        if ((self.page == StudioPage::Settings
            && self.settings_section == pages::SettingsSection::Quotas)
            || (self.cfg.limits.any()
                && matches!(
                    self.page,
                    StudioPage::Overview | StudioPage::History | StudioPage::Designer
                )))
            && self
                .quota_checked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(3))
        {
            self.refresh_quota_usage(cx);
            cx.notify();
        }
        if self.page == StudioPage::Settings
            && self.settings_section == pages::SettingsSection::Maintenance
            && self
                .self_cost_checked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            self.refresh_self_cost(cx);
        }
        if self.page == StudioPage::Settings
            && self.settings_section == pages::SettingsSection::Maintenance
            && self
                .maintenance_meta_checked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            self.refresh_maintenance_meta_async(cx);
        }
        let fresh = self.snap.is_fresh();
        if self.was_fresh != fresh {
            self.was_fresh = fresh;
            cx.notify();
        }
        if self.reader.is_none() {
            self.reader = BusReader::open();
        }
        let Some(reader) = self.reader.as_ref() else {
            return;
        };
        let had_specs = !self.snap.specs.cpu_brand.is_empty();
        let read_res = if self.live_window_secs <= 300 {
            let max_tail = (self.live_window_secs + 12).min(3600);
            reader.read_tail_if_changed(self.cursor, max_tail, &mut self.snap)
        } else {
            reader.read_if_changed(self.cursor, &mut self.snap)
        };
        if let Ok(true) = read_res {
            if !self.snap.apps.is_empty()
                && matches!(
                    self.page,
                    StudioPage::Hardware | StudioPage::History | StudioPage::ScreenTime
                )
            {
                let live_keys: Vec<String> = self.snap.apps.iter().map(|a| a.key.clone()).collect();
                self.warm_unseen_app_names_async(live_keys, cx);
            }
            if !had_specs && !self.snap.specs.cpu_brand.is_empty() && !self.is_desktop_ac_pc() {
                self.scan_battery_env_async(false, cx);
            }
            self.was_fresh = self.snap.is_fresh();
            self.cursor = Some((self.snap.generation, self.snap.head));
            if let Some(latest) = self.snap.latest() {
                if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER != 0
                    && latest.battery_watts.is_finite()
                    && latest.battery_watts.abs() > 0.15
                {
                    if let Some(&prev) = self.bat_rate_samples.back() {
                        if prev.signum() != latest.battery_watts.signum() {
                            self.bat_rate_samples.clear();
                        }
                    }
                    if self.bat_rate_samples.len() >= 16 {
                        self.bat_rate_samples.pop_front();
                    }
                    self.bat_rate_samples.push_back(latest.battery_watts);
                }
                if self.osd_bench_active && (latest.fps > 0.0 || latest.frametime_ms > 0.0) {
                    let same_ts = self
                        .osd_bench_samples
                        .last()
                        .is_some_and(|s| s.ts_ms == latest.timestamp_ms);
                    if !same_ts && self.osd_bench_samples.len() < 36_000 {
                        self.osd_bench_samples.push(crate::OsdBenchSample {
                            ts_ms: latest.timestamp_ms,
                            fps: latest.fps.max(0.0),
                            frametime_ms: latest.frametime_ms.max(0.0),
                            fps_1pct_low: latest.fps_1pct_low.max(0.0),
                            fps_01pct_low: latest.fps_01pct_low.max(0.0),
                            stutters: latest.fps_stutters,
                        });
                    }
                }
            }
            if self.page == StudioPage::Overview && !self.live_paused {
                if self.live_window_secs > 60 {
                    self.maybe_reload_recent_minutes_async(false, cx);
                }
                self.rebuild_live_points();
                self.live_points_dirty = false;
            } else {
                self.live_points_dirty = true;
            }

            cx.notify();
        }
    }
    pub(crate) fn warm_unseen_app_names_async<I>(&mut self, paths: I, cx: &mut Context<Self>)
    where
        I: IntoIterator<Item = String>,
    {
        let mut todo: Vec<String> = Vec::new();
        for p in paths {
            let trimmed = p.trim();
            if trimmed.is_empty() || !trimmed.contains(['\\', '/']) {
                continue;
            }
            let norm = omnimeter_core::sys::canonical_app_key(trimmed);
            if !self.pe_warm_seen.insert(norm) {
                continue;
            }
            if omnimeter_core::sys::try_cached_pe_friendly_app_name(trimmed).is_none() {
                todo.push(trimmed.to_string());
            }
        }
        if todo.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for chunk in todo.chunks(32) {
                let batch = chunk.to_vec();
                let discovered = cx
                    .background_spawn(async move {
                        omnimeter_core::sys::warm_pe_friendly_app_names(&batch)
                    })
                    .await;
                if discovered > 0 {
                    let ok = this
                        .update(cx, |this, cx| {
                            this.hist_view_epoch = this.hist_view_epoch.wrapping_add(1);
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            }
        })
        .detach();
    }
}

fn period_includes_today(scale: HistScale, anchor: NaiveDate, today: NaiveDate) -> bool {
    match scale {
        HistScale::Day => anchor == today,
        HistScale::Month => (anchor.year(), anchor.month()) == (today.year(), today.month()),
        HistScale::Year => anchor.year() == today.year(),
        HistScale::All => true,
    }
}

fn local_hour_bounds(day: NaiveDate, hour: u32) -> Option<(i64, i64)> {
    let local = Local.from_local_datetime(&day.and_hms_opt(hour.min(23), 0, 0)?);
    let first = local.earliest()?;
    Some((
        first.timestamp(),
        local.latest().unwrap_or(first).timestamp(),
    ))
}

fn logical_hour_bounds(logical_day: NaiveDate, hour: u32, rollover_hour: u8) -> Option<(i64, i64)> {
    let r = u32::from(rollover_hour.min(12));
    let actual_day = if hour < r {
        logical_day.succ_opt().unwrap_or(logical_day)
    } else {
        logical_day
    };
    local_hour_bounds(actual_day, hour)
}

fn query_hour_apps_from_conn(
    db: &tsdb::Connection,
    day: NaiveDate,
    hour: u32,
    exclude_lan: bool,
) -> Vec<AppHistoryRow> {
    let Some((first, last)) = local_hour_bounds(day, hour) else {
        return Vec::new();
    };
    let mut rows = tsdb::apps_for_hour(db, first, last);
    if exclude_lan {
        for app in &mut rows {
            app.rx = app.wan_rx;
            app.tx = app.wan_tx;
        }
        rows.retain(|a| a.total() > 0 || a.disk_read > 0 || a.disk_write > 0);
        rows.sort_by_key(|a| std::cmp::Reverse(a.total()));
    }
    rows
}

pub(crate) fn query_hour_apps(day: NaiveDate, hour: u32, exclude_lan: bool) -> Vec<AppHistoryRow> {
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return Vec::new();
    };
    query_hour_apps_from_conn(&db, day, hour, exclude_lan)
}

pub(crate) fn load_today_app_map(exclude_lan: bool) -> HashMap<String, (u64, u64)> {
    let mut map: HashMap<String, (u64, u64)> = HashMap::new();
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return map;
    };
    let k = tsdb::day_key(Local::now().date_naive());
    for app in tsdb::apps_between(&db, &k, &k) {
        let (rx, tx) = if exclude_lan {
            (app.wan_rx, app.wan_tx)
        } else {
            (app.rx, app.tx)
        };
        if rx + tx == 0 {
            continue;
        }
        let path = crate::app_icons::dos_device_path(&app.key).unwrap_or(app.key);
        let key = path.to_lowercase();
        map.entry(key)
            .and_modify(|e| {
                e.0 += rx;
                e.1 += tx;
            })
            .or_insert((rx, tx));
    }
    map
}

pub(crate) fn today_app_focus_map_from_conn(
    db: &tsdb::Connection,
    rollover_hr: u8,
) -> HashMap<String, u64> {
    let mut map: HashMap<String, u64> = HashMap::new();
    let k = tsdb::day_key(config::WellbeingConfig::logical_date(
        Local::now(),
        rollover_hr,
    ));
    for (raw_key, secs) in tsdb::today_app_focus_map(db, &k) {
        if secs == 0 {
            continue;
        }
        let path = crate::app_icons::dos_device_path(&raw_key).unwrap_or(raw_key);
        map.entry(path.to_lowercase())
            .and_modify(|e| *e += secs)
            .or_insert(secs);
    }
    map
}

pub(crate) fn load_today_app_focus_map(rollover_hr: u8) -> HashMap<String, u64> {
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return HashMap::new();
    };
    today_app_focus_map_from_conn(&db, rollover_hr)
}
