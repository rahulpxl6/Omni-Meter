//! `omnimeter.exe`: Always-running multi-metric background agent (`~12–15 MB`).
//!
//! Responsibilities:
//! * Samples Network, CPU, RAM, GPU, Storage, Battery, Ping/Wi-Fi every 1s.
//! * Renders multi-monitor taskbar pills + optional floating OSD overlay.
//! * Publishes to `Local\OmniMeter.Bus.v1` and persists TSDB v2 records to `telemetry.db`.
//! * Listens on Named Pipe `\\.\pipe\OmniMeter.Control.v1` and configurable palette hotkey.

#![windows_subsystem = "windows"]

mod apps;
mod sampling;
mod render;
mod taskbar;
mod tray;
mod widget;

use chrono::{Local, Timelike};

fn local_hour_start<T: chrono::TimeZone>(time: chrono::DateTime<T>) -> i64 {
    time.timestamp() - i64::from(time.minute() * 60 + time.second())
}

#[cfg(test)]
#[test]
fn hourly_app_archive_starts_at_local_midnight() {
    let time = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:12:34+05:30").unwrap();
    let midnight = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00+05:30").unwrap();
    assert_eq!(local_hour_start(time), midnight.timestamp());
}
use omnimeter_core::anim::{RowState, Track};
use omnimeter_core::config::{
    self, Config, LimitAction, MetricChip, MultiMonitorMode, OsdCorner, OsdShortcut,
    PaletteShortcut, PillClickAction, PillGrouping, Placement,
};
use omnimeter_core::limits;
use omnimeter_core::sys::{self, APP_USER_MODEL_ID};
use omnimeter_core::{format, i18n};
use omnimeter_ipc::control::{self, ControlCommand, ControlReply};
use omnimeter_ipc::instance_suffix;
use omnimeter_ipc::shm::{
    AppActivityState, BusWriter, LIVE_WINDOWS_CAP, LiveApp, LiveWindowApp, PublishPayload,
    ScreenTimeSnapshot, StudioPage, TelemetrySample, VALID_BATTERY, VALID_PING,
};
use omnimeter_sensors::memory;
use omnimeter_sensors::network::NetReading;
use omnimeter_sensors::probe;
use omnimeter_storage::{self as tsdb, AlertEventRow, MinuteRecord, WriteMsg};
use render::{OsdScene, PillRenderer, PillScene};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use taskbar::SharedTaskbars;
use tray::{ToastStyle, Tray};
use widget::Widget;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    SetCurrentProcessExplicitAppUserModelID, SHQueryUserNotificationState, QUNS_BUSY,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_RELOAD: u32 = WM_APP + 2;
pub const WM_APP_QUIT: u32 = WM_APP + 3;
pub const WM_APP_WIDGET: u32 = WM_APP + 4;
pub const WM_APP_TOGGLE_OSD: u32 = WM_APP + 5;
pub const WM_APP_TEST_ALERT: u32 = WM_APP + 6;
pub const WM_APP_ALERT_CLICK: u32 = WM_APP + 14;
const WM_APP_HISTORY_IMPORTED: u32 = WM_APP + 12;
const WM_APP_CLEAR_HISTORY: u32 = WM_APP + 24;
const WM_APP_SAMPLE: u32 = WM_APP + 7;
const WM_APP_START_FOCUS: u32 = WM_APP + 8;
const WM_APP_STOP_FOCUS: u32 = WM_APP + 9;
const WM_APP_TOGGLE_TRACKING: u32 = WM_APP + 10;
const WM_APP_TASKBAR_LAYOUT: u32 = WM_APP + 13;
const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_HUD_ID: i32 = 1001;
const HOTKEY_OSD_ID: i32 = 1002;
const WM_WTSSESSION_CHANGE_U: u32 = 0x02B1;
const WTS_SESSION_LOCK_U: usize = 0x7;
const WTS_SESSION_UNLOCK_U: usize = 0x8;
const PBT_APMSUSPEND_U: usize = 0x0004;
const NIN_SELECT: u32 = WM_USER;
const NIN_KEYSELECT: u32 = WM_USER + 1;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static STATE: RefCell<Option<Agent>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Agent) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn main_class() -> &'static HSTRING {
    static CLS: std::sync::OnceLock<HSTRING> = std::sync::OnceLock::new();
    CLS.get_or_init(|| format!("OmniMeter.Agent{}", instance_suffix()).into())
}

fn main_window() -> Option<HWND> {
    unsafe { FindWindowW(main_class(), None).ok().filter(|h| !h.is_invalid()) }
}

fn ink(dark: bool) -> [u8; 3] {
    omnimeter_core::pill_layout::palette(dark, 0.0, false).ink
}

fn demo_reading(tick: u64) -> NetReading {
    let t = (tick % 24) as f64;
    let down_bps = if t < 14.0 {
        4.0e3 * (80.0e6f64 / 4.0e3).powf(t / 13.0)
    } else if t < 18.0 {
        80.0e6 * (1.0 + 0.08 * (t * 2.7).sin())
    } else {
        20.0e3 * (1.0 + 0.5 * (t * 1.3).sin())
    };
    let up_bps = down_bps * 0.08;
    NetReading { measured:true, down_bps, up_bps, rx: down_bps as u64, tx: up_bps as u64 }
}

#[allow(clippy::too_many_arguments)]
fn build_scene<'a>(
    cfg: &'a Config,
    chips: &'a [MetricChip],
    sample: &TelemetrySample,
    ping_ms: f32,
    down: RowState,
    up: RowState,
    alert_active: bool,
    limit_fraction: Option<f32>,
    spark_down: &'a VecDeque<f32>,
    screen: &ScreenTimeSnapshot,
    dark: bool,
    hover: f32,
    floating: bool,
    scale: f32,
) -> PillScene<'a> {
    let ram_used_gb = if sample.memory_valid() {
        format::gigabytes_value(sample.ram_used_bytes, cfg.limits.decimal_gb) as f32
    } else {
        f32::NAN
    };
    let ram_total_gb = format::gigabytes_value(sample.ram_total_bytes, cfg.limits.decimal_gb) as f32;
    let rates = sample.display_net_speeds(cfg.exclude_lan_from_live_speeds);
    PillScene {
        cfg,
        chips,
        down: displayed_rate(rates[0], down),
        up: displayed_rate(rates[1], up),
        ping_ms,
        cpu_pct: sample.cpu_pct,
        cpu_temp_c: sample.cpu_temp_c,
        ram_used_gb,
        ram_total_gb,
        ram_used_bytes: sample.ram_used_bytes,
        ram_total_bytes: sample.ram_total_bytes,
        gpu_pct: if sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 { sample.gpu_pct } else { f32::NAN },
        gpu_temp_c: sample.gpu_temp_c,
        disk_bps: sample.disk_read_bps + sample.disk_write_bps,
        battery_pct: sample.measured_battery_pct(),
        fps: sample.fps,
        screen_secs: screen.today_secs,
        focus_active: screen.focus_active,
        focus_remaining_secs: screen.focus_remaining_secs,
        focus_total_secs: screen.focus_total_secs,
        daily_screen_limit_secs: u64::from(cfg.wellbeing.daily_screen_limit_mins) * 60,
        tracking_paused: screen.tracking_paused,
        alert_active,
        limit_fraction,
        spark_down,
        dark,
        floating,
        hover,
        scale,
    }
}

// An unavailable observation must replace an in-flight animation immediately.
fn displayed_rate(measured: f32, animated: RowState) -> RowState {
    if !measured.is_finite() || !animated.speed.is_finite() {
        RowState { speed: measured.into(), ..animated }
    } else {
        animated
    }
}

struct Totals {
    day: String,
    month: String,
    today: (u64, u64),
    this_month: (u64, u64),
    week_before: (u64, u64),
    period_before: (u64, u64),
}

struct WellbeingRuntime {
    day: String,
    today_active_secs: u64,
    today_visible_secs: u64,
    today_bg_work_secs: u64,
    today_battery_secs: u64,
    today_switches: u32,
    longest_streak_secs: u64,
    app_today_secs: HashMap<String, u64>,
    current_app_key: String,
    current_app_name: String,
    current_context: String,
    current_session_secs: u32,
    live_windows: Vec<LiveWindowApp>,
    window_state_since: HashMap<isize, (AppActivityState, Instant)>,
    eye_active_secs: u32,
    eye_idle_reset_secs: u32,
    focus_until: Option<Instant>,
    focus_total_secs: u32,
    focus_sessions_today: u32,
    daily_notified_80: bool,
    daily_notified_100: bool,
    bedtime_notified: bool,
    app_limit_80: HashSet<String>,
    app_limit_100: HashSet<String>,
    app_last_nudge: HashMap<String, Instant>,
    daily_last_nudge: Option<Instant>,
    last_tick_at: Instant,
    pending_focus: tsdb::FocusMinute,
    pending_apps: HashMap<String, tsdb::FocusAppDelta>,
    pending_contexts: HashMap<(String, String), tsdb::FocusContextDelta>,
}

impl WellbeingRuntime {
    fn new(now: chrono::DateTime<Local>) -> Self {
        let day = now.format("%Y-%m-%d").to_string();
        let hour = local_hour_start(now);
        Self {
            day: day.clone(),
            today_active_secs: 0,
            today_visible_secs: 0,
            today_bg_work_secs: 0,
            today_battery_secs: 0,
            today_switches: 0,
            longest_streak_secs: 0,
            app_today_secs: HashMap::new(),
            current_app_key: String::new(),
            current_app_name: String::new(),
            current_context: String::new(),
            current_session_secs: 0,
            live_windows: Vec::new(),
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

    fn snapshot(&self, cfg: &Config, session_locked: bool) -> ScreenTimeSnapshot {
        let now = Instant::now();
        let (focus_active, focus_remaining_secs) = match self.focus_until {
            Some(until) if until > now => (true, until.saturating_duration_since(now).as_secs() as u32),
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
                    AppActivityState::BgAudio | AppActivityState::BgWorking | AppActivityState::VisibleSplit
                )
            })
            .count() as u32;
        let tracking_paused = session_locked || !cfg.wellbeing.enabled || cfg.wellbeing.paused;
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
            live_windows,
        }
    }

    fn has_pending(&self) -> bool {
        self.pending_focus.active_secs > 0
            || self.pending_focus.visible_secs > 0
            || self.pending_focus.bg_work_secs > 0
            || self.pending_focus.idle_secs > 0
            || self.pending_focus.switches > 0
            || !self.pending_apps.is_empty()
            || !self.pending_contexts.is_empty()
    }
}

