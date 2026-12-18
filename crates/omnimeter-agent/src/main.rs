//! omnimeter.exe: Always-running multi-metric background agent (~12-15 MB).
//!
//! Responsibilities:
//! * Samples Network, CPU, RAM, GPU, Storage, Battery, Ping/Wi-Fi every 1s.
//! * Renders multi-monitor taskbar pills + optional floating OSD overlay.
//! * Publishes to Local\OmniMeter.Bus.v15 and persists TSDB v2 records to telemetry.db.
//! * Listens on Named Pipe \\.\pipe\OmniMeter.Control.v1 and configurable palette hotkey.

#![windows_subsystem = "windows"]

use omnimeter_agent::apps;
mod render;
mod sampling;
mod scene;
mod taskbar;
mod telemetry;
mod tray;
mod wellbeing;
mod widget;
mod win_loop;

use chrono::Local;
use omnimeter_core::anim::Track;
use omnimeter_core::config::{
    self, Config, OsdShortcut, PaletteShortcut, PillClickAction, Placement,
};
use omnimeter_core::sys::{self, APP_USER_MODEL_ID};
use omnimeter_core::{format, i18n, limits};
use omnimeter_ipc::control::{self, ControlCommand, ControlReply};
use omnimeter_ipc::instance_suffix;
use omnimeter_ipc::shm::{BusWriter, ChassisKind, LiveApp, StudioPage, TelemetrySample};
use omnimeter_sensors::{memory, probe};
use omnimeter_storage::{self as tsdb, MinuteRecord, WriteMsg};
use render::PillRenderer;
use scene::{ink, read_battery_saver};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use taskbar::SharedTaskbars;
use telemetry::Totals;
use tray::Tray;
use wellbeing::WellbeingRuntime;
use widget::Widget;
use win_loop::main_proc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_RELOAD: u32 = WM_APP + 2;
pub const WM_APP_QUIT: u32 = WM_APP + 3;
pub const WM_APP_WIDGET: u32 = WM_APP + 4;
pub const WM_APP_TOGGLE_OSD: u32 = WM_APP + 5;
pub const WM_APP_TEST_ALERT: u32 = WM_APP + 6;
pub const WM_APP_ALERT_CLICK: u32 = WM_APP + 14;
pub(crate) const WM_APP_HISTORY_IMPORTED: u32 = WM_APP + 12;
pub(crate) const WM_APP_FLUSH_NOW: u32 = WM_APP + 24;
pub(crate) const WM_APP_CLEAR_DONE: u32 = WM_APP + 25;
pub(crate) const WM_APP_RESYNC_ADAPTERS: u32 = WM_APP + 26;
pub(crate) const WM_APP_TOGGLE_PRIVACY_PAUSE: u32 = WM_APP + 27;
pub(crate) const WM_APP_SAMPLE: u32 = WM_APP + 7;
pub(crate) const WM_APP_START_FOCUS: u32 = WM_APP + 8;
pub(crate) const WM_APP_STOP_FOCUS: u32 = WM_APP + 9;
pub(crate) const WM_APP_TOGGLE_TRACKING: u32 = WM_APP + 10;
pub(crate) const WM_APP_TASKBAR_LAYOUT: u32 = WM_APP + 13;
pub(crate) const TIMER_TICK: usize = 1;
pub(crate) const TIMER_ANIM: usize = 2;
pub(crate) const HOTKEY_HUD_ID: i32 = 1001;
pub(crate) const HOTKEY_OSD_ID: i32 = 1002;
pub(crate) const WM_WTSSESSION_CHANGE_U: u32 = 0x02B1;
pub(crate) const WTS_SESSION_LOCK_U: usize = 0x7;
pub(crate) const WTS_SESSION_UNLOCK_U: usize = 0x8;
pub(crate) const PBT_APMSUSPEND_U: usize = 0x0004;
pub(crate) const NIN_SELECT: u32 = WM_USER;
pub(crate) const NIN_KEYSELECT: u32 = WM_USER + 1;
pub(crate) const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    pub(crate) static STATE: RefCell<Option<Agent>> = const { RefCell::new(None) };
}

pub(crate) fn with<R>(f: impl FnOnce(&mut Agent) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn main_class() -> &'static HSTRING {
    static CLS: std::sync::OnceLock<HSTRING> = std::sync::OnceLock::new();
    CLS.get_or_init(|| format!("OmniMeter.Agent{}", instance_suffix()).into())
}

fn main_window() -> Option<HWND> {
    unsafe {
        FindWindowW(main_class(), None)
            .ok()
            .filter(|h| !h.is_invalid())
    }
}

