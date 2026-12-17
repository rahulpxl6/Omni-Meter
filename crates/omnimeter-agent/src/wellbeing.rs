use crate::tray::ToastStyle;
use crate::Agent;
use chrono::{Local, Timelike};
use omnimeter_core::config::{self, AppCategory, Config, LimitAction};
use omnimeter_core::{format, i18n, sys};
use omnimeter_ipc::shm::{
    AppActivityState, LiveApp, LiveWindowApp, ScreenTimeSnapshot, StudioPage, TelemetrySample,
    LIVE_WINDOWS_CAP, VALID_BATTERY,
};
use omnimeter_storage::{self as tsdb, WriteMsg};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub(crate) fn local_hour_start<T: chrono::TimeZone>(time: chrono::DateTime<T>) -> i64 {
    time.timestamp() - i64::from(time.minute() * 60 + time.second())
}

#[cfg(test)]
#[test]
fn hourly_app_archive_starts_at_local_midnight() {
    let time = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:12:34+05:30").unwrap();
    let midnight = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00+05:30").unwrap();
    assert_eq!(local_hour_start(time), midnight.timestamp());
}
pub(crate) struct WellbeingRuntime {
    pub(crate) day: String,
    pub(crate) today_active_secs: u64,
    pub(crate) today_visible_secs: u64,
    pub(crate) today_bg_work_secs: u64,
    pub(crate) today_battery_secs: u64,
    pub(crate) today_remote_secs: u64,
    pub(crate) today_switches: u32,
    pub(crate) longest_streak_secs: u64,
    pub(crate) active_virtual_desktop: u8,
    pub(crate) is_remote_session: bool,
    pub(crate) app_today_secs: HashMap<String, u64>,
    pub(crate) current_app_key: String,
    pub(crate) current_app_name: String,
    pub(crate) current_context: String,
    pub(crate) runtime_app_key: String,
    pub(crate) runtime_app_name: String,
    pub(crate) current_session_secs: u32,
    pub(crate) live_windows: Vec<LiveWindowApp>,
    pub(crate) truncated_windows: u32,
    pub(crate) window_state_since: HashMap<isize, (AppActivityState, Instant)>,
    pub(crate) eye_active_secs: u32,
    pub(crate) eye_idle_reset_secs: u32,
    pub(crate) focus_until: Option<Instant>,
    pub(crate) focus_total_secs: u32,
    pub(crate) focus_sessions_today: u32,
    pub(crate) daily_notified_80: bool,
    pub(crate) daily_notified_100: bool,
    pub(crate) bedtime_notified: bool,
    pub(crate) app_limit_80: HashSet<String>,
    pub(crate) app_limit_100: HashSet<String>,
    pub(crate) app_last_nudge: HashMap<String, Instant>,
    pub(crate) category_today_secs: HashMap<AppCategory, u64>,
    pub(crate) category_limit_80: HashSet<AppCategory>,
    pub(crate) category_limit_100: HashSet<AppCategory>,
    pub(crate) category_last_nudge: HashMap<AppCategory, Instant>,
    pub(crate) daily_last_nudge: Option<Instant>,
    pub(crate) last_tick_at: Instant,
    pub(crate) pending_focus: tsdb::FocusMinute,
    pub(crate) pending_apps: HashMap<String, tsdb::FocusAppDelta>,
    pub(crate) pending_contexts: HashMap<(String, String), tsdb::FocusContextDelta>,
}

impl WellbeingRuntime {
    pub(crate) fn new(now: chrono::DateTime<Local>) -> Self {
        let day = now.format("%Y-%m-%d").to_string();
        let hour = local_hour_start(now);
        Self {
            day: day.clone(),
            today_active_secs: 0,
            today_visible_secs: 0,
            today_bg_work_secs: 0,
            today_battery_secs: 0,
            today_remote_secs: 0,
            today_switches: 0,
            longest_streak_secs: 0,
            active_virtual_desktop: 0,
            is_remote_session: false,
            app_today_secs: HashMap::new(),
            current_app_key: String::new(),
            current_app_name: String::new(),
            current_context: String::new(),
            runtime_app_key: String::new(),
            runtime_app_name: String::new(),
            current_session_secs: 0,
            live_windows: Vec::new(),
            truncated_windows: 0,
            window_state_since: HashMap::new(),
            eye_active_secs: 0,
            eye_idle_reset_secs: 0,
            focus_until: None,
            focus_total_secs: 0,
            focus_sessions_today: 0,
            daily_notified_80: false,
            daily_notified_100: false,
            bedtime_notified: false,
            app_limit_80: HashSet::new(),
            app_limit_100: HashSet::new(),
            app_last_nudge: HashMap::new(),
            category_today_secs: HashMap::new(),
            category_limit_80: HashSet::new(),
            category_limit_100: HashSet::new(),
            category_last_nudge: HashMap::new(),
            daily_last_nudge: None,
            last_tick_at: Instant::now(),
            pending_focus: tsdb::FocusMinute {
                hour,
                day,
                ..Default::default()
            },
            pending_apps: HashMap::new(),
            pending_contexts: HashMap::new(),
        }
    }