struct Agent {
    hwnd: HWND,
    cfg: Config,
    cfg_mtime: Option<std::time::SystemTime>,
    sampler: sampling::Sampler,
    probe_target: Arc<Mutex<String>>,
    throttled: Arc<AtomicBool>,
    writer: tsdb::HistoryWriter,
    bus: Option<BusWriter>,
    renderer: Option<PillRenderer>,
    taskbars: SharedTaskbars,
    docked_active: Arc<AtomicBool>,
    oem_charge_limit_pct: u32,
    widgets: Vec<Widget>,
    osd: Option<Widget>,
    tray: Tray,
    hover: bool,
    hover_t: f32,
    menu_open: bool,
    dark: bool,
    apps_dark: bool,
    motion_ok: bool,
    anim_running: bool,
    last_frame: Instant,
    last_bucket_flush: Instant,
    down: Track,
    up: Track,
    spark_down: VecDeque<f32>,
    last_sample: TelemetrySample,
    last_probe: probe::ProbeStatus,
    last_live_apps: Vec<LiveApp>,
    dock_no_space: bool,
    bucket: MinuteRecord,
    minute_apps: std::collections::HashMap<String, tsdb::AppDelta>,
    ping_samples: Vec<f32>,
    last_probe_attempt: u64,
    recent_ping: Option<(u64, u64, f32)>,
    cpu_sum: f32,
    cpu_samples: u32,
    totals: Totals,
    wellbeing: WellbeingRuntime,
    notified: limits::Notified,
    limit_bar: Option<f32>,
    alert_cooldowns: HashMap<&'static str, Instant>,
    alert_active_until: Option<Instant>,
    high_cpu_secs: u32,
    battery_high_latched: bool,
    battery_low_latched: bool,
    app_hour_key: i64,
    app_hour_totals: std::collections::HashMap<String, u64>,
    app_hour_alerted: std::collections::HashSet<String>,
    palette_shortcut_registered: bool,
    osd_shortcut_registered: bool,
    session_locked: bool,
    battery_saver: bool,
    ticks: u64,
    label: (String, String),
    demo: bool,
}

impl Agent {
    fn new(hwnd: HWND, mut cfg: Config) -> Self {
        i18n::configure(&mut cfg.language);
        let probe_target = Arc::new(Mutex::new(cfg.ping_target.clone()));
        let gateway_ip = Arc::new(Mutex::new(String::new()));
        let throttled = Arc::new(AtomicBool::new(false));
        let probe_state = probe::spawn_probe_with_gateway(probe_target.clone(), gateway_ip.clone());
        let writer = tsdb::spawn_writer(config::db_path());
        let _ = writer.send(WriteMsg::Prune {
            keep_days: cfg.keep_minutes_days,
            context_days: cfg.wellbeing.context_retention_days,
        });
        let now = Local::now();
        let demo = std::env::var_os("OMNIMETER_DEMO").is_some();
        let docked_active = Arc::new(AtomicBool::new(cfg.placement != Placement::Floating));
        widget::set_wait_double_click(cfg.pill_click_action == PillClickAction::HudOnSingleStudioOnDouble);
        let mut agent = Self {
            hwnd,
            sampler: sampling::Sampler::new(hwnd, probe_state, gateway_ip, throttled.clone(), demo),
            probe_target,
            throttled,
            writer,
            bus: BusWriter::create(),
            renderer: PillRenderer::new().ok(),
            taskbars: taskbar::spawn_layout_watcher(Arc::clone(&docked_active), hwnd),
            docked_active,
            oem_charge_limit_pct: 0,
            widgets: Vec::new(),
            osd: None,
            tray: Tray::new(hwnd),
            hover: false,
            hover_t: 0.0,
            menu_open: false,
            dark: sys::taskbar_is_dark(),
            apps_dark: sys::apps_are_dark(),
            motion_ok: sys::windows_animations_enabled(),
            anim_running: false,
            last_frame: Instant::now(),
            last_bucket_flush: Instant::now(),
            down: Track::default(),
            up: Track::default(),
            spark_down: VecDeque::with_capacity(24),
            last_sample: TelemetrySample::default(),
            last_probe: probe::ProbeStatus::default(),
            last_live_apps: Vec::new(),
            dock_no_space: false,
            bucket: MinuteRecord {
                ts: now.timestamp() / 60 * 60,
                day: now.format("%Y-%m-%d").to_string(),
                ..Default::default()
            },
            minute_apps: Default::default(),
            ping_samples: Vec::new(),
            last_probe_attempt: 0,
            recent_ping: None,
            cpu_sum: 0.0,
            cpu_samples: 0,
            totals: Totals {
                day: String::new(),
                month: String::new(),
                today: (0, 0),
                this_month: (0, 0),
                week_before: (0, 0),
                period_before: (0, 0),
            },
            wellbeing: WellbeingRuntime::new(now),
            notified: limits::Notified::load(),
            limit_bar: None,
            alert_cooldowns: HashMap::new(),
            alert_active_until: None,
            high_cpu_secs: 0,
            battery_high_latched: false,
            battery_low_latched: false,
            app_hour_key: 0,
            app_hour_totals: std::collections::HashMap::new(),
            app_hour_alerted: std::collections::HashSet::new(),
            palette_shortcut_registered: false,
            osd_shortcut_registered: false,
            session_locked: false,
            battery_saver: read_battery_saver(),
            ticks: 0,
            label: (String::new(), String::new()),
            demo,
            cfg_mtime: std::fs::metadata(config::config_path()).ok().and_then(|m| m.modified().ok()),
            cfg,
        };
        agent.update_throttle();
        let (ready, ack) = mpsc::channel();
        if agent.writer.send(WriteMsg::Flush(ready)).is_ok() {
            let _ = ack.recv_timeout(Duration::from_secs(5));
        }
        agent.register_shortcuts();
        agent.load_totals();
        agent.tray.set_visible(agent.cfg.show_tray_icon);
        sys::set_menu_theme(sys::apps_are_dark());
        agent
    }

    fn load_totals(&mut self) {
        let now = Local::now();
        let date = now.date_naive();
        let day = now.format("%Y-%m-%d").to_string();
        let (mut today, mut this_month, mut week_before, mut period_before) = ((0, 0), (0, 0), (0, 0), (0, 0));
        if let Ok(c) = tsdb::open_readonly(&config::db_path()) {
            today = tsdb::day_totals(&c, &day);
            this_month = tsdb::month_totals(&c, chrono::Datelike::year(&date), chrono::Datelike::month(&date));
            let week = tsdb::day_key(limits::week_start(date));
            let period = tsdb::day_key(limits::month_start(date, self.cfg.limits.month_starts));
            week_before = tsdb::sum_days(&c, &week, &day);
            period_before = tsdb::sum_days(&c, &period, &day);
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
        }
        self.totals = Totals {
            day,
            month: now.format("%Y-%m").to_string(),
            today: (today.0 + self.bucket.rx, today.1 + self.bucket.tx),
            this_month: (this_month.0 + self.bucket.rx, this_month.1 + self.bucket.tx),
            week_before,
            period_before,
        };
    }

    fn persist_settings(&mut self, original: &Config) {
        match config::save_changes(original,&self.cfg) {
            Ok(_) => {
                self.cfg = original.clone();
                self.reload_cfg_from_disk(false);
            }
            Err(error) => {
                self.cfg=original.clone();
                sys::log(&format!("Settings were not saved: {error}"));
            }
        }
    }

    fn update_throttle(&self) {
        self.throttled.store(
            self.session_locked || self.battery_saver,
            Ordering::Release,
        );
    }