pub(crate) enum ConfigSaveMsg {
    Save(Box<Config>, Box<Config>),
    Flush(mpsc::Sender<()>),
}

pub(crate) struct Agent {
    pub(crate) hwnd: HWND,
    pub(crate) cfg: Config,
    pub(crate) cfg_mtime: Option<std::time::SystemTime>,
    pub(crate) cfg_save_tx: mpsc::Sender<ConfigSaveMsg>,
    pub(crate) cfg_save_pending: Arc<AtomicUsize>,
    pub(crate) sampler: sampling::Sampler,
    pub(crate) probe_target: Arc<Mutex<String>>,
    pub(crate) throttled: Arc<AtomicBool>,
    pub(crate) hw_policy: Arc<AtomicU8>,
    pub(crate) probe_mode: Arc<AtomicU8>,
    pub(crate) session_locked_atomic: Arc<AtomicBool>,
    pub(crate) writer: tsdb::HistoryWriter,
    pub(crate) pending_writes: VecDeque<WriteMsg>,
    pub(crate) bus: Option<BusWriter>,
    pub(crate) renderer: Option<PillRenderer>,
    pub(crate) taskbars: SharedTaskbars,
    pub(crate) docked_active: Arc<AtomicBool>,
    pub(crate) oem_charge_limit_pct: u32,
    pub(crate) chassis_kind: ChassisKind,
    pub(crate) widgets: Vec<Widget>,
    pub(crate) osd: Option<Widget>,
    pub(crate) flyout: Option<Widget>,
    pub(crate) tray: Tray,
    pub(crate) hover: bool,
    pub(crate) hover_t: f32,
    pub(crate) menu_open: bool,
    pub(crate) dark: bool,
    pub(crate) apps_dark: bool,
    pub(crate) motion_ok: bool,
    pub(crate) anim_running: bool,
    pub(crate) last_frame: Instant,
    pub(crate) last_bucket_flush: Instant,
    pub(crate) down: Track,
    pub(crate) up: Track,
    pub(crate) spark_down: VecDeque<f32>,
    pub(crate) osd_frametimes: VecDeque<f32>,
    pub(crate) last_sample: TelemetrySample,
    pub(crate) last_probe: probe::ProbeStatus,
    pub(crate) last_live_apps: Vec<LiveApp>,
    pub(crate) dock_no_space: bool,
    pub(crate) bucket: MinuteRecord,
    pub(crate) minute_apps: std::collections::HashMap<String, tsdb::AppDelta>,
    pub(crate) ping_samples: Vec<f32>,
    pub(crate) last_probe_attempt: u64,
    pub(crate) recent_ping: Option<(u64, u64, f32)>,
    pub(crate) cpu_sum: f32,
    pub(crate) cpu_samples: u32,
    pub(crate) temp_samples: u32,
    pub(crate) dns_sum: f32,
    pub(crate) dns_samples: u32,
    pub(crate) loss_sum: f32,
    pub(crate) loss_samples: u32,
    pub(crate) bat_discharge_sum_w: f32,
    pub(crate) bat_discharge_samples: u32,
    pub(crate) bat_last_sample: Option<tsdb::BatterySample>,
    pub(crate) custom_period_before: Option<(u32, String, (u64, u64))>,
    pub(crate) network_key: String,
    pub(crate) os_metered: bool,
    pub(crate) network_is_wifi: bool,
    pub(crate) net_today: (u64, u64),
    pub(crate) net_period_before: (u64, u64),
    pub(crate) net_period_meta: Option<(String, u32, String)>,
    pub(crate) daily_baseline_bytes: Option<(u64, usize)>,
    pub(crate) daily_baseline_day: String,
    pub(crate) daily_anomaly_alerted_day: String,
    pub(crate) last_outage_probe_attempt: u64,
    pub(crate) active_outage_miss_streak: u32,
    pub(crate) active_outage_start: Option<i64>,
    pub(crate) active_outage_target: String,
    pub(crate) sleep_snapshot: Option<(i64, u32, f32)>,
    pub(crate) sleep_resume_pending: bool,
    pub(crate) idle_bg_secs: u32,
    pub(crate) idle_bg_app_bytes: HashMap<String, u64>,
    pub(crate) totals: Totals,
    pub(crate) wellbeing: WellbeingRuntime,
    pub(crate) notified: limits::Notified,
    pub(crate) limit_bar: Option<f32>,
    pub(crate) alert_cooldowns: HashMap<&'static str, Instant>,
    pub(crate) alert_active_until: Option<Instant>,
    pub(crate) last_alert_tick: Option<Instant>,
    pub(crate) high_cpu_secs: u32,
    pub(crate) battery_high_latched: bool,
    pub(crate) battery_low_latched: bool,
    pub(crate) app_hour_key: i64,
    pub(crate) app_hour_totals: std::collections::HashMap<String, u64>,
    pub(crate) app_hour_alerted: std::collections::HashSet<String>,
    pub(crate) palette_shortcut_registered: bool,
    pub(crate) osd_shortcut_registered: bool,
    pub(crate) session_locked: bool,
    pub(crate) battery_saver: bool,
    pub(crate) ticks: u64,
    pub(crate) last_maint_check: Instant,
    pub(crate) maint_busy: Arc<AtomicBool>,
    pub(crate) label: (String, String),
    pub(crate) demo: bool,
}

