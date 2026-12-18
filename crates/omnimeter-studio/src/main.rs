//! `omnimeter-studio.exe`: Flagship GPUI Kit (`0.11.0`) Command Center & Raycast HUD.
//!
//! Craft & UX Upgrades:
//! * Raycast multi-layer elevation depth: distinct Canvas, Sidebar, Card, Well, and Raised Button planes.
//! * Crisp Windows `Segoe UI Variable Text` + `Cascadia Mono` typography + `260ms` motion easing.
//! * Properly bounded `AreaChart` (`flex_1().min_h(px(184.))` + non-degenerate `.y_domain`) & smooth `Progress` bars.
//! * In-window `Ctrl+K` Command Palette modal (Esc / click-outside / [X] dismiss) + unified `QuitAll` across Pill & HUD.
//! * Minimum window size (`640x520`), responsive TitleBar/Sidebar icon alignment & footer status bar, and real `.exe` icons.

#![windows_subsystem = "windows"]

mod actions;
mod activity_table;
mod app_icons;
mod brand;
mod charts;
mod hud;
mod loaders;
mod pages;
mod palette_host;
mod pill_preview;
mod series;
mod service;
mod shader_fx;
mod shell;
mod smooth_scroll;
mod theme_engine;
mod ui;

pub(crate) use activity_table::{
    ActivityTabMode, ActivityTable, AppSortCol, ChartPoint, HistScale, HistoryMetric, PinnedSpike,
    SocketFilter,
};
pub(crate) use service::{
    is_telemetry_service_running, manage_service_elevated, start_service_elevated,
};
pub(crate) use ui::{
    hairline_panel, inset_well, interactive_card, meta_chip, page_header_for, page_spacing,
    STUDIO_CONTENT_MAX,
};

use app_icons::AppIconCache;
use chrono::NaiveDate;
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::SliderState;
use gpui_kit::component::table::TableState;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, px, size, Bounds, Entity, FocusHandle, KeyBinding, Pixels, RenderImage, Subscription,
    WindowBounds, WindowKind, WindowOptions,
};
use hud::{
    AppGroupSummary, CloseHud, PaletteInspect, PendingKill, RaycastHud, TogglePalette,
    HUD_WINDOW_TITLE,
};
use omnimeter_core::config::{self, Config};
use omnimeter_ipc::control::{self, ControlCommand, StudioNavRequest};
use omnimeter_ipc::shm::{BusReader, BusSnapshot, StudioPage};
use omnimeter_sensors::network::Adapter;
use omnimeter_sensors::processes::{
    self, OmniSelfCost, ProcessEntry, ProcessMonitor, ServiceEntry,
};
use omnimeter_sensors::sockets::TcpSocketRow;
use omnimeter_storage::{self as tsdb, AppHistoryRow, PeriodRow};
use shell::{restored_studio_bounds, set_windows_icon};
use smol::Timer;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::HSTRING;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

pub(crate) static STUDIO_NAVIGATION: std::sync::Mutex<Option<StudioNavRequest>> =
    std::sync::Mutex::new(None);

actions!(
    omnimeter_studio,
    [
        QuitStudio,
        SwitchTab1,
        SwitchTab2,
        SwitchTab3,
        SwitchTab4,
        SwitchTab5,
        SwitchTab6,
        SwitchTab7,
        SwitchTab8,
        SwitchTab9,
        OpenGuide,
        FocusSearch
    ]
);

pub(crate) fn config_file_mtime() -> Option<SystemTime> {
    std::fs::metadata(config::config_path())
        .and_then(|m| m.modified())
        .ok()
}

pub(crate) fn shutdown_all_processes() {
    let _ = control::send_command(&ControlCommand::QuitAll);
}

