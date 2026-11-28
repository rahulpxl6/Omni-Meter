//! `omnimeter-studio.exe`: Flagship GPUI Kit (`0.11.0`) Command Center & Raycast HUD.
//!
//! Craft & UX Upgrades:
//! * Raycast multi-layer elevation depth: distinct Canvas, Sidebar, Card, Well, and Raised Button planes.
//! * Crisp Windows `Segoe UI Variable Text` + `Cascadia Mono` typography + `260ms` motion easing.
//! * Properly bounded `AreaChart` (`flex_1().min_h(px(184.))` + non-degenerate `.y_domain`) & smooth `Progress` bars.
//! * In-window `Ctrl+K` Command Palette modal (Esc / click-outside / [X] dismiss) + unified `QuitAll` across Pill & HUD.
//! * Minimum window size (`640x520`), responsive TitleBar/Sidebar icon alignment & footer status bar, and real `.exe` icons.

#![windows_subsystem = "windows"]

mod app_icons;
mod brand;
mod charts;
mod series;
mod hud;
mod pages;
mod pill_preview;
mod shader_fx;
mod smooth_scroll;
mod theme_engine;

use app_icons::AppIconCache;
use brand::{brand_mark, studio_app_icon, tabular_nums, usage_accent};
use charts::{ChartSeries, TelemetryAreaChart};
use chrono::{Datelike, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use gpui_kit::component::sidebar::SidebarToggleButton;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{Column, ColumnSort, DataTable, TableDelegate, TableEvent, TableState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, canvas, div, px, size, App, Bounds, ClipboardItem, Context, Div, ElementId, Entity,
    FocusHandle, Hsla, IntoElement, KeyBinding, Keystroke, ParentElement, Pixels, Point, Render,
    RenderImage, ScrollEvent, Stateful, Styled, Subscription, Window, WindowBounds, WindowKind,
    WindowOptions,
};
use hud::{
    build_app_groups, build_palette_panel, next_theme_preset, AppGroupSummary, CloseHud,
    PaletteAction, PaletteInspect, PaletteInspectCmd, PalettePanelData, RaycastHud, TogglePalette,
    HUD_WINDOW_TITLE,
};
use omnimeter_core::config::{self, Config, MB};
use omnimeter_core::format;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::service_table::{SERVICE_EXE, SERVICE_NAME};
use omnimeter_ipc::shm::{BusReader, BusSnapshot, StudioPage};
use omnimeter_sensors::network::{self, Adapter};
use omnimeter_sensors::processes::{
    self, ProcessEntry, ProcessMonitor, ServiceAction, ServiceEntry, ServiceState,
};
use omnimeter_sensors::sockets::{self, TcpSocketRow};
use omnimeter_storage::{self as tsdb, AppHistoryRow, PeriodRow};
use smol::Timer;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LPARAM, WPARAM};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

actions!(omnimeter_studio, [QuitStudio]);

/// Raised surface panel for primary grouped sections (Settings rows, preview strips, dialogs).
pub(crate) fn surface_card(cx: &App) -> Div {
    v_flex()
        .p_5()
        .gap_3p5()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
        .shadow(theme_engine::card_shadow(cx.theme().is_dark()))
}

/// Sleek hairline-bordered obsidian band (no stacked box-in-box borders inside).
pub(crate) fn hairline_panel(cx: &App) -> Div {
    v_flex()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
}

/// Editorial page header strip placed directly on canvas above a subtle 1px hairline.
pub(crate) fn page_header(
    eyebrow: &str,
    title: impl Into<String>,
    right: gpui_kit::AnyElement,
    cx: &App,
) -> Div {
    h_flex()
        .w_full()
        .pb_4()
        .justify_between()
        .items_end()
        .flex_wrap()
        .gap_3()
        .border_b_1()
        .border_color(cx.theme().border.opacity(0.75))
        .child(
            v_flex()
                .gap_0p5()
                .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(eyebrow.to_string()))
                .child(div().text_xl().font_semibold().text_color(cx.theme().foreground).child(title.into())),
        )
        .child(right)
}

/// Recessed inset well inside panels for secondary containers.
pub(crate) fn inset_well(cx: &App) -> Div {
    v_flex()
        .p_3()
        .gap_2()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .bg(cx.theme().muted)
}

/// Clickable tile/swatch with crisp tactile button cap lift, pointer cursor, and hover border brightening.
pub(crate) fn interactive_card(id: impl Into<ElementId>, active: bool, cx: &App) -> Stateful<Div> {
    let hover_bg = cx.theme().button_hover;
    let hover_border = cx.theme().foreground.opacity(0.28);
    div()
        .id(id)
        .cursor_pointer()
        .p_3p5()
        .rounded_xl()
        .border_1()
        .border_color(if active {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .bg(if active {
            cx.theme().primary.opacity(0.11)
        } else {
            cx.theme().button
        })
        .shadow(theme_engine::control_shadow(cx.theme().is_dark()))
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
}

/// Passive read-only metadata label — flat/borderless so it NEVER mimics clickable buttons.
pub(crate) fn meta_chip(label: &str, dot_color: Option<Hsla>, cx: &App) -> Div {
    h_flex()
        .gap_1p5()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded_md()
        .bg(cx.theme().background.opacity(0.55))
        .when_some(dot_color, |row, col| {
            row.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
        })
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(label.to_string()))
}

fn config_file_mtime() -> Option<SystemTime> {
    std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok()
}

pub(crate) fn shutdown_all_processes() {
    let _ = control::send_command(&ControlCommand::QuitAll);
}

#[derive(Clone)]
pub(crate) struct ChartPoint {
    t: String,
    down_mb: f64,
    up_mb: f64,
    cpu_pct: f64,
    gpu_pct: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistScale {
    Day,
    Month,
    Year,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActivityTabMode {
    AllProcesses,
    NetworkActive,
    Services,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppSortCol {
    Name,
    Cpu,
    Down,
    Up,
    Ram,
    Pid,
    SvcId,
    SvcState,
}

pub(crate) struct ActivityTable {
    measured_pids: std::collections::HashSet<u32>,
    unit: format::UnitMode,
    decimals: format::Decimals,
    mode: ActivityTabMode,
    all_procs: Vec<ProcessEntry>,
    procs: Vec<ProcessEntry>,
    all_svcs: Vec<ServiceEntry>,
    svcs: Vec<ServiceEntry>,
    filter: String,
    columns: Vec<Column>,
    sort_col: AppSortCol,
    sort_dir: ColumnSort,
    icon_cache: Rc<RefCell<AppIconCache>>,
}

impl ActivityTable {
    fn proc_columns() -> Vec<Column> {
        vec![
            Column::new("app", "Application / Process").width(260.).sortable(),
            Column::new("cpu", "CPU").width(76.).sortable(),
            Column::new("down", "Down/s").width(105.).sortable(),
            Column::new("up", "Up/s").width(105.).sortable(),
            Column::new("ram", "Memory").width(105.).sortable(),
            Column::new("pid", "PID").width(78.).sortable(),
        ]
    }

    fn svc_columns() -> Vec<Column> {
        vec![
            Column::new("svc_disp", "Service Display Name").width(290.).sortable(),
            Column::new("svc_id", "Service ID").width(205.).sortable(),
            Column::new("svc_state", "State").width(105.).sortable(),
            Column::new("svc_pid", "PID").width(85.).sortable(),
        ]
    }

    fn new(icon_cache: Rc<RefCell<AppIconCache>>) -> Self {
        Self {
            mode: ActivityTabMode::AllProcesses,
            measured_pids: Default::default(),
            unit: format::UnitMode::Bytes,
            decimals: format::Decimals::Auto,
            all_procs: Vec::new(),
            procs: Vec::new(),
            all_svcs: Vec::new(),
            svcs: Vec::new(),
            filter: String::new(),
            columns: Self::proc_columns(),
            sort_col: AppSortCol::Ram,
            sort_dir: ColumnSort::Descending,
            icon_cache,
        }
    }

    fn set_mode(&mut self, mode: ActivityTabMode) {
        if self.mode != mode {
            let was_svc = self.mode == ActivityTabMode::Services;
            let now_svc = mode == ActivityTabMode::Services;
            self.mode = mode;
            if was_svc != now_svc {
                self.columns = if now_svc { Self::svc_columns() } else { Self::proc_columns() };
                self.sort_col = if now_svc {
                    AppSortCol::SvcState
                } else if mode == ActivityTabMode::NetworkActive {
                    AppSortCol::Down
                } else {
                    AppSortCol::Ram
                };
                self.sort_dir = ColumnSort::Descending;
            }
            self.rebuild();
        }
    }

    fn set_data(&mut self, procs: Vec<ProcessEntry>, svcs: Vec<ServiceEntry>) {
        self.all_procs = procs;
        self.all_svcs = svcs;
        self.rebuild();
    }

    fn set_filter(&mut self, query: String) {
        self.filter = query.trim().to_ascii_lowercase();
        self.rebuild();
    }

    fn row_process(&self, row_ix: usize) -> Option<&ProcessEntry> {
        (self.mode != ActivityTabMode::Services)
            .then(|| self.procs.get(row_ix))
            .flatten()
    }

    fn row_service(&self, row_ix: usize) -> Option<&ServiceEntry> {
        (self.mode == ActivityTabMode::Services)
            .then(|| self.svcs.get(row_ix))
            .flatten()
    }

    fn rebuild(&mut self) {
        let q = &self.filter;
        let dir = self.sort_dir;
        if self.mode == ActivityTabMode::Services {
            self.procs.clear();
            self.svcs = self
                .all_svcs
                .iter()
                .filter(|s| {
                    q.is_empty()
                        || s.display_name.to_ascii_lowercase().contains(q)
                        || s.name.to_ascii_lowercase().contains(q)
                        || s.pid.to_string().contains(q)
                })
                .cloned()
                .collect();
            self.svcs.sort_by(|a, b| {
                let ord = match self.sort_col {
                    AppSortCol::SvcId => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    AppSortCol::SvcState => (a.state == ServiceState::Running).cmp(&(b.state == ServiceState::Running)),
                    AppSortCol::Pid => a.pid.cmp(&b.pid),
                    _ => a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()),
                };
                match dir {
                    ColumnSort::Ascending => ord,
                    _ => ord.reverse(),
                }
            });
            return;
        }

        self.svcs.clear();
        self.procs = self
            .all_procs
            .iter()
            .filter(|p| {
                if self.mode == ActivityTabMode::NetworkActive && p.down_bps + p.up_bps <= 1.0 {
                    return false;
                }
                q.is_empty()
                    || p.name.to_ascii_lowercase().contains(q)
                    || p.path.to_ascii_lowercase().contains(q)
                    || p.pid.to_string().contains(q)
            })
            .cloned()
            .collect();
        self.procs.sort_by(|a, b| {
            let ord = match self.sort_col {
                AppSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                AppSortCol::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
                AppSortCol::Down => a.down_bps.total_cmp(&b.down_bps),
                AppSortCol::Up => a.up_bps.total_cmp(&b.up_bps),
                AppSortCol::Ram => a.ram_bytes.cmp(&b.ram_bytes),
                AppSortCol::Pid => a.pid.cmp(&b.pid),
                _ => a.ram_bytes.cmp(&b.ram_bytes),
            };
            match dir {
                ColumnSort::Ascending => ord,
                _ => ord.reverse(),
            }
        });
    }
}

impl TableDelegate for ActivityTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        if self.mode == ActivityTabMode::Services {
            self.svcs.len()
        } else {
            self.procs.len()
        }
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(&mut self, col_ix: usize, sort: ColumnSort, _: &mut Window, _: &mut Context<TableState<Self>>) {
        self.sort_col = if self.mode == ActivityTabMode::Services {
            match col_ix {
                0 => AppSortCol::Name,
                1 => AppSortCol::SvcId,
                2 => AppSortCol::SvcState,
                _ => AppSortCol::Pid,
            }
        } else {
            match col_ix {
                0 => AppSortCol::Name,
                1 => AppSortCol::Cpu,
                2 => AppSortCol::Down,
                3 => AppSortCol::Up,
                4 => AppSortCol::Ram,
                _ => AppSortCol::Pid,
            }
        };
        self.sort_dir = sort;
        self.rebuild();
    }

    fn render_td(&mut self, row_ix: usize, col_ix: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        if self.mode == ActivityTabMode::Services {
            let Some(svc) = self.svcs.get(row_ix) else {
                return div().into_any_element();
            };
            return match col_ix {
                0 => h_flex()
                    .gap_2p5()
                    .items_center()
                    .overflow_hidden()
                    .child(Icon::new(IconName::Server).small().text_color(if svc.state == ServiceState::Running { cx.theme().green } else { cx.theme().muted_foreground }))
                    .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(svc.display_name.clone()))
                    .into_any_element(),
                1 => div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(svc.name.clone()).into_any_element(),
                2 => {
                    let dot = match svc.state {
                        ServiceState::Running => Some(cx.theme().green),
                        ServiceState::Stopped => Some(cx.theme().muted_foreground),
                        _ => Some(cx.theme().yellow),
                    };
                    meta_chip(svc.state.label(), dot, cx).into_any_element()
                }
                _ => div()
                    .text_sm()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .child(if svc.pid > 0 { format!("{}", svc.pid) } else { "—".into() })
                    .into_any_element(),
            };
        }

        let Some(row) = self.procs.get(row_ix) else {
            return div().into_any_element();
        };
        if col_ix == 0 {
            let icon = {
                let mut cache = self.icon_cache.borrow_mut();
                studio_app_icon(&mut cache, &row.path, &row.name, 18.0, cx)
            };
            return h_flex()
                .gap_2p5()
                .items_center()
                .overflow_hidden()
                .child(icon)
                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(row.name.clone()))
                .into_any_element();
        }
        let label = match col_ix {
            1 => format!("{:.1}%", row.cpu_pct),
            2 | 3 if !self.measured_pids.contains(&row.pid) => "—".into(),
            2 => format::speed(row.down_bps as f64, self.unit, self.decimals).to_string(),
            3 => format::speed(row.up_bps as f64, self.unit, self.decimals).to_string(),
            4 => format::bytes(row.ram_bytes),
            _ => format!("{}", row.pid),
        };
        let color = match col_ix {
            1 if row.cpu_pct >= 25.0 => cx.theme().yellow,
            2 if row.down_bps > 16_384.0 => cx.theme().chart_1,
            3 if row.up_bps > 16_384.0 => cx.theme().chart_2,
            5 => cx.theme().muted_foreground,
            _ => cx.theme().foreground,
        };
        div()
            .text_sm()
            .map(|d| {
                if col_ix == 5 {
                    d.font_family(cx.theme().mono_font_family.clone())
                } else {
                    d.font_features(tabular_nums()).font_medium()
                }
            })
            .text_color(color)
            .child(label)
            .into_any_element()
    }
}