    pub(crate) fn snapshot(&self, cfg: &Config, session_locked: bool) -> ScreenTimeSnapshot {
        let now = Instant::now();
        let (focus_active, focus_remaining_secs) = match self.focus_until {
            Some(until) if until > now => {
                (true, until.saturating_duration_since(now).as_secs() as u32)
            }
            _ => (false, 0),
        };
        let eye_break_in_secs = if cfg.wellbeing.eye_rest_interval_mins > 0 {
            (cfg.wellbeing.eye_rest_interval_mins * 60).saturating_sub(self.eye_active_secs)
        } else {
            0
        };
        let minimized_active_count = self
            .live_windows
            .iter()
            .filter(|w| w.state == AppActivityState::Minimized)
            .count() as u32;
        let bg_working_count = self
            .live_windows
            .iter()
            .filter(|w| {
                matches!(
                    w.state,
                    AppActivityState::BgAudio
                        | AppActivityState::BgWorking
                        | AppActivityState::VisibleSplit
                )
            })
            .count() as u32;
        let tracking_paused =
            session_locked || cfg.privacy_pause || !cfg.wellbeing.enabled || cfg.wellbeing.paused;
        let show_titles = !tracking_paused && cfg.wellbeing.track_window_context;
        let mut live_windows = if tracking_paused {
            Vec::new()
        } else {
            self.live_windows.clone()
        };
        if !show_titles {
            for window in &mut live_windows {
                window.context.clear();
            }
        }
        ScreenTimeSnapshot {
            today_secs: self.today_active_secs,
            battery_secs: self.today_battery_secs,
            longest_streak_secs: self.longest_streak_secs,
            visible_secs: self.today_visible_secs,
            bg_work_secs: self.today_bg_work_secs,
            remote_secs: self.today_remote_secs,
            switches: self.today_switches,
            current_session_secs: self.current_session_secs,
            focus_active,
            focus_remaining_secs,
            focus_total_secs: self.focus_total_secs,
            focus_sessions_today: self.focus_sessions_today,
            tracking_paused,
            eye_break_in_secs,
            minimized_active_count,
            bg_working_count,
            active_virtual_desktop: if tracking_paused {
                0
            } else {
                self.active_virtual_desktop
            },
            is_remote_session: self.is_remote_session,
            active_day: self.day.clone(),
            fg_app_key: if tracking_paused {
                String::new()
            } else {
                self.current_app_key.clone()
            },
            fg_app_name: if tracking_paused {
                String::new()
            } else {
                self.current_app_name.clone()
            },
            fg_context: if show_titles {
                self.current_context.clone()
            } else {
                String::new()
            },
            runtime_fg_app_key: if session_locked {
                String::new()
            } else {
                self.runtime_app_key.clone()
            },
            runtime_fg_app_name: if session_locked {
                String::new()
            } else {
                self.runtime_app_name.clone()
            },
            live_windows,
        }
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending_focus.active_secs > 0
            || self.pending_focus.visible_secs > 0
            || self.pending_focus.bg_work_secs > 0
            || self.pending_focus.remote_secs > 0
            || self.pending_focus.idle_secs > 0
            || self.pending_focus.switches > 0
            || !self.pending_apps.is_empty()
            || !self.pending_contexts.is_empty()
    }
}

impl Agent {
    pub(crate) fn flush_wellbeing(&mut self) {
        if !self.wellbeing.has_pending() {
            return;
        }
        let next_hour = self.wellbeing.pending_focus.hour;
        let next_day = self.wellbeing.pending_focus.day.clone();
        let mut batch = std::mem::replace(
            &mut self.wellbeing.pending_focus,
            tsdb::FocusMinute {
                hour: next_hour,
                day: next_day,
                ..Default::default()
            },
        );
        batch.apps = self
            .wellbeing
            .pending_apps
            .drain()
            .map(|(_, v)| v)
            .collect();
        batch.contexts = self
            .wellbeing
            .pending_contexts
            .drain()
            .map(|(_, v)| v)
            .collect();
        self.enqueue_write(WriteMsg::Focus(batch));
    }

    pub(crate) fn account_wellbeing_demo(
        &mut self,
        desktop: &omnimeter_sensors::wellbeing::DesktopActivitySnapshot,
    ) {
        let now_dt = Local::now();
        self.wellbeing.day = self.cfg.wellbeing.logical_day_key(now_dt);
        self.wellbeing.pending_focus.day = self.wellbeing.day.clone();
        self.wellbeing.active_virtual_desktop = desktop.active_virtual_desktop;
        self.wellbeing.is_remote_session = desktop.is_remote_session;
        let fg = &desktop.foreground;
        let now_inst = Instant::now();
        let elapsed_secs = now_inst
            .saturating_duration_since(self.wellbeing.last_tick_at)
            .as_secs();
        let dt = elapsed_secs.min(5);
        if elapsed_secs > 0 {
            self.wellbeing.last_tick_at = now_inst;
        }
        if self.cfg.wellbeing.enabled && !self.cfg.wellbeing.paused && !fg.app_key.is_empty() {
            self.wellbeing.runtime_app_key = fg.app_key.clone();
            self.wellbeing.runtime_app_name = fg.app_name.clone();
            self.wellbeing.today_active_secs = self.wellbeing.today_active_secs.saturating_add(dt);
            self.wellbeing.today_visible_secs =
                self.wellbeing.today_visible_secs.saturating_add(dt);
            if desktop.is_remote_session {
                self.wellbeing.today_remote_secs =
                    self.wellbeing.today_remote_secs.saturating_add(dt);
            }
            self.wellbeing.current_app_key = fg.app_key.clone();
            self.wellbeing.current_app_name = fg.app_name.clone();
            self.wellbeing.current_context = fg.context.clone();
            self.wellbeing.current_session_secs = self
                .wellbeing
                .current_session_secs
                .saturating_add(dt as u32);
            self.wellbeing.longest_streak_secs = self
                .wellbeing
                .longest_streak_secs
                .max(u64::from(self.wellbeing.current_session_secs));
            self.wellbeing.live_windows = desktop
                .windows
                .iter()
                .take(LIVE_WINDOWS_CAP)
                .map(|w| LiveWindowApp {
                    app_key: w.app_key.clone(),
                    app_name: w.app_name.clone(),
                    context: w.context.clone(),
                    state: if w.is_foreground {
                        AppActivityState::Foreground
                    } else if w.is_visible_split {
                        AppActivityState::VisibleSplit
                    } else if w.is_minimized {
                        AppActivityState::Minimized
                    } else {
                        AppActivityState::BgOpen
                    },
                    audio_active: w.has_active_audio,
                    virtual_desktop: w.virtual_desktop,
                    cpu_pct: if w.is_foreground { 4.2 } else { 1.4 },
                    net_bps: if w.is_foreground { 24_576.0 } else { 0.0 },
                    session_secs: self.wellbeing.current_session_secs,
                })
                .collect();
        } else {
            self.wellbeing.live_windows.clear();
        }
        self.tick_focus_timer();
    }