pub(crate) fn begin_shutdown_and_quit(cx: &mut gpui_kit::App) {
    cx.spawn(async move |cx| {
        cx.background_spawn(async {
            shutdown_all_processes();
        })
        .await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[derive(Clone)]
pub(crate) struct NavReturn {
    pub(crate) from_page: StudioPage,
    pub(crate) label: &'static str,
    pub(crate) scroll_y: Pixels,
    pub(crate) settings_section: pages::SettingsSection,
    pub(crate) hist_scale: HistScale,
    pub(crate) hist_anchor: NaiveDate,
    pub(crate) hist_pinned_hour: Option<u32>,
    pub(crate) hist_apps_tab: usize,
    pub(crate) hist_app_sort: usize,
    pub(crate) hist_category_filter: Option<config::AppCategory>,
    pub(crate) hist_custom_category_filter: Option<String>,
    pub(crate) hist_selected_app: Option<(String, String)>,
    pub(crate) hist_apps_scroll_y: Pixels,
    pub(crate) st_scale: HistScale,
    pub(crate) st_anchor: NaiveDate,
    pub(crate) st_pinned_hour: Option<u32>,
    pub(crate) st_state_filter: usize,
    pub(crate) st_apps_tab: usize,
    pub(crate) st_category_filter: Option<config::AppCategory>,
    pub(crate) st_custom_category_filter: Option<String>,
    pub(crate) st_selected_app: Option<(String, String)>,
    pub(crate) st_apps_scroll_y: Pixels,
    pub(crate) activity_mode: ActivityTabMode,
    pub(crate) activity_filter: String,
    pub(crate) selected_pid: Option<u32>,
    pub(crate) selected_service: Option<String>,
    pub(crate) selected_app_group: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct OsdBenchSample {
    pub(crate) ts_ms: i64,
    pub(crate) fps: f32,
    pub(crate) frametime_ms: f32,
    pub(crate) fps_1pct_low: f32,
    pub(crate) fps_01pct_low: f32,
    pub(crate) stutters: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct OsdBenchSummary {
    pub(crate) started_at: String,
    pub(crate) duration_secs: f32,
    pub(crate) sample_count: usize,
    pub(crate) avg_fps: f32,
    pub(crate) p1_low_fps: f32,
    pub(crate) p01_low_fps: f32,
    pub(crate) total_stutters: u32,
    pub(crate) peak_frametime_ms: f32,
    pub(crate) samples: Vec<OsdBenchSample>,
}

pub(crate) const ACT_COL_CPU: u16 = 1 << 0;
pub(crate) const ACT_COL_DOWN: u16 = 1 << 1;
pub(crate) const ACT_COL_UP: u16 = 1 << 2;
pub(crate) const ACT_COL_DISK: u16 = 1 << 3;
pub(crate) const ACT_COL_TODAY: u16 = 1 << 4;
pub(crate) const ACT_COL_SCREEN: u16 = 1 << 5;
pub(crate) const ACT_COL_RAM: u16 = 1 << 6;
pub(crate) const ACT_COL_PID: u16 = 1 << 7;
pub(crate) const ACT_COL_ALL: u16 = 0x00FF;

pub(crate) struct OmniStudio {
    pub(crate) page: StudioPage,
    pub(crate) cfg: Config,
    pub(crate) saved_cfg: Config,
    pub(crate) cfg_mtime: Option<SystemTime>,
    pub(crate) pending_ping_sync: bool,
    pub(crate) pending_repo_sync: bool,
    pub(crate) pending_trace_sync: bool,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) sidebar_t: f32,
    pub(crate) sidebar_animating: bool,
    pub(crate) sidebar_anim_last: Instant,
    pub(crate) palette_open: bool,
    pub(crate) palette_t: f32,
    pub(crate) palette_animating: bool,
    pub(crate) palette_anim_last: Instant,
    pub(crate) palette_last_refresh: Instant,
    pub(crate) root_focus: FocusHandle,
    pub(crate) capture_palette_origin: bool,
    pub(crate) palette_origin: Option<(StudioPage, FocusHandle)>,
    pub(crate) pending_root_focus: bool,
    pub(crate) pending_clear_activity_search: bool,
    pub(crate) pending_navigation: Option<StudioPage>,
    pub(crate) pending_filter_pid: Option<u32>,
    pub(crate) pending_pin_peak: bool,
    pub(crate) studio_hwnd: Option<isize>,
    pub(crate) window_visible: bool,
    pub(crate) live_points_dirty: bool,
    pub(crate) pending_svc_check: bool,
    pub(crate) bounds_dirty_at: Option<Instant>,
    pub(crate) pending_palette_focus: bool,
    pub(crate) pending_palette_reset: bool,
    pub(crate) pending_search_focus: Option<StudioPage>,
    pub(crate) palette_cmd: Entity<CommandState>,
    pub(crate) reader: Option<BusReader>,
    pub(crate) cursor: Option<(u64, u64)>,
    pub(crate) snap: BusSnapshot,
    pub(crate) live_window_secs: usize,
    pub(crate) live_paused: bool,
    pub(crate) points: VecDeque<ChartPoint>,
    pub(crate) db_minute_cache: Vec<tsdb::MinuteRecord>,
    pub(crate) db_minute_last: Instant,
    pub(crate) was_fresh: bool,
    pub(crate) maintenance_busy: bool,
    pub(crate) activity_table: Entity<TableState<ActivityTable>>,
    pub(crate) activity_search: Entity<InputState>,
    pub(crate) socket_search: Entity<InputState>,
    pub(crate) trace_input: Entity<InputState>,
    pub(crate) ping_error: Option<String>,
    pub(crate) trace_target_ran: String,
    pub(crate) trace_hops: Vec<omnimeter_sensors::probe::TracerouteHop>,
    pub(crate) trace_busy: bool,
    pub(crate) trace_error: Option<String>,
    pub(crate) dns_result: Option<(String, Vec<String>, f32)>,
    pub(crate) dns_busy: bool,
    pub(crate) dns_error: Option<String>,
    pub(crate) speedtest_busy: bool,
    pub(crate) speedtest_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) speedtest_result: Option<(u64, f64, f64)>,
    pub(crate) speedtest_error: Option<String>,
    pub(crate) upload_speedtest_busy: bool,
    pub(crate) upload_speedtest_result: Option<(u64, f64, f64)>,
    pub(crate) upload_speedtest_error: Option<String>,
    pub(crate) net_breakdown: Vec<tsdb::NetworkDayRow>,
    pub(crate) recent_outages: Vec<tsdb::OutageEventRow>,
    pub(crate) socket_limit: usize,
    pub(crate) socket_filter: SocketFilter,
    pub(crate) selected_socket: Option<TcpSocketRow>,
    pub(crate) rdns_cache: HashMap<String, String>,
    pub(crate) rdns_pending: HashSet<String>,
    pub(crate) rdns_busy: bool,
    pub(crate) ping_input: Entity<InputState>,
    pub(crate) hist_scale: HistScale,
    pub(crate) hist_metric: HistoryMetric,
    pub(crate) hist_anchor: NaiveDate,
    pub(crate) hist_pinned_hour: Option<u32>,
    pub(crate) hist_hour_loading: bool,
    pub(crate) hist_hour_apps: Vec<AppHistoryRow>,
    pub(crate) hist_selected_app: Option<(String, String)>,
    pub(crate) hist_app_series: Vec<(String, u64, u64, u64, u64)>,
    pub(crate) hist_bar_hit: Rc<RefCell<Option<charts::BandHitTest>>>,
    pub(crate) hist_bar_keys: RefCell<Vec<String>>,
    pub(crate) hist_focus_bar: Option<usize>,
    pub(crate) hist_app_focus_bar: Option<usize>,
    pub(crate) hist_last_minute_key: i64,
    pub(crate) hist_last_date: NaiveDate,
    pub(crate) st_last_logical_date: NaiveDate,
    pub(crate) diag_focus_ix: Option<usize>,
    pub(crate) hist_pending_refresh_at: Option<Instant>,
    pub(crate) hist_rows: Vec<PeriodRow>,
    pub(crate) history_icons_checked: Option<Instant>,
    pub(crate) history_day_total: Option<(u64, u64)>,
    pub(crate) hist_db_today: (String, u64, u64),
    pub(crate) hist_refreshed_at: Instant,
    pub(crate) hist_apps: Vec<AppHistoryRow>,
    pub(crate) hist_view_epoch: u64,
    pub(crate) hist_view_cache: RefCell<Option<pages::history::HistoryViewCache>>,
    pub(crate) hist_app_limit: usize,
    pub(crate) st_app_limit: usize,
    pub(crate) st_context_limit: usize,
    pub(crate) pe_warm_seen: HashSet<String>,
    pub(crate) hist_apps_tab: usize,
    pub(crate) hist_app_sort: usize,
    pub(crate) history_trend_loading: bool,
    pub(crate) history_trend_anchor: gpui_kit::ScrollAnchor,
    pub(crate) screen_trend_anchor: gpui_kit::ScrollAnchor,
    pub(crate) history_loaded_period: Option<(HistScale, NaiveDate)>,
    pub(crate) screen_trend_loading: bool,
    pub(crate) screen_loaded_period: Option<(HistScale, NaiveDate)>,
    pub(crate) history_db_error: Option<String>,
    pub(crate) st_db_error: Option<String>,
    pub(crate) hist_prev_comparison: Option<(u64, u64, u64, u64)>,
    pub(crate) battery_history: Vec<tsdb::BatteryDayRow>,
    pub(crate) battery_sleep_sessions: Vec<tsdb::BatterySleepSessionRow>,
    pub(crate) srum_rows: Vec<omnimeter_core::srum::SrumAppDayRecord>,
    pub(crate) srum_totals: (u64, u64),
    pub(crate) srum_busy: bool,
    pub(crate) db_stats: tsdb::DbStats,
    pub(crate) hist_category_filter: Option<config::AppCategory>,
    pub(crate) hist_custom_category_filter: Option<String>,
    pub(crate) captured_period_bytes: u64,
    pub(crate) st_scale: HistScale,
    pub(crate) st_anchor: NaiveDate,
    pub(crate) st_pinned_hour: Option<u32>,
    pub(crate) st_hour_loading: bool,
    pub(crate) st_hour_apps: Vec<tsdb::AppFocusRow>,
    pub(crate) st_hour_contexts: Vec<tsdb::ContextFocusRow>,
    pub(crate) st_selected_app: Option<(String, String)>,
    pub(crate) st_selected_context: Option<String>,
    pub(crate) st_app_series: Vec<tsdb::AppFocusTrendDay>,
    pub(crate) st_bar_hit: Rc<RefCell<Option<charts::BandHitTest>>>,
    pub(crate) st_bar_keys: RefCell<Vec<String>>,
    pub(crate) st_focus_bar: Option<usize>,
    pub(crate) st_rows: Vec<tsdb::FocusPeriodRow>,
    pub(crate) st_apps: Vec<tsdb::AppFocusRow>,
    pub(crate) st_contexts: Vec<tsdb::ContextFocusRow>,
    pub(crate) st_today_apps: Vec<tsdb::AppFocusRow>,
    pub(crate) st_today_contexts: Vec<tsdb::ContextFocusRow>,
    pub(crate) st_day_total: tsdb::FocusDayTotals,
    pub(crate) st_weekly_digest: tsdb::FocusWeeklyDigest,
    pub(crate) st_weekly_digest_loaded: bool,
    pub(crate) st_db_today: (String, u64, u64, u64, u64),
    pub(crate) st_refreshed_at: Instant,
    pub(crate) st_busy: bool,
    pub(crate) st_chart_mode: usize,
    pub(crate) st_state_filter: usize,
    pub(crate) st_apps_tab: usize,
    pub(crate) st_category_filter: Option<config::AppCategory>,
    pub(crate) st_custom_category_filter: Option<String>,
    pub(crate) st_ctx_group_mode: usize,
    pub(crate) st_ctx_app_filter: Option<(String, String)>,
    pub(crate) st_ctx_collapsed: std::collections::HashSet<String>,
    pub(crate) st_apps_scroll: smooth_scroll::SmoothScroll,
    pub(crate) st_show_rules: bool,
    pub(crate) st_rule_is_site: bool,
    pub(crate) st_rule_cat: config::AppCategory,
    pub(crate) st_rule_custom_cat: Option<String>,
    pub(crate) st_rule_input: Entity<InputState>,
    pub(crate) st_custom_cat_input: Entity<InputState>,
    pub(crate) privacy_rule_input: Entity<InputState>,
    pub(crate) privacy_rule_is_domain: bool,
    pub(crate) net_quota_ssid_input: Entity<InputState>,
    pub(crate) net_quota_gb_input: Entity<InputState>,
    pub(crate) lan_cidr_input: Entity<InputState>,
    pub(crate) update_repo_input: Entity<InputState>,
    pub(crate) settings_search_input: Entity<InputState>,
    pub(crate) backup_pass_input: Entity<InputState>,
    pub(crate) overview_customizing: bool,
    pub(crate) hist_zoom_slice: usize,
    pub(crate) hist_compare_open: bool,
    pub(crate) hist_cmp_a: (chrono::NaiveDate, chrono::NaiveDate),
    pub(crate) hist_cmp_b: (chrono::NaiveDate, chrono::NaiveDate),
    pub(crate) hist_cmp_result: Option<tsdb::RangeComparison>,
    pub(crate) hist_cmp_busy: bool,
    pub(crate) custom_db_dir: Option<std::path::PathBuf>,
    pub(crate) export_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) export_busy: bool,
    pub(crate) export_progress_label: Option<String>,
    pub(crate) update_release_url: Option<String>,
    pub(crate) update_download_url: Option<String>,
    pub(crate) update_download_sha256: Option<String>,
    pub(crate) update_download_busy: bool,
    pub(crate) update_download_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) update_download_pct: f32,
    pub(crate) update_downloaded_outcome: Option<omnimeter_core::updater::InstallerDownloadOutcome>,
    pub(crate) restore_modal: Option<(std::path::PathBuf, bool, bool)>,
    pub(crate) restore_merge_hours: bool,
    pub(crate) restore_replace_existing: bool,
    pub(crate) restore_modal_pass: Entity<InputState>,
    pub(crate) restore_modal_focus: FocusHandle,
    pub(crate) settings_show_advanced: bool,
    pub(crate) activity_col_mask: u16,
    pub(crate) hist_zoom_offset: f32,
    pub(crate) hist_cmp_from_a_input: Entity<InputState>,
    pub(crate) hist_cmp_to_a_input: Entity<InputState>,
    pub(crate) hist_cmp_from_b_input: Entity<InputState>,
    pub(crate) hist_cmp_to_b_input: Entity<InputState>,
    pub(crate) osd_bench_active: bool,
    pub(crate) osd_bench_started: Option<Instant>,
    pub(crate) osd_bench_samples: Vec<OsdBenchSample>,
    pub(crate) osd_bench_last: Option<OsdBenchSummary>,
    pub(crate) osd_rule_app_input: Entity<InputState>,
    pub(crate) osd_rule_fps: bool,
    pub(crate) osd_rule_ft_graph: bool,
    pub(crate) osd_rule_p01: bool,
    pub(crate) osd_rule_stutters: bool,
    pub(crate) osd_rule_bottleneck: bool,
    pub(crate) auto_backup_status: Option<(i64, String, String)>,
    pub(crate) auto_export_status: Option<(i64, String, String)>,
    pub(crate) maintenance_meta_checked: Option<Instant>,
    pub(crate) adapters: Vec<Adapter>,
    pub(crate) show_all_adapters: bool,
    pub(crate) sockets: Vec<TcpSocketRow>,
    pub(crate) pid_names: HashMap<u32, String>,
    pub(crate) svc_installed: bool,
    pub(crate) svc_running: bool,
    pub(crate) service_busy: bool,
    pub(crate) svc_check_busy: bool,
    pub(crate) history_busy: bool,
    pub(crate) history_reload_pending: bool,
    pub(crate) st_reload_pending: bool,
    pub(crate) db_minute_busy: bool,
    pub(crate) display_cpu: f32,
    pub(crate) display_ram: f32,
    pub(crate) display_gpu: f32,
    pub(crate) display_cpu_temp: f32,
    pub(crate) display_gpu_temp: f32,
    pub(crate) display_soc_temp: f32,
    pub(crate) display_board_temp: f32,
    pub(crate) display_bat_temp: f32,
    pub(crate) display_bat_health: f32,
    pub(crate) metric_animating: bool,
    pub(crate) metric_anim_last: Instant,
    pub(crate) bat_rate_samples: VecDeque<f32>,
    pub(crate) pinned_spike: Option<PinnedSpike>,
    pub(crate) live_scrub_range: Option<(usize, usize)>,
    pub(crate) live_drag_anchor: Option<usize>,
    pub(crate) live_crosshair_ix: Option<usize>,
    pub(crate) live_focus_ix: Option<usize>,
    pub(crate) net_chart_hit: Rc<(Cell<Bounds<Pixels>>, Cell<f32>)>,
    pub(crate) compute_chart_hit: Rc<(Cell<Bounds<Pixels>>, Cell<f32>)>,
    pub(crate) self_cost: OmniSelfCost,
    pub(crate) self_cost_checked: Option<Instant>,
    pub(crate) last_render_ms: f32,
    pub(crate) proc_mon: Option<ProcessMonitor>,
    pub(crate) proc_cost_mon: Option<ProcessMonitor>,
    pub(crate) proc_refresh_pending: bool,
    pub(crate) kill_busy: bool,
    pub(crate) svc_ctrl_busy: bool,
    pub(crate) bat_fix_busy: bool,
    pub(crate) quota_busy: bool,
    pub(crate) diagnostics_busy: bool,
    pub(crate) proc_snapshot: Vec<ProcessEntry>,
    pub(crate) proc_sparklines: HashMap<u32, (VecDeque<f32>, VecDeque<f64>)>,
    pub(crate) app_groups: Vec<AppGroupSummary>,
    pub(crate) today_app_bytes: HashMap<String, (u64, u64)>,
    pub(crate) today_app_focus: HashMap<String, u64>,
    pub(crate) today_apps_checked: Option<Instant>,
    pub(crate) svc_snapshot: Vec<ServiceEntry>,
    pub(crate) startup_items: Vec<processes::StartupEntry>,
    pub(crate) startup_busy: bool,
    pub(crate) activity_mode: ActivityTabMode,
    pub(crate) activity_paused: bool,
    pub(crate) selected_pid: Option<u32>,
    pub(crate) selected_proc_snapshot: Option<ProcessEntry>,
    pub(crate) selected_proc_exited: bool,
    pub(crate) selected_service: Option<String>,
    pub(crate) selected_app_group: Option<String>,
    pub(crate) pending_kill: Option<PendingKill>,
    pub(crate) pending_service_action:
        Option<(String, omnimeter_sensors::processes::ServiceAction)>,
    pub(crate) palette_inspect: Option<PaletteInspect>,
    pub(crate) alert_events: Vec<tsdb::AlertEventRow>,
    pub(crate) alert_events_loaded: bool,
    pub(crate) update_check_busy: bool,
    pub(crate) update_check_status: Option<String>,
    pub(crate) update_is_available: bool,
    pub(crate) designer_preview_hover: bool,
    pub(crate) designer_preview_dark: bool,
    pub(crate) last_system_dark: bool,
    pub(crate) pending_theme_window_sync: bool,
    pub(crate) pill_backdrop_dark: bool,
    pub(crate) pill_preview_zoom: f32,
    pub(crate) pill_studio_tab: usize,
    pub(crate) pill_rule_preset: config::PillProfilePreset,
    pub(crate) pill_rule_app_input: Entity<InputState>,
    pub(crate) chip_move_handles:
        HashMap<omnimeter_core::config::MetricChip, (gpui_kit::FocusHandle, gpui_kit::FocusHandle)>,
    pub(crate) pill_radius_slider: Entity<SliderState>,
    pub(crate) applied_pill_radius: u8,
    pub(crate) custom_accent_hue_slider: Entity<SliderState>,
    pub(crate) custom_secondary_hue_slider: Entity<SliderState>,
    pub(crate) custom_accent_hex: Entity<InputState>,
    pub(crate) custom_secondary_hex: Entity<InputState>,
    pub(crate) custom_surface_hex: Entity<InputState>,
    pub(crate) applied_custom_theme: omnimeter_core::config::CustomTheme,
    pub(crate) settings_section: pages::SettingsSection,
    pub(crate) guide_section: pages::GuideSection,
    pub(crate) tour_open: bool,
    pub(crate) tour_step: usize,
    pub(crate) tour_focus: gpui_kit::FocusHandle,
    pub(crate) quota_usage: Vec<omnimeter_core::limits::Usage>,
    pub(crate) quota_checked: Option<Instant>,
    pub(crate) confirm_clear_history: bool,
    pub(crate) confirm_clear_context_history: bool,
    pub(crate) confirm_reset_defaults: bool,
    pub(crate) confirm_clear_alerts: bool,
    pub(crate) confirm_reset_db_dir: bool,
    pub(crate) confirm_clear_srum: bool,
    pub(crate) quitting: bool,
    pub(crate) battery_env: omnimeter_sensors::battery_advisor::BatteryEnvProbe,
    pub(crate) host_chassis: (omnimeter_ipc::shm::ChassisKind, String),
    pub(crate) icon_cache: Rc<RefCell<AppIconCache>>,
    pub(crate) scroll: smooth_scroll::SmoothScroll,
    pub(crate) page_scroll: HashMap<u8, Pixels>,
    pub(crate) nav_return: Option<NavReturn>,
    pub(crate) hist_apps_scroll: smooth_scroll::SmoothScroll,
    pub(crate) dither_tex: Arc<RenderImage>,
    pub(crate) prev_narrow: bool,
    pub(crate) status_toast: Option<String>,
    pub(crate) toast_open_folder: Option<std::path::PathBuf>,
    pub(crate) toast_folder_msg: Option<String>,
    pub(crate) visible_toast: Option<(String, bool)>,
    pub(crate) toast_reveal: f32,
    pub(crate) motion_at: Instant,
    pub(crate) motion_panel: Option<(u8, usize, u8)>,
    pub(crate) panel_entered: Instant,
    pub(crate) status_is_err: bool,
    pub(crate) toast_seen_msg: Option<String>,
    pub(crate) toast_expires_at: Option<Instant>,
    pub(crate) _subs: Vec<Subscription>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let is_hud = args.iter().any(|a| a == "--hud");
    let page = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .map(|s| StudioPage::from_name(s))
        .unwrap_or(StudioPage::Overview);
    let filter_pid = args
        .iter()
        .position(|a| a == "--pid")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u32>().ok());
    let section = args
        .iter()
        .position(|a| a == "--section")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let initial_req = StudioNavRequest {
        page,
        filter_pid,
        section,
    };

    let instance_lock = if !is_hud {
        omnimeter_ipc::locking::SharedLock::new(&format!(
            "Local\\OmniMeter.Studio{}",
            omnimeter_ipc::instance_suffix()
        ))
    } else {
        None
    };
    let _instance_guard = if !is_hud {
        let Some(lock) = instance_lock.as_ref() else {
            omnimeter_core::sys::log("Could not open Studio instance lock");
            return;
        };
        match lock.acquire() {
            Some(guard) => Some(guard),
            None => {
                for _ in 0..20 {
                    if control::request_studio_target(&initial_req).is_ok_and(|r| r.ok) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                omnimeter_core::sys::log("Existing Studio did not accept navigation");
                return;
            }
        }
    } else {
        None
    };
    if !is_hud {
        control::spawn_studio_target_server(|req| match STUDIO_NAVIGATION.lock() {
            Ok(mut pending) => {
                *pending = Some(req);
                control::ControlReply::ok("Studio navigation requested")
            }
            Err(_) => control::ControlReply::err("Studio navigation unavailable"),
        });
    }

    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
        cx.set_app_identity(omnimeter_core::sys::APP_USER_MODEL_ID, "OmniMeter");
        let _ = cx.text_system().add_fonts(
            omnimeter_core::fonts::bundled_fonts()
                .into_iter()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
        );
        gpui_kit::init(cx);
        let cfg = config::load();
        cx.bind_keys([
            KeyBinding::new("alt-f4", QuitStudio, None),
            KeyBinding::new("ctrl-k", TogglePalette, None),
            KeyBinding::new("escape", CloseHud, None),
            KeyBinding::new("ctrl-1", SwitchTab1, None),
            KeyBinding::new("ctrl-2", SwitchTab2, None),
            KeyBinding::new("ctrl-3", SwitchTab3, None),
            KeyBinding::new("ctrl-4", SwitchTab4, None),
            KeyBinding::new("ctrl-5", SwitchTab5, None),
            KeyBinding::new("ctrl-6", SwitchTab6, None),
            KeyBinding::new("ctrl-7", SwitchTab7, None),
            KeyBinding::new("ctrl-8", SwitchTab8, None),
            KeyBinding::new("ctrl-9", SwitchTab9, None),
            KeyBinding::new("f1", OpenGuide, None),
            KeyBinding::new("ctrl-f", FocusSearch, None),
        ]);

        if is_hud {
            unsafe {
                let hud_title = HSTRING::from(HUD_WINDOW_TITLE);
                if let Ok(existing) = FindWindowW(None, &hud_title) {
                    if !existing.is_invalid() {
                        let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                        cx.quit();
                        return;
                    }
                }
            }
            let mut snap = BusSnapshot::default();
            if let Some(r) = BusReader::open() {
                let _ = r.read_if_changed(None, &mut snap);
            }
            let (hud_w, hud_h) = cfg.palette_dimensions(false);
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(hud_w), px(hud_h)), cx)),
                window_min_size: Some(size(px(400.), px(340.))),
                kind: WindowKind::PopUp,
                window_background: gpui_kit::WindowBackgroundAppearance::Transparent,
                titlebar: None,
                focus: true,
                ..Default::default()
            };
            let _ = gpui_kit::open_window(opts, cx, |window, cx| {
                window.activate_window();
                window.set_window_title(HUD_WINDOW_TITLE);
                set_windows_icon(window);
                theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
                let view = cx.new(|cx| RaycastHud::new(snap, window, cx));
                view.update(cx, |view, cx| {
                    cx.observe_window_activation(window, |view, window, cx| {
                        if !window.is_window_active() && !view.is_elevated_busy() {
                            view.start_close(window, cx);
                        }
                    })
                    .detach();
                    view.load_initial_results(cx);
                });
                let close_view = view.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    close_view
                        .update(cx, |view, cx| view.start_close(window, cx))
                        .is_err()
                });
                let weak = view.downgrade();
                cx.spawn(async move |cx| {
                    let mut reader = BusReader::open();
                    let mut cursor = None;
                    loop {
                        Timer::after(Duration::from_millis(350)).await;
                        if reader.is_none() {
                            reader = BusReader::open();
                        }
                        if let Some(r) = &reader {
                            if r.is_shutting_down() {
                                cx.update(|cx| cx.quit());
                                break;
                            }
                            let mut next = BusSnapshot::default();
                            if let Ok(true) = r.read_if_changed(cursor, &mut next) {
                                cursor = Some((next.generation, next.head));
                                if weak
                                    .update(cx, |v, cx| v.update_snapshot(next, cx))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                })
                .detach();
                view
            });
        } else {
            let initial_bounds = restored_studio_bounds(cfg.studio_bounds, cx);
            let opts = WindowOptions {
                window_bounds: Some(initial_bounds),
                window_min_size: Some(size(px(640.), px(520.))),
                ..TitleBar::window_options()
            };
            let _ = gpui_kit::open_window(opts, cx, |window, cx| {
                window.activate_window();
                window.set_window_title("OmniMeter");
                set_windows_icon(window);
                theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
                cx.new(|cx| OmniStudio::new(initial_req, window, cx))
            });
        }
    });
}