    fn record_alert(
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

    fn register_shortcuts(&mut self) {
        if self.palette_shortcut_registered {
            unsafe { let _ = UnregisterHotKey(self.hwnd, HOTKEY_HUD_ID); }
            self.palette_shortcut_registered = false;
        }
        if self.osd_shortcut_registered {
            unsafe { let _ = UnregisterHotKey(self.hwnd, HOTKEY_OSD_ID); }
            self.osd_shortcut_registered = false;
        }
        if config::is_isolated_instance() { return; }
        let modifiers = match self.cfg.palette_shortcut {
            PaletteShortcut::CtrlAltSpace => Some(MOD_CONTROL | MOD_ALT),
            PaletteShortcut::CtrlShiftSpace => Some(MOD_CONTROL | MOD_SHIFT),
            PaletteShortcut::AltSpace => Some(MOD_ALT),
            PaletteShortcut::Off => None,
        };
        if let Some(m) = modifiers {
            match unsafe { RegisterHotKey(self.hwnd, HOTKEY_HUD_ID, m | MOD_NOREPEAT, VK_SPACE.0 as u32) } {
                Ok(()) => self.palette_shortcut_registered = true,
                Err(error) => sys::log(&format!("Command Palette shortcut {} unavailable: {error}", self.cfg.palette_shortcut.label())),
            }
        }
        let osd_mod = match self.cfg.osd_shortcut {
            OsdShortcut::CtrlAltO => Some(MOD_CONTROL | MOD_ALT),
            OsdShortcut::CtrlShiftO => Some(MOD_CONTROL | MOD_SHIFT),
            OsdShortcut::Off => None,
        };
        if let Some(m) = osd_mod {
            match unsafe { RegisterHotKey(self.hwnd, HOTKEY_OSD_ID, m | MOD_NOREPEAT, b'O' as u32) } {
                Ok(()) => self.osd_shortcut_registered = true,
                Err(error) => sys::log(&format!(
                    "Performance overlay shortcut {} unavailable: {error}",
                    self.cfg.osd_shortcut.label()
                )),
            }
        }
    }

    fn reload_cfg_from_disk(&mut self, history_changed: bool) {
        let prev_billing_day = self.cfg.limits.month_starts;
        let prev_retention = (
            self.cfg.keep_minutes_days,
            self.cfg.wellbeing.context_retention_days,
        );
        let previous_scope = self.cfg.exclude_lan_from_live_speeds;
        let previous_shortcut = self.cfg.palette_shortcut;
        let prev_osd_shortcut = self.cfg.osd_shortcut;
        self.cfg = config::load();
        if previous_shortcut != self.cfg.palette_shortcut || prev_osd_shortcut != self.cfg.osd_shortcut {
            self.register_shortcuts();
        }
        if (
            self.cfg.keep_minutes_days,
            self.cfg.wellbeing.context_retention_days,
        ) != prev_retention
        {
            let _ = self.writer.send(WriteMsg::Prune {
                keep_days: self.cfg.keep_minutes_days,
                context_days: self.cfg.wellbeing.context_retention_days,
            });
        }
        self.cfg_mtime = std::fs::metadata(config::config_path()).ok().and_then(|m| m.modified().ok());
        i18n::configure(&mut self.cfg.language);
        if let Ok(mut t) = self.probe_target.lock() {
            *t = self.cfg.ping_target.clone();
        }
        if history_changed {
            self.bucket.rx = 0;
            self.bucket.tx = 0;
            self.bucket.wan_rx = 0;
            self.bucket.wan_tx = 0;
            self.minute_apps.clear();
            self.ping_samples.clear();
            self.cpu_sum = 0.0;
            self.cpu_samples = 0;
            self.bucket = MinuteRecord { ts: self.bucket.ts, day: self.bucket.day.clone(), ..Default::default() };
            self.wellbeing = WellbeingRuntime::new(Local::now());
        }
        if history_changed || prev_billing_day != self.cfg.limits.month_starts { self.load_totals(); }
        self.dark = sys::taskbar_is_dark();
        self.apps_dark = sys::apps_are_dark();
        self.sampler.refresh = true;
        let next_docked = self.cfg.placement != Placement::Floating;
        let prev_docked = self.docked_active.swap(next_docked, Ordering::Release);
        if next_docked && !prev_docked {
            taskbar::wake_layout_watcher();
        }
        widget::set_wait_double_click(
            self.cfg.pill_click_action == PillClickAction::HudOnSingleStudioOnDouble,
        );
        self.tray.set_visible(self.cfg.show_tray_icon);
        sys::set_autostart(self.cfg.start_with_windows);
        let scope_changed = previous_scope != self.cfg.exclude_lan_from_live_speeds;
        if scope_changed {
            self.spark_down.clear();
        }
        if scope_changed || !self.cfg.animations || !self.motion_ok {
            self.snap_motion();
        }
        self.render_all();
    }

    fn tick(&mut self) {
        self.ticks += 1;
        // Fallback config reload in case an external writer/elevated Studio updated config.toml.
        let disk_mtime = std::fs::metadata(config::config_path()).ok().and_then(|m| m.modified().ok());
        if disk_mtime.is_some() && disk_mtime != self.cfg_mtime {
            self.reload_cfg_from_disk(false);
        }
        self.sampler.request(&self.cfg);
    }

    fn receive_sample(&mut self) {
        let Ok(frame) = self.sampler.frames.try_recv() else { return; };
        self.sampler.pending = false;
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
        let tip = if sample.cpu_temp_c > 0.0 && sample.cpu_temp_c.is_finite() {
            format!(
                "OmniMeter · ↓ {tip_down} ↑ {tip_up} · {cpu_lbl} {:.0}% ({:.0}°C){focus_suffix}",
                sample.cpu_pct.max(0.0),
                sample.cpu_temp_c
            )
        } else {
            format!(
                "OmniMeter · ↓ {tip_down} ↑ {tip_up} · {cpu_lbl} {:.0}%{focus_suffix}",
                sample.cpu_pct.max(0.0)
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

    fn pill_env_dark(&self, floating: bool) -> bool {
        if floating && self.cfg.theme == config::ThemePreset::System {
            self.apps_dark
        } else {
            self.dark
        }
    }

    fn pill_surface_dark(&self) -> bool {
        if self.cfg.placement == Placement::Floating {
            let env_dark = self.pill_env_dark(true);
            self.cfg.theme.is_dark_with(env_dark, self.cfg.custom_theme.dark)
        } else {
            self.dark
        }
    }

    fn snap_motion(&mut self) {
        let [down, up] = self.last_sample.display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let dark = self.pill_surface_dark();
        self.down.snap(down.into(), &self.cfg.heat, dark, ink(dark));
        self.up.snap(up.into(), &self.cfg.heat, dark, ink(dark));
        self.hover_t = u8::from(self.hover).into();
        for widget in &mut self.widgets {
            widget.hover_t = u8::from(widget.hover).into();
        }
        if self.anim_running {
            self.anim_running = false;
            unsafe { let _ = KillTimer(self.hwnd, TIMER_ANIM); }
        }
    }

    fn start_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_frame = Instant::now();
            unsafe { SetTimer(self.hwnd, TIMER_ANIM, 16, None) };
        }
    }

    fn flush_wellbeing(&mut self) {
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
        batch.apps = self.wellbeing.pending_apps.drain().map(|(_, v)| v).collect();
        batch.contexts = self.wellbeing.pending_contexts.drain().map(|(_, v)| v).collect();
        let _ = self.writer.send(WriteMsg::Focus(batch));
    }

    fn flush_bucket(&mut self) {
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
        let _ = self.writer.send(WriteMsg::Bucket(self.bucket.clone(), apps));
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

    fn account_wellbeing_demo(&mut self, desktop: &omnimeter_sensors::wellbeing::DesktopActivitySnapshot) {
        let fg = &desktop.foreground;
        let now_inst = Instant::now();
        let dt = now_inst.saturating_duration_since(self.wellbeing.last_tick_at).as_secs().clamp(1, 5);
        self.wellbeing.last_tick_at = now_inst;
        if self.cfg.wellbeing.enabled && !self.cfg.wellbeing.paused && !fg.app_key.is_empty() {
            self.wellbeing.today_active_secs = self.wellbeing.today_active_secs.saturating_add(dt);
            self.wellbeing.today_visible_secs = self.wellbeing.today_visible_secs.saturating_add(dt);
            self.wellbeing.current_app_key = fg.app_key.clone();
            self.wellbeing.current_app_name = fg.app_name.clone();
            self.wellbeing.current_context = fg.context.clone();
            self.wellbeing.current_session_secs = self.wellbeing.current_session_secs.saturating_add(dt as u32);
            self.wellbeing.longest_streak_secs = self.wellbeing.longest_streak_secs.max(u64::from(self.wellbeing.current_session_secs));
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

    fn update_desktop_states(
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
                    cpu_pct: 0.0,
                    net_bps: 0.0,
                    session_secs: self.wellbeing.current_session_secs,
                });
            }
            return;
        }

        let mut app_metrics: HashMap<String, (f32, f32, f32)> = HashMap::with_capacity(live_apps.len());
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
            *windows_per_app.entry(&window.app_key).or_insert(0) += 1;
        }
        let mut live = Vec::with_capacity(desktop.windows.len());
        let mut any_visible = false;
        let mut any_bg_work = false;

        for w in &desktop.windows {
            let (cpu_pct, net_bps, disk_bps) = app_metrics.get(&w.app_key).copied().unwrap_or((0.0, 0.0, 0.0));
            let state = if w.is_foreground && is_human_active {
                AppActivityState::Foreground
            } else if w.is_visible_split && is_human_active {
                AppActivityState::VisibleSplit
            } else if w.has_active_audio {
                AppActivityState::BgAudio
            } else if cpu_pct >= 8.0 || net_bps >= 65_536.0 || disk_bps >= 4_194_304.0 {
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
                context: w.context.clone(),
                state,
                audio_active: w.has_active_audio,
                cpu_pct,
                net_bps,
                session_secs,
            });

            if state != AppActivityState::Foreground
                && dt > 0
                && !(self.cfg.wellbeing.exclude_self_app && config::is_self_app_exe(&w.app_key))
            {
                let credit = matches!(
                    state,
                    AppActivityState::BgAudio | AppActivityState::BgWorking
                ) || (is_human_active
                    && matches!(
                        state,
                        AppActivityState::VisibleSplit | AppActivityState::Minimized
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
                    let work = matches!(
                        state,
                        AppActivityState::BgAudio | AppActivityState::BgWorking
                    );
                    if credited_states.insert((
                        &w.app_key,
                        work,
                        state == AppActivityState::Minimized,
                    )) {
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
                    let attributable_audio =
                        state == AppActivityState::BgAudio && windows_per_app[&w.app_key] == 1;
                    if self.cfg.wellbeing.track_window_context
                        && !w.context.is_empty()
                        && (state == AppActivityState::VisibleSplit || attributable_audio)
                        && credited_contexts.insert((&w.app_key, &w.context, attributable_audio))
                    {
                        let ctx_entry = self
                            .wellbeing
                            .pending_contexts
                            .entry((w.app_key.clone(), w.context.clone()))
                            .or_insert_with(|| tsdb::FocusContextDelta {
                                app_key: w.app_key.clone(),
                                app_name: w.app_name.clone(),
                                app_file: w.app_file.clone(),
                                context: w.context.clone(),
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

        self.wellbeing.window_state_since.retain(|k, _| seen_keys.contains(k));
        if any_visible {
            self.wellbeing.today_visible_secs = self.wellbeing.today_visible_secs.saturating_add(dt);
            self.wellbeing.pending_focus.visible_secs = self.wellbeing.pending_focus.visible_secs.saturating_add(dt);
        }
        if any_bg_work {
            self.wellbeing.today_bg_work_secs = self.wellbeing.today_bg_work_secs.saturating_add(dt);
            self.wellbeing.pending_focus.bg_work_secs = self.wellbeing.pending_focus.bg_work_secs.saturating_add(dt);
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
                    (b.net_bps + b.cpu_pct * 1024.0)
                        .total_cmp(&(a.net_bps + a.cpu_pct * 1024.0))
                })
                .then_with(|| a.app_name.cmp(&b.app_name))
        });
        live.truncate(LIVE_WINDOWS_CAP);
        self.wellbeing.live_windows = live;
    }

    fn tick_focus_timer(&mut self) {
        if let Some(until) = self.wellbeing.focus_until {
            if Instant::now() >= until {
                self.wellbeing.focus_until = None;
                let mins = (self.wellbeing.focus_total_secs / 60).max(1);
                self.wellbeing.focus_total_secs = 0;
                self.wellbeing.focus_sessions_today = self.wellbeing.focus_sessions_today.saturating_add(1);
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

    fn account_wellbeing(
        &mut self,
        desktop: &omnimeter_sensors::wellbeing::DesktopActivitySnapshot,
        live_apps: &[LiveApp],
        s: &TelemetrySample,
    ) {
        let fg = &desktop.foreground;
        let now_dt = Local::now();
        let hour = local_hour_start(now_dt);
        let day = now_dt.format("%Y-%m-%d").to_string();
        let now_inst = Instant::now();
        let dt = now_inst.saturating_duration_since(self.wellbeing.last_tick_at).as_secs().clamp(1, 5);
        self.wellbeing.last_tick_at = now_inst;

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
            self.wellbeing.today_switches = 0;
            self.wellbeing.longest_streak_secs = 0;
            self.wellbeing.app_today_secs.clear();
            self.wellbeing.current_session_secs = 0;
            self.wellbeing.live_windows.clear();
            self.wellbeing.window_state_since.clear();
            self.wellbeing.daily_notified_80 = false;
            self.wellbeing.daily_notified_100 = false;
            self.wellbeing.bedtime_notified = false;
            self.wellbeing.app_limit_80.clear();
            self.wellbeing.app_limit_100.clear();
            self.wellbeing.app_last_nudge.clear();
            self.wellbeing.daily_last_nudge = None;
            self.wellbeing.focus_sessions_today = 0;
        }

        self.tick_focus_timer();

        if !self.cfg.wellbeing.enabled || self.cfg.wellbeing.paused || self.session_locked {
            self.wellbeing.live_windows.clear();
            self.wellbeing.window_state_since.clear();
            self.wellbeing.current_app_key.clear();
            self.wellbeing.current_app_name.clear();
            self.wellbeing.current_context.clear();
            self.wellbeing.current_session_secs = 0;
            return;
        }

        let user_present = !fg.is_shell_idle
            && !fg.app_key.is_empty()
            && (fg.idle_secs < self.cfg.wellbeing.idle_threshold_secs
                || (self.cfg.wellbeing.count_media_while_idle && (fg.media_playing || fg.is_fullscreen)));
        let is_self_excluded =
            self.cfg.wellbeing.exclude_self_app && config::is_self_app_exe(&fg.app_key);
        let is_active = user_present && !is_self_excluded;

        if !is_active {
            self.wellbeing.current_context.clear();
            self.update_desktop_states(desktop, live_apps, user_present, dt);
            if !is_self_excluded {
                self.wellbeing.pending_focus.idle_secs = self.wellbeing.pending_focus.idle_secs.saturating_add(dt);
                self.wellbeing.eye_idle_reset_secs = self.wellbeing.eye_idle_reset_secs.saturating_add(dt as u32);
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
        let hr_u8 = now_dt.hour() as u8;
        let in_bedtime = self.cfg.wellbeing.bedtime_enabled
            && is_hour_in_window(hr_u8, self.cfg.wellbeing.bedtime_start_hour, self.cfg.wellbeing.bedtime_end_hour);
        let late_dt = if in_bedtime { dt } else { 0 };

        let app_switched = !self.wellbeing.current_app_key.is_empty() && self.wellbeing.current_app_key != fg.app_key;
        let ctx_switched = !fg.context.is_empty()
            && (self.wellbeing.current_app_key != fg.app_key || self.wellbeing.current_context != fg.context);

        if app_switched || self.wellbeing.current_app_key.is_empty() {
            self.wellbeing.current_app_key = fg.app_key.clone();
            self.wellbeing.current_app_name = fg.app_name.clone();
            if app_switched {
                self.wellbeing.today_switches = self.wellbeing.today_switches.saturating_add(1);
                self.wellbeing.pending_focus.switches = self.wellbeing.pending_focus.switches.saturating_add(1);
                self.wellbeing.current_session_secs = 0;
            }
        } else if self.wellbeing.current_app_name.is_empty() {
            self.wellbeing.current_app_name = fg.app_name.clone();
        }
        self.wellbeing.current_context = fg.context.clone();

        self.wellbeing.today_active_secs = self.wellbeing.today_active_secs.saturating_add(dt);
        self.wellbeing.today_battery_secs = self.wellbeing.today_battery_secs.saturating_add(bat_dt);
        self.wellbeing.current_session_secs = self.wellbeing.current_session_secs.saturating_add(dt as u32);
        let cur_streak = u64::from(self.wellbeing.current_session_secs);
        self.wellbeing.longest_streak_secs = self.wellbeing.longest_streak_secs.max(cur_streak);

        self.wellbeing.pending_focus.active_secs = self.wellbeing.pending_focus.active_secs.saturating_add(dt);
        self.wellbeing.pending_focus.battery_secs = self.wellbeing.pending_focus.battery_secs.saturating_add(bat_dt);
        self.wellbeing.pending_focus.late_secs = self.wellbeing.pending_focus.late_secs.saturating_add(late_dt);
        self.wellbeing.pending_focus.longest_streak_secs = self.wellbeing.pending_focus.longest_streak_secs.max(cur_streak);

        let app_switch_inc = u32::from(app_switched);
        let app_entry = self.wellbeing.pending_apps.entry(fg.app_key.clone()).or_insert_with(|| tsdb::FocusAppDelta {
            key: fg.app_key.clone(),
            name: fg.app_name.clone(),
            file: fg.app_file.clone(),
            ..Default::default()
        });
        app_entry.active_secs = app_entry.active_secs.saturating_add(dt);
        app_entry.battery_secs = app_entry.battery_secs.saturating_add(bat_dt);
        app_entry.late_secs = app_entry.late_secs.saturating_add(late_dt);
        app_entry.switches = app_entry.switches.saturating_add(app_switch_inc);
        app_entry.longest_streak_secs = app_entry.longest_streak_secs.max(cur_streak);

        if self.cfg.wellbeing.track_window_context && !fg.context.is_empty() {
            let ctx_entry = self
                .wellbeing
                .pending_contexts
                .entry((fg.app_key.clone(), fg.context.clone()))
                .or_insert_with(|| tsdb::FocusContextDelta {
                    app_key: fg.app_key.clone(),
                    app_name: fg.app_name.clone(),
                    app_file: fg.app_file.clone(),
                    context: fg.context.clone(),
                    ..Default::default()
                });
            ctx_entry.active_secs = ctx_entry.active_secs.saturating_add(dt);
            ctx_entry.switches = ctx_entry.switches.saturating_add(u32::from(ctx_switched));
        }

        let app_total = self.wellbeing.app_today_secs.entry(fg.app_key.clone()).or_insert(0);
        *app_total = app_total.saturating_add(dt);
        let app_total_val = *app_total;

        self.update_desktop_states(desktop, live_apps, true, dt);

        // Eye-Rest / Break Reminder
        if self.cfg.wellbeing.eye_rest_interval_mins > 0 {
            self.wellbeing.eye_active_secs = self.wellbeing.eye_active_secs.saturating_add(dt as u32);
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
            let start_pt = format::clock_hour_point(
                u32::from(self.cfg.wellbeing.bedtime_start_hour),
                self.cfg.use_24h_clock(),
            );
            let line1 = format!("Wind-down schedule active ({start_pt})");
            let line2 = format!("Today's screen time: {}", format::duration_secs(self.wellbeing.today_active_secs));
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
        if self.cfg.wellbeing.daily_screen_limit_mins > 0 {
            let cap_secs = u64::from(self.cfg.wellbeing.daily_screen_limit_mins) * 60;
            if !self.wellbeing.daily_notified_80 && self.wellbeing.today_active_secs * 5 >= cap_secs * 4 && self.wellbeing.today_active_secs < cap_secs {
                self.wellbeing.daily_notified_80 = true;
                let title = i18n::tr("Screen Time Limit (80%)");
                let line1 = format!("Used {} of {} daily goal", format::duration_secs(self.wellbeing.today_active_secs), format::duration_secs(cap_secs));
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
                    && self.wellbeing.daily_last_nudge.is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                if first || due_nudge {
                    self.wellbeing.daily_notified_100 = true;
                    self.wellbeing.daily_last_nudge = Some(Instant::now());
                    let title = i18n::tr("Daily Screen Limit Reached");
                    let line1 = format!("Screen time reached {}", format::duration_secs(self.wellbeing.today_active_secs));
                    let line2 = format!("Configured daily limit: {}", format::duration_secs(cap_secs));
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
                    && self.wellbeing.app_last_nudge.get(&fg.app_key).is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
                let due_min = rule.action == LimitAction::Minimize
                    && self.wellbeing.app_last_nudge.get(&fg.app_key).is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
                if first || due_nudge || due_min {
                    self.wellbeing.app_last_nudge.insert(fg.app_key.clone(), Instant::now());
                    if rule.action == LimitAction::Minimize {
                        omnimeter_sensors::wellbeing::minimize_window(fg.hwnd_raw);
                    }
                    if first || due_nudge {
                        let title = format!("{app_friendly} Limit Reached");
                        let line1 = format!("Reached {} daily limit", format::duration_secs(cap_secs));
                        let line2 = format!("Total used today: {}", format::duration_secs(app_total_val));
                        let msg = format!("{line1} ({line2})");
                        self.record_alert("app_limit", "crit", &title, &msg, fg.pid, app_friendly);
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
        }
    }

    fn account_minute(&mut self, r: &NetReading, s: &TelemetrySample, traffic: &apps::AppTraffic, probe_attempt: u64) {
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

    fn render_all(&mut self) {
        if self.session_locked {
            for w in &self.widgets {
                w.set_visible(false);
            }
            if let Some(o) = &self.osd {
                o.set_visible(false);
            }
            return;
        }
        let Some(mut renderer) = self.renderer.take() else { return };
        let floating = self.cfg.placement == Placement::Floating;
        let floating_topmost = self.cfg.floating_always_on_top && !self.menu_open;
        let separate = self.cfg.pill_grouping == PillGrouping::Separate;
        let float_dark = self.pill_env_dark(true);
        let pill_ping = self.recent_ping.map(|(_, _, rtt)| rtt).unwrap_or(f32::NAN);
        let alert_active = self.alert_active_until.is_some_and(|u| u > Instant::now());
        let screen_snap = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let fs_mon = active_fullscreen_monitor();
        let tbs = self.taskbars.lock().map(|g| g.clone()).unwrap_or_default();
        let target_tbs: Vec<_> = if floating {
            Vec::new()
        } else if self.cfg.multi_monitor == MultiMonitorMode::AllTaskbars {
            tbs
        } else {
            tbs.into_iter().take(1).collect()
        };

        let chips_list: Vec<MetricChip> = if self.cfg.chips.is_empty() {
            vec![MetricChip::Net]
        } else {
            self.cfg.chips.clone()
        };

        let mut dock_no_space = false;
        if floating {
            if separate {
                let need_rebuild = self.widgets.len() != chips_list.len()
                    || self
                        .widgets
                        .iter()
                        .zip(&chips_list)
                        .any(|(w, &c)| !w.floating || !w.alive() || w.chip != Some(c));
                if need_rebuild {
                    self.widgets.clear();
                    for &c in &chips_list {
                        if let Some(w) =
                            Widget::create(true, false, floating_topmost, None, Some(c))
                        {
                            self.widgets.push(w);
                        }
                    }
                }
                let origin = self.cfg.floating_pos.unwrap_or_else(|| Widget::default_floating_origin(360, 40));
                let mut cascade_x = origin.0;
                let mut cascade_y = origin.1;
                let mut row_max_h = 0i32;
                for (w, &chip) in self.widgets.iter_mut().zip(&chips_list) {
                    let dpi = unsafe { GetDpiForWindow(w.hwnd) }.max(96);
                    let scale = dpi as f32 / 96.0;
                    let slice = [chip];
                    if let Ok((pw, ph)) = renderer.measure(&self.cfg, &slice, true, scale, None) {
                        let gap_px = (omnimeter_core::pill_layout::separate_pill_gap(&self.cfg) * scale).round() as i32;
                        let (target_x, target_y) = if let Some(&(fx, fy)) = self.cfg.separate_positions.get(chip.key()) {
                            (fx, fy)
                        } else {
                            if let Some(work) = Widget::work_area_for(cascade_x, cascade_y, pw, ph) {
                                if cascade_x > origin.0 && cascade_x + pw > work.right - 12 {
                                    cascade_x = origin.0;
                                    cascade_y += row_max_h + gap_px;
                                    row_max_h = 0;
                                }
                            }
                            (cascade_x, cascade_y)
                        };
                        row_max_h = row_max_h.max(ph);
                        cascade_x += pw + gap_px;
                        let scene = build_scene(
                            &self.cfg,
                            &slice,
                            &self.last_sample,
                            pill_ping,
                            self.down.row,
                            self.up.row,
                            alert_active && chip == MetricChip::Net,
                            if chip == MetricChip::Net { self.limit_bar } else { None },
                            &self.spark_down,
                            &screen_snap,
                            float_dark,
                            w.hover_t,
                            true,
                            scale,
                        );
                        if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                            let _ = w.present(dc, pw, ph);
                        }
                        let fs_hidden = fs_mon.is_some_and(|m| {
                            let work = Widget::work_area_for(target_x, target_y, pw, ph);
                            let (cx, cy) = work
                                .map(|wk| (target_x.clamp(wk.left, (wk.right - pw).max(wk.left)), target_y.clamp(wk.top, (wk.bottom - ph).max(wk.top))))
                                .unwrap_or((target_x, target_y));
                            rect_on_monitor(RECT { left: cx, top: cy, right: cx + pw, bottom: cy + ph }, m)
                        });
                        w.place_floating(target_x, target_y, pw, ph, floating_topmost, !fs_hidden);
                        w.set_visible(!fs_hidden);
                        if floating_topmost && !fs_hidden {
                            w.reassert_topmost();
                        }
                    }
                }
            } else {
                if self.widgets.len() != 1
                    || !self.widgets[0].floating
                    || !self.widgets[0].alive()
                    || self.widgets[0].chip.is_some()
                {
                    self.widgets.clear();
                    if let Some(w) = Widget::create(true, false, floating_topmost, None, None) {
                        self.widgets.push(w);
                    }
                }
                if let Some(w) = self.widgets.first_mut() {
                    let dpi = unsafe { GetDpiForWindow(w.hwnd) }.max(96);
                    let scale = dpi as f32 / 96.0;
                    if let Ok((pw, ph)) = renderer.measure(&self.cfg, &chips_list, true, scale, None) {
                        let (target_x, target_y) = self
                            .cfg
                            .floating_pos
                            .unwrap_or_else(|| Widget::default_floating_origin(pw, ph));
                        let scene = build_scene(
                            &self.cfg,
                            &chips_list,
                            &self.last_sample,
                            pill_ping,
                            self.down.row,
                            self.up.row,
                            alert_active,
                            self.limit_bar,
                            &self.spark_down,
                            &screen_snap,
                            float_dark,
                            w.hover_t,
                            true,
                            scale,
                        );
                        if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                            let _ = w.present(dc, pw, ph);
                        }
                        let fs_hidden = fs_mon.is_some_and(|m| {
                            let work = Widget::work_area_for(target_x, target_y, pw, ph);
                            let (cx, cy) = work
                                .map(|wk| (target_x.clamp(wk.left, (wk.right - pw).max(wk.left)), target_y.clamp(wk.top, (wk.bottom - ph).max(wk.top))))
                                .unwrap_or((target_x, target_y));
                            rect_on_monitor(RECT { left: cx, top: cy, right: cx + pw, bottom: cy + ph }, m)
                        });
                        w.place_floating(target_x, target_y, pw, ph, floating_topmost, !fs_hidden);
                        w.set_visible(!fs_hidden);
                        if floating_topmost && !fs_hidden {
                            w.reassert_topmost();
                        }
                    }
                }
            }
        } else if separate {
            let expected: Vec<(HWND, MetricChip)> = target_tbs
                .iter()
                .flat_map(|tb| chips_list.iter().copied().map(move |c| (tb.hwnd, c)))
                .collect();
            let need_rebuild = self.widgets.len() != expected.len()
                || self
                    .widgets
                    .iter()
                    .zip(&expected)
                    .any(|(w, (tb_hwnd, chip))| !w.alive() || w.floating || w.parent != *tb_hwnd || w.chip != Some(*chip));
            if need_rebuild {
                self.widgets.clear();
                for &(tb_hwnd, chip) in &expected {
                    if let Some(w) = Widget::create(false, false, false, Some(tb_hwnd), Some(chip))
                    {
                        self.widgets.push(w);
                    }
                }
            }
            let per_tb = chips_list.len().max(1);
            for (tb_idx, tb) in target_tbs.iter().enumerate() {
                let start = tb_idx * per_tb;
                let end = (start + per_tb).min(self.widgets.len());
                let Some(slice_w) = self.widgets.get_mut(start..end) else { continue };
                if !tb.visible {
                    for w in slice_w {
                        w.set_visible(false);
                    }
                    continue;
                }
                let scale = tb.scale();
                let dims: Vec<(i32, i32, MetricChip)> = chips_list
                    .iter()
                    .filter_map(|&c| renderer.measure(&self.cfg, &[c], false, scale, Some(tb.height())).ok().map(|(w, h)| (w, h, c)))
                    .collect();
                let gap_px = (omnimeter_core::pill_layout::separate_pill_gap(&self.cfg) * scale).round() as i32;
                let width = dims.iter().map(|(w, _, _)| w).sum::<i32>()
                    + gap_px * dims.len().saturating_sub(1) as i32;
                let slot = tb.slot(self.cfg.placement, width, self.cfg.offset);
                let measured = dims.len() == chips_list.len();
                let Some(base) = slot.filter(|_| measured && slice_w.len() == dims.len()) else {
                    dock_no_space |= (tb.primary && !tb.buttons.is_empty() || !tb.primary) && measured && slot.is_none();
                    for w in slice_w { w.set_visible(false); }
                    continue;
                };
                let mut x = base.left;
                for (w, (pw, ph, chip)) in slice_w.iter_mut().zip(dims) {
                    let slot = windows::Win32::Foundation::RECT {
                        left: x,
                        top: base.top,
                        right: x + pw,
                        bottom: base.bottom,
                    };
                    x += pw + gap_px;
                    w.place_docked(slot);
                    w.set_visible(true);
                    let chip_arr = [chip];
                    let scene = build_scene(
                        &self.cfg,
                        &chip_arr,
                        &self.last_sample,
                        pill_ping,
                        self.down.row,
                        self.up.row,
                        alert_active && chip == MetricChip::Net,
                        if chip == MetricChip::Net { self.limit_bar } else { None },
                        &self.spark_down,
                        &screen_snap,
                        self.dark,
                        w.hover_t,
                        false,
                        scale,
                    );
                    if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                        let _ = w.present(dc, pw, ph);
                    }
                }
            }
        } else {
            if self.widgets.len() != target_tbs.len()
                || self
                    .widgets
                    .iter()
                    .zip(&target_tbs)
                    .any(|(w, tb)| !w.alive() || w.floating || w.parent != tb.hwnd || w.chip.is_some())
            {
                self.widgets.clear();
                for tb in &target_tbs {
                    if let Some(w) = Widget::create(false, false, false, Some(tb.hwnd), None) {
                        self.widgets.push(w);
                    }
                }
            }
            for (w, tb) in self.widgets.iter_mut().zip(&target_tbs) {
                if !tb.visible {
                    w.set_visible(false);
                    continue;
                }
                let scale = tb.scale();
                if let Ok((pw, ph)) = renderer.measure(&self.cfg, &chips_list, false, scale, Some(tb.height())) {
                    let Some(slot) = tb.slot(self.cfg.placement, pw, self.cfg.offset) else {
                        dock_no_space |= tb.primary && !tb.buttons.is_empty() || !tb.primary;
                        w.set_visible(false);
                        continue;
                    };
                    w.place_docked(slot);
                    w.set_visible(true);
                    let scene = build_scene(
                        &self.cfg,
                        &chips_list,
                        &self.last_sample,
                        pill_ping,
                        self.down.row,
                        self.up.row,
                        alert_active,
                        self.limit_bar,
                        &self.spark_down,
                        &screen_snap,
                        self.dark,
                        w.hover_t,
                        false,
                        scale,
                    );
                    if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                        let _ = w.present(dc, pw, ph);
                    }
                }
            }
        }

        // Gaming HUD / Performance OSD v2 (click-through, foreground-monitor anchored, DPI-scaled, custom opacity + FPS)
        if self.cfg.show_osd {
            if self.osd.as_ref().is_none_or(|o| !o.alive()) {
                self.osd = Widget::create(true, true, !self.menu_open, None, None);
            }
            if let Some(osd) = self.osd.as_mut() {
                let target_mon = active_osd_monitor_rect(fs_mon.is_some());
                let scale = monitor_scale_for_rect(target_mon).unwrap_or_else(|| {
                    unsafe { GetDpiForWindow(osd.hwnd) }.max(96) as f32 / 96.0
                });
                let speeds = self.last_sample.display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
                let oscene = OsdScene {
                    cfg: &self.cfg,
                    fps: self.last_sample.fps,
                    frametime_ms: self.last_sample.frametime_ms,
                    cpu_pct: self.last_sample.cpu_pct,
                    cpu_temp_c: self.last_sample.cpu_temp_c,
                    gpu_pct: if self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
                        self.last_sample.gpu_pct
                    } else {
                        0.0
                    },
                    gpu_temp_c: self.last_sample.gpu_temp_c,
                    gpu_power_w: self.last_sample.gpu_power_w,
                    ram_used_bytes: self.last_sample.ram_used_bytes,
                    ram_total_bytes: self.last_sample.ram_total_bytes,
                    disk_bps: self.last_sample.disk_read_bps + self.last_sample.disk_write_bps,
                    battery_pct: self.last_sample.measured_battery_pct(),
                    down_bps: speeds[0] as f64,
                    up_bps: speeds[1] as f64,
                    ping_ms: pill_ping,
                    screen_secs: screen_snap.today_secs,
                    focus_active: screen_snap.focus_active,
                    focus_remaining_secs: screen_snap.focus_remaining_secs,
                    dark: true,
                };
                if let Ok((dc, ow, oh)) = renderer.draw_osd(&oscene, scale) {
                    let (ox, oy) = osd_corner_coords(target_mon, self.cfg.osd_corner, ow, oh, scale);
                    let _ = osd.present(dc, ow, oh);
                    osd.place_floating(ox, oy, ow, oh, !self.menu_open, true);
                    osd.set_visible(true);
                    if fs_mon.is_some() && !self.menu_open {
                        osd.reassert_topmost();
                    }
                }
            }
        } else {
            self.osd = None;
        }
        self.dock_no_space = dock_no_space;
        self.last_sample.pill_dock_no_space = u32::from(dock_no_space);
        self.renderer = Some(renderer);
    }

    fn open_studio(&self, page: StudioPage, hud: bool) {
        self.open_studio_target(page, hud, None, None);
    }

    fn open_studio_target(
        &self,
        page: StudioPage,
        hud: bool,
        filter_pid: Option<u32>,
        section: Option<&str>,
    ) {
        if hud {
            unsafe {
                if let Ok(existing) = FindWindowW(None, w!("OmniMeter Command HUD")) {
                    if !existing.is_invalid() && IsWindowVisible(existing).as_bool() {
                        let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                        return;
                    }
                }
            }
            // Dismiss Studio's in-window palette without stealing focus when the Command HUD opens.
            std::thread::spawn(|| {
                let _ = control::request_studio_target(&control::StudioNavRequest {
                    page: StudioPage::Overview,
                    filter_pid: None,
                    section: Some("close_palette".to_string()),
                });
            });
        }
        if !hud {
            unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
            if control::request_studio_target(&control::StudioNavRequest {
                page,
                filter_pid,
                section: section.map(ToString::to_string),
            })
            .is_ok()
            {
                return;
            }
        }
        let studio = sys::studio_exe_path();
        let mut cmd = std::process::Command::new(studio);
        if hud {
            cmd.arg("--hud");
        } else {
            cmd.args(["--page", page.as_str()]);
            if let Some(pid) = filter_pid {
                cmd.args(["--pid", &pid.to_string()]);
            }
            if let Some(sec) = section {
                cmd.args(["--section", sec]);
            }
        }
        let _ = cmd.spawn();
    }

    fn shutdown(&mut self) {
        self.receive_sample();
        self.flush_bucket();
        let (tx, rx) = mpsc::channel();
        if self.writer.send(WriteMsg::Flush(tx)).is_ok()
            && rx.recv_timeout(Duration::from_secs(10)).is_err()
        {
            sys::log("History writer could not confirm the final commit before shutdown");
        }
        self.widgets.clear();
        self.osd = None;
        self.tray.set_visible(false);
        if let Some(bus) = self.bus.as_mut() {
            bus.signal_shutdown();
        }
    }
}

fn read_battery_saver() -> bool {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
        (sps.SystemStatusFlag & 1) != 0
    } else {
        false
    }
}

fn active_fullscreen_monitor() -> Option<RECT> {
    let state = unsafe { SHQueryUserNotificationState() }.ok()?;
    let d3d_or_pres = state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE;
    if !d3d_or_pres && state != QUNS_BUSY {
        return None;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || IsIconic(fg).as_bool() {
            return None;
        }
        let mut cls = [0u16; 48];
        let n = GetClassNameW(fg, &mut cls);
        if n > 0 {
            let name = String::from_utf16_lossy(&cls[..n as usize]);
            if matches!(
                name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return None;
            }
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        if d3d_or_pres {
            return Some(mi.rcMonitor);
        }
        // Only treat QUNS_BUSY as fullscreen when the foreground window actually covers the
        // full monitor bounds (ignoring normal/maximized windows or Focus Assist transitions).
        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return None;
        }
        let r = mi.rcMonitor;
        let w = mi.rcWork;
        let covers_monitor = fg_rect.left <= r.left
            && fg_rect.top <= r.top
            && fg_rect.right >= r.right
            && fg_rect.bottom >= r.bottom;
        let extends_over_taskbar = w.bottom < r.bottom || w.top > r.top || w.left > r.left || w.right < r.right;
        if covers_monitor && (extends_over_taskbar || (GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION.0) == 0) {
            Some(r)
        } else {
            None
        }
    }
}

fn rect_on_monitor(r: RECT, mon: RECT) -> bool {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    cx >= mon.left && cx < mon.right && cy >= mon.top && cy < mon.bottom
}

fn active_osd_monitor_rect(fullscreen: bool) -> RECT {
    unsafe {
        let fg = GetForegroundWindow();
        let mon = if !fg.is_invalid() {
            MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
        } else {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            if fullscreen { mi.rcMonitor } else { mi.rcWork }
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

fn monitor_scale_for_rect(r: RECT) -> Option<f32> {
    let tb = taskbar::enumerate_taskbars().into_iter().find(|&h| {
        let mut tr = RECT::default();
        (unsafe { GetWindowRect(h, &mut tr).is_ok() }) && rect_on_monitor(tr, r)
    });
    tb.map(|h| unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0)
}

fn osd_corner_coords(area: RECT, corner: OsdCorner, w: i32, h: i32, scale: f32) -> (i32, i32) {
    let pad = (18.0 * scale).round() as i32;
    match corner {
        OsdCorner::TopLeft => (area.left + pad, area.top + pad),
        OsdCorner::TopRight => ((area.right - w - pad).max(area.left), area.top + pad),
        OsdCorner::BottomLeft => (area.left + pad, (area.bottom - h - pad).max(area.top)),
        OsdCorner::BottomRight => (
            (area.right - w - pad).max(area.left),
            (area.bottom - h - pad).max(area.top),
        ),
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP_HISTORY_IMPORTED => {
            with(|a| a.load_totals());
            LRESULT(0)
        }
        WM_APP_CLEAR_HISTORY => {
            let titles_only = wp.0 != 0;
            let cleared = with(|a| {
                // Commit pending records before deleting so a subsequent replay cannot
                // bring them back, and leave data intact if storage cannot complete.
                a.flush_bucket();
                let (tx, rx) = mpsc::channel();
                let cleared = a
                    .writer
                    .send(WriteMsg::ClearHistory {
                        titles_only,
                        ack: tx,
                    })
                    .is_ok()
                    && rx
                        .recv_timeout(Duration::from_secs(6))
                        .is_ok_and(|result| result.is_ok());
                if cleared {
                    a.wellbeing.current_context.clear();
                    a.wellbeing.live_windows.clear();
                    if !titles_only {
                        let focus_until = a.wellbeing.focus_until;
                        let focus_total_secs = a.wellbeing.focus_total_secs;
                        a.wellbeing = WellbeingRuntime::new(Local::now());
                        a.wellbeing.focus_until = focus_until;
                        a.wellbeing.focus_total_secs = focus_total_secs;
                        a.load_totals();
                    }
                }
                cleared
            })
            .unwrap_or(false);
            LRESULT(cleared as isize)
        }
        WM_APP_TASKBAR_LAYOUT => {
            with(|a| a.render_all());
            LRESULT(0)
        }
        WM_APP_SAMPLE => {
            with(|a| a.receive_sample());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_TICK => {
            with(|a| a.tick());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            with(|a| {
                if !a.cfg.animations || !a.motion_ok {
                    a.snap_motion();
                    a.render_all();
                    return;
                }
                let now = Instant::now();
                let dt = now.duration_since(a.last_frame).as_secs_f32().clamp(0.0, 0.05);
                a.last_frame = now;
                let heat = a.cfg.heat.clone();
                let eff_dark = a.pill_surface_dark();
                let mut moving = a.down.step(dt, &heat, eff_dark, ink(eff_dark));
                moving |= a.up.step(dt, &heat, eff_dark, ink(eff_dark));
                let goal = if a.hover { 1.0 } else { 0.0 };
                if (a.hover_t - goal).abs() > 0.005 {
                    a.hover_t += (goal - a.hover_t) * (1.0 - (-dt / 0.09).exp());
                    moving = true;
                } else {
                    a.hover_t = goal;
                }
                for w in &mut a.widgets {
                    let wg = if w.hover { 1.0 } else { 0.0 };
                    if (w.hover_t - wg).abs() > 0.005 {
                        w.hover_t += (wg - w.hover_t) * (1.0 - (-dt / 0.09).exp());
                        moving = true;
                    } else {
                        w.hover_t = wg;
                    }
                }
                a.render_all();
                if !moving {
                    a.anim_running = false;
                    let _ = KillTimer(a.hwnd, TIMER_ANIM);
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == HOTKEY_HUD_ID => {
            with(|a| a.open_studio(StudioPage::Overview, true));
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == HOTKEY_OSD_ID => {
            let _ = PostMessageW(hwnd, WM_APP_TOGGLE_OSD, WPARAM(0), LPARAM(0));
            LRESULT(0)
        }
        WM_APP_TRAY => {
            match (lp.0 & 0xFFFF) as u32 {
                NIN_SELECT | NIN_KEYSELECT => {
                    with(|a| a.open_studio(StudioPage::Overview, true));
                }
                NIN_BALLOONUSERCLICK => {
                    with(|a| {
                        if let Some((page, section)) = a.tray.take_balloon_target() {
                            a.open_studio_target(page, false, None, section);
                        }
                    });
                }
                WM_CONTEXTMENU => {
                    let x = wp.0 as u16 as i16 as i32;
                    let y = (wp.0 >> 16) as u16 as i16 as i32;
                    show_context_menu(hwnd, Some(POINT { x, y }));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_WIDGET => {
            let src_hwnd = HWND(lp.0 as *mut _);
            match wp.0 {
                widget::EV_HOVER_ON | widget::EV_HOVER_OFF => with(|a| {
                    let on = wp.0 == widget::EV_HOVER_ON;
                    if let Some(w) = a.widgets.iter_mut().find(|w| w.hwnd == src_hwnd) {
                        w.hover = on;
                    }
                    a.hover = a.widgets.iter().any(|w| w.hover);
                    if a.cfg.animations && a.motion_ok {
                        a.start_anim();
                    } else {
                        a.snap_motion();
                    }
                    a.render_all();
                }),
                widget::EV_DESTROYED => with(|a| {
                    a.widgets.retain(|w| w.hwnd != src_hwnd);
                    a.hover = a.widgets.iter().any(|w| w.hover);
                }),
                widget::EV_DPI_CHANGED => with(|a| a.render_all()),
                widget::EV_DOUBLE_CLICK => with(|a| {
                    let chip = a.widgets.iter().find(|w| w.hwnd == src_hwnd).and_then(|w| w.chip);
                    let page = match chip {
                        Some(MetricChip::Ping) => StudioPage::Diagnostics,
                        Some(MetricChip::Cpu | MetricChip::Ram | MetricChip::Gpu | MetricChip::Disk | MetricChip::Battery) => StudioPage::Hardware,
                        _ => StudioPage::Overview,
                    };
                    a.open_studio(page, false);
                }),
                widget::EV_SINGLE_CLICK => with(|a| {
                    let chip = a.widgets.iter().find(|w| w.hwnd == src_hwnd).and_then(|w| w.chip);
                    match a.cfg.pill_click_action {
                        PillClickAction::HudOnSingleStudioOnDouble | PillClickAction::InstantHud => {
                            a.open_studio(StudioPage::Overview, true);
                        }
                        PillClickAction::InstantStudio => {
                            let page = match chip {
                                Some(MetricChip::Ping) => StudioPage::Diagnostics,
                                Some(MetricChip::Cpu | MetricChip::Ram | MetricChip::Gpu | MetricChip::Disk | MetricChip::Battery) => StudioPage::Hardware,
                                _ => StudioPage::Overview,
                            };
                            a.open_studio(page, false);
                        }
                        PillClickAction::CycleMetric => {
                            let original = a.cfg.clone();
                            if a.cfg.chips.len() > 1 {
                                a.cfg.chips.rotate_left(1);
                            } else {
                                const ORDER: [MetricChip; 7] = [
                                    MetricChip::Net,
                                    MetricChip::Cpu,
                                    MetricChip::Ram,
                                    MetricChip::Gpu,
                                    MetricChip::Ping,
                                    MetricChip::Disk,
                                    MetricChip::Battery,
                                ];
                                let cur = a.cfg.chips.first().copied().unwrap_or(MetricChip::Net);
                                let next = ORDER
                                    .iter()
                                    .position(|&c| c == cur)
                                    .map_or(MetricChip::Net, |i| ORDER[(i + 1) % ORDER.len()]);
                                a.cfg.chips = vec![next];
                            }
                            if let Ok(saved) = config::save_changes(&original, &a.cfg) {
                                a.cfg = saved;
                                a.cfg_mtime = std::fs::metadata(config::config_path())
                                    .ok()
                                    .and_then(|m| m.modified().ok());
                            }
                            a.render_all();
                        }
                    }
                }),
                widget::EV_RIGHT_CLICK => {
                    show_context_menu(hwnd, None);
                    Some(())
                }
                widget::EV_MOVED => with(|a| {
                    if let Some(w) = a.widgets.iter().find(|w| w.hwnd == src_hwnd).or(a.widgets.first()) {
                        if w.floating {
                            let r = w.screen_rect();
                            let original=a.cfg.clone();
                            if let Some(chip) = w.chip {
                                a.cfg.separate_positions.insert(chip.key().to_string(), (r.left, r.top));
                            } else {
                                a.cfg.floating_pos = Some((r.left, r.top));
                            }
                            a.persist_settings(&original);
                        }
                    }
                }),
                _ => None,
            };
            LRESULT(0)
        }
        WM_APP_ALERT_CLICK => {
            with(|a| {
                if let Some((page, section)) = tray::decode_alert_target(wp, lp) {
                    a.open_studio_target(page, false, None, section);
                }
            });
            LRESULT(0)
        }
        WM_APP_RELOAD => {
            with(|a| {
                a.reload_cfg_from_disk(wp.0 != 0);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_START_FOCUS => {
            with(|a| {
                let mins = (wp.0 as u32).clamp(1, 240);
                a.wellbeing.focus_total_secs = mins.saturating_mul(60);
                a.wellbeing.focus_until =
                    Some(Instant::now() + Duration::from_secs(u64::from(a.wellbeing.focus_total_secs)));
                a.sampler.request(&a.cfg);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_STOP_FOCUS => {
            with(|a| {
                a.wellbeing.focus_until = None;
                a.wellbeing.focus_total_secs = 0;
                a.sampler.request(&a.cfg);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_TOGGLE_TRACKING => {
            with(|a| {
                let original = a.cfg.clone();
                let mut edited = original.clone();
                edited.wellbeing.paused = !edited.wellbeing.paused;
                if config::save_changes(&original, &edited).is_ok() {
                    a.reload_cfg_from_disk(false);
                    a.sampler.request(&a.cfg);
                    a.render_all();
                }
            });
            LRESULT(0)
        }
        WM_APP_TOGGLE_OSD => {
            with(|a| {
                let original=a.cfg.clone();
                a.cfg.show_osd = !a.cfg.show_osd;
                a.persist_settings(&original);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_TEST_ALERT => {
            with(|a| {
                let sample = a.last_sample;
                let line1 = format!(
                    "CPU {:.0}% ({:.0}°C) · GPU {:.0}%",
                    sample.cpu_pct,
                    sample.cpu_temp_c.max(0.0),
                    sample.gpu_pct,
                );
                let line2 = format!(
                    "Ping {:.0} ms · Target {}",
                    sample.ping_ms,
                    a.cfg.ping_target,
                );
                a.tray.notify_card(
                    "Telemetry Health Check",
                    &line1,
                    &line2,
                    "Diagnostics · Monitoring Preview",
                    "Open Monitoring",
                    (
                        ToastStyle::Telemetry,
                        (StudioPage::Settings, Some("monitoring")),
                    ),
                );
            });
            LRESULT(0)
        }
        WM_APP_QUIT | WM_CLOSE => {
            with(|a| a.shutdown());
            let _ = WTSUnRegisterSessionNotification(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with(|a| a.render_all());
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            with(|a| {
                let prev = (a.dark, a.apps_dark);
                a.dark = sys::taskbar_is_dark();
                a.apps_dark = sys::apps_are_dark();
                a.motion_ok = sys::windows_animations_enabled();
                sys::set_menu_theme(a.apps_dark);
                if (a.dark, a.apps_dark) != prev || !a.cfg.animations || !a.motion_ok {
                    a.snap_motion();
                }
                a.render_all();
            });
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE_U => {
            with(|a| {
                if wp.0 == WTS_SESSION_LOCK_U {
                    a.session_locked = true;
                } else if wp.0 == WTS_SESSION_UNLOCK_U {
                    a.session_locked = false;
                    a.sampler.refresh = true;
                }
                a.update_throttle();
                a.render_all();
            });
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMSUSPEND_U => {
            with(|a| {
                a.flush_bucket();
                a.throttled.store(true, Ordering::Release);
            });
            LRESULT(1)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            with(|a| {
                a.spark_down.clear();
                a.last_frame = Instant::now();
                a.sampler.refresh = true;
                a.battery_saver = read_battery_saver();
                a.update_throttle();
                a.render_all();
            });
            LRESULT(1)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize => {
            with(|a| {
                a.battery_saver = read_battery_saver();
                a.update_throttle();
            });
            LRESULT(1)
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with(|a| {
                a.widgets.clear();
                a.tray.recreate(a.cfg.show_tray_icon);
                a.render_all();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn show_context_menu(hwnd: HWND, anchor: Option<POINT>) {
    let Some((mut cfg, shortcut_registered, osd_shortcut_registered, focus_active)) = with(|a| {
        a.menu_open = true;
        for w in &mut a.widgets {
            w.suspend_topmost();
        }
        if let Some(o) = a.osd.as_mut() {
            o.suspend_topmost();
        }
        (
            a.cfg.clone(),
            a.palette_shortcut_registered,
            a.osd_shortcut_registered,
            a.wellbeing.focus_until.is_some_and(|u| u > Instant::now()),
        )
    }) else {
        return;
    };
    let original=cfg.clone();
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            with(|a| {
                a.menu_open = false;
                a.render_all();
            });
            return;
        };
        let add_to = |parent: HMENU, id: u32, label: &str, checked: Option<bool>| {
            let w = sys::wide(&i18n::tr(label));
            let flags = match checked {
                Some(true) => MF_STRING | MF_CHECKED,
                Some(false) => MF_STRING | MF_UNCHECKED,
                None => MF_STRING,
            };
            let _ = AppendMenuW(parent, flags, id as usize, PCWSTR(w.as_ptr()));
        };
        let add_sub = |parent: HMENU, label: &str| -> Option<HMENU> {
            let sub = CreatePopupMenu().ok()?;
            let w = sys::wide(&i18n::tr(label));
            let _ = AppendMenuW(parent, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
            Some(sub)
        };

        add_to(menu, 2, "Command Palette", None);
        if (cfg.palette_shortcut != PaletteShortcut::Off && !shortcut_registered)
            || (cfg.osd_shortcut != OsdShortcut::Off && !osd_shortcut_registered)
        {
            add_to(menu, 17, "Shortcut unavailable", None);
        }
        add_to(menu, 1, "Open Studio", None);
        add_to(menu, 14, "Open Pill Studio", None);

        if let Some(sub_pages) = add_sub(menu, "Go to page") {
            add_to(sub_pages, 10, "Live Monitor", None);
            add_to(sub_pages, 11, "Apps && Processes", None);
            add_to(sub_pages, 16, "System && Health", None);
            add_to(sub_pages, 12, "Usage History", None);
            add_to(sub_pages, 18, "Screen Time", None);
            add_to(sub_pages, 13, "Network && Ping", None);
            add_to(sub_pages, 14, "Pill Studio", None);
            add_to(sub_pages, 15, "Preferences", None);
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        if focus_active {
            add_to(menu, 8, "Stop Focus Session", None);
        } else {
            add_to(menu, 8, "Start Focus Session", None);
        }
        add_to(menu, 4, "Pause Screen Time Tracking", Some(cfg.wellbeing.paused));

        let pill_menu = add_sub(menu, "Pill quick settings").unwrap_or(menu);
        if let Some(sub_chips) = add_sub(pill_menu, "Visible metrics") {
            let chip_items = [
                (20u32, "Network Throughput", config::MetricChip::Net),
                (21u32, "ICMP Ping / Jitter", config::MetricChip::Ping),
                (22u32, "CPU Utilization", config::MetricChip::Cpu),
                (23u32, "Memory Usage", config::MetricChip::Ram),
                (24u32, "GPU Telemetry", config::MetricChip::Gpu),
                (25u32, "Disk Throughput", config::MetricChip::Disk),
                (26u32, "Battery / Power", config::MetricChip::Battery),
                (27u32, "Screen Time / Focus", config::MetricChip::Focus),
            ];
            for (id, label, chip) in chip_items {
                add_to(sub_chips, id, label, Some(cfg.chips.contains(&chip)));
            }
        }

        if let Some(sub_place) = add_sub(pill_menu, "Placement") {
            add_to(sub_place, 30, "Taskbar Right", Some(cfg.placement == Placement::TaskbarRight));
            add_to(sub_place, 31, "Taskbar Left", Some(cfg.placement == Placement::TaskbarLeft));
            add_to(sub_place, 32, "Floating Desk Gadget", Some(cfg.placement == Placement::Floating));
        }

        if let Some(sub_units) = add_sub(pill_menu, "Speed & data units") {
            let bytes_lbl = if cfg.limits.decimal_gb {
                "Bytes per second (KB/s, MB/s)"
            } else {
                "Bytes per second (KiB/s, MiB/s)"
            };
            add_to(sub_units, 40, bytes_lbl, Some(cfg.unit == format::UnitMode::Bytes));
            add_to(sub_units, 41, "Bits per second (Kbps, Mbps)", Some(cfg.unit == format::UnitMode::Bits));
            let _ = AppendMenuW(sub_units, MF_SEPARATOR, 0, None);
            add_to(sub_units, 42, "Decimal GB / MB / KB (1000³)", Some(cfg.limits.decimal_gb));
            add_to(sub_units, 43, "Binary GiB / MiB / KiB (1024³)", Some(!cfg.limits.decimal_gb));
        }

        add_to(pill_menu, 6, "Separate pills", Some(cfg.pill_grouping == PillGrouping::Separate));
        if cfg.placement == Placement::Floating {
            add_to(pill_menu, 7, "Always on top", Some(cfg.floating_always_on_top));
        } else {
            add_to(pill_menu, 5, "Show on all taskbars", Some(cfg.multi_monitor == MultiMonitorMode::AllTaskbars));
        }
        add_to(menu, 3, "Desktop Performance Overlay", Some(cfg.show_osd));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add_to(menu, 9, "Exit OmniMeter", None);

        let pt = anchor.filter(|point| (point.x, point.y) != (-1, -1)).unwrap_or_else(|| {
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            cursor
        });
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        with(|a| {
            a.menu_open = false;
            a.render_all();
        });

        let mut dirty_cfg = false;
        match cmd.0 as u32 {
            1 => {
                with(|a| a.open_studio(StudioPage::Overview, false));
            }
            2 => {
                with(|a| a.open_studio(StudioPage::Overview, true));
            }
            10 => {
                with(|a| a.open_studio(StudioPage::Overview, false));
            }
            11 => {
                with(|a| a.open_studio(StudioPage::Activity, false));
            }
            12 => {
                with(|a| a.open_studio(StudioPage::History, false));
            }
            13 => {
                with(|a| a.open_studio(StudioPage::Diagnostics, false));
            }
            14 => {
                with(|a| a.open_studio(StudioPage::Designer, false));
            }
            15 => {
                with(|a| a.open_studio(StudioPage::Settings, false));
            }
            18 => {
                with(|a| a.open_studio(StudioPage::ScreenTime, false));
            }
            17 => {
                with(|a| a.open_studio_target(StudioPage::Settings, false, None, Some("general")));
            }
            4 => {
                let _ = PostMessageW(hwnd, WM_APP_TOGGLE_TRACKING, WPARAM(0), LPARAM(0));
            }
            8 => {
                if focus_active {
                    let _ = PostMessageW(hwnd, WM_APP_STOP_FOCUS, WPARAM(0), LPARAM(0));
                } else {
                    let mins = cfg.wellbeing.focus_minutes.clamp(1, 240);
                    let _ = PostMessageW(hwnd, WM_APP_START_FOCUS, WPARAM(mins as usize), LPARAM(0));
                }
            }
            id @ 20..=27 => {
                let chip = match id {
                    20 => config::MetricChip::Net,
                    21 => config::MetricChip::Ping,
                    22 => config::MetricChip::Cpu,
                    23 => config::MetricChip::Ram,
                    24 => config::MetricChip::Gpu,
                    25 => config::MetricChip::Disk,
                    26 => config::MetricChip::Battery,
                    _ => config::MetricChip::Focus,
                };
                if let Some(pos) = cfg.chips.iter().position(|c| *c == chip) {
                    if cfg.chips.len() > 1 {
                        cfg.chips.remove(pos);
                    }
                } else {
                    cfg.chips.push(chip);
                }
                dirty_cfg = true;
            }
            30 => {
                cfg.placement = Placement::TaskbarRight;
                dirty_cfg = true;
            }
            31 => {
                cfg.placement = Placement::TaskbarLeft;
                dirty_cfg = true;
            }
            32 => {
                cfg.placement = Placement::Floating;
                dirty_cfg = true;
            }
            40 => {
                cfg.unit = format::UnitMode::Bytes;
                dirty_cfg = true;
            }
            41 => {
                cfg.unit = format::UnitMode::Bits;
                dirty_cfg = true;
            }
            42 => {
                cfg.limits.decimal_gb = true;
                dirty_cfg = true;
            }
            43 => {
                cfg.limits.decimal_gb = false;
                dirty_cfg = true;
            }
            3 => {
                let _ = PostMessageW(hwnd, WM_APP_TOGGLE_OSD, WPARAM(0), LPARAM(0));
            }
            6 => {
                cfg.pill_grouping = if cfg.pill_grouping == PillGrouping::Separate {
                    PillGrouping::Unified
                } else {
                    PillGrouping::Separate
                };
                dirty_cfg = true;
            }
            7 => {
                cfg.floating_always_on_top = !cfg.floating_always_on_top;
                dirty_cfg = true;
            }
            5 => {
                cfg.multi_monitor = if cfg.multi_monitor == MultiMonitorMode::AllTaskbars {
                    MultiMonitorMode::PrimaryOnly
                } else {
                    MultiMonitorMode::AllTaskbars
                };
                dirty_cfg = true;
            }
            16 => { with(|a| a.open_studio(StudioPage::Hardware, false)); }
            9 => {
                let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
        if dirty_cfg {
            match config::save_changes(&original,&cfg) {
                Ok(_) => { let _ = PostMessageW(hwnd, WM_APP_RELOAD, WPARAM(0), LPARAM(0)); }
                Err(error) => sys::log(&format!("Settings were not saved: {error}")),
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--quit") {
        let _ = control::send_command(&ControlCommand::QuitAll);
        if let Some(h) = main_window() {
            unsafe {
                let _ = PostMessageW(h, WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_USER_MODEL_ID));
        sys::register_aumid();

        let lock = HSTRING::from(format!("Local\\OmniMeter.Agent{}", instance_suffix()));
        let _mutex = CreateMutexW(None, true, &lock);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !args.iter().any(|a| a == "--background") {
                let _ = control::send_command(&control::open_studio_cmd(StudioPage::Overview, false));
            }
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(main_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(main_class().as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        widget::register_class();
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            main_class(),
            w!("OmniMeter Agent"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

        let first_run = !config::exists();
        let cfg = config::load();
        if first_run {
            let _ = config::save(&cfg);
        }
        sys::set_autostart(cfg.start_with_windows);
        STATE.with(|s| *s.borrow_mut() = Some(Agent::new(hwnd, cfg)));

        let hwnd_raw = hwnd.0 as isize;
        control::spawn_server(move |cmd| match cmd {
            ControlCommand::Ping => ControlReply::ok("pong"),
            ControlCommand::ClearHistory { titles_only } => {
                let result = SendMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_CLEAR_HISTORY,
                    WPARAM(titles_only as usize),
                    LPARAM(0),
                );
                if result.0 != 0 {
                    ControlReply::ok("Cleared requested history")
                } else {
                    ControlReply::err("Could not confirm that history was cleared")
                }
            }
            ControlCommand::HistoryImported => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_HISTORY_IMPORTED, WPARAM(0), LPARAM(0));
                ControlReply::ok("refreshing history totals")
            }
            ControlCommand::ReloadConfig { history_changed } => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_RELOAD, WPARAM(history_changed as usize), LPARAM(0));
                ControlReply::ok("reloading")
            }
            ControlCommand::OpenStudio {
                page,
                hud,
                filter_pid,
                section,
            } => {
                if !hud
                    && control::request_studio_target(&control::StudioNavRequest {
                        page: StudioPage::from_name(&page),
                        filter_pid,
                        section: section.clone(),
                    })
                    .is_ok()
                {
                    return ControlReply::ok("Focused running Studio");
                }
                let studio = sys::studio_exe_path();
                let mut p = std::process::Command::new(studio);
                if hud {
                    p.arg("--hud");
                } else {
                    p.args(["--page", &page]);
                    if let Some(pid) = filter_pid {
                        p.args(["--pid", &pid.to_string()]);
                    }
                    if let Some(sec) = section {
                        p.args(["--section", &sec]);
                    }
                }
                match p.spawn() {
                    Ok(_) => ControlReply::ok("Studio launch requested"),
                    Err(e) => ControlReply::err(format!("Could not launch Studio: {e}")),
                }
            }
            ControlCommand::TrimStandbyRam => {
                let reclaimed = memory::trim_working_sets();
                let dec = config::load().limits.decimal_gb;
                ControlReply {
                    ok: true,
                    message: format!("Available memory change after trim: {}", format::bytes_with_unit(reclaimed, dec)),
                    reclaimed_bytes: reclaimed,
                }
            }
            ControlCommand::ToggleOsd => {
                let original=config::load();
                let mut edited=original.clone();
                edited.show_osd = !edited.show_osd;
                let msg = if edited.show_osd {
                    "Desktop Performance Overlay enabled"
                } else {
                    "Desktop Performance Overlay disabled"
                };
                match config::save_changes(&original,&edited) {
                    Ok(_) => {
                        let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_RELOAD, WPARAM(0), LPARAM(0));
                        ControlReply::ok(msg)
                    }
                    Err(error) => ControlReply::err(format!("OSD setting was not saved: {error}")),
                }
            }
            ControlCommand::ForceAdapterRefresh => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_RELOAD, WPARAM(0), LPARAM(0));
                ControlReply::ok("Adapter refresh requested")
            }
            ControlCommand::TestAlert => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_TEST_ALERT, WPARAM(0), LPARAM(0));
                ControlReply::ok("Alert requested")
            }
            ControlCommand::StartFocus { minutes } => {
                let mins = minutes.clamp(1, 240);
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_START_FOCUS, WPARAM(mins as usize), LPARAM(0));
                ControlReply::ok(format!("Focus session started ({mins}m)"))
            }
            ControlCommand::StopFocus => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_STOP_FOCUS, WPARAM(0), LPARAM(0));
                ControlReply::ok("Focus session stopped")
            }
            ControlCommand::ToggleScreenTracking => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_TOGGLE_TRACKING, WPARAM(0), LPARAM(0));
                ControlReply::ok("Screen Time tracking toggled")
            }
            ControlCommand::QuitAll => {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_QUIT, WPARAM(0), LPARAM(0));
                ControlReply::ok("quitting")
            }
        });

        SetTimer(hwnd, TIMER_TICK, 1000, None);
        with(|a| a.tick());
        if !args.iter().any(|a| a == "--background") {
            with(|a| a.open_studio(StudioPage::Overview, false));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.with(|s| *s.borrow_mut() = None);
    }
}

fn is_hour_in_window(hour: u8, start: u8, end: u8) -> bool {
    if start == end {
        false
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

fn pick_top_cpu_app(live: &[omnimeter_ipc::shm::LiveApp]) -> Option<(u32, String, f32)> {
    live.iter()
        .filter(|a| a.cpu_pct.is_finite() && a.cpu_pct >= 0.5)
        .max_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct))
        .map(|a| {
            let name = a.key.rsplit(['\\', '/']).next().unwrap_or(&a.key).to_string();
            (a.pid, name, a.cpu_pct)
        })
}

#[cfg(test)]
mod tests {
    use super::{
        is_hour_in_window, pick_top_cpu_app, Config, LiveWindowApp, Local, WellbeingRuntime,
    };
    use omnimeter_ipc::shm::LiveApp;

    #[test]
    fn screen_snapshot_keeps_window_titles_private_when_capture_is_off() {
        let mut wellbeing = WellbeingRuntime::new(Local::now());
        wellbeing.current_app_name = "Demo browser".into();
        wellbeing.current_context = "Private title".into();
        wellbeing.live_windows.push(LiveWindowApp {
            app_name: "Demo browser".into(),
            context: "Private title".into(),
            ..Default::default()
        });
        let mut config = Config::default();

        let snapshot = wellbeing.snapshot(&config, false);
        assert!(snapshot.fg_context.is_empty());
        assert!(snapshot.live_windows[0].context.is_empty());
        assert_eq!(snapshot.live_windows[0].app_name, "Demo browser");

        config.wellbeing.track_window_context = true;
        assert_eq!(
            wellbeing.snapshot(&config, false).fg_context,
            "Private title"
        );
        let locked = wellbeing.snapshot(&config, true);
        assert!(locked.tracking_paused);
        assert!(locked.fg_context.is_empty() && locked.live_windows.is_empty());
    }

    #[test]
    fn hour_window_wraps_overnight_cleanly() {
        assert!(is_hour_in_window(23, 22, 6));
        assert!(is_hour_in_window(0, 22, 6));
        assert!(is_hour_in_window(5, 22, 6));
        assert!(!is_hour_in_window(6, 22, 6));
        assert!(!is_hour_in_window(14, 22, 6));
        assert!(is_hour_in_window(10, 9, 17));
        assert!(!is_hour_in_window(17, 9, 17));
        assert!(!is_hour_in_window(12, 8, 8));
    }

    #[test]
    fn cpu_alert_picks_highest_cpu_app_not_highest_bandwidth() {
        let live = vec![
            LiveApp {
                key: r"C:\Apps\downloader.exe".into(),
                pid: 101,
                down_bps: 50_000_000.0,
                disk_bps: 20_000_000.0,
                cpu_pct: 0.4,
                ..Default::default()
            },
            LiveApp {
                key: r"C:\Dev\rustc.exe".into(),
                pid: 202,
                cpu_pct: 64.5,
                ..Default::default()
            },
        ];
        assert_eq!(
            pick_top_cpu_app(&live),
            Some((202, "rustc.exe".to_string(), 64.5))
        );
    }
}