pub(crate) fn should_resync_sampler(previous: &Config, current: &Config) -> bool {
    previous.connection != current.connection
        || previous.ping_target != current.ping_target
        || previous.ping_gateway != current.ping_gateway
        || previous.preferred_gpu != current.preferred_gpu
}

impl Agent {
    fn new(hwnd: HWND, mut cfg: Config, writer: tsdb::HistoryWriter) -> Self {
        i18n::configure(&mut cfg.language);
        let probe_target = Arc::new(Mutex::new(cfg.ping_target.clone()));
        let gateway_ip = Arc::new(Mutex::new(String::new()));
        let throttled = Arc::new(AtomicBool::new(false));
        let hw_policy = Arc::new(AtomicU8::new(cfg.operating_mode.as_u8() & 0b11));
        let probe_mode = Arc::new(AtomicU8::new(cfg.operating_mode.as_u8()));
        let session_locked_atomic = Arc::new(AtomicBool::new(false));
        let probe_state = probe::spawn_probe_with_policy(
            probe_target.clone(),
            gateway_ip.clone(),
            Arc::clone(&probe_mode),
        );
        let _ = writer.send(WriteMsg::Prune {
            keep_days: cfg.keep_minutes_days,
            hourly_days: cfg.hourly_retention_days,
            context_days: cfg.wellbeing.context_retention_days,
        });
        let now = Local::now();
        let demo = std::env::var_os("OMNIMETER_DEMO").is_some();
        let docked_active = Arc::new(AtomicBool::new(cfg.placement != Placement::Floating));
        widget::set_wait_double_click(
            cfg.pill_click_action == PillClickAction::HudOnSingleStudioOnDouble,
        );
        let _ = std::thread::Builder::new()
            .name("omnimeter-toast-prewarm".into())
            .spawn(tray::prewarm_toast_logos);
        let (cfg_save_tx, cfg_save_rx) = mpsc::channel::<ConfigSaveMsg>();
        let cfg_save_pending = Arc::new(AtomicUsize::new(0));
        let pending_ctr = Arc::clone(&cfg_save_pending);
        let hwnd_cfg = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("omnimeter-cfg-save".into())
            .spawn(move || {
                while let Ok(msg) = cfg_save_rx.recv() {
                    match msg {
                        ConfigSaveMsg::Save(orig, edited) => {
                            if let Err(error) = config::save_changes(&orig, &edited) {
                                sys::log(&format!("Settings were not saved: {error}"));
                            }
                            if pending_ctr.fetch_sub(1, Ordering::AcqRel) == 1 {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_cfg as *mut _),
                                        WM_APP_RELOAD,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                        ConfigSaveMsg::Flush(ack) => {
                            let _ = ack.send(());
                        }
                    }
                }
            });
        let mut agent = Self {
            hwnd,
            cfg_save_tx,
            cfg_save_pending,
            sampler: sampling::Sampler::new(
                hwnd,
                probe_state,
                gateway_ip,
                sampling::SamplingControl {
                    throttled: throttled.clone(),
                    hw_policy: hw_policy.clone(),
                    probe_mode: probe_mode.clone(),
                    session_locked: session_locked_atomic.clone(),
                },
                demo,
            ),
            probe_target,
            throttled,
            hw_policy,
            probe_mode,
            session_locked_atomic,
            writer,
            pending_writes: VecDeque::new(),
            bus: BusWriter::create(),
            renderer: PillRenderer::new().ok(),
            taskbars: taskbar::spawn_layout_watcher(Arc::clone(&docked_active), hwnd),
            docked_active,
            oem_charge_limit_pct: 0,
            chassis_kind: omnimeter_sensors::specs::detect_smbios_chassis().0,
            widgets: Vec::new(),
            osd: None,
            flyout: None,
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
            osd_frametimes: VecDeque::with_capacity(48),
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
            temp_samples: 0,
            dns_sum: 0.0,
            dns_samples: 0,
            loss_sum: 0.0,
            loss_samples: 0,
            bat_discharge_sum_w: 0.0,
            bat_discharge_samples: 0,
            bat_last_sample: None,
            custom_period_before: None,
            network_key: String::new(),
            os_metered: false,
            network_is_wifi: false,
            net_today: (0, 0),
            net_period_before: (0, 0),
            net_period_meta: None,
            daily_baseline_bytes: None,
            daily_baseline_day: String::new(),
            daily_anomaly_alerted_day: String::new(),
            last_outage_probe_attempt: 0,
            active_outage_miss_streak: 0,
            active_outage_start: None,
            active_outage_target: String::new(),
            sleep_snapshot: None,
            sleep_resume_pending: false,
            idle_bg_secs: 0,
            idle_bg_app_bytes: HashMap::new(),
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
            last_alert_tick: None,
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
            last_maint_check: Instant::now() - Duration::from_secs(240),
            maint_busy: Arc::new(AtomicBool::new(false)),
            label: (String::new(), String::new()),
            demo,
            cfg_mtime: std::fs::metadata(config::config_path())
                .ok()
                .and_then(|m| m.modified().ok()),
            cfg,
        };
        agent.update_throttle();
        let (ready, ack) = mpsc::channel();
        if agent.writer.send(WriteMsg::Flush(ready)).is_ok() {
            let _ = ack.recv_timeout(Duration::from_secs(5));
        }
        widget::set_wait_double_click(
            agent.cfg.pill_click_action == PillClickAction::HudOnSingleStudioOnDouble,
        );
        widget::set_dock_locked(agent.cfg.taskbar_lock_position);
        agent.register_shortcuts();
        agent.load_totals();
        agent.tray.set_visible(agent.cfg.show_tray_icon);
        agent.sync_tray_icon();
        sys::set_menu_theme(sys::apps_are_dark());
        agent
    }

    pub(crate) fn sync_tray_icon(&mut self) {
        let tip_rates = self
            .last_sample
            .display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        self.tray.update_live_icon(crate::tray::TrayIconInput {
            mode: self.cfg.tray_icon_mode,
            dark_taskbar: self.dark,
            cpu_pct: self.last_sample.cpu_pct,
            down_bps: f64::from(tip_rates[0]),
            up_bps: f64::from(tip_rates[1]),
            warn_cpu_pct: self.cfg.metric_thresholds.cpu_warn_pct,
            hot_cpu_pct: self.cfg.metric_thresholds.cpu_hot_pct,
        });
    }

    pub(crate) fn persist_settings(&mut self, original: &Config) {
        let target = self.cfg.clone();
        self.apply_config_diff(original, false);
        self.cfg_save_pending.fetch_add(1, Ordering::AcqRel);
        if self
            .cfg_save_tx
            .send(ConfigSaveMsg::Save(
                Box::new(original.clone()),
                Box::new(target.clone()),
            ))
            .is_err()
        {
            self.cfg_save_pending.fetch_sub(1, Ordering::AcqRel);
            match config::save_changes(original, &target) {
                Ok(saved) => {
                    self.cfg = saved;
                    self.cfg_mtime = std::fs::metadata(config::config_path())
                        .ok()
                        .and_then(|m| m.modified().ok());
                }
                Err(error) => {
                    self.cfg = original.clone();
                    self.apply_config_diff(&target, false);
                    sys::log(&format!("Settings were not saved: {error}"));
                }
            }
        }
    }

    pub(crate) fn update_throttle(&self) {
        let thr = self.session_locked || self.battery_saver;
        self.session_locked_atomic
            .store(self.session_locked, Ordering::Release);
        self.throttled.store(thr, Ordering::Release);
        let mode = self.cfg.operating_mode.as_u8() & 0b11;
        let prev = self.hw_policy.load(Ordering::Acquire) & !(0b11 | 0x10);
        self.hw_policy
            .store(prev | mode | (u8::from(thr) << 4), Ordering::Release);
        let metered_bit = self.probe_mode.load(Ordering::Acquire) & probe::POLICY_METERED_BIT;
        self.probe_mode.store(mode | metered_bit, Ordering::Release);
    }

    pub(crate) fn register_shortcuts(&mut self) {
        if self.palette_shortcut_registered {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_HUD_ID);
            }
            self.palette_shortcut_registered = false;
        }
        if self.osd_shortcut_registered {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_OSD_ID);
            }
            self.osd_shortcut_registered = false;
        }
        if config::is_isolated_instance() {
            return;
        }
        let modifiers = match self.cfg.palette_shortcut {
            PaletteShortcut::CtrlAltSpace => Some(MOD_CONTROL | MOD_ALT),
            PaletteShortcut::CtrlShiftSpace => Some(MOD_CONTROL | MOD_SHIFT),
            PaletteShortcut::AltSpace => Some(MOD_ALT),
            PaletteShortcut::Off => None,
        };
        if let Some(m) = modifiers {
            match unsafe {
                RegisterHotKey(
                    self.hwnd,
                    HOTKEY_HUD_ID,
                    m | MOD_NOREPEAT,
                    VK_SPACE.0 as u32,
                )
            } {
                Ok(()) => self.palette_shortcut_registered = true,
                Err(error) => sys::log(&format!(
                    "Command Palette shortcut {} unavailable: {error}",
                    self.cfg.palette_shortcut.label()
                )),
            }
        }
        let osd_mod = match self.cfg.osd_shortcut {
            OsdShortcut::CtrlAltO => Some(MOD_CONTROL | MOD_ALT),
            OsdShortcut::CtrlShiftO => Some(MOD_CONTROL | MOD_SHIFT),
            OsdShortcut::Off => None,
        };
        if let Some(m) = osd_mod {
            match unsafe { RegisterHotKey(self.hwnd, HOTKEY_OSD_ID, m | MOD_NOREPEAT, b'O' as u32) }
            {
                Ok(()) => self.osd_shortcut_registered = true,
                Err(error) => sys::log(&format!(
                    "Performance overlay shortcut {} unavailable: {error}",
                    self.cfg.osd_shortcut.label()
                )),
            }
        }
    }

    pub(crate) fn reload_cfg_from_disk(&mut self, history_changed: bool) {
        let next = config::load();
        let previous = std::mem::replace(&mut self.cfg, next);
        self.cfg_mtime = std::fs::metadata(config::config_path())
            .ok()
            .and_then(|m| m.modified().ok());
        self.apply_config_diff(&previous, history_changed);
    }

    pub(crate) fn apply_config_diff(&mut self, previous: &Config, history_changed: bool) {
        if previous.palette_shortcut != self.cfg.palette_shortcut
            || previous.osd_shortcut != self.cfg.osd_shortcut
        {
            self.register_shortcuts();
        }
        if (
            self.cfg.keep_minutes_days,
            self.cfg.hourly_retention_days,
            self.cfg.wellbeing.context_retention_days,
        ) != (
            previous.keep_minutes_days,
            previous.hourly_retention_days,
            previous.wellbeing.context_retention_days,
        ) {
            let _ = self.writer.send(WriteMsg::Prune {
                keep_days: self.cfg.keep_minutes_days,
                hourly_days: self.cfg.hourly_retention_days,
                context_days: self.cfg.wellbeing.context_retention_days,
            });
        }
        if previous.language != self.cfg.language {
            i18n::configure(&mut self.cfg.language);
        }
        if previous.ping_target != self.cfg.ping_target {
            if let Ok(mut t) = self.probe_target.lock() {
                *t = self.cfg.ping_target.clone();
            }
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
            self.temp_samples = 0;
            self.dns_sum = 0.0;
            self.dns_samples = 0;
            self.loss_sum = 0.0;
            self.loss_samples = 0;
            self.custom_period_before = None;
            self.net_today = (0, 0);
            self.net_period_before = (0, 0);
            self.net_period_meta = None;
            self.daily_baseline_bytes = None;
            self.daily_baseline_day.clear();
            self.bucket = MinuteRecord {
                ts: self.bucket.ts,
                day: self.bucket.day.clone(),
                ..Default::default()
            };
            self.wellbeing = WellbeingRuntime::new(Local::now());
        }
        if previous.operating_mode != self.cfg.operating_mode {
            self.update_throttle();
            self.sampler.request(&self.cfg);
        }
        if history_changed || previous.limits.month_starts != self.cfg.limits.month_starts {
            self.custom_period_before = None;
            self.load_totals();
        }
        if history_changed || previous.wellbeing != self.cfg.wellbeing {
            self.reload_category_totals_and_prune_latches();
        }
        if previous.placement != self.cfg.placement
            || previous.theme != self.cfg.theme
            || previous.custom_theme != self.cfg.custom_theme
        {
            self.dark = sys::taskbar_is_dark();
            self.apps_dark = sys::apps_are_dark();
        }
        if should_resync_sampler(previous, &self.cfg) {
            // Force a fresh adapter/sensor read without clearing active counter baselines.
            self.sampler.resync_adapters = true;
        }
        let next_docked = self.cfg.placement != Placement::Floating;
        let prev_docked = self.docked_active.swap(next_docked, Ordering::Release);
        if next_docked && !prev_docked {
            taskbar::wake_layout_watcher();
        }
        widget::set_wait_double_click(
            self.cfg.pill_click_action == PillClickAction::HudOnSingleStudioOnDouble,
        );
        widget::set_dock_locked(self.cfg.taskbar_lock_position);
        if previous.show_tray_icon != self.cfg.show_tray_icon {
            self.tray.set_visible(self.cfg.show_tray_icon);
        }
        if previous.tray_icon_mode != self.cfg.tray_icon_mode
            || previous.show_tray_icon != self.cfg.show_tray_icon
            || previous.theme != self.cfg.theme
            || previous.metric_thresholds != self.cfg.metric_thresholds
        {
            self.sync_tray_icon();
        }
        if previous.start_with_windows != self.cfg.start_with_windows {
            sys::set_autostart(self.cfg.start_with_windows);
        }
        let scope_changed =
            previous.exclude_lan_from_live_speeds != self.cfg.exclude_lan_from_live_speeds;
        if scope_changed {
            self.spark_down.clear();
        }
        let surface_changed = (previous.placement == Placement::Floating)
            != (self.cfg.placement == Placement::Floating)
            || previous.theme != self.cfg.theme
            || previous.custom_theme != self.cfg.custom_theme
            || previous.heat != self.cfg.heat;
        if scope_changed || !self.cfg.animations || !self.motion_ok {
            self.snap_motion();
        } else if surface_changed {
            let [down, up] = self
                .last_sample
                .display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
            let dark = self.pill_surface_dark();
            self.down
                .retarget(down.into(), &self.cfg.heat, dark, ink(dark));
            self.up.retarget(up.into(), &self.cfg.heat, dark, ink(dark));
            self.start_anim();
        }
        self.render_all();
    }

    fn maybe_run_scheduled_maintenance(&mut self) {
        if self.demo || config::is_isolated_instance() {
            return;
        }
        if !self.cfg.maintenance.auto_backup_enabled && !self.cfg.maintenance.auto_export_enabled {
            return;
        }
        if self.last_maint_check.elapsed() < Duration::from_secs(300) {
            return;
        }
        self.last_maint_check = Instant::now();
        if self.maint_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let cfg = self.cfg.clone();
        let writer = self.writer.clone();
        let busy = Arc::clone(&self.maint_busy);
        let _ = std::thread::Builder::new()
            .name("omnimeter-maint".into())
            .spawn(move || {
                struct BusyReset(Arc<AtomicBool>);
                impl Drop for BusyReset {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _reset = BusyReset(busy);
                let db_path = config::db_path();
                let Ok(db) = tsdb::open_readonly(&db_path) else {
                    return;
                };
                let now_ms = chrono::Utc::now().timestamp_millis();
                if cfg.maintenance.auto_backup_enabled {
                    let last_ms = tsdb::get_meta(&db, "auto_backup_last_ms")
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(0);
                    let interval_ms =
                        i64::from(cfg.maintenance.auto_backup_interval_days) * 86_400_000;
                    if last_ms <= 0 || now_ms.saturating_sub(last_ms) >= interval_ms {
                        let dir = cfg.resolved_backup_dir();
                        match tsdb::run_scheduled_backup_with_opts(
                            &db_path,
                            &dir,
                            cfg.maintenance.auto_backup_keep as usize,
                            cfg.maintenance.encrypt_auto_backups,
                        ) {
                            Ok(path) => {
                                let p_str = path.to_string_lossy().into_owned();
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_backup_last_ms".into(),
                                    now_ms.to_string(),
                                ));
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_backup_last_path".into(),
                                    p_str.clone(),
                                ));
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_backup_last_err".into(),
                                    String::new(),
                                ));
                                writer.try_send(WriteMsg::Alert(tsdb::AlertEventRow {
                                    id: 0,
                                    ts: now_ms / 1000,
                                    kind: "auto_backup".into(),
                                    severity: "info".into(),
                                    title: "Automatic SQLite Backup".into(),
                                    detail: format!("Saved backup to {p_str}"),
                                    pid: 0,
                                    app: String::new(),
                                }));
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_backup_last_err".into(),
                                    msg.clone(),
                                ));
                                writer.try_send(WriteMsg::Alert(tsdb::AlertEventRow {
                                    id: 0,
                                    ts: now_ms / 1000,
                                    kind: "auto_backup".into(),
                                    severity: "warn".into(),
                                    title: "Automatic Backup Failed".into(),
                                    detail: msg,
                                    pid: 0,
                                    app: String::new(),
                                }));
                            }
                        }
                    }
                }
                if cfg.maintenance.auto_export_enabled {
                    let last_ms = tsdb::get_meta(&db, "auto_export_last_ms")
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(0);
                    let interval_ms =
                        i64::from(cfg.maintenance.auto_export_interval_days) * 86_400_000;
                    if last_ms <= 0 || now_ms.saturating_sub(last_ms) >= interval_ms {
                        let dir = cfg.resolved_export_dir();
                        match tsdb::run_scheduled_export(
                            &db_path,
                            &dir,
                            cfg.maintenance.auto_export_format,
                            cfg.maintenance.auto_export_keep as usize,
                        ) {
                            Ok(path) => {
                                let p_str = path.to_string_lossy().into_owned();
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_export_last_ms".into(),
                                    now_ms.to_string(),
                                ));
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_export_last_path".into(),
                                    p_str.clone(),
                                ));
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_export_last_err".into(),
                                    String::new(),
                                ));
                                writer.try_send(WriteMsg::Alert(tsdb::AlertEventRow {
                                    id: 0,
                                    ts: now_ms / 1000,
                                    kind: "auto_export".into(),
                                    severity: "info".into(),
                                    title: "Scheduled Data Export".into(),
                                    detail: format!(
                                        "Saved {} export to {p_str}",
                                        cfg.maintenance.auto_export_format.label()
                                    ),
                                    pid: 0,
                                    app: String::new(),
                                }));
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                let _ = writer.send(WriteMsg::SetMeta(
                                    "auto_export_last_err".into(),
                                    msg.clone(),
                                ));
                                writer.try_send(WriteMsg::Alert(tsdb::AlertEventRow {
                                    id: 0,
                                    ts: now_ms / 1000,
                                    kind: "auto_export".into(),
                                    severity: "warn".into(),
                                    title: "Scheduled Export Failed".into(),
                                    detail: msg,
                                    pid: 0,
                                    app: String::new(),
                                }));
                            }
                        }
                    }
                }
            });
    }

    fn tick(&mut self) {
        self.ticks += 1;
        // Fallback config reload in case an external writer/elevated Studio updated config.toml.
        if self.ticks.is_multiple_of(5) && self.cfg_save_pending.load(Ordering::Acquire) == 0 {
            let disk_mtime = std::fs::metadata(config::config_path())
                .ok()
                .and_then(|m| m.modified().ok());
            if disk_mtime.is_some() && disk_mtime != self.cfg_mtime {
                self.reload_cfg_from_disk(false);
            }
        }
        self.drain_pending_writes();
        if self.sampler.pending {
            self.receive_sample();
        }
        self.maybe_run_scheduled_maintenance();
        if self.cfg.operating_mode == config::OperatingMode::Eco
            && !self.cfg.show_osd
            && !self.hover
            && !self.ticks.is_multiple_of(2)
        {
            return;
        }
        self.sampler.request(&self.cfg);
    }

    pub(crate) fn open_studio(&self, page: StudioPage, hud: bool) {
        self.open_studio_target(page, hud, None, None);
    }

    pub(crate) fn open_studio_target(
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
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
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

    pub(crate) fn shutdown(&mut self) {
        self.receive_sample();
        self.flush_battery();
        self.flush_bucket();
        let (cfg_tx, cfg_rx) = mpsc::channel();
        if self.cfg_save_tx.send(ConfigSaveMsg::Flush(cfg_tx)).is_ok() {
            let _ = cfg_rx.recv_timeout(Duration::from_secs(2));
        }
        while let Some(msg) = self.pending_writes.pop_front() {
            if self.writer.send(msg).is_err() {
                break;
            }
        }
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
        struct ComApartment(bool);
        impl Drop for ComApartment {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let _com_guard = ComApartment(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_USER_MODEL_ID));
        sys::register_aumid();

        let lock = HSTRING::from(format!("Local\\OmniMeter.Agent{}", instance_suffix()));
        let _mutex = CreateMutexW(None, true, &lock);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !args.iter().any(|a| a == "--background") {
                let _ =
                    control::send_command(&control::open_studio_cmd(StudioPage::Overview, false));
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
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );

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
        let writer = tsdb::spawn_writer(config::db_path());
        STATE.with(|s| *s.borrow_mut() = Some(Agent::new(hwnd, cfg, writer.clone())));

        let hwnd_raw = hwnd.0 as isize;
        control::spawn_server(move |cmd| match cmd {
            ControlCommand::Ping => ControlReply::ok("pong"),
            ControlCommand::ClearHistory { titles_only } => {
                let _ = SendMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_FLUSH_NOW,
                    WPARAM(0),
                    LPARAM(0),
                );
                let (tx, rx) = mpsc::channel();
                let cleared = writer
                    .send(WriteMsg::ClearHistory {
                        titles_only,
                        ack: tx,
                    })
                    .is_ok()
                    && rx
                        .recv_timeout(Duration::from_secs(8))
                        .is_ok_and(|result| result.is_ok());
                if cleared {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_CLEAR_DONE,
                        WPARAM(titles_only as usize),
                        LPARAM(0),
                    );
                    ControlReply::ok("Cleared requested history")
                } else {
                    ControlReply::err("Could not confirm that history was cleared")
                }
            }
            ControlCommand::HistoryImported => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_HISTORY_IMPORTED,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("refreshing history totals")
            }
            ControlCommand::ReloadConfig { history_changed } => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_RELOAD,
                    WPARAM(history_changed as usize),
                    LPARAM(0),
                );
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
                    message: format!(
                        "Trimmed process working sets — available memory delta: {}",
                        format::bytes_with_unit(reclaimed, dec)
                    ),
                    reclaimed_bytes: reclaimed,
                }
            }
            ControlCommand::ToggleOsd => {
                let original = config::load();
                let mut edited = original.clone();
                edited.show_osd = !edited.show_osd;
                let msg = if edited.show_osd {
                    "Desktop Performance Overlay enabled"
                } else {
                    "Desktop Performance Overlay disabled"
                };
                match config::save_changes(&original, &edited) {
                    Ok(_) => {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_RELOAD,
                            WPARAM(0),
                            LPARAM(0),
                        );
                        ControlReply::ok(msg)
                    }
                    Err(error) => ControlReply::err(format!("OSD setting was not saved: {error}")),
                }
            }
            ControlCommand::ForceAdapterRefresh => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_RESYNC_ADAPTERS,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("Adapter refresh requested")
            }
            ControlCommand::TestAlert => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_TEST_ALERT,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("Alert requested")
            }
            ControlCommand::StartFocus { minutes } => {
                let mins = minutes.clamp(1, 240);
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_START_FOCUS,
                    WPARAM(mins as usize),
                    LPARAM(0),
                );
                ControlReply::ok(format!("Focus session started ({mins}m)"))
            }
            ControlCommand::StopFocus => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_STOP_FOCUS,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("Focus session stopped")
            }
            ControlCommand::ToggleScreenTracking => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_TOGGLE_TRACKING,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("Screen Time tracking toggled")
            }
            ControlCommand::TogglePrivacyPause => {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_TOGGLE_PRIVACY_PAUSE,
                    WPARAM(0),
                    LPARAM(0),
                );
                ControlReply::ok("Privacy Pause toggled")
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