#[cfg(test)]
mod tests {

    use crate::shell::clamp_rect_to_displays;

    #[test]
    fn probe_host_validation_accepts_ips_and_hosts_and_rejects_bad_input() {
        use super::OmniStudio;
        assert!(OmniStudio::validate_probe_host("1.1.1.1").is_ok());
        assert!(OmniStudio::validate_probe_host("2606:4700:4700::1111").is_ok());
        assert!(OmniStudio::validate_probe_host("dns.google").is_ok());
        assert!(OmniStudio::validate_probe_host("  cloudflare.com  ").is_ok());
        assert!(OmniStudio::validate_probe_host("").is_err());
        assert!(OmniStudio::validate_probe_host("https://1.1.1.1").is_err());
        assert!(OmniStudio::validate_probe_host("bad host").is_err());
        assert!(OmniStudio::validate_probe_host("-bad-.com").is_err());
    }

    #[test]
    fn clamps_offscreen_saved_bounds_onto_nearest_display() {
        let displays = [(0, 0, 1920, 1032)];
        // Monitor 2 was disconnected at x = 2200
        let clamped = clamp_rect_to_displays((2200, 150, 1240, 820), &displays).unwrap();
        assert_eq!(clamped, (680, 150, 1240, 820));

        // Oversized window shrinks into work area while respecting minimums
        let shrunk = clamp_rect_to_displays((-200, -100, 2600, 1600), &displays).unwrap();
        assert_eq!(shrunk, (0, 0, 1920, 1032));

        // High-DPI small screen shorter than 520dp clamps height inside display rather than overflowing
        let tiny_displays = [(0, 0, 900, 480)];
        let tiny = clamp_rect_to_displays((40, 40, 1240, 820), &tiny_displays).unwrap();
        assert_eq!(tiny, (0, 0, 900, 480));
    }
}