pub(crate) fn is_telemetry_service_running() -> (bool, bool) {
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else {
            return (false, false);
        };
        let svc = OpenServiceW(scm, SERVICE_NAME, SERVICE_QUERY_STATUS);
        let res = match svc {
            Ok(h) => {
                let mut st = SERVICE_STATUS::default();
                let running = QueryServiceStatus(h, &mut st).is_ok() && st.dwCurrentState == SERVICE_RUNNING;
                let _ = CloseServiceHandle(h);
                (true, running)
            }
            Err(_) => (false, false),
        };
        let _ = CloseServiceHandle(scm);
        res
    }
}

pub(crate) fn manage_service_elevated(install: bool) -> Result<(), String> {
    let exe = omnimeter_core::sys::exe_path()
        .parent()
        .map(|d| d.join(SERVICE_EXE))
        .unwrap_or_else(|| SERVICE_EXE.into());
    if install && !exe.exists() {
        return Err(format!("Service binary missing: {}", exe.display()));
    }
    let file = HSTRING::from(exe.as_os_str());
    let args = if install { w!("--install") } else { w!("--uninstall") };
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: 0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|_| "Administrator approval declined".to_string())?;
        if !info.hProcess.is_invalid() {
            let _ = WaitForSingleObject(info.hProcess, INFINITE);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
            if code != 0 {
                return Err(format!("Service setup exited with code {code}"));
            }
        }
    }
    Ok(())
}

pub(crate) struct OmniStudio {
    pub(crate) page: StudioPage,
    pub(crate) cfg: Config,
    pub(crate) cfg_mtime: Option<SystemTime>,
    pub(crate) pending_ping_sync: bool,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) sidebar_t: f32,
    sidebar_animating: bool,
    sidebar_anim_last: Instant,
    pub(crate) palette_open: bool,
    pub(crate) palette_t: f32,
    palette_animating: bool,
    palette_anim_last: Instant,
    palette_last_refresh: Instant,
    root_focus: FocusHandle,
    pending_root_focus: bool,
    pub(crate) pending_palette_focus: bool,
    pub(crate) palette_cmd: Entity<CommandState>,
    pub(crate) reader: Option<BusReader>,
    pub(crate) cursor: Option<(u64, u64)>,
    pub(crate) snap: BusSnapshot,
    pub(crate) live_window_secs: usize,
    pub(crate) points: VecDeque<ChartPoint>,
    pub(crate) db_minute_cache: Vec<tsdb::MinuteRecord>,
    pub(crate) db_minute_last: Instant,
    was_fresh: bool,
    maintenance_busy: bool,
    pub(crate) activity_table: Entity<TableState<ActivityTable>>,
    pub(crate) activity_search: Entity<InputState>,
    pub(crate) socket_search: Entity<InputState>,
    pub(crate) ping_input: Entity<InputState>,
    pub(crate) hist_scale: HistScale,
    pub(crate) hist_anchor: NaiveDate,
    pub(crate) hist_rows: Vec<PeriodRow>,
    pub(crate) hist_apps: Vec<AppHistoryRow>,
    pub(crate) adapters: Vec<Adapter>,
    pub(crate) sockets: Vec<TcpSocketRow>,
    pub(crate) pid_names: HashMap<u32, String>,
    pub(crate) svc_installed: bool,
    pub(crate) svc_running: bool,
    pub(crate) proc_mon: Option<ProcessMonitor>,
    diagnostics_busy: bool,
    pub(crate) proc_snapshot: Vec<ProcessEntry>,
    pub(crate) app_groups: Vec<AppGroupSummary>,
    pub(crate) svc_snapshot: Vec<ServiceEntry>,
    pub(crate) activity_mode: ActivityTabMode,
    pub(crate) selected_pid: Option<u32>,
    pub(crate) selected_service: Option<String>,
    pub(crate) palette_inspect: Option<PaletteInspect>,
    pub(crate) designer_preview_hover: bool,
    pub(crate) designer_preview_dark: bool,
    pub(crate) confirm_clear_history: bool,
    pub(crate) battery_env: omnimeter_sensors::battery_advisor::BatteryEnvProbe,
    pub(crate) icon_cache: Rc<RefCell<AppIconCache>>,
    pub(crate) scroll: smooth_scroll::SmoothScroll,
    dither_tex: Arc<RenderImage>,
    prev_narrow: bool,
    pub(crate) status_toast: Option<String>,
    pub(crate) status_is_err: bool,
    _subs: Vec<Subscription>,
}