    pub(crate) fn update_desktop_states(
        &mut self,
        desktop: &omnimeter_sensors::wellbeing::DesktopActivitySnapshot,
        live_apps: &[LiveApp],
        is_human_active: bool,
        dt: u64,
    ) {
        if !self.cfg.wellbeing.track_background_states {
            self.wellbeing.live_windows.clear();
            if is_human_active && !desktop.foreground.app_key.is_empty() {
                let fg = &desktop.foreground;
                self.wellbeing.live_windows.push(LiveWindowApp {
                    app_key: fg.app_key.clone(),
                    app_name: fg.app_name.clone(),
                    context: fg.context.clone(),
                    state: AppActivityState::Foreground,
                    audio_active: fg.media_playing,
                    virtual_desktop: fg.virtual_desktop,
                    cpu_pct: 0.0,
                    net_bps: 0.0,
                    session_secs: self.wellbeing.current_session_secs,
                });
            }
            return;
        }

        let mut app_metrics: HashMap<String, (f32, f32, f32)> =
            HashMap::with_capacity(live_apps.len());
        for a in live_apps {
            let key = sys::canonical_app_key(&a.key);
            let entry = app_metrics.entry(key).or_insert((0.0, 0.0, 0.0));
            entry.0 += a.cpu_pct;
            entry.1 += a.down_bps + a.up_bps;
            entry.2 += a.disk_bps;
        }

        let now_inst = Instant::now();
        let mut seen_keys: HashSet<isize> = HashSet::with_capacity(desktop.windows.len());
        let mut credited_states = HashSet::new();
        let mut credited_contexts = HashSet::new();
        let mut windows_per_app = HashMap::new();
        for window in &desktop.windows {
            if (self.cfg.wellbeing.exclude_self_app && config::is_self_app_exe(&window.app_key))
                || self
                    .cfg
                    .wellbeing
                    .is_excluded_app(&window.app_key, &window.app_name)
            {
                continue;
            }
            *windows_per_app.entry(&window.app_key).or_insert(0) += 1;
        }
        let mut live = Vec::with_capacity(desktop.windows.len());
        let mut any_visible = false;
        let mut any_bg_work = false;

        for w in &desktop.windows {
            if (self.cfg.wellbeing.exclude_self_app && config::is_self_app_exe(&w.app_key))
                || self.cfg.wellbeing.is_excluded_app(&w.app_key, &w.app_name)
            {
                continue;
            }
            let sanitized_ctx = if self.cfg.wellbeing.track_window_context
                && !self.cfg.wellbeing.is_excluded_domain_or_context(&w.context)
            {
                w.context.clone()
            } else {
                String::new()
            };
            let (cpu_pct, net_bps, disk_bps) = app_metrics
                .get(&w.app_key)
                .copied()
                .unwrap_or((0.0, 0.0, 0.0));
            let state = if w.is_foreground && is_human_active {
                AppActivityState::Foreground
            } else if w.is_visible_split && is_human_active {
                AppActivityState::VisibleSplit
            } else if w.has_active_audio {
                AppActivityState::BgAudio
            } else if !w.is_foreground
                && is_human_active
                && (cpu_pct >= 8.0 || net_bps >= 65_536.0 || disk_bps >= 4_194_304.0)
            {
                AppActivityState::BgWorking
            } else if w.is_minimized {
                AppActivityState::Minimized
            } else {
                AppActivityState::BgOpen
            };

            seen_keys.insert(w.hwnd_raw);
            let since = match self.wellbeing.window_state_since.entry(w.hwnd_raw) {
                std::collections::hash_map::Entry::Occupied(mut occ) => {
                    if occ.get().0 == state {
                        occ.get().1
                    } else {
                        *occ.get_mut() = (state, now_inst);
                        now_inst
                    }
                }
                std::collections::hash_map::Entry::Vacant(vac) => {
                    vac.insert((state, now_inst));
                    now_inst
                }
            };
            let session_secs = if state == AppActivityState::Foreground
                && w.app_key == self.wellbeing.current_app_key
            {
                self.wellbeing.current_session_secs
            } else {
                now_inst.saturating_duration_since(since).as_secs() as u32
            };

            live.push(LiveWindowApp {
                app_key: w.app_key.clone(),
                app_name: w.app_name.clone(),
                context: sanitized_ctx.clone(),
                state,
                audio_active: w.has_active_audio,
                virtual_desktop: w.virtual_desktop,
                cpu_pct,
                net_bps,
                session_secs,
            });

            if state != AppActivityState::Foreground && dt > 0 {
                let credit = (state == AppActivityState::BgAudio
                    && (is_human_active || self.cfg.wellbeing.count_media_while_idle))
                    || (is_human_active
                        && matches!(
                            state,
                            AppActivityState::BgWorking
                                | AppActivityState::VisibleSplit
                                | AppActivityState::Minimized
                        ));
                if credit {
                    let entry = self
                        .wellbeing
                        .pending_apps
                        .entry(w.app_key.clone())
                        .or_insert_with(|| tsdb::FocusAppDelta {
                            key: w.app_key.clone(),
                            name: w.app_name.clone(),
                            file: w.app_file.clone(),
                            ..Default::default()
                        });
                    let bucket_kind = match state {
                        AppActivityState::VisibleSplit => 1u8,
                        AppActivityState::BgAudio | AppActivityState::BgWorking => 2u8,
                        AppActivityState::Minimized => 3u8,
                        _ => 0u8,
                    };
                    if bucket_kind != 0 && credited_states.insert((&w.app_key, bucket_kind)) {
                        match state {
                            AppActivityState::VisibleSplit => {
                                any_visible = true;
                                entry.visible_secs = entry.visible_secs.saturating_add(dt);
                            }
                            AppActivityState::BgAudio | AppActivityState::BgWorking => {
                                any_bg_work = true;
                                entry.bg_work_secs = entry.bg_work_secs.saturating_add(dt);
                            }
                            AppActivityState::Minimized => {
                                entry.minimized_secs = entry.minimized_secs.saturating_add(dt);
                            }
                            _ => {}
                        }
                    }
                    // Windows exposes audio sessions by process, not by browser window or tab.
                    let attributable_audio = state == AppActivityState::BgAudio
                        && windows_per_app.get(&w.app_key).copied().unwrap_or(0) == 1;
                    if self.cfg.wellbeing.track_window_context
                        && !sanitized_ctx.is_empty()
                        && (state == AppActivityState::VisibleSplit || attributable_audio)
                        && credited_contexts.insert((
                            w.app_key.clone(),
                            sanitized_ctx.clone(),
                            attributable_audio,
                        ))
                    {
                        let ctx_entry = self
                            .wellbeing
                            .pending_contexts
                            .entry((w.app_key.clone(), sanitized_ctx.clone()))
                            .or_insert_with(|| tsdb::FocusContextDelta {
                                app_key: w.app_key.clone(),
                                app_name: w.app_name.clone(),
                                app_file: w.app_file.clone(),
                                context: sanitized_ctx,
                                ..Default::default()
                            });
                        if attributable_audio {
                            ctx_entry.bg_audio_secs = ctx_entry.bg_audio_secs.saturating_add(dt);
                        } else {
                            ctx_entry.visible_secs = ctx_entry.visible_secs.saturating_add(dt);
                        }
                    }
                }
            }
        }

        self.wellbeing
            .window_state_since
            .retain(|k, _| seen_keys.contains(k));
        if any_visible {
            self.wellbeing.today_visible_secs =
                self.wellbeing.today_visible_secs.saturating_add(dt);
            self.wellbeing.pending_focus.visible_secs =
                self.wellbeing.pending_focus.visible_secs.saturating_add(dt);
        }
        if any_bg_work {
            self.wellbeing.today_bg_work_secs =
                self.wellbeing.today_bg_work_secs.saturating_add(dt);
            self.wellbeing.pending_focus.bg_work_secs =
                self.wellbeing.pending_focus.bg_work_secs.saturating_add(dt);
        }

        live.sort_by(|a, b| {
            let ord = |s: AppActivityState| match s {
                AppActivityState::Foreground => 0u8,
                AppActivityState::BgAudio => 1,
                AppActivityState::BgWorking => 2,
                AppActivityState::VisibleSplit => 3,
                AppActivityState::BgOpen => 4,
                AppActivityState::Minimized => 5,
            };
            ord(a.state)
                .cmp(&ord(b.state))
                .then_with(|| {
                    (b.net_bps + b.cpu_pct * 1024.0).total_cmp(&(a.net_bps + a.cpu_pct * 1024.0))
                })
                .then_with(|| a.app_name.cmp(&b.app_name))
        });
        self.wellbeing.truncated_windows = live.len().saturating_sub(LIVE_WINDOWS_CAP) as u32;
        live.truncate(LIVE_WINDOWS_CAP);
        self.wellbeing.live_windows = live;
    }