#[cfg(test)]
mod tests {
    use super::{Config, WellbeingRuntime};
    use crate::telemetry::pick_top_cpu_app;
    use crate::wellbeing::is_hour_in_window;
    use chrono::Local;
    use omnimeter_ipc::shm::{LiveApp, LiveWindowApp};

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
        assert!(locked.runtime_fg_app_key.is_empty());

        wellbeing.runtime_app_key = r"c:\games\game.exe".into();
        wellbeing.runtime_app_name = "Game".into();
        config.privacy_pause = true;
        let paused = wellbeing.snapshot(&config, false);
        assert!(paused.tracking_paused);
        assert!(paused.fg_app_key.is_empty());
        assert!(paused.fg_context.is_empty());
        assert_eq!(paused.runtime_fg_app_key, r"c:\games\game.exe");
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

    #[test]
    fn pill_layout_and_position_edits_do_not_resync_or_reset_sampler() {
        use super::should_resync_sampler;
        use omnimeter_core::config::{
            Connection, MetricChip, PillGrouping, Placement, ThemePreset,
        };

        let base = Config::default();
        let mut pill_edit = base.clone();
        pill_edit.floating_pos = Some((320, 480));
        pill_edit
            .separate_positions
            .insert("net".into(), (100, 200));
        pill_edit.placement = Placement::TaskbarRight;
        pill_edit.offset = 140;
        pill_edit.taskbar_lock_position = true;
        pill_edit.pill_grouping = PillGrouping::Separate;
        pill_edit.chips = vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Gpu];
        pill_edit.animations = true;
        pill_edit.theme = ThemePreset::SolarAmber;
        assert!(!should_resync_sampler(&base, &pill_edit));

        let mut net_edit = base.clone();
        net_edit.connection = Connection::All;
        assert!(should_resync_sampler(&base, &net_edit));
    }
}