impl OmniStudio {
    fn new(initial_page: StudioPage, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = config::load();
        let cfg_mtime = config_file_mtime();
        theme_engine::apply_preset(cfg.theme, Some(window), cx);

        // Enforce unified shutdown when Studio window closes unless Keep Background is enabled.
        let view_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            let keep_bg = view_close
                .update(cx, |this, _| this.cfg.keep_background_on_close)
                .unwrap_or(false);
            if !keep_bg {
                shutdown_all_processes();
            }
            true
        });

        let icon_cache = Rc::new(RefCell::new(AppIconCache::default()));
        let activity_table = cx.new(|cx| {
            TableState::new(ActivityTable::new(icon_cache.clone()), window, cx)
                .col_selectable(false)
                .col_movable(false)
        });
        let activity_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter processes, paths, or PIDs...")
        });
        let socket_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter PID, endpoint, or state...")
        });
        let ping_initial = cfg.ping_target.clone();
        let ping_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Custom host / IP (e.g. 1.1.1.1)");
            st.set_value(ping_initial, window, cx);
            st
        });
        let palette_cmd = cx.new(|cx| CommandState::new(window, cx));

        let sub_act = cx.subscribe_in(&activity_search, window, |this, inp, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = inp.read(cx).value().to_string();
                this.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_filter(q);
                    cx.notify();
                });
            }
        });
        let sub_sock = cx.subscribe_in(&socket_search, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let _ = &this.socket_search;
                cx.notify();
            }
        });
        let sub_ping = cx.subscribe_in(&ping_input, window, |this, inp, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let target = inp.read(cx).value().trim().to_string();
                if !target.is_empty() {
                    this.cfg.ping_target = target;
                    this.save_and_apply(window, cx);
                    this.status_toast = Some(format!("Ping probe set to {}", this.cfg.ping_target));
                }
            }
        });

        let sub_table = cx.subscribe_in(&activity_table, window, |this, tbl, ev: &TableEvent, _, cx| {
            match *ev {
                TableEvent::SelectRow(ix) => {
                    tbl.read_with(cx, |t, _| {
                        if let Some(p) = t.delegate().row_process(ix) {
                            this.selected_pid = Some(p.pid);
                            this.selected_service = None;
                        } else if let Some(s) = t.delegate().row_service(ix) {
                            this.selected_service = Some(s.name.clone());
                            this.selected_pid = None;
                        }
                    });
                    cx.notify();
                }
                TableEvent::DoubleClickedRow(ix) => {
                    let target = tbl.read_with(cx, |t, _| {
                        if let Some(p) = t.delegate().row_process(ix) {
                            Some(PaletteInspect::Process(p.clone()))
                        } else if let Some(s) = t.delegate().row_service(ix) {
                            let bin = processes::query_service_binary(&s.name);
                            Some(PaletteInspect::Service {
                                entry: s.clone(),
                                binary_path: bin,
                            })
                        } else {
                            None
                        }
                    });
                    if let Some(insp) = target {
                        this.open_palette_with(Some(insp), cx);
                    }
                }
                _ => {}
            }
        });

        let (svc_installed, svc_running) = is_telemetry_service_running();
        let designer_preview_dark = cfg.theme != omnimeter_core::config::ThemePreset::FluentLight;
        let root_focus = cx.focus_handle();
        window.focus(&root_focus, cx);

        let mut studio = Self {
            page: initial_page,
            cfg,
            cfg_mtime,
            pending_ping_sync: false,
            sidebar_collapsed: false,
            sidebar_t: 1.0,
            sidebar_animating: false,
            sidebar_anim_last: Instant::now(),
            palette_open: false,
            palette_t: 0.0,
            palette_animating: false,
            palette_anim_last: Instant::now(),
            palette_last_refresh: Instant::now() - Duration::from_secs(10),
            root_focus,
            pending_root_focus: false,
            pending_palette_focus: false,
            palette_cmd,
            reader: BusReader::open(),
            cursor: None,
            snap: BusSnapshot::default(),
            live_window_secs: 60,
            points: VecDeque::with_capacity(300),
            db_minute_cache: Vec::new(),
            db_minute_last: Instant::now() - Duration::from_secs(60),
            was_fresh: false,
            maintenance_busy: false,
            activity_table,
            activity_search,
            socket_search,
            ping_input,
            hist_scale: HistScale::Month,
            hist_anchor: Local::now().date_naive(),
            hist_rows: Vec::new(),
            hist_apps: Vec::new(),
            adapters: omnimeter_sensors::network::list_adapters(),
            sockets: Vec::new(),
            pid_names: HashMap::new(),
            svc_installed,
            svc_running,
            proc_mon: Some(ProcessMonitor::default()),
            diagnostics_busy: false,
            proc_snapshot: Vec::new(),
            app_groups: Vec::new(),
            svc_snapshot: Vec::new(),
            activity_mode: ActivityTabMode::AllProcesses,
            selected_pid: None,
            selected_service: None,
            palette_inspect: None,
            designer_preview_hover: false,
            designer_preview_dark,
            confirm_clear_history: false,
            battery_env: Default::default(),
            icon_cache,
            scroll: smooth_scroll::SmoothScroll::new(),
            dither_tex: shader_fx::build_bayer_dither_texture(5),
            prev_narrow: false,
            status_toast: None,
            status_is_err: false,
            _subs: vec![sub_act, sub_sock, sub_ping, sub_table],
        };
        studio.poll_bus(cx);
        studio.scan_battery_env();
        studio.reload_history();
        if initial_page == StudioPage::Diagnostics {
            studio.refresh_diagnostics(cx);
        } else if initial_page == StudioPage::Activity {
            studio.refresh_activity_snapshot(cx);
        }

        cx.spawn(async move |this, cx| {
            let mut ticks = 0u64;
            loop {
                Timer::after(Duration::from_millis(450)).await;
                ticks += 1;
                let res = this.update(cx, |this, cx| {
                    if let Some(r) = &this.reader {
                        if r.is_shutting_down() {
                            cx.quit();
                            return;
                        }
                    }
                    this.poll_bus(cx);
                    this.sync_config_from_disk(cx);
                    if ticks.is_multiple_of(4) && this.page == StudioPage::Activity && !this.palette_open {
                        this.refresh_activity_snapshot(cx);
                    }
                    if ticks.is_multiple_of(6) {
                        let (inst, run) = is_telemetry_service_running();
                        this.svc_installed = inst;
                        this.svc_running = run;
                        if this.page == StudioPage::Diagnostics {
                            this.refresh_diagnostics(cx);
                        }
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        })
        .detach();

        studio
    }

    fn refresh_activity_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(mut monitor) = self.proc_mon.take() else { return; };
        let apps = if self.snap.is_fresh() && self.snap.apps_state == omnimeter_ipc::shm::AppsServiceState::Counting {
            self.snap.apps.clone()
        } else { Vec::new() };
        let measured_pids = apps.iter().map(|a| a.pid).collect();
        let include_services = self.activity_mode == ActivityTabMode::Services || self.palette_open || self.svc_snapshot.is_empty();
        cx.spawn(async move |this, cx| {
            let (monitor, procs, services, groups) = cx.background_spawn(async move {
                let mut procs = monitor.sample(&apps);
                procs.sort_by(|a,b| {
                    let active = |p: &ProcessEntry| p.down_bps + p.up_bps > 128.0;
                    active(b).cmp(&active(a)).then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
                });
                let groups = build_app_groups(&procs);
                let services = include_services.then(processes::list_services);
                (monitor, procs, services, groups)
            }).await;
            let _ = this.update(cx, |this,cx| {
                this.proc_mon = Some(monitor);
                if let Some(rows) = services { this.svc_snapshot = rows; }
                this.app_groups = groups;
                this.proc_snapshot = procs.clone();
                let services = this.svc_snapshot.clone();
                this.activity_table.update(cx, |t,cx| {
                    let table = t.delegate_mut();
                    table.measured_pids = measured_pids;
                    table.unit = this.cfg.unit;
                    table.decimals = this.cfg.decimals;
                    table.set_data(procs, services);
                    cx.notify();
                });
                cx.notify();
            });
        }).detach();
    }

    fn toggle_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_palette(cx);
        } else {
            // Dismiss any standalone `--hud` popup so two palettes never coexist.
            unsafe {
                let title = HSTRING::from(HUD_WINDOW_TITLE);
                if let Ok(hwnd) = FindWindowW(None, &title) {
                    if !hwnd.is_invalid() {
                        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            self.open_palette(cx);
        }
    }

    fn open_palette(&mut self, cx: &mut Context<Self>) {
        self.open_palette_with(None, cx);
    }

    fn open_palette_with(&mut self, inspect: Option<PaletteInspect>, cx: &mut Context<Self>) {
        if self.palette_open && inspect.is_none() {
            self.pending_palette_focus = true;
            cx.notify();
            return;
        }
        self.palette_open = true;
        self.status_is_err = false;
        self.palette_inspect = inspect;
        self.pending_root_focus = false;
        self.pending_palette_focus = self.palette_inspect.is_none();

        let needs_refresh = self.proc_snapshot.is_empty()
            || self.svc_snapshot.is_empty()
            || self.palette_last_refresh.elapsed() >= Duration::from_secs(2);
        if needs_refresh {
            cx.spawn(async move |this, cx| {
                Timer::after(Duration::from_millis(85)).await;
                let svcs = cx
                    .background_spawn(async { processes::list_services() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if !this.palette_open {
                        return;
                    }
                    this.svc_snapshot = svcs;
                    this.refresh_activity_snapshot(cx);
                    this.palette_last_refresh = Instant::now();
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn close_palette(&mut self, cx: &mut Context<Self>) {
        self.palette_open = false;
        self.pending_palette_focus = false;
        self.pending_root_focus = true;
        cx.notify();
    }

    fn kick_palette_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.palette_open { 1.0 } else { 0.0 };
        if !self.cfg.animations {
            if (target - self.palette_t).abs() > 1e-4 {
                self.palette_t = target;
                if target <= 0.01 {
                    self.finalize_palette_close();
                }
            }
            return;
        }
        if self.palette_animating || (target - self.palette_t).abs() <= 0.008 {
            return;
        }
        self.palette_animating = true;
        self.palette_anim_last = Instant::now();
        Self::schedule_palette_frame(cx.entity().clone(), window);
    }

    fn finalize_palette_close(&mut self) {
        self.palette_inspect = None;
        if self.page != StudioPage::Activity {
            self.proc_snapshot.clear();
            self.proc_snapshot.shrink_to_fit();
            self.app_groups.clear();
            self.app_groups.shrink_to_fit();
            self.svc_snapshot.clear();
            self.svc_snapshot.shrink_to_fit();
        }
    }

    fn schedule_palette_frame(view: Entity<Self>, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let target = if this.palette_open { 1.0 } else { 0.0 };
                let now = Instant::now();
                let dt = now
                    .duration_since(this.palette_anim_last)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                this.palette_anim_last = now;
                let tau = if this.palette_open { 0.055 } else { 0.042 };
                let diff = target - this.palette_t;
                if diff.abs() <= 0.008 {
                    this.palette_t = target;
                    this.palette_animating = false;
                    if !this.palette_open {
                        this.finalize_palette_close();
                    }
                } else {
                    let k = 1.0 - (-dt / tau).exp();
                    this.palette_t += diff * k;
                    keep_going = true;
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_palette_frame(view, window);
            }
        });
    }

    fn kick_sidebar_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.sidebar_collapsed { 0.0 } else { 1.0 };
        if !self.cfg.animations {
            if (target - self.sidebar_t).abs() > 1e-4 {
                self.sidebar_t = target;
            }
            self.sidebar_animating = false;
            return;
        }
        if self.sidebar_animating || (target - self.sidebar_t).abs() <= 0.008 {
            return;
        }
        self.sidebar_animating = true;
        self.sidebar_anim_last = Instant::now();
        Self::schedule_sidebar_frame(cx.entity().clone(), window);
    }

    fn schedule_sidebar_frame(view: Entity<Self>, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let target = if this.sidebar_collapsed { 0.0 } else { 1.0 };
                let now = Instant::now();
                let dt = now
                    .duration_since(this.sidebar_anim_last)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                this.sidebar_anim_last = now;
                let diff = target - this.sidebar_t;
                if diff.abs() <= 0.008 {
                    this.sidebar_t = target;
                    this.sidebar_animating = false;
                } else {
                    let k = 1.0 - (-dt / 0.052).exp();
                    this.sidebar_t += diff * k;
                    keep_going = true;
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_sidebar_frame(view, window);
            }
        });
    }

    fn handle_palette_confirm(&mut self, act: PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            PaletteAction::Message(m) => {
                self.status_toast = Some(m);
                self.status_is_err = false;
                self.close_palette(cx);
            }
            PaletteAction::Navigate(pg) => {
                self.page = pg;
                self.close_palette(cx);
                self.scroll.reset();
                if pg == StudioPage::History {
                    self.reload_history();
                } else if pg == StudioPage::Diagnostics {
                    self.refresh_diagnostics(cx);
                } else if pg == StudioPage::Activity {
                    self.refresh_activity_snapshot(cx);
                }
            }
            PaletteAction::CycleTheme => {
                self.cfg.theme = next_theme_preset(self.cfg.theme);
                self.designer_preview_dark = self.cfg.theme != config::ThemePreset::FluentLight;
                theme_engine::apply_preset(self.cfg.theme, Some(window), cx);
                self.close_palette(cx);
                self.status_toast = Some(format!("Theme switched to {:?}", self.cfg.theme));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleUnits => {
                self.cfg.unit = match self.cfg.unit {
                    format::UnitMode::Bytes => format::UnitMode::Bits,
                    format::UnitMode::Bits => format::UnitMode::Bytes,
                };
                self.close_palette(cx);
                self.status_toast = Some(format!(
                    "Speed units set to {}",
                    if self.cfg.unit == format::UnitMode::Bits { "Bits/s" } else { "Bytes/s" }
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleStacked => {
                self.cfg.layout = match self.cfg.layout {
                    config::MeterLayout::Stacked => config::MeterLayout::Inline,
                    config::MeterLayout::Inline => config::MeterLayout::Stacked,
                };
                self.close_palette(cx);
                self.status_toast = Some(format!(
                    "Pill layout set to {}",
                    if self.cfg.layout == config::MeterLayout::Stacked { "Stacked" } else { "Inline" }
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleGrouping => {
                self.cfg.pill_grouping = match self.cfg.pill_grouping {
                    config::PillGrouping::Unified => config::PillGrouping::Separate,
                    config::PillGrouping::Separate => config::PillGrouping::Unified,
                };
                self.close_palette(cx);
                self.status_toast = Some(format!("Pill grouping set to {:?}", self.cfg.pill_grouping));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::QuitAll => {
                shutdown_all_processes();
                cx.quit();
            }
            PaletteAction::KillAllByName(name) => {
                match processes::terminate_all_by_name(&name) {
                    Ok(msg) => {
                        self.status_toast = Some(msg);
                        self.status_is_err = false;
                        self.refresh_activity_snapshot(cx);
                    }
                    Err(e) => {
                        self.status_toast = Some(e);
                        self.status_is_err = true;
                    }
                }
                self.palette_cmd.update(cx, |s, cx| s.set_query("", window, cx));
            }
            PaletteAction::InspectProcess(p) => {
                self.palette_inspect = Some(PaletteInspect::Process(p));
                self.status_is_err = false;
            }
            PaletteAction::InspectService(s) => {
                let bin = processes::query_service_binary(&s.name);
                self.palette_inspect = Some(PaletteInspect::Service {
                    entry: s,
                    binary_path: bin,
                });
                self.status_is_err = false;
            }
        }
        cx.notify();
    }

    fn handle_palette_inspect_cmd(&mut self, cmd: PaletteInspectCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.palette_inspect = None;
                self.pending_palette_focus = true;
            }
            PaletteInspectCmd::KillProcess { pid, tree } => {
                match processes::terminate_process(pid, tree) {
                    Ok(msg) => {
                        self.status_toast = Some(msg);
                        self.status_is_err = false;
                        self.palette_inspect = None;
                        if self.selected_pid == Some(pid) {
                            self.selected_pid = None;
                        }
                        self.refresh_activity_snapshot(cx);
                        self.pending_palette_focus = true;
                    }
                    Err(e) => {
                        self.status_toast = Some(e);
                        self.status_is_err = true;
                    }
                }
            }
            PaletteInspectCmd::KillAllByName(name) => {
                match processes::terminate_all_by_name(&name) {
                    Ok(msg) => {
                        self.status_toast = Some(msg);
                        self.status_is_err = false;
                        self.palette_inspect = None;
                        self.selected_pid = None;
                        self.refresh_activity_snapshot(cx);
                        self.pending_palette_focus = true;
                    }
                    Err(e) => {
                        self.status_toast = Some(e);
                        self.status_is_err = true;
                    }
                }
            }
            PaletteInspectCmd::OpenPath(path) => {
                processes::open_file_location(&path);
            }
            PaletteInspectCmd::CopyText(txt) => {
                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                self.status_toast = Some("Copied details to clipboard".into());
            }
            PaletteInspectCmd::FilterInActivity(pid) => {
                self.close_palette(cx);
                self.palette_inspect = None;
                self.page = StudioPage::Activity;
                self.activity_mode = ActivityTabMode::AllProcesses;
                self.selected_pid = Some(pid);
                self.activity_search.update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
                self.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
                    t.delegate_mut().set_filter(pid.to_string());
                    t.refresh(cx);
                });
                self.refresh_activity_snapshot(cx);
            }
            PaletteInspectCmd::ControlService { name, action } => {
                match processes::control_service(&name, action) {
                    Ok(msg) => {
                        self.status_toast = Some(msg);
                        self.svc_snapshot = processes::list_services();
                        self.refresh_activity_snapshot(cx);
                        if let Some(updated) = self.svc_snapshot.iter().find(|s| s.name == name).cloned() {
                            let bin = processes::query_service_binary(&name);
                            self.palette_inspect = Some(PaletteInspect::Service {
                                entry: updated,
                                binary_path: bin,
                            });
                        }
                    }
                    Err(e) => self.status_toast = Some(e),
                }
            }
        }
        cx.notify();
    }

    fn sync_config_from_disk(&mut self, cx: &mut Context<Self>) {
        let Some(disk_mtime) = config_file_mtime() else { return };
        if self.cfg_mtime == Some(disk_mtime) {
            return;
        }
        self.cfg_mtime = Some(disk_mtime);
        let next = config::load();
        let theme_changed = next.theme != self.cfg.theme;
        let ping_changed = next.ping_target != self.cfg.ping_target;
        self.cfg = next;
        if theme_changed {
            self.designer_preview_dark = self.cfg.theme != omnimeter_core::config::ThemePreset::FluentLight;
            theme_engine::apply_preset(self.cfg.theme, None, cx);
        }
        if ping_changed {
            self.pending_ping_sync = true;
        }
        cx.notify();
    }

    pub(crate) fn scan_battery_env(&mut self) {
        self.battery_env = omnimeter_sensors::battery_advisor::probe_battery_environment(&self.snap.specs);
    }

    pub(crate) fn save_and_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = config::save(&self.cfg) {
            self.status_toast = Some(format!("Save failed: {e}"));
        } else {
            self.cfg_mtime = config_file_mtime();
            let _ = control::send_command(&ControlCommand::ReloadConfig { history_changed: false });
            theme_engine::apply_preset(self.cfg.theme, Some(window), cx);
        }
        cx.notify();
    }

    pub(crate) fn apply_ping_target(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let t = target.trim();
        if t.is_empty() {
            return;
        }
        self.cfg.ping_target = t.to_string();
        self.ping_input.update(cx, |s, cx| s.set_value(t.to_string(), window, cx));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_busy { return; }
        self.diagnostics_busy = true;
        let apps = self.snap.apps.clone();
        cx.spawn(async move |this, cx| {
            let (sockets, adapters, names) = cx.background_spawn(async move {
                let sockets = sockets::list_tcp_v4();
                let adapters = network::list_adapters();
                let mut names = HashMap::new();
                for a in &apps {
                    let base = a.key.rsplit(['\\', '/']).next().unwrap_or(&a.key);
                    if !base.is_empty() {
                        names.insert(a.pid, base.to_string());
                    }
                }
                for s in &sockets {
                    if names.contains_key(&s.pid) {
                        continue;
                    }
                    if s.pid == 0 {
                        names.insert(0, "System Idle".into());
                        continue;
                    }
                    if s.pid == 4 {
                        names.insert(4, "System".into());
                        continue;
                    }
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, s.pid) {
                            let mut buf = [0u16; 260];
                            let mut len = buf.len() as u32;
                            let ok = QueryFullProcessImageNameW(
                                h,
                                PROCESS_NAME_WIN32,
                                PWSTR(buf.as_mut_ptr()),
                                &mut len,
                            )
                            .is_ok();
                            let _ = CloseHandle(h);
                            if ok && len > 0 {
                                let full = String::from_utf16_lossy(&buf[..len as usize]);
                                let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
                                if !base.is_empty() {
                                    names.insert(s.pid, base.to_string());
                                }
                            }
                        }
                    }
                }
                (sockets, adapters, names)
            }).await;
            let _ = this.update(cx, |this,cx| {
                this.sockets = sockets;
                this.adapters = adapters;
                this.pid_names = names;
                this.diagnostics_busy = false;
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn reload_history(&mut self) {
        let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
            self.hist_rows.clear();
            self.hist_apps.clear();
            return;
        };
        self.hist_rows = match self.hist_scale {
            HistScale::Day => tsdb::hours_of_day(&db, self.hist_anchor),
            HistScale::Month => tsdb::days_of_month(&db, self.hist_anchor.year(), self.hist_anchor.month()),
            HistScale::Year => tsdb::months_of_year(&db, self.hist_anchor.year()),
            HistScale::All => tsdb::years_summary(&db),
        };
        let (from, to) = match self.hist_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.hist_anchor);
                (k.clone(), k)
            }
            HistScale::Month => tsdb::month_bounds(self.hist_anchor.year(), self.hist_anchor.month()),
            HistScale::Year => (format!("{:04}-01-01", self.hist_anchor.year()), format!("{:04}-12-31", self.hist_anchor.year())),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        self.hist_apps = tsdb::apps_between(&db, &from, &to);
        if self.cfg.exclude_lan_from_app_history {
            for app in &mut self.hist_apps {
                app.rx = app.wan_rx;
                app.tx = app.wan_tx;
            }
            self.hist_apps.retain(|app| app.total() > 0);
            self.hist_apps.sort_by_key(|app| std::cmp::Reverse(app.total()));
        }
        self.hist_apps.truncate(20);
    }

    pub(crate) fn step_history(&mut self, delta: i32) {
        let today = Local::now().date_naive();
        let d = self.hist_anchor;
        let next = match self.hist_scale {
            HistScale::Day => d + chrono::Duration::days(delta as i64),
            HistScale::Month => {
                let total_m = d.year() * 12 + (d.month() as i32 - 1) + delta;
                let ny = total_m.div_euclid(12);
                let nm = (total_m.rem_euclid(12) + 1) as u32;
                let max_day = match nm {
                    2 => if NaiveDate::from_ymd_opt(ny, 2, 29).is_some() { 29 } else { 28 },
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
        self.reload_history();
    }

    fn maybe_reload_recent_minutes(&mut self, force: bool) {
        if !force && self.db_minute_last.elapsed() < Duration::from_secs(30) {
            return;
        }
        self.db_minute_last = Instant::now();
        if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
            self.db_minute_cache = tsdb::recent_minutes(&db, 65);
        }
    }

    fn rebuild_live_points(&mut self) {
        self.points = series::live_series(&self.snap.samples, &self.db_minute_cache, self.live_window_secs, self.cfg.exclude_lan_from_live_speeds);
    }

    fn poll_bus(&mut self, cx: &mut Context<Self>) {
        let fresh = self.snap.is_fresh();
        if self.was_fresh != fresh {
            self.was_fresh = fresh;
            cx.notify();
        }
        if self.reader.is_none() {
            self.reader = BusReader::open();
        }
        let Some(reader) = self.reader.as_ref() else { return };
        if let Ok(true) = reader.read_if_changed(self.cursor, &mut self.snap) {
            self.was_fresh = self.snap.is_fresh();
            self.cursor = Some((self.snap.generation, self.snap.head));
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes(false);
            }
            self.rebuild_live_points();

            cx.notify();
        }
    }

    pub(crate) fn kpi_cell(
        &self,
        title: &str,
        primary: String,
        sub: String,
        accent: Hsla,
        icon: IconName,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .flex_1()
            .min_w_0()
            .px_4()
            .py_3p5()
            .gap_1p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_medium()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(title.to_string()),
                    )
                    .child(Icon::new(icon).small().flex_shrink_0().text_color(accent)),
            )
            .child(
                div()
                    .text_xl()
                    .font_features(tabular_nums())
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .child(primary),
            )
            .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(sub))
    }

    #[allow(clippy::too_many_arguments)]
    fn radial_cell(
        &self,
        id: &str,
        title: &str,
        pct: f32,
        headline: String,
        sub1: String,
        sub2: String,
        accent: Hsla,
        icon: IconName,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .flex_1()
            .min_w_0()
            .px_4()
            .py_4()
            .gap_3p5()
            .items_center()
            .child(
                ProgressCircle::new(id.to_string())
                    .value(if pct.is_finite() { pct.clamp(0.0, 100.0) } else { 0.0 })
                    .color(accent)
                    .w(px(54.))
                    .h(px(54.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_xs()
                            .font_features(tabular_nums())
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(if pct.is_finite() { format!("{:.0}%", pct) } else { "—".into() }),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(Icon::new(icon).xsmall().text_color(accent))
                            .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).truncate().child(title.to_string())),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(headline),
                    )
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(sub1))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(sub2)),
            )
    }

    fn render_overview(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let unit = self.cfg.unit;
        let decimals = self.cfg.decimals;
        let rate_label = |i: usize| rates.map(|r| format::speed(r[i] as f64, unit, decimals).to_string()).unwrap_or_else(|| "Unavailable".into());
        let ram_pct = if latest.ram_total_bytes > 0 { 100.0 * latest.ram_used_bytes as f32 / latest.ram_total_bytes as f32 } else { 0.0 };
        let cpu_pct_disp = latest.cpu_pct;
        let gpu_pct_disp = if latest.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 { latest.gpu_pct } else { f32::NAN };
        let data: Vec<_> = self.points.iter().cloned().collect();
        let has_traffic = self.points.iter().any(|point| point.down_mb.is_finite());
        let peak_dn = self.points.iter().map(|d| d.down_mb).fold(0.0f64, f64::max);
        let peak_up = self.points.iter().map(|d| d.up_mb).fold(0.0f64, f64::max);

        let ranges = [(60usize, "1m"), (300, "5m"), (900, "15m"), (3600, "1h")];
        let range_ix = ranges.iter().position(|(s, _)| *s == self.live_window_secs).unwrap_or(0);

        let cores = &self.snap.core_pcts;
        let core_cols = if vw >= 840.0 { 6 } else { 4 };
        let core_rows: Vec<&[f32]> = cores.chunks(core_cols).take(12).collect();
        let pad = if vw >= 900.0 { px(24.) } else { px(16.) };
        let gap = if vw >= 900.0 { px(20.) } else { px(14.) };
        let hairline = cx.theme().border.opacity(0.70);

        let scope = if self.cfg.exclude_lan_from_live_speeds { "Internet traffic" } else { "Interface traffic" };
        let down = self.kpi_cell("Download", rate_label(0), format!("Interface today · {}", format::bytes(self.snap.today_rx)), cx.theme().chart_1, IconName::Download, cx);
        let up = self.kpi_cell("Upload", rate_label(1), format!("Interface today · {}", format::bytes(self.snap.today_tx)), cx.theme().chart_2, IconName::Upload, cx);
        let latency = if latest.valid_mask & omnimeter_ipc::shm::VALID_PING != 0 { format::latency(latest.ping_ms) } else { "No reply".into() };
        let latency_cell = self.kpi_cell("Round trip", latency, self.cfg.ping_target.clone(), cx.theme().chart_3, IconName::Activity, cx);
        let network_header = if vw >= 620.0 {
            h_flex()
                .w_full()
                .items_stretch()
                .child(down.border_r_1().border_color(hairline))
                .child(up.border_r_1().border_color(hairline))
                .child(latency_cell)
        } else {
            v_flex()
                .w_full()
                .items_stretch()
                .child(down.border_b_1().border_color(hairline))
                .child(up.border_b_1().border_color(hairline))
                .child(latency_cell)
        };

        let cpu_cell = self.radial_cell(
            "ov-cpu-ring",
            "CPU COMPUTE",
            cpu_pct_disp,
            format!("{:.0} MHz", latest.cpu_mhz),
            format!("{} logical threads", self.snap.core_pcts.len().max(1)),
            if latest.cpu_temp_c > 0.0 {
                format!("Pkg {:.0}°C · {:.0}W", latest.cpu_temp_c, latest.cpu_power_w)
            } else {
                "Processor Load".into()
            },
            cx.theme().chart_3,
            IconName::Cpu,
            cx,
        );

        let ram_used_gb = latest.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let ram_total_gb = latest.ram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let ram_cell = self.radial_cell(
            "ov-ram-ring",
            "MEMORY",
            ram_pct,
            format!("{ram_used_gb:.1} / {ram_total_gb:.1} GiB"),
            format!("{} available", format::bytes(latest.ram_total_bytes.saturating_sub(latest.ram_used_bytes))),
            format!("{} MT/s", self.snap.ram_speed_mts),
            cx.theme().chart_2,
            IconName::MemoryStick,
            cx,
        );

        let gpu_headline = self
            .snap
            .gpus
            .first()
            .map(|g| {
                g.name
                    .replace("(TM)", "")
                    .replace("(R)", "")
                    .replace("  ", " ")
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "DXGI Adapter".into());
        let gpu_sub2 = match (latest.gpu_temp_c > 0.0, latest.gpu_core_mhz > 0) {
            (true, true) => format!("{} · {} MHz", format::temp_c(latest.gpu_temp_c), latest.gpu_core_mhz),
            (true, false) => format!("Thermal {}", format::temp_c(latest.gpu_temp_c)),
            (false, true) => format!("{} MHz", latest.gpu_core_mhz),
            (false, false) => "Graphics Pipeline".into(),
        };
        let gpu_cell = self.radial_cell(
            "ov-gpu-ring",
            "GPU ENGINE",
            gpu_pct_disp,
            gpu_headline,
            format!("VRAM {} / {}", format::sensor_bytes(latest.vram_used_bytes), format::bytes(latest.vram_total_bytes)),
            gpu_sub2,
            cx.theme().chart_4,
            IconName::Flame,
            cx,
        );

        let kpi_band = hairline_panel(cx).w_full().overflow_hidden().child(if vw >= 900.0 {
            h_flex()
                .items_stretch()
                .child(cpu_cell.border_r_1().border_color(hairline))
                .child(ram_cell.border_r_1().border_color(hairline))
                .child(gpu_cell)
                .into_any_element()
        } else {
            v_flex()
                .items_stretch()
                .child(cpu_cell.border_b_1().border_color(hairline))
                .child(ram_cell.border_b_1().border_color(hairline))
                .child(gpu_cell)
                .into_any_element()
        });

        let is_bits = unit == format::UnitMode::Bits;
        let peak_dn_bytes = peak_dn * MB;
        let peak_up_bytes = peak_up * MB;
        let peak_raw = peak_dn_bytes.max(peak_up_bytes) * if is_bits { 8.0 } else { 1.0 };
        let use_kb = peak_raw < 1_000_000.0;
        let divisor = if is_bits {
            if use_kb { 1_000.0 } else { 1_000_000.0 }
        } else if use_kb {
            1024.0
        } else {
            MB
        };
        let scale_factor = MB * (if is_bits { 8.0 } else { 1.0 }) / divisor;
        let net_unit_lbl = match (is_bits, use_kb) {
            (false, false) => "MiB/s",
            (false, true) => "KiB/s",
            (true, false) => "Mbps",
            (true, true) => "Kbps",
        };
        let peak_dn_disp = peak_dn * scale_factor;
        let peak_up_disp = peak_up * scale_factor;
        let min_net_ceil = if use_kb { 64.0 } else { 1.0 };
        let net_y_ceil = (peak_dn_disp.max(peak_up_disp) * 1.12).max(min_net_ceil);
        let plot_h = if vw >= 980.0 { 212.0 } else { 196.0 };

        let net_chart = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .min_w_0()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(scope))
                            .child(meta_chip(net_unit_lbl, None, cx)),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_1p5()
                            .when(has_traffic, |row| row
                                .child(meta_chip(&format!("Peak ↓ {:.1}", peak_dn_disp), Some(cx.theme().chart_1), cx))
                                .child(meta_chip(&format!("Peak ↑ {:.1}", peak_up_disp), Some(cx.theme().chart_2), cx)))
                            .when(!has_traffic, |row| row.child(meta_chip("No samples in this window", None, cx))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(plot_h))
                    .pt_1()
                    .child(
                        TelemetryAreaChart::new("ov-net-chart", data.clone(), |d: &ChartPoint| d.t.clone().into())
                            .series(
                                ChartSeries::new("Download", cx.theme().chart_1, 2.25, move |d: &ChartPoint| d.down_mb * scale_factor)
                                    .fill_alpha(0.28, 0.01),
                            )
                            .series(
                                ChartSeries::new("Upload", cx.theme().chart_2, 1.85, move |d: &ChartPoint| d.up_mb * scale_factor)
                                    .fill_alpha(0.18, 0.01),
                            )
                            .y_domain(0.0, net_y_ceil)
                            .min_y_ceil(min_net_ceil)
                            .y_tick_count(4)
                            .y_tick_format(|v| {
                                if v < 0.05 {
                                    "0".to_string()
                                } else if v < 10.0 {
                                    format!("{v:.1}")
                                } else {
                                    format!("{v:.0}")
                                }
                            })
                            .x_tick_count(if vw >= 740.0 { 5 } else { 3 })
                            .tooltip_value(move |d: &ChartPoint, i, _| {
                                let bps = if i == 0 { d.down_mb } else { d.up_mb } * MB;
                                format::speed(bps, unit, decimals).to_string()
                            }),
                    ),
            );

        let compute_chart = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child("Compute Utilization"))
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_1p5()
                            .child(meta_chip(&format!("CPU {:.0}%", latest.cpu_pct), Some(cx.theme().chart_3), cx))
                            .child(meta_chip(&format!("GPU {:.0}%", latest.gpu_pct), Some(cx.theme().chart_4), cx)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(plot_h))
                    .pt_1()
                    .child(
                        TelemetryAreaChart::new("ov-compute-chart", data.clone(), |d: &ChartPoint| d.t.clone().into())
                            .series(
                                ChartSeries::new("CPU", cx.theme().chart_3, 2.25, |d: &ChartPoint| d.cpu_pct)
                                    .fill_alpha(0.26, 0.01),
                            )
                            .series(
                                ChartSeries::new("GPU", cx.theme().chart_4, 1.85, |d: &ChartPoint| d.gpu_pct)
                                    .fill_alpha(0.18, 0.01),
                            )
                            .y_domain(0.0, 100.0)
                            .y_tick_count(5)
                            .y_tick_format(|v| format!("{:.0}%", v.round()))
                            .x_tick_count(if vw >= 740.0 { 5 } else { 3 })
                            .reference_lines(vec![50.0, 100.0])
                            .tooltip_value(|_, _, v| format!("{v:.1}%")),
                    ),
            );

        let network_panel = hairline_panel(cx).overflow_hidden()
            .child(network_header)
            .child(net_chart.w_full().p_4().border_t_1().border_color(hairline));
        let compute_panel = hairline_panel(cx).w_full().p_4().child(compute_chart.w_full());

        // Upgraded Logical Core Execution observatory with peak/average summary & crisp core cells
        let (peak_idx, peak_val) = cores
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, &v)| (i, v))
            .unwrap_or((0, 0.0));
        let avg_core = if cores.is_empty() {
            0.0
        } else {
            cores.iter().sum::<f32>() / cores.len() as f32
        };
        let core_section = v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Logical Core Execution"))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(meta_chip(&format!("Peak C{peak_idx:02} · {peak_val:.0}%"), Some(usage_accent(peak_val, cx)), cx))
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("Avg {avg_core:.0}% · {} threads", cores.len())),
                            ),
                    ),
            )
            .children(core_rows.into_iter().enumerate().map(|(row_i, slice)| {
                let mut padded_row: Vec<Option<(usize, f32)>> = slice
                    .iter()
                    .enumerate()
                    .map(|(c_i, &p)| Some((row_i * core_cols + c_i, p)))
                    .collect();
                while padded_row.len() < core_cols {
                    padded_row.push(None);
                }
                h_flex().gap_2p5().children(padded_row.into_iter().map(|slot| match slot {
                    Some((idx, p)) => {
                        let clamped = p.clamp(0.0, 100.0);
                        let accent = usage_accent(clamped, cx);
                        let active = clamped >= 15.0;
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px_2p5()
                            .py_2()
                            .gap_1p5()
                            .rounded_lg()
                            .border_1()
                            .border_color(if clamped >= 65.0 { accent.opacity(0.45) } else { cx.theme().border.opacity(0.55) })
                            .bg(if active { cx.theme().muted } else { cx.theme().secondary.opacity(0.65) })
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(
                                                div()
                                                    .w(px(5.))
                                                    .h(px(5.))
                                                    .rounded_full()
                                                    .bg(if active { accent } else { cx.theme().muted_foreground.opacity(0.35) }),
                                            )
                                            .child(
                                                div()
                                                    .font_family(cx.theme().mono_font_family.clone())
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!("C{idx:02}")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_features(tabular_nums())
                                            .font_semibold()
                                            .text_color(if clamped >= 65.0 { accent } else { cx.theme().foreground })
                                            .child(format!("{:.0}%", clamped)),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(5.))
                                    .rounded_full()
                                    .bg(cx.theme().background.opacity(0.65))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .w(gpui_kit::relative((clamped / 100.0).max(if clamped > 0.5 { 0.04 } else { 0.0 })))
                                            .h_full()
                                            .rounded_full()
                                            .bg(accent),
                                    ),
                            )
                            .into_any_element()
                    }
                    None => div().flex_1().into_any_element(),
                }))
            }));

        // Clean hairline Storage & Power ledger (NO stacked nested boxes!)
        let storage_section = v_flex()
            .map(|c| if vw >= 1060.0 { c.w(px(360.)) } else { c.w_full() })
            .flex_shrink_0()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Storage & Power"))
                    .child(meta_chip(
                        &format!("I/O {}", format::speed((latest.disk_read_bps + latest.disk_write_bps) as f64, self.cfg.unit, self.cfg.decimals)),
                        None,
                        cx,
                    )),
            )
            .children(self.snap.disks.iter().take(4).enumerate().map(|(i, d)| {
                let used = d.total_bytes.saturating_sub(d.free_bytes);
                let pct = if d.total_bytes > 0 { (used as f64 / d.total_bytes as f64 * 100.0) as f32 } else { 0.0 };
                let rw = format::speed((d.read_bps + d.write_bps) as f64, self.cfg.unit, self.cfg.decimals);
                v_flex()
                    .py_1p5()
                    .gap_1p5()
                    .border_b_1()
                    .border_color(hairline.opacity(0.6))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .min_w_0()
                                    .child(Icon::new(IconName::HardDrive).small().flex_shrink_0().text_color(cx.theme().muted_foreground))
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).flex_shrink_0().child(d.mount.clone()))
                                    .when(d.model != d.mount && !d.model.is_empty(), |r| {
                                        r.child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(d.model.clone()))
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_shrink_0()
                                    .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!("{rw} · {} free", format::bytes(d.free_bytes))))
                                    .when(d.temp_c > 0.0, |t| t.child(meta_chip(&format::temp_c(d.temp_c), Some(crate::brand::temp_accent(d.temp_c, self.cfg.alerts.nvme_temp_c, cx)), cx))),
                            ),
                    )
                    .child(Progress::new(format!("ov-disk-{i}")).xsmall().color(usage_accent(pct, cx)).value(pct))
            }))
            .when((latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0, |v| {
                let has_health = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
                let health_col = if latest.battery_health_pct >= 80.0 {
                    cx.theme().green
                } else if latest.battery_health_pct >= 60.0 {
                    cx.theme().yellow
                } else {
                    cx.theme().red
                };
                let pwr_state = if latest.battery_charging != 0 {
                    format!("{:.0}% · +{:.1}W Charging", latest.battery_pct, latest.battery_watts.abs())
                } else if latest.battery_ac_online != 0 {
                    format!("{:.0}% · AC Online", latest.battery_pct)
                } else if latest.battery_watts.abs() > 0.1 {
                    format!("{:.0}% · -{:.1}W", latest.battery_pct, latest.battery_watts.abs())
                } else {
                    format!("{:.0}% · On Battery", latest.battery_pct)
                };
                v.child(
                    v_flex()
                        .pt_1()
                        .gap_1()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(Icon::new(IconName::BatteryCharging).small().text_color(cx.theme().green))
                                        .child(div().text_xs().font_medium().text_color(cx.theme().foreground).child("Battery Charge")),
                                )
                                .child(meta_chip(&pwr_state, Some(cx.theme().green), cx)),
                        )
                        .when(has_health, |b| {
                            b.child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("Battery Health"))
                                    .child(meta_chip(
                                        &format!(
                                            "{:.1}% · {:.1}/{:.1}Wh · {} cyc",
                                            latest.battery_health_pct,
                                            latest.battery_full_mwh as f32 / 1000.0,
                                            latest.battery_design_mwh as f32 / 1000.0,
                                            latest.battery_cycles
                                        ),
                                        Some(health_col),
                                        cx,
                                    )),
                            )
                        }),
                )
            });

        let specs = &self.snap.specs;
        let has_bat = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0;
        let has_health = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
        let health_col = if latest.battery_health_pct >= 80.0 {
            cx.theme().green
        } else if latest.battery_health_pct >= 60.0 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };
        let sys_uptime = {
            let s = specs.uptime_secs;
            let days = s / 86_400;
            let hrs = (s % 86_400) / 3600;
            let mins = (s % 3600) / 60;
            if days > 0 { format!("{days}d {hrs}h") } else if hrs > 0 { format!("{hrs}h {mins}m") } else { format!("{mins}m") }
        };
        let short_cpu = specs
            .cpu_brand
            .replace("(TM)", "")
            .replace("(R)", "")
            .replace("with Radeon Graphics", "")
            .replace("Processor", "")
            .trim()
            .to_string();
        let short_model = specs
            .system_model
            .replace("VivoBook_ASUSLaptop ", "")
            .replace("ASUSLaptop ", "")
            .trim()
            .to_string();
        let summary_tag = [
            short_model.as_str(),
            short_cpu.as_str(),
            specs.power_plan.as_str(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

        let health_strip = hairline_panel(cx)
            .w_full()
            .px_4()
            .py_2p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .min_w_0()
                            .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("System & Health"))
                            .when(latest.cpu_temp_c > 0.0, |r| {
                                let col = crate::brand::temp_accent(latest.cpu_temp_c, self.cfg.alerts.cpu_temp_c, cx);
                                r.child(meta_chip(
                                    &if latest.cpu_power_w > 0.0 {
                                        format!("CPU {:.0}°C · {:.0}W", latest.cpu_temp_c, latest.cpu_power_w)
                                    } else {
                                        format!("CPU {:.0}°C", latest.cpu_temp_c)
                                    },
                                    Some(col),
                                    cx,
                                ))
                            })
                            .when(latest.soc_temp_c > 0.0 || latest.board_temp_c > 0.0, |r| {
                                let t = if latest.soc_temp_c > 0.0 { latest.soc_temp_c } else { latest.board_temp_c };
                                let lbl = if latest.soc_temp_c > 0.0 { "SoC" } else { "ACPI" };
                                r.child(meta_chip(&format!("{lbl} {:.0}°C", t), Some(crate::brand::temp_accent(t, self.cfg.alerts.cpu_temp_c, cx)), cx))
                            })
                            .when(latest.gpu_temp_c > 0.0, |r| {
                                r.child(meta_chip(&format!("GPU {:.0}°C", latest.gpu_temp_c), Some(crate::brand::temp_accent(latest.gpu_temp_c, self.cfg.alerts.gpu_temp_c, cx)), cx))
                            })
                            .when(has_health, |r| {
                                r.child(meta_chip(
                                    &format!("Bat Health {:.1}% · {} cyc", latest.battery_health_pct, latest.battery_cycles),
                                    Some(health_col),
                                    cx,
                                ))
                            })
                            .when(has_bat && latest.battery_voltage_v > 0.1, |r| {
                                r.child(meta_chip(
                                    &format!("{:.2}V · {:+.1}W", latest.battery_voltage_v, latest.battery_watts),
                                    None,
                                    cx,
                                ))
                            })
                            .when(specs.uptime_secs > 0, |r| r.child(meta_chip(&format!("Up {sys_uptime}"), None, cx))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_shrink_0()
                            .when(!summary_tag.is_empty() && vw >= 920.0, |r| {
                                r.child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().max_w(px(340.)).child(summary_tag))
                            })
                            .child(
                                Button::new("ov-to-hardware")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::ChevronRight)
                                    .label("Details")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.page = StudioPage::Hardware;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );

        v_flex()
            .w_full()
            .max_w(px(1100.))
            .mx_auto()
            .p(pad)
            .gap(gap)
            // Clean Editorial Header Strip (no box wrapper)
            .child(page_header(
                "TELEMETRY",
                "Live Monitor",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        TabBar::new("live-range")
                            .segmented()
                            .small()
                            .selected_index(range_ix)
                            .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                                if let Some(&(sec, _)) = ranges.get(*ix) {
                                    this.live_window_secs = sec;
                                    this.cursor = None;
                                    this.maybe_reload_recent_minutes(true);
                                    this.poll_bus(cx);
                                    this.rebuild_live_points();

                                    cx.notify();
                                }
                            }))
                            .child(Tab::new().label("1m"))
                            .child(Tab::new().label("5m"))
                            .child(Tab::new().label("15m"))
                            .child(Tab::new().label("1h")),
                    )
                    .into_any_element(),
                cx,
            ))
            .child(network_panel)
            .child(kpi_band)
            .child(compute_panel)
            .child(health_strip)
            .child(if vw >= 1060.0 {
                h_flex()
                    .gap(px(28.))
                    .pt_2()
                    .items_start()
                    .child(core_section)
                    .child(storage_section)
                    .into_any_element()
            } else {
                v_flex().gap(gap).pt_2().child(core_section).child(storage_section).into_any_element()
            })
    }

    fn render_activity(&self, vw: f32, vh: f32, cx: &Context<Self>) -> impl IntoElement {
        let pad = if vw >= 900.0 { px(24.) } else { px(16.) };
        let gap = if vw >= 900.0 { px(16.) } else { px(12.) };
        let hairline = cx.theme().border.opacity(0.70);
        let q_len = self.activity_search.read(cx).value().len();
        let shown = self.activity_table.read(cx).delegate().rows_count(cx);
        let total_procs = self.proc_snapshot.len();
        let net_procs = self.proc_snapshot.iter().filter(|p| p.down_bps + p.up_bps > 1.0).count();
        let total_ram: u64 = self.proc_snapshot.iter().map(|p| p.ram_bytes).sum();
        let running_svcs = self.svc_snapshot.iter().filter(|s| s.state == ServiceState::Running).count();
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds).filter(|_| self.snap.is_fresh());
        let rate = |i: usize| rates.map(|r| format::speed(r[i] as f64, self.cfg.unit, self.cfg.decimals).to_string()).unwrap_or_else(|| "—".into());
        let mode_ix = match self.activity_mode {
            ActivityTabMode::AllProcesses => 0,
            ActivityTabMode::NetworkActive => 1,
            ActivityTabMode::Services => 2,
        };
        let has_selection = (self.activity_mode != ActivityTabMode::Services && self.selected_pid.is_some())
            || (self.activity_mode == ActivityTabMode::Services && self.selected_service.is_some());
        let table_h = (vh - if has_selection { 350.0 } else { 286.0 }).max(280.0);

        let selected_proc = if self.activity_mode != ActivityTabMode::Services {
            self.selected_pid
                .and_then(|pid| self.proc_snapshot.iter().find(|p| p.pid == pid))
                .cloned()
        } else {
            None
        };
        let selected_svc = if self.activity_mode == ActivityTabMode::Services {
            self.selected_service
                .as_ref()
                .and_then(|name| self.svc_snapshot.iter().find(|s| &s.name == name))
                .cloned()
        } else {
            None
        };

        let proc_cell = self.kpi_cell(
            "RUNNING PROCESSES",
            format!("{total_procs}"),
            if self.snap.is_fresh() && self.snap.apps_state == omnimeter_ipc::shm::AppsServiceState::Counting { format!("{net_procs} with measured traffic") } else { "App traffic unavailable".into() },
            cx.theme().primary,
            IconName::Layers,
            cx,
        );
        let ram_cell = self.kpi_cell(
            "PROCESS WORKING SET",
            format::bytes(total_ram),
            format!("{} / {}", format::bytes(latest.ram_used_bytes), format::bytes(latest.ram_total_bytes)),
            cx.theme().green,
            IconName::MemoryStick,
            cx,
        );
        let net_cell = self.kpi_cell(
            if self.cfg.exclude_lan_from_live_speeds { "INTERNET TRAFFIC" } else { "INTERFACE TRAFFIC" },
            format!("↓ {}", rate(0)),
            format!("↑ {}", rate(1)),
            cx.theme().chart_1,
            IconName::ArrowDownUp,
            cx,
        );
        let svc_cell = self.kpi_cell(
            "WINDOWS SERVICES",
            format!("{running_svcs} running"),
            format!("{} total registered", self.svc_snapshot.len()),
            cx.theme().chart_2,
            IconName::Server,
            cx,
        );

        let kpi_band = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if vw >= 1240.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(proc_cell.border_r_1().border_color(hairline))
                    .child(ram_cell.border_r_1().border_color(hairline))
                    .child(net_cell.border_r_1().border_color(hairline))
                    .child(svc_cell)
                    .into_any_element()
            } else if vw >= 660.0 {
                v_flex()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .border_b_1()
                            .border_color(hairline)
                            .child(proc_cell.border_r_1().border_color(hairline))
                            .child(ram_cell),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .child(net_cell.border_r_1().border_color(hairline))
                            .child(svc_cell),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(proc_cell.border_b_1().border_color(hairline))
                    .child(ram_cell.border_b_1().border_color(hairline))
                    .child(net_cell.border_b_1().border_color(hairline))
                    .child(svc_cell)
                    .into_any_element()
            });

        v_flex()
            .w_full()
            .max_w(px(1100.))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "SYSTEM PROCESSES, SERVICES & ETW TRAFFIC",
                "Apps & Processes",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(if self.snap.is_fresh() && self.snap.apps_state == omnimeter_ipc::shm::AppsServiceState::Counting {
                        meta_chip(&format!("{shown} shown · ETW live"), Some(cx.theme().green), cx)
                    } else if self.svc_running {
                        meta_chip(&format!("{shown} shown · Capture unavailable"), Some(cx.theme().yellow), cx)
                    } else {
                        meta_chip(&format!("{shown} shown · Capture off"), Some(cx.theme().primary), cx)
                    })
                    .child(
                        Button::new("act-open-hud")
                            .outline()
                            .small()
                            .icon(IconName::Command)
                            .label("Command HUD")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_palette(cx))),
                    )
                    .when(!self.svc_installed, |bar| {
                        bar.child(
                            Button::new("enable-etw")
                                .small()
                                .primary()
                                .icon(IconName::Shield)
                                .label("Install ETW Service")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.status_toast = Some(match manage_service_elevated(true) {
                                        Ok(()) => "Telemetry Service installed".into(),
                                        Err(e) => e,
                                    });
                                    let (inst, run) = is_telemetry_service_running();
                                    this.svc_installed = inst;
                                    this.svc_running = run;
                                    cx.notify();
                                })),
                        )
                    })
                    .into_any_element(),
                cx,
            ))
            .child(kpi_band)
            // Mode Segmented Switch + Search Filter
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2p5()
                    .child(
                        TabBar::new("act-mode")
                            .segmented()
                            .small()
                            .selected_index(mode_ix)
                            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                let next = match *ix {
                                    1 => ActivityTabMode::NetworkActive,
                                    2 => ActivityTabMode::Services,
                                    _ => ActivityTabMode::AllProcesses,
                                };
                                this.activity_mode = next;
                                this.selected_pid = None;
                                this.selected_service = None;
                                if next == ActivityTabMode::Services && this.svc_snapshot.is_empty() {
                                    this.refresh_activity_snapshot(cx);
                                }
                                let procs = this.proc_snapshot.clone();
                                let svcs = this.svc_snapshot.clone();
                                this.activity_table.update(cx, |t, cx| {
                                    t.delegate_mut().set_mode(next);
                                    t.delegate_mut().set_data(procs, svcs);
                                    t.refresh(cx);
                                });
                                cx.notify();
                            }))
                            .child(Tab::new().label("All Processes"))
                            .child(Tab::new().label("Network Active"))
                            .child(Tab::new().label("Services")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div().w(px(260.)).child(
                                    Input::new(&self.activity_search)
                                        .small()
                                        .cleanable(q_len > 0)
                                        .prefix(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground)),
                                ),
                            )
                            .child(
                                Button::new("act-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_activity_snapshot(cx);
                                        this.refresh_activity_snapshot(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Selected Process Action & Inspector Strip
            .when_some(selected_proc, |col, p| {
                let icon = {
                    let mut cache = self.icon_cache.borrow_mut();
                    studio_app_icon(&mut cache, &p.path, &p.name, 22.0, cx)
                };
                let pid = p.pid;
                let has_path = !p.path.is_empty();
                let path_open = p.path.clone();
                let p_insp = p.clone();
                col.child(
                    hairline_panel(cx)
                        .px_4()
                        .py_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .min_w_0()
                                        .child(icon)
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(p.name.clone()))
                                                        .child(meta_chip(&format!("PID {pid} · {} threads · {}", p.threads, format::bytes(p.ram_bytes)), None, cx)),
                                                )
                                                .when(has_path, |v| {
                                                    v.child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(p.path.clone()))
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            Button::new("sel-kill-all")
                                                .danger()
                                                .small()
                                                .icon(IconName::Zap)
                                                .label("End Entire App")
                                                .on_click(cx.listener({
                                                    let name = p.name.clone();
                                                    move |this, _, _, cx| {
                                                        match processes::terminate_all_by_name(&name) {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.status_is_err = false;
                                                                this.selected_pid = None;
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => {
                                                                this.status_toast = Some(e);
                                                                this.status_is_err = true;
                                                            }
                                                        }
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-kill")
                                                .outline()
                                                .small()
                                                .icon(IconName::CircleX)
                                                .label("End PID")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    match processes::terminate_process(pid, false) {
                                                        Ok(msg) => {
                                                            this.status_toast = Some(msg);
                                                            this.status_is_err = false;
                                                            this.selected_pid = None;
                                                            this.refresh_activity_snapshot(cx);
                                                        }
                                                        Err(e) => {
                                                            this.status_toast = Some(e);
                                                            this.status_is_err = true;
                                                        }
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-kill-tree")
                                                .outline()
                                                .small()
                                                .icon(IconName::Trash)
                                                .label("Kill Tree")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    match processes::terminate_process(pid, true) {
                                                        Ok(msg) => {
                                                            this.status_toast = Some(msg);
                                                            this.selected_pid = None;
                                                            this.refresh_activity_snapshot(cx);
                                                        }
                                                        Err(e) => this.status_toast = Some(e),
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .when(has_path, |row| {
                                            row.child(
                                                Button::new("sel-open-loc")
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::FolderOpen)
                                                    .label("Open Folder")
                                                    .on_click(move |_, _, _| processes::open_file_location(&path_open)),
                                            )
                                        })
                                        .child(
                                            Button::new("sel-inspect-pal")
                                                .outline()
                                                .small()
                                                .icon(IconName::Command)
                                                .label("Inspect")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_palette_with(Some(PaletteInspect::Process(p_insp.clone())), cx);
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            // Selected Service Action & Inspector Strip
            .when_some(selected_svc, |col, s| {
                let running = s.state == ServiceState::Running;
                let s_start = s.name.clone();
                let s_stop = s.name.clone();
                let s_restart = s.name.clone();
                let s_insp = s.clone();
                col.child(
                    hairline_panel(cx)
                        .px_4()
                        .py_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .min_w_0()
                                        .child(Icon::new(IconName::Server).small().text_color(if running { cx.theme().green } else { cx.theme().muted_foreground }))
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(s.display_name.clone()))
                                                        .child(meta_chip(s.state.label(), Some(if running { cx.theme().green } else { cx.theme().muted_foreground }), cx)),
                                                )
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).child(s.name.clone())),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .when(!running, |row| {
                                            row.child(
                                                Button::new("sel-svc-start")
                                                    .primary()
                                                    .small()
                                                    .icon(IconName::Play)
                                                    .label("Start")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        match processes::control_service(&s_start, ServiceAction::Start) {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => this.status_toast = Some(e),
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .when(running, |row| {
                                            row.child(
                                                Button::new("sel-svc-stop")
                                                    .danger()
                                                    .small()
                                                    .icon(IconName::Square)
                                                    .label("Stop")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        match processes::control_service(&s_stop, ServiceAction::Stop) {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => this.status_toast = Some(e),
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sel-svc-restart")
                                                .outline()
                                                .small()
                                                .icon(IconName::RefreshCw)
                                                .label("Restart")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    match processes::control_service(&s_restart, ServiceAction::Restart) {
                                                        Ok(msg) => {
                                                            this.status_toast = Some(msg);
                                                            this.refresh_activity_snapshot(cx);
                                                            this.refresh_activity_snapshot(cx);
                                                        }
                                                        Err(e) => this.status_toast = Some(e),
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-svc-insp")
                                                .outline()
                                                .small()
                                                .icon(IconName::Command)
                                                .label("Inspect")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let bin = processes::query_service_binary(&s_insp.name);
                                                    this.open_palette_with(
                                                        Some(PaletteInspect::Service {
                                                            entry: s_insp.clone(),
                                                            binary_path: bin,
                                                        }),
                                                        cx,
                                                    );
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            .child(
                hairline_panel(cx)
                    .relative()
                    .w_full()
                    .h(px(table_h))
                    .p_2()
                    .child(DataTable::new(&self.activity_table))
                    .when(shown == 0, |panel| {
                        panel.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    v_flex()
                                        .items_center()
                                        .gap_2()
                                        .px_6()
                                        .py_5()
                                        .rounded_xl()
                                        .bg(cx.theme().secondary.opacity(0.92))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .child(Icon::new(IconName::AppWindow).size(px(22.)).text_color(cx.theme().muted_foreground))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child(if q_len > 0 {
                                                    "No items match your search"
                                                } else if self.activity_mode == ActivityTabMode::NetworkActive {
                                                    "No active network transfers right now"
                                                } else {
                                                    "Scanning running processes..."
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(if q_len > 0 {
                                                    "Clear the filter box or search by name, service ID, or PID."
                                                } else if self.activity_mode == ActivityTabMode::NetworkActive && !self.svc_installed {
                                                    "Install the Windows Telemetry Service or switch to All Processes."
                                                } else {
                                                    "Click a row to inspect details, End Task, or manage services."
                                                }),
                                        ),
                                ),
                        )
                    }),
            )
    }
}

impl Render for OmniStudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_ping_sync {
            self.pending_ping_sync = false;
            let next_t = self.cfg.ping_target.clone();
            self.ping_input.update(cx, |s, cx| s.set_value(next_t, window, cx));
        }
        if self.pending_palette_focus {
            self.pending_palette_focus = false;
            self.palette_cmd.update(cx, |s, cx| {
                s.set_query("", window, cx);
                s.set_selected_index(None, window, cx);
                s.focus(window, cx);
            });
        }
        if self.pending_root_focus {
            self.pending_root_focus = false;
            window.focus(&self.root_focus, cx);
        }
        self.kick_palette_anim(window, cx);

        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let is_narrow = vw < 860.0;
        if is_narrow != self.prev_narrow {
            self.prev_narrow = is_narrow;
            self.sidebar_collapsed = is_narrow;
        }
        self.kick_sidebar_anim(window, cx);
        let compact_sidebar = self.sidebar_collapsed;
        let dither = self.dither_tex.clone();
        let ambient_accent = cx.theme().primary;
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds).filter(|_| self.snap.is_fresh());
        let rate = |i: usize| rates.map(|r| format::speed(r[i] as f64, self.cfg.unit, self.cfg.decimals).to_string()).unwrap_or_else(|| "—".into());
        let fresh = self.snap.is_fresh();
        let view_pal = cx.entity().clone();
        let view_close = cx.entity().clone();

        let telemetry_nav = [
            (StudioPage::Overview, "Live Monitor", IconName::Activity),
            (StudioPage::Activity, "Apps & Processes", IconName::Layers),
            (StudioPage::Hardware, "System & Health", IconName::Cpu),
            (StudioPage::History, "Usage History", IconName::CalendarDays),
            (StudioPage::Diagnostics, "Network & Ping", IconName::Network),
        ];
        let studio_nav = [
            (StudioPage::Designer, "Pill Studio", IconName::Palette),
            (StudioPage::Settings, "Preferences", IconName::Settings),
        ];

        let page_title = match self.page {
            StudioPage::Overview => "Live Monitor",
            StudioPage::Activity => "Apps & Processes",
            StudioPage::Hardware => "System & Health",
            StudioPage::History => "Usage History",
            StudioPage::Diagnostics => "Network & Ping",
            StudioPage::Designer => "Pill Studio",
            StudioPage::Settings => "Preferences",
        };
        let status_label = if self.snap.iface_name.is_empty() || vw < 720.0 {
            if fresh { "Live".into() } else { "Standby".into() }
        } else {
            format!("{} · {}", if fresh { "Live" } else { "Standby" }, self.snap.iface_name)
        };

        v_flex()
            .id("studio-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .on_action(cx.listener(|this, _: &TogglePalette, _, cx| {
                this.toggle_palette(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseHud, _, cx| {
                if this.palette_open {
                    if this.palette_inspect.is_some() {
                        this.palette_inspect = None;
                        this.pending_palette_focus = true;
                        cx.notify();
                    } else {
                        this.close_palette(cx);
                    }
                }
            }))
            // Responsive TitleBar (single unified Brand + Active View breadcrumb + Live chip)
            .child(
                TitleBar::new()
                    .on_close_window(|_, _, _| {
                        if !config::load().keep_background_on_close {
                            shutdown_all_processes();
                        }
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .gap_2()
                            .items_center()
                            .child(brand_mark(18.0, cx.theme().primary))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .flex_shrink_0()
                                    .child("OmniMeter"),
                            )
                            .when(vw >= 600.0, |bar| {
                                bar.child(div().text_xs().text_color(cx.theme().muted_foreground.opacity(0.6)).child("/"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(cx.theme().muted_foreground)
                                            .truncate()
                                            .child(page_title),
                                    )
                            })
                            .when(vw >= 520.0, |bar| {
                                bar.child(meta_chip(
                                    &status_label,
                                    Some(if fresh { cx.theme().green } else { cx.theme().yellow }),
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .mr_2()
                            .gap_1p5()
                            .items_center()
                            .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new("hdr-hud")
                                    .outline()
                                    .small()
                                    .icon(IconName::Command)
                                    .when(vw >= 540.0, |b| b.child(Kbd::new(Keystroke::parse("ctrl-k").unwrap())))
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_palette(cx))),
                            ),
                    ),
            )
            // Main Split Workspace: Centered Icon-Rail Sidebar (with integrated collapse control) + Scroll Viewport
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child({
                        let t = self.sidebar_t;
                        let sidebar_w = 64.0 + (224.0 - 64.0) * t;
                        let label_alpha = ((t - 0.22) / 0.78).clamp(0.0, 1.0);
                        let collapsed_pill_alpha = (1.0 - t * 1.35).clamp(0.0, 1.0);
                        let show_labels = t > 0.16;
                        let render_group = |title: &'static str,
                                            items: Vec<(StudioPage, &'static str, IconName)>,
                                            cx: &mut Context<Self>| {
                            v_flex()
                                .w_full()
                                .gap(px(4.))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .h(px(24.))
                                        .items_center()
                                        .when(show_labels, |h| {
                                            h.px(px(6.)).child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_medium()
                                                    .text_color(cx.theme().muted_foreground.opacity(label_alpha))
                                                    .whitespace_nowrap()
                                                    .overflow_hidden()
                                                    .child(title),
                                            )
                                        })
                                        .when(!show_labels, |h| {
                                            h.justify_center().child(
                                                div()
                                                    .w(px(20.))
                                                    .h(px(1.))
                                                    .rounded_full()
                                                    .bg(cx.theme().border.opacity(0.55)),
                                            )
                                        }),
                                )
                                .children(items.into_iter().map(|(pg, label, icon)| {
                                    let active = self.page == pg;
                                    let row_bg = if active {
                                        cx.theme().primary.opacity(0.16)
                                    } else {
                                        cx.theme().secondary.opacity(0.48 * collapsed_pill_alpha)
                                    };
                                    let row_border = if active {
                                        cx.theme().primary.opacity(0.45)
                                    } else {
                                        cx.theme().border.opacity(0.42 * collapsed_pill_alpha)
                                    };
                                    let hover_bg = if active {
                                        cx.theme().primary.opacity(0.22)
                                    } else {
                                        cx.theme().secondary_hover
                                    };
                                    let hover_border = if active {
                                        cx.theme().primary.opacity(0.60)
                                    } else {
                                        cx.theme().border.opacity(0.70)
                                    };
                                    let icon_col = if active {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    };
                                    let text_col = if active {
                                        cx.theme().foreground.opacity(label_alpha)
                                    } else {
                                        cx.theme().muted_foreground.opacity(label_alpha)
                                    };
                                    h_flex()
                                        .id(("omni-nav-item", pg as usize))
                                        .cursor_pointer()
                                        .w_full()
                                        .h(px(36.))
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(row_border)
                                        .bg(row_bg)
                                        .overflow_hidden()
                                        .items_center()
                                        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
                                        .when(compact_sidebar, |el| {
                                            el.tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.page = pg;
                                            this.scroll.reset();
                                            if pg == StudioPage::History {
                                                this.reload_history();
                                            } else if pg == StudioPage::Diagnostics {
                                                this.refresh_diagnostics(cx);
                                            } else if pg == StudioPage::Activity {
                                                this.refresh_activity_snapshot(cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .relative()
                                                .w(px(38.))
                                                .h_full()
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(active, |slot| {
                                                    slot.child(
                                                        div()
                                                            .absolute()
                                                            .left(px(0.))
                                                            .w(px(3.))
                                                            .h(px(16.))
                                                            .rounded_full()
                                                            .bg(cx.theme().primary),
                                                    )
                                                })
                                                .child(Icon::new(icon).size(px(16.)).text_color(icon_col)),
                                        )
                                        .when(show_labels, |row| {
                                            row.child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .pr(px(10.))
                                                    .text_xs()
                                                    .when(active, |d| d.font_semibold())
                                                    .when(!active, |d| d.font_medium())
                                                    .text_color(text_col)
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .child(label),
                                            )
                                        })
                                }))
                        };

                        v_flex()
                            .id("omni-nav")
                            .w(px(sidebar_w))
                            .flex_shrink_0()
                            .h_full()
                            .overflow_hidden()
                            .px(px(12.))
                            .py(px(10.))
                            .bg(cx.theme().sidebar)
                            .border_r_1()
                            .border_color(cx.theme().sidebar_border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(36.))
                                    .mb(px(8.))
                                    .items_center()
                                    .justify_between()
                                    .overflow_hidden()
                                    .when(show_labels, |h| {
                                        h.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .pl(px(6.))
                                                .text_size(px(11.))
                                                .font_semibold()
                                                .text_color(cx.theme().muted_foreground.opacity(label_alpha))
                                                .whitespace_nowrap()
                                                .truncate()
                                                .child("SYSTEM STUDIO"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .when(!show_labels, |d| d.w(px(40.)))
                                            .when(show_labels, |d| d.w(px(32.)))
                                            .h(px(32.))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                SidebarToggleButton::new()
                                                    .collapsed(compact_sidebar)
                                                    .accessibility_label("Toggle navigation sidebar")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.sidebar_collapsed = !this.sidebar_collapsed;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(render_group("Observatory", telemetry_nav.to_vec(), cx))
                            .child(div().h(px(8.)))
                            .child(render_group("Studio", studio_nav.to_vec(), cx))
                            .child(div().flex_1())
                            .child(if t < 0.72 {
                                let orb_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                div()
                                    .id("rail-status-orb")
                                    .w(px(40.))
                                    .h(px(36.))
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(orb_col.opacity(0.35))
                                    .bg(cx.theme().secondary.opacity(0.48))
                                    .hover(|s| s.bg(cx.theme().secondary_hover).border_color(orb_col.opacity(0.65)))
                                    .cursor_pointer()
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(if fresh { "Live Sync · Click for Network & Ping" } else { "Standby · Click for Network & Ping" }).build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.page = StudioPage::Diagnostics;
                                        this.refresh_diagnostics(cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(18.))
                                            .h(px(18.))
                                            .flex_shrink_0()
                                            .rounded_full()
                                            .bg(orb_col.opacity(0.22))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(px(8.))
                                                    .flex_shrink_0()
                                                    .rounded_full()
                                                    .bg(orb_col),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                let sync_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                let card_alpha = ((t - 0.72) / 0.28).clamp(0.0, 1.0);
                                v_flex()
                                    .w_full()
                                    .p_2p5()
                                    .gap_2()
                                    .rounded_xl()
                                    .bg(cx.theme().muted.opacity(card_alpha))
                                    .border_1()
                                    .border_color(cx.theme().border.opacity(0.75 * card_alpha))
                                    .child(
                                        h_flex()
                                            .pb_1p5()
                                            .border_b_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(sync_col))
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(if fresh { "Live Sync" } else { "Standby" })),
                                            )
                                            .child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_md()
                                                    .bg(cx.theme().background.opacity(0.70))
                                                    .text_size(px(10.5))
                                                    .font_features(tabular_nums())
                                                    .font_medium()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(if fresh && latest.valid_mask & omnimeter_ipc::shm::VALID_PING != 0 { format::latency(latest.ping_ms) } else { "—".into() }),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap_0p5()
                                                    .child(div().text_size(px(9.5)).font_medium().text_color(cx.theme().muted_foreground).child("DOWN"))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_features(tabular_nums())
                                                            .font_semibold()
                                                            .text_color(cx.theme().chart_1)
                                                            .truncate()
                                                            .child(rate(0)),
                                                    ),
                                            )
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .items_end()
                                                    .gap_0p5()
                                                    .child(div().text_size(px(9.5)).font_medium().text_color(cx.theme().muted_foreground).child("UP"))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_features(tabular_nums())
                                                            .font_semibold()
                                                            .text_color(cx.theme().chart_2)
                                                            .truncate()
                                                            .child(rate(1)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .pt_1p5()
                                            .border_t_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .justify_between()
                                            .text_size(px(10.5))
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(div().child(if fresh { format!("Day {}", format::bytes(self.snap.today_rx + self.snap.today_tx)) } else { "Day —".into() }))
                                            .child(div().child(if fresh { format!("Mo {}", format::bytes(self.snap.month_rx + self.snap.month_tx)) } else { "Mo —".into() })),
                                    )
                                    .into_any_element()
                            })
                    })
                    .child(
                        div()
                            .id("studio-scroll-host")
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(self.cfg.dither_fx, |this| {
                                this.child(
                                    canvas(
                                        |_, _, _| {},
                                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                                            let tile = px(256.0);
                                            let mut y = bounds.origin.y;
                                            while y < bounds.origin.y + bounds.size.height {
                                                let mut x = bounds.origin.x;
                                                while x < bounds.origin.x + bounds.size.width {
                                                    let tb = Bounds::new(Point::new(x, y), size(tile, tile));
                                                    let _ = window.paint_image(bounds, tb, px(0.).into(), dither.clone(), 0, false);
                                                    x += tile;
                                                }
                                                y += tile;
                                            }
                                            shader_fx::paint_ambient_sheen(bounds, ambient_accent, window);
                                        },
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                            })
                            .child(
                                div()
                                    .id("studio-scroll")
                                    .size_full()
                                    .track_scroll(&self.scroll.handle)
                                    .overflow_y_scroll()
                                    .child(
                                        div()
                                            .w_full()
                                            .min_h_full()
                                            .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                                                this.scroll.on_wheel(ev, window, cx, |s| &mut s.scroll);
                                            }))
                                            .map(|this| match self.page {
                                                StudioPage::Overview | StudioPage::Hardware if !fresh => this.child(
                                                    v_flex().p_6().gap_3().items_start()
                                                        .child(div().text_2xl().font_semibold().child(if self.snap.samples.is_empty() { "Waiting for telemetry" } else { "Telemetry interrupted" }))
                                                        .child(div().text_sm().text_color(cx.theme().muted_foreground).child("Studio will resume live readings when the agent publishes a sample."))
                                                        .child(h_flex().gap_2().flex_wrap()
                                                            .child(Button::new("offline-start").primary().small().label("Start agent")
                                                                .on_click(cx.listener(|this, _, _, cx| {
                                                                    let launch = std::env::current_exe().and_then(|exe| std::process::Command::new(exe.with_file_name("omnimeter.exe")).arg("--background").spawn());
                                                                    this.status_is_err = launch.is_err();
                                                                    this.status_toast = launch.err().map(|e| format!("Could not start the agent: {e}"));
                                                                    cx.notify();
                                                                })))
                                                            .child(Button::new("offline-history").outline().small().label("View usage history")
                                                            .on_click(cx.listener(|this, _, _, cx| { this.page = StudioPage::History; this.reload_history(); cx.notify(); }))))
                                                ),
                                                StudioPage::Overview => this.child(self.render_overview(vw, cx)),
                                                StudioPage::Activity => this.child(self.render_activity(vw, vh, cx)),
                                                StudioPage::Hardware => this.child(self.render_hardware(vw, cx)),
                                                StudioPage::History => this.child(self.render_history(vw, cx)),
                                                StudioPage::Diagnostics => this.child(self.render_diagnostics(vw, cx)),
                                                StudioPage::Designer => this.child(self.render_designer(vw, cx)),
                                                StudioPage::Settings => this.child(self.render_settings(vw, cx)),
                                            }),
                                    ),
                            )
                            .child(
                                div().absolute().inset_0().child(
                                    Scrollbar::new(&self.scroll.handle)
                                        .id("studio-scrollbar")
                                        .axis(ScrollbarAxis::Vertical)
                                        .viewport_from_layout(),
                                ),
                            ),
                    ),
            )
            // Global In-Window Command Palette Modal Overlay (Smooth fade/slide open & close; Ctrl+K, Esc, backdrop, or [X])
            .when(self.palette_open || self.palette_t > 0.01, |root| {
                let ease = 1.0 - (1.0 - self.palette_t.clamp(0.0, 1.0)).powi(3);
                let modal_w = (vw - 48.0).clamp(400.0, 720.0);
                let modal_h = (vh - 72.0).clamp(450.0, 580.0);
                let view_insp = cx.entity().clone();
                let view_query = cx.entity().clone();
                root.child(
                    div()
                        .id("palette-backdrop")
                        .absolute()
                        .top(px(34.))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .bg(cx.theme().background.opacity(0.68 * ease))
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(14.0 + 18.0 * ease))
                        .on_click(cx.listener(|this, _, _, cx| this.close_palette(cx)))
                        .child(
                            div()
                                .id("palette-dialog-box")
                                .w(px(modal_w))
                                .h(px(modal_h))
                                .opacity(ease.max(0.02))
                                .on_click(|_, _, _| {})
                                .child(build_palette_panel(
                                    PalettePanelData {
                                        cmd_state: &self.palette_cmd,
                                        snap: &self.snap,
                                        cfg: &self.cfg,
                                        app_groups: &self.app_groups,
                                        procs: &self.proc_snapshot,
                                        svcs: &self.svc_snapshot,
                                        inspect: self.palette_inspect.as_ref(),
                                        icon_cache: &self.icon_cache,
                                        status_msg: self.status_toast.as_deref(),
                                        status_is_err: self.status_is_err,
                                    },
                                    move |act, window, cx| {
                                        view_pal.update(cx, |this, cx| this.handle_palette_confirm(act, window, cx));
                                    },
                                    Rc::new(move |cmd, window, cx| {
                                        view_insp.update(cx, |this, cx| this.handle_palette_inspect_cmd(cmd, window, cx));
                                    }),
                                    move |cx| {
                                        view_query.update(cx, |_, cx| cx.notify());
                                    },
                                    move |_, cx| {
                                        view_close.update(cx, |this, cx| this.close_palette(cx));
                                    },
                                    cx,
                                )),
                        ),
                )
            })
            // Clean Status Notification Bar
            .when_some(self.status_toast.clone(), |this, msg| {
                let dot_col = if self.status_is_err { cx.theme().red } else { cx.theme().green };
                this.child(
                    h_flex()
                        .px_4()
                        .py_2()
                        .justify_between()
                        .items_center()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().sidebar)
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(dot_col))
                                .child(msg),
                        )
                        .child(Button::new("toast-close").outline().xsmall().label("Dismiss").on_click(cx.listener(|this, _, _, cx| {
                            this.status_toast = None;
                            this.status_is_err = false;
                            cx.notify();
                        }))),
                )
            })
    }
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

    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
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
        ]);
        cx.on_action(|_: &QuitStudio, cx: &mut App| {
            if !config::load().keep_background_on_close {
                shutdown_all_processes();
            }
            cx.quit();
        });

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
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(710.), px(580.)), cx)),
                window_min_size: Some(size(px(480.), px(440.))),
                kind: WindowKind::PopUp,
                titlebar: None,
                focus: true,
                ..Default::default()
            };
            let _ = gpui_kit::open_window(opts, cx, |window, cx| {
                window.activate_window();
                window.set_window_title(HUD_WINDOW_TITLE);
                theme_engine::apply_preset(cfg.theme, Some(window), cx);
                let view = cx.new(|cx| RaycastHud::new(snap, window, cx));
                let weak = view.downgrade();
                cx.spawn(async move |cx| {
                    let mut reader = BusReader::open();
                    let mut cursor = None;
                    loop {
                        Timer::after(Duration::from_millis(350)).await;
                        if reader.is_none() { reader = BusReader::open(); }
                        if let Some(r) = &reader {
                            if r.is_shutting_down() {
                                cx.update(|cx| cx.quit());
                                break;
                            }
                            let mut next = BusSnapshot::default();
                            if let Ok(true) = r.read_if_changed(cursor, &mut next) {
                                cursor = Some((next.generation, next.head));
                                if weak.update(cx, |v, cx| v.update_snapshot(next, cx)).is_err() {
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
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1240.), px(820.)), cx)),
                window_min_size: Some(size(px(640.), px(520.))),
                ..TitleBar::window_options()
            };
            let _ = gpui_kit::open_window(opts, cx, |window, cx| {
                window.activate_window();
                window.set_window_title("OmniMeter");
                theme_engine::apply_preset(cfg.theme, Some(window), cx);
                cx.new(|cx| OmniStudio::new(page, window, cx))
            });
        }
    });
}