    pub(crate) fn tick_focus_timer(&mut self) {
        if let Some(until) = self.wellbeing.focus_until {
            if Instant::now() >= until {
                self.wellbeing.focus_until = None;
                let mins = (self.wellbeing.focus_total_secs / 60).max(1);
                self.wellbeing.focus_total_secs = 0;
                self.wellbeing.focus_sessions_today =
                    self.wellbeing.focus_sessions_today.saturating_add(1);
                let title = i18n::tr("Focus Session Complete");
                let line1 = format!("Your {mins}m focus timer ended.");
                let line2 = "Great work — take a short breather before the next block.";
                self.record_alert("focus_done", "info", &title, &line1, 0, String::new());
                self.tray.notify_card(
                    &title,
                    &line1,
                    line2,
                    "Screen Time · Focus Timer",
                    "Open Screen Time",
                    (ToastStyle::Wellbeing, (StudioPage::ScreenTime, None)),
                );
            }
        }
    }

    pub(crate) fn account_wellbeing(
        &mut self,
        desktop: &omnimeter_sensors::wellbeing::DesktopActivitySnapshot,
        live_apps: &[LiveApp],
        fps_by_pid: &HashMap<u32, crate::apps::FpsMetrics>,
        s: &TelemetrySample,
    ) {
        let fg = &desktop.foreground;
        let now_dt = Local::now();
        let hour = local_hour_start(now_dt);
        let wb_date = self.cfg.wellbeing.logical_day_of(now_dt);
        let day = wb_date.format("%Y-%m-%d").to_string();
        self.wellbeing.active_virtual_desktop = desktop.active_virtual_desktop;
        self.wellbeing.is_remote_session = desktop.is_remote_session;
        let now_inst = Instant::now();
        let elapsed_secs = now_inst
            .saturating_duration_since(self.wellbeing.last_tick_at)
            .as_secs();
        let dt = elapsed_secs.min(5);
        if elapsed_secs > 0 {
            self.wellbeing.last_tick_at = now_inst;
        }

        if self.wellbeing.day != day || self.wellbeing.pending_focus.hour != hour {
            self.flush_wellbeing();
            self.wellbeing.pending_focus.hour = hour;
            self.wellbeing.pending_focus.day = day.clone();
        }
        if self.wellbeing.day != day {
            self.wellbeing.day = day.clone();
            self.wellbeing.today_active_secs = 0;
            self.wellbeing.today_visible_secs = 0;
            self.wellbeing.today_bg_work_secs = 0;
            self.wellbeing.today_battery_secs = 0;
            self.wellbeing.today_remote_secs = 0;
            self.wellbeing.today_switches = 0;
            self.wellbeing.longest_streak_secs = 0;
            self.wellbeing.app_today_secs.clear();
            self.wellbeing.current_app_key.clear();
            self.wellbeing.current_app_name.clear();
            self.wellbeing.current_context.clear();
            self.wellbeing.current_session_secs = 0;
            self.wellbeing.live_windows.clear();
            self.wellbeing.window_state_since.clear();
            self.wellbeing.daily_notified_80 = false;
            self.wellbeing.daily_notified_100 = false;
            self.wellbeing.bedtime_notified = false;
            self.wellbeing.app_limit_80.clear();
            self.wellbeing.app_limit_100.clear();
            self.wellbeing.app_last_nudge.clear();
            self.wellbeing.category_today_secs.clear();
            self.wellbeing.category_limit_80.clear();
            self.wellbeing.category_limit_100.clear();
            self.wellbeing.category_last_nudge.clear();
            self.wellbeing.daily_last_nudge = None;
            self.wellbeing.focus_sessions_today = 0;
        }

        self.tick_focus_timer();

        let is_self_excluded =
            self.cfg.wellbeing.exclude_self_app && config::is_self_app_exe(&fg.app_key);
        let is_app_excluded = is_self_excluded
            || self
                .cfg
                .wellbeing
                .is_excluded_app(&fg.app_key, &fg.app_name);
        if self.session_locked || is_app_excluded || fg.app_key.is_empty() {
            self.wellbeing.runtime_app_key.clear();
            self.wellbeing.runtime_app_name.clear();
        } else {
            self.wellbeing.runtime_app_key = fg.app_key.clone();
            self.wellbeing.runtime_app_name = fg.app_name.clone();
        }

        if self.cfg.privacy_pause
            || !self.cfg.wellbeing.enabled
            || self.cfg.wellbeing.paused
            || self.session_locked
        {
            self.wellbeing.live_windows.clear();
            self.wellbeing.truncated_windows = 0;
            self.wellbeing.window_state_since.clear();
            self.wellbeing.current_app_key.clear();
            self.wellbeing.current_app_name.clear();
            self.wellbeing.current_context.clear();
            self.wellbeing.current_session_secs = 0;
            return;
        }

        // Only treat passive fullscreen viewing as active when audio is playing or DXGI Present >= 5 FPS,
        // preventing overnight fullscreen terminals/editors from accruing active screen time.
        let fg_fps = fps_by_pid.get(&fg.pid).map(|m| m.fps);
        let fg_video_active =
            is_passive_media_or_video_active(fg.media_playing, fg.is_fullscreen, fg_fps);
        let user_present = !fg.is_shell_idle
            && !fg.app_key.is_empty()
            && (fg.idle_secs < self.cfg.wellbeing.idle_threshold_secs
                || (self.cfg.wellbeing.count_media_while_idle && fg_video_active));
        let is_active = user_present && !is_app_excluded;
        let fg_ctx = if self.cfg.wellbeing.track_window_context
            && !self
                .cfg
                .wellbeing
                .is_excluded_domain_or_context(&fg.context)
        {
            fg.context.as_str()
        } else {
            ""
        };

        if !is_active {
            if is_app_excluded {
                self.wellbeing.current_app_key.clear();
                self.wellbeing.current_app_name.clear();
                self.wellbeing.current_session_secs = 0;
                self.wellbeing.current_context.clear();
            } else if !fg.is_shell_idle {
                self.wellbeing.current_context.clear();
            }
            self.update_desktop_states(desktop, live_apps, user_present, dt);
            if !is_self_excluded {
                self.wellbeing.pending_focus.idle_secs =
                    self.wellbeing.pending_focus.idle_secs.saturating_add(dt);
                self.wellbeing.eye_idle_reset_secs =
                    self.wellbeing.eye_idle_reset_secs.saturating_add(dt as u32);
                if self.wellbeing.eye_idle_reset_secs >= 90 {
                    self.wellbeing.eye_active_secs = 0;
                }
            }
            if fg.idle_secs >= self.cfg.wellbeing.idle_threshold_secs {
                self.wellbeing.current_session_secs = 0;
            }
            return;
        }

        self.wellbeing.eye_idle_reset_secs = 0;
        let on_battery = (s.valid_mask & VALID_BATTERY) != 0 && s.battery_ac_online == 0;
        let bat_dt = if on_battery { dt } else { 0 };
        let remote_dt = if desktop.is_remote_session { dt } else { 0 };
        let hr_u8 = now_dt.hour() as u8;
        let (bedtime_enabled, bed_start_hr, bed_end_hr) =
            self.cfg.wellbeing.effective_bedtime(wb_date);
        let in_bedtime = bedtime_enabled && is_hour_in_window(hr_u8, bed_start_hr, bed_end_hr);
        let late_dt = if in_bedtime { dt } else { 0 };

        let app_switched = !self.wellbeing.current_app_key.is_empty()
            && self.wellbeing.current_app_key != fg.app_key;
        let ctx_switched = !fg_ctx.is_empty()
            && (self.wellbeing.current_app_key != fg.app_key
                || self.wellbeing.current_context != fg_ctx);

        if app_switched || self.wellbeing.current_app_key.is_empty() {
            self.wellbeing.current_app_key = fg.app_key.clone();
            self.wellbeing.current_app_name = fg.app_name.clone();
            if app_switched {
                self.wellbeing.today_switches = self.wellbeing.today_switches.saturating_add(1);
                self.wellbeing.pending_focus.switches =
                    self.wellbeing.pending_focus.switches.saturating_add(1);
                self.wellbeing.current_session_secs = 0;
            }
        } else if self.wellbeing.current_app_name.is_empty() {
            self.wellbeing.current_app_name = fg.app_name.clone();
        }
        self.wellbeing.current_context = fg_ctx.to_string();

        self.wellbeing.today_active_secs = self.wellbeing.today_active_secs.saturating_add(dt);
        self.wellbeing.today_battery_secs =
            self.wellbeing.today_battery_secs.saturating_add(bat_dt);
        self.wellbeing.today_remote_secs =
            self.wellbeing.today_remote_secs.saturating_add(remote_dt);
        self.wellbeing.current_session_secs = self
            .wellbeing
            .current_session_secs
            .saturating_add(dt as u32);
        let cur_streak = u64::from(self.wellbeing.current_session_secs);
        self.wellbeing.longest_streak_secs = self.wellbeing.longest_streak_secs.max(cur_streak);

        self.wellbeing.pending_focus.active_secs =
            self.wellbeing.pending_focus.active_secs.saturating_add(dt);
        self.wellbeing.pending_focus.battery_secs = self
            .wellbeing
            .pending_focus
            .battery_secs
            .saturating_add(bat_dt);
        self.wellbeing.pending_focus.late_secs = self
            .wellbeing
            .pending_focus
            .late_secs
            .saturating_add(late_dt);
        self.wellbeing.pending_focus.remote_secs = self
            .wellbeing
            .pending_focus
            .remote_secs
            .saturating_add(remote_dt);
        self.wellbeing.pending_focus.longest_streak_secs = self
            .wellbeing
            .pending_focus
            .longest_streak_secs
            .max(cur_streak);

        let app_switch_inc = u32::from(app_switched);
        let app_entry = self
            .wellbeing
            .pending_apps
            .entry(fg.app_key.clone())
            .or_insert_with(|| tsdb::FocusAppDelta {
                key: fg.app_key.clone(),
                name: fg.app_name.clone(),
                file: fg.app_file.clone(),
                ..Default::default()
            });
        app_entry.active_secs = app_entry.active_secs.saturating_add(dt);
        app_entry.battery_secs = app_entry.battery_secs.saturating_add(bat_dt);
        app_entry.late_secs = app_entry.late_secs.saturating_add(late_dt);
        app_entry.remote_secs = app_entry.remote_secs.saturating_add(remote_dt);
        app_entry.switches = app_entry.switches.saturating_add(app_switch_inc);
        app_entry.longest_streak_secs = app_entry.longest_streak_secs.max(cur_streak);

        if !fg_ctx.is_empty() {
            let ctx_entry = self
                .wellbeing
                .pending_contexts
                .entry((fg.app_key.clone(), fg_ctx.to_string()))
                .or_insert_with(|| tsdb::FocusContextDelta {
                    app_key: fg.app_key.clone(),
                    app_name: fg.app_name.clone(),
                    app_file: fg.app_file.clone(),
                    context: fg_ctx.to_string(),
                    ..Default::default()
                });
            ctx_entry.active_secs = ctx_entry.active_secs.saturating_add(dt);
            ctx_entry.switches = ctx_entry.switches.saturating_add(u32::from(ctx_switched));
        }

        let app_total = self
            .wellbeing
            .app_today_secs
            .entry(fg.app_key.clone())
            .or_insert(0);
        *app_total = app_total.saturating_add(dt);
        let app_total_val = *app_total;

        let fg_cat =
            resolve_effective_category(&self.cfg.wellbeing, &fg.app_key, &fg.app_name, fg_ctx);
        let cat_total = self
            .wellbeing
            .category_today_secs
            .entry(fg_cat)
            .or_insert(0);
        *cat_total = cat_total.saturating_add(dt);
        let cat_total_val = *cat_total;

        self.update_desktop_states(desktop, live_apps, true, dt);

        // Eye-Rest / Break Reminder
        if self.cfg.wellbeing.eye_rest_interval_mins > 0 {
            self.wellbeing.eye_active_secs =
                self.wellbeing.eye_active_secs.saturating_add(dt as u32);
            let target_secs = self.cfg.wellbeing.eye_rest_interval_mins * 60;
            if self.wellbeing.eye_active_secs >= target_secs {
                self.wellbeing.eye_active_secs = 0;
                let title = i18n::tr("20-20-20 Eye Break");
                let dur_str = format::duration_secs(u64::from(target_secs));
                let line1 = format!("Active for {dur_str} without a break");
                let line2 = "Look 20 ft away for 20 seconds to rest your eyes.";
                let msg = format!("{line1} — {line2}");
                self.record_alert("eye_rest", "info", &title, &msg, 0, String::new());
                self.tray.notify_card(
                    &title,
                    &line1,
                    line2,
                    "Screen Time · Wellbeing",
                    "Open Screen Time",
                    (ToastStyle::Wellbeing, (StudioPage::ScreenTime, None)),
                );
            }
        }

        // Bedtime Wind-Down Nudge
        if in_bedtime && !self.wellbeing.bedtime_notified {
            self.wellbeing.bedtime_notified = true;
            let title = i18n::tr("Bedtime Wind-Down");
            let start_pt =
                format::clock_hour_point(u32::from(bed_start_hr), self.cfg.use_24h_clock());
            let line1 = format!("Wind-down schedule active ({start_pt})");
            let line2 = format!(
                "Today's screen time: {}",
                format::duration_secs(self.wellbeing.today_active_secs)
            );
            let msg = format!("{line1} · {line2}");
            self.record_alert("bedtime", "info", &title, &msg, 0, String::new());
            self.tray.notify_card(
                &title,
                &line1,
                &line2,
                "Screen Time · Wellbeing",
                "Open Screen Time",
                (ToastStyle::Wellbeing, (StudioPage::ScreenTime, None)),
            );
        }

        // Daily Overall Screen Time Limit
        let effective_daily_limit_mins = self.cfg.wellbeing.effective_daily_limit_mins(wb_date);
        if effective_daily_limit_mins > 0 {
            let cap_secs = u64::from(effective_daily_limit_mins) * 60;
            if !self.wellbeing.daily_notified_80
                && self.wellbeing.today_active_secs * 5 >= cap_secs * 4
                && self.wellbeing.today_active_secs < cap_secs
            {
                self.wellbeing.daily_notified_80 = true;
                let title = i18n::tr("Screen Time Limit (80%)");
                let line1 = format!(
                    "Used {} of {} daily goal",
                    format::duration_secs(self.wellbeing.today_active_secs),
                    format::duration_secs(cap_secs)
                );
                let line2 = "20% daily screen budget remaining.";
                let msg = format!("{line1} · {line2}");
                self.record_alert("screen_limit", "warn", &title, &msg, 0, String::new());
                self.tray.notify_card(
                    &title,
                    &line1,
                    line2,
                    "Screen Time · Daily Goal",
                    "Open Screen Time",
                    (ToastStyle::Wellbeing, (StudioPage::ScreenTime, None)),
                );
            } else if self.wellbeing.today_active_secs >= cap_secs {
                let first = !self.wellbeing.daily_notified_100;
                let due_nudge = self.cfg.wellbeing.daily_limit_action == LimitAction::Nudge
                    && self
                        .wellbeing
                        .daily_last_nudge
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                if first || due_nudge {
                    self.wellbeing.daily_notified_100 = true;
                    self.wellbeing.daily_last_nudge = Some(Instant::now());
                    let title = i18n::tr("Daily Screen Limit Reached");
                    let line1 = format!(
                        "Screen time reached {}",
                        format::duration_secs(self.wellbeing.today_active_secs)
                    );
                    let line2 = format!(
                        "Configured daily limit: {}",
                        format::duration_secs(cap_secs)
                    );
                    let msg = format!("{line1} ({line2})");
                    self.record_alert("screen_limit", "crit", &title, &msg, 0, String::new());
                    self.tray.notify_card(
                        &title,
                        &line1,
                        &line2,
                        "Screen Time · Limit Reached",
                        "Open Screen Time",
                        (ToastStyle::Warning, (StudioPage::ScreenTime, None)),
                    );
                }
            }
        }

        // Per-App Daily Time Limit
        if let Some(rule) = self.cfg.wellbeing.app_limit_for(&fg.app_key).cloned() {
            let cap_secs = u64::from(rule.daily_mins) * 60;
            let app_friendly = config::friendly_app_name(&fg.app_key, &fg.app_name);
            if !self.wellbeing.app_limit_80.contains(&fg.app_key)
                && app_total_val * 5 >= cap_secs * 4
                && app_total_val < cap_secs
            {
                self.wellbeing.app_limit_80.insert(fg.app_key.clone());
                let title = format!("{app_friendly} · 80% Limit");
                let line1 = format!("{} active today", format::duration_secs(app_total_val));
                let line2 = format!("Daily app limit: {}", format::duration_secs(cap_secs));
                let msg = format!("{line1} ({line2})");
                self.record_alert("app_limit", "warn", &title, &msg, fg.pid, app_friendly);
                self.tray.notify_card(
                    &title,
                    &line1,
                    &line2,
                    "Screen Time · App Limit",
                    "Open Screen Time",
                    (ToastStyle::Wellbeing, (StudioPage::ScreenTime, None)),
                );
            } else if app_total_val >= cap_secs {
                let first = self.wellbeing.app_limit_100.insert(fg.app_key.clone());
                let due_nudge = rule.action == LimitAction::Nudge
                    && self
                        .wellbeing
                        .app_last_nudge
                        .get(&fg.app_key)
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                let due_min = rule.action == LimitAction::Minimize
                    && self
                        .wellbeing
                        .app_last_nudge
                        .get(&fg.app_key)
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
                if first || due_nudge || due_min {
                    self.wellbeing
                        .app_last_nudge
                        .insert(fg.app_key.clone(), Instant::now());
                    if rule.action == LimitAction::Minimize {
                        omnimeter_sensors::wellbeing::minimize_window(fg.hwnd_raw);
                    }
                    if first || due_nudge {
                        let title = format!("{app_friendly} Limit Reached");
                        let line1 =
                            format!("Reached {} daily limit", format::duration_secs(cap_secs));
                        let line2 =
                            format!("Total used today: {}", format::duration_secs(app_total_val));
                        let msg = format!("{line1} ({line2})");
                        self.record_alert("app_limit", "crit", &title, &msg, fg.pid, app_friendly);
                        self.tray.notify_card(
                            &title,
                            &line1,
                            &line2,
                            "Screen Time · Limit Reached",
                            "Open Rules & Budgets",
                            (ToastStyle::Warning, (StudioPage::ScreenTime, Some("rules"))),
                        );
                    }
                }
            }
        }

        // Per-Category Daily Time Budget
        if let Some(rule) = self.cfg.wellbeing.category_limit_for(fg_cat).cloned() {
            let cap_secs = u64::from(rule.daily_mins) * 60;
            let cat_lbl = fg_cat.label();
            let app_friendly = config::friendly_app_name(&fg.app_key, &fg.app_name);
            if !self.wellbeing.category_limit_80.contains(&fg_cat)
                && cat_total_val * 5 >= cap_secs * 4
                && cat_total_val < cap_secs
            {
                self.wellbeing.category_limit_80.insert(fg_cat);
                let title = format!("{cat_lbl} · 80% Budget");
                let line1 = format!(
                    "{} active today across {cat_lbl}",
                    format::duration_secs(cat_total_val)
                );
                let line2 = format!("Daily category budget: {}", format::duration_secs(cap_secs));
                let msg = format!("{line1} ({line2})");
                self.record_alert("category_limit", "warn", &title, &msg, fg.pid, app_friendly);
                self.tray.notify_card(
                    &title,
                    &line1,
                    &line2,
                    "Screen Time · Category Budget",
                    "Open Rules & Budgets",
                    (
                        ToastStyle::Wellbeing,
                        (StudioPage::ScreenTime, Some("rules")),
                    ),
                );
            } else if cat_total_val >= cap_secs {
                let first = self.wellbeing.category_limit_100.insert(fg_cat);
                let due_nudge = rule.action == LimitAction::Nudge
                    && self
                        .wellbeing
                        .category_last_nudge
                        .get(&fg_cat)
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                let due_min = rule.action == LimitAction::Minimize
                    && self
                        .wellbeing
                        .category_last_nudge
                        .get(&fg_cat)
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
                if first || due_nudge || due_min {
                    self.wellbeing
                        .category_last_nudge
                        .insert(fg_cat, Instant::now());
                    if rule.action == LimitAction::Minimize {
                        omnimeter_sensors::wellbeing::minimize_window(fg.hwnd_raw);
                    }
                    if first || due_nudge {
                        let title = format!("{cat_lbl} Budget Reached");
                        let line1 = format!(
                            "Reached {} daily {cat_lbl} budget",
                            format::duration_secs(cap_secs)
                        );
                        let line2 =
                            format!("Total used today: {}", format::duration_secs(cat_total_val));
                        let msg = format!("{line1} ({line2})");
                        self.record_alert(
                            "category_limit",
                            "crit",
                            &title,
                            &msg,
                            fg.pid,
                            app_friendly,
                        );
                        self.tray.notify_card(
                            &title,
                            &line1,
                            &line2,
                            "Screen Time · Category Budget",
                            "Open Rules & Budgets",
                            (ToastStyle::Warning, (StudioPage::ScreenTime, Some("rules"))),
                        );
                    }
                }
            }
        }
    }
}

pub(crate) fn is_passive_media_or_video_active(
    media_playing: bool,
    is_fullscreen: bool,
    fg_present_fps: Option<f32>,
) -> bool {
    media_playing || (is_fullscreen && fg_present_fps.is_some_and(|fps| fps >= 5.0))
}

pub(crate) fn resolve_effective_category(
    wb: &config::WellbeingConfig,
    app_key: &str,
    app_name: &str,
    context: &str,
) -> AppCategory {
    let base_cat = wb.category_for(app_key, app_name);
    if wb.smart_context_categories
        && wb.track_window_context
        && !context.is_empty()
        && !wb.has_category_override(app_key)
        && matches!(base_cat, AppCategory::Browsers | AppCategory::Other)
    {
        wb.category_for_context(context, app_key, app_name)
    } else {
        base_cat
    }
}

pub(crate) fn is_hour_in_window(hour: u8, start: u8, end: u8) -> bool {
    if start == end {
        false
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

#[cfg(test)]
mod tests {
    use super::is_passive_media_or_video_active;

    #[test]
    fn fullscreen_static_terminal_does_not_bypass_idle_threshold() {
        assert!(!is_passive_media_or_video_active(false, true, None));
        assert!(!is_passive_media_or_video_active(false, true, Some(1.0)));
        assert!(is_passive_media_or_video_active(false, true, Some(24.0)));
        assert!(is_passive_media_or_video_active(true, false, None));
    }
}
