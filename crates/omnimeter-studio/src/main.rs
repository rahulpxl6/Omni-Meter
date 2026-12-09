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
use brand::{studio_app_icon, tabular_nums};
use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use gpui_kit::component::sidebar::SidebarToggleButton;
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableEvent, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, canvas, div, px, size, AnyElement, App, Bounds, ClipboardItem, Context, Div,
    ElementId, Entity, FocusHandle, Focusable, Hsla, IntoElement, KeyBinding, KeyDownEvent,
    Keystroke, ParentElement, Pixels, Point, Render, RenderImage, ScrollEvent, Stateful, Styled,
    Subscription, Window, WindowBounds, WindowKind, WindowOptions, WindowVisibility,
};
use hud::{
    build_app_groups, build_palette_panel, next_theme_preset, AppGroupSummary, CloseHud,
    PaletteAction, PaletteInspect, PaletteInspectCmd, PalettePanelData, PendingKill, RaycastHud,
    TogglePalette, HUD_WINDOW_TITLE,
};
use omnimeter_core::config::{self, Config, MB};
use omnimeter_core::format;
use omnimeter_ipc::control::{self, ControlCommand, StudioNavRequest};
use omnimeter_ipc::service_table::{SERVICE_EXE, SERVICE_NAME, SERVICE_NAME_STR};
use omnimeter_ipc::shm::{BusReader, BusSnapshot, StudioPage};
use omnimeter_sensors::network::{self, Adapter};
use omnimeter_sensors::processes::{
    self, summarize_self_cost, OmniSelfCost, ProcessEntry, ProcessMonitor, ServiceEntry,
    ServiceState,
};
use omnimeter_sensors::sockets::{self, TcpSocketRow};
use omnimeter_storage::{self as tsdb, AppHistoryRow, PeriodRow};
use smol::Timer;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow,
    SW_RESTORE, WM_CLOSE,
};

static STUDIO_NAVIGATION: std::sync::Mutex<Option<StudioNavRequest>> = std::sync::Mutex::new(None);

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
        FocusSearch
    ]
);

pub(crate) const STUDIO_CONTENT_MAX: f32 = 1100.0;

pub(crate) fn page_spacing(width: f32) -> (Pixels, Pixels) {
    let scale = ((width - 560.0) / 580.0).clamp(0.0, 1.0);
    (px((16.0 + 16.0 * scale).round()), px((14.0 + 10.0 * scale).round()))
}

fn studio_sidebar_width(expansion: f32) -> f32 {
    64.0 + (216.0 - 64.0) * expansion
}

fn accent_icon(icon: IconName, accent: Hsla, size: f32) -> Div {
    div().size(px(size)).flex_shrink_0().flex().items_center().justify_center()
        .rounded_lg().bg(accent.opacity(0.13))
        .child(Icon::new(icon).size(px(size * 0.53)).text_color(accent))
}

/// Sleek hairline-bordered obsidian band (no stacked box-in-box borders inside).
pub(crate) fn hairline_panel(cx: &App) -> Div {
    v_flex()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
}

/// Responsive page header strip: uses `22 / 28` compact title below 620 px and `26 / 32` wide.
pub(crate) fn page_header_for(
    vw: f32,
    description: &str,
    icon: IconName,
    title: impl Into<String>,
    right: gpui_kit::AnyElement,
    cx: &App,
) -> Div {
    let compact = vw < pages::COMPACT_PAGE_MAX_WIDTH;
    let title_sz = if compact { px(22.) } else { px(26.) };
    let title_lh = if compact { px(28.) } else { px(32.) };
    let icon_sz = if compact { 36.0 } else { 44.0 };
    h_flex()
        .w_full()
        .pb_4()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            h_flex().gap_3().items_center().min_w_0()
                .child(accent_icon(icon, cx.theme().primary, icon_sz))
                .child(v_flex().gap_0p5().min_w_0()
                    .child(div().text_size(title_sz).line_height(title_lh).font_semibold().text_color(cx.theme().foreground).child(title.into()))
                    .child(div().text_size(px(14.)).line_height(px(20.)).text_color(cx.theme().muted_foreground).child(description.to_string()))),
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

/// Clickable tile/swatch with crisp tactile button cap lift, pointer cursor, keyboard focus ring, and hover border brightening.
pub(crate) fn interactive_card(id: impl Into<ElementId>, active: bool, cx: &App) -> Stateful<Div> {
    let hover_bg = cx.theme().button_hover;
    let hover_border = cx.theme().foreground.opacity(0.28);
    let focus_ring = cx.theme().ring;
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.border_2().border_color(focus_ring))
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
    ts_ms: i64,
    t: String,
    down_mb: f64,
    up_mb: f64,
    cpu_pct: f64,
    gpu_pct: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct PinnedSpike {
    pub(crate) index: usize,
    pub(crate) ts_ms: i64,
    pub(crate) label: String,
    pub(crate) down_bps: f64,
    pub(crate) up_bps: f64,
    pub(crate) scope: &'static str,
    pub(crate) adapter: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SocketFilter {
    All,
    TcpV4,
    TcpV6,
    Udp,
    Established,
    Listening,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistScale {
    Day,
    Month,
    Year,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryMetric {
    Network,
    ComputePeak,
    MaxTemp,
    PeakSpeed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActivityTabMode {
    AllProcesses,
    NetworkActive,
    ByApp,
    Services,
    Startup,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppSortCol {
    Name,
    Cpu,
    Down,
    Up,
    Disk,
    Today,
    ScreenTime,
    Ram,
    Pid,
    SvcId,
    SvcState,
}

pub(crate) struct ActivityTable {
    measured_pids: std::collections::HashSet<u32>,
    capture_live: bool,
    unit: format::UnitMode,
    decimals: format::Decimals,
    decimal_gb: bool,
    mode: ActivityTabMode,
    all_procs: Vec<ProcessEntry>,
    procs: Vec<ProcessEntry>,
    all_groups: Vec<AppGroupSummary>,
    groups: Vec<AppGroupSummary>,
    all_svcs: Vec<ServiceEntry>,
    svcs: Vec<ServiceEntry>,
    pub(crate) today_app_bytes: HashMap<String, (u64, u64)>,
    pub(crate) today_app_focus: HashMap<String, u64>,
    filter: String,
    columns: Vec<Column>,
    col_widths: HashMap<String, f32>,
    auto_widths: HashMap<String, f32>,
    viewport_w: f32,
    sort_col: AppSortCol,
    sort_dir: ColumnSort,
    icon_cache: Rc<RefCell<AppIconCache>>,
}

impl ActivityTable {
    fn mode_bucket(mode: ActivityTabMode) -> &'static str {
        match mode {
            ActivityTabMode::ByApp => "g",
            ActivityTabMode::Services => "s",
            _ => "p",
        }
    }

    fn est_text_px(text: &str, px_per_char: f32) -> f32 {
        text.chars().fold(0.0f32, |acc, c| {
            acc + if matches!(c, '↓' | '↑') {
                px_per_char + 2.0
            } else if c.is_ascii_uppercase() || c == 'W' || c == 'M' {
                px_per_char + 0.8
            } else {
                px_per_char
            }
        })
    }

    fn column_inner_px(&self, col_ix: usize) -> Option<f32> {
        let col = self.columns.get(col_ix)?;
        let header_w = Self::est_text_px(&col.name, 7.9) + 22.0; // title + sort icon
        let mut max_w = header_w;
        match (self.mode, col.key.as_ref()) {
            (ActivityTabMode::Services, "svc_disp") => {
                for s in &self.svcs {
                    max_w = max_w.max(24.0 + Self::est_text_px(&s.display_name, 8.2));
                }
            }
            (ActivityTabMode::Services, "svc_id") => {
                for s in &self.svcs {
                    max_w = max_w.max(Self::est_text_px(&s.name, 7.5));
                }
            }
            (ActivityTabMode::Services, "svc_state") => {
                for s in &self.svcs {
                    max_w = max_w.max(24.0 + Self::est_text_px(s.state.label(), 7.8));
                }
            }
            (ActivityTabMode::Services, "svc_pid") => {
                for s in &self.svcs {
                    if s.pid > 0 {
                        max_w = max_w.max(Self::est_text_px(&s.pid.to_string(), 8.1));
                    }
                }
            }
            (ActivityTabMode::ByApp, "app") => {
                for g in &self.groups {
                    let chip_w = if g.count > 1 { 36.0 } else { 0.0 };
                    max_w = max_w.max(26.0 + chip_w + Self::est_text_px(&g.name, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "cpu") => {
                for g in &self.groups {
                    max_w = max_w.max(Self::est_text_px(&format!("{:.1}%", g.cpu_pct), 8.2));
                }
            }
            (ActivityTabMode::ByApp, "down") => {
                for g in &self.groups {
                    let s = format::speed_with_base(g.down_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "up") => {
                for g in &self.groups {
                    let s = format::speed_with_base(g.up_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "disk") => {
                for g in &self.groups {
                    let s = format::speed_with_base(g.disk_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "today") => {
                for g in &self.groups {
                    let (rx, tx) = self.lookup_today(&g.path);
                    if rx + tx > 0 {
                        let s = format!(
                            "↓{} ↑{}",
                            format::bytes_with_unit(rx, self.decimal_gb),
                            format::bytes_with_unit(tx, self.decimal_gb),
                        );
                        max_w = max_w.max(Self::est_text_px(&s, 8.4));
                    }
                }
            }
            (ActivityTabMode::ByApp, "screen") => {
                for g in &self.groups {
                    let secs = self.lookup_focus(&g.path);
                    if secs > 0 {
                        max_w = max_w.max(Self::est_text_px(&format::duration_secs(secs), 8.2));
                    }
                }
            }
            (ActivityTabMode::ByApp, "ram") => {
                for g in &self.groups {
                    max_w = max_w.max(Self::est_text_px(&format::bytes_with_unit(g.total_ram, self.decimal_gb), 8.2));
                }
            }
            (ActivityTabMode::ByApp, "pid") => {
                for g in &self.groups {
                    let lbl = format!("{} proc{}", g.count, if g.count == 1 { "" } else { "s" });
                    max_w = max_w.max(Self::est_text_px(&lbl, 8.2));
                }
            }
            (_, "app") => {
                for p in &self.procs {
                    max_w = max_w.max(26.0 + Self::est_text_px(&p.name, 8.2));
                }
            }
            (_, "cpu") => {
                for p in &self.procs {
                    max_w = max_w.max(Self::est_text_px(&format!("{:.1}%", p.cpu_pct), 8.2));
                }
            }
            (_, "down") => {
                for p in &self.procs {
                    let s = format::speed_with_base(p.down_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "up") => {
                for p in &self.procs {
                    let s = format::speed_with_base(p.up_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "disk") => {
                for p in &self.procs {
                    let s = format::speed_with_base((p.disk_read_bps + p.disk_write_bps).max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "ram") => {
                for p in &self.procs {
                    max_w = max_w.max(Self::est_text_px(&format::bytes_with_unit(p.ram_bytes, self.decimal_gb), 8.2));
                }
            }
            (_, "pid") => {
                for p in &self.procs {
                    max_w = max_w.max(Self::est_text_px(&p.pid.to_string(), 8.2));
                }
            }
            _ => {}
        }
        Some(max_w.ceil())
    }

    fn specs_for_mode(mode: ActivityTabMode) -> Vec<(&'static str, &'static str, f32, f32)> {
        // (key, title, min_w, max_auto_w)
        if mode == ActivityTabMode::Services {
            return vec![
                ("svc_disp", "Service Display Name", 240.0, 560.0),
                ("svc_id", "Service ID", 190.0, 340.0),
                ("svc_state", "State", 112.0, 140.0),
                ("svc_pid", "PID", 82.0, 112.0),
            ];
        }
        let grouped = mode == ActivityTabMode::ByApp;
        let mut specs = vec![
            ("app", if grouped { "Application" } else { "Application / Process" }, if grouped { 200.0 } else { 210.0 }, 560.0),
            ("cpu", "CPU", 76.0, 96.0),
            ("down", "Down/s", 96.0, 142.0),
            ("up", "Up/s", 96.0, 142.0),
            ("disk", "Process I/O", 106.0, 148.0),
        ];
        if grouped {
            specs.push(("today", "App today ↓ / ↑", 188.0, 245.0));
            specs.push(("screen", "Screen time", 104.0, 145.0));
        }
        specs.push(("ram", "Memory", 96.0, 128.0));
        specs.push(("pid", if grouped { "Instances" } else { "PID" }, if grouped { 112.0 } else { 82.0 }, if grouped { 140.0 } else { 112.0 }));
        specs
    }

    fn build_columns(mode: ActivityTabMode, saved_widths: &HashMap<String, f32>) -> Vec<Column> {
        Self::specs_for_mode(mode)
            .into_iter()
            .map(|(key, title, def_w, _)| {
                let w = saved_widths.get(key).copied().unwrap_or(def_w).max(40.0);
                Column::new(key, title).width(w).sortable()
            })
            .collect()
    }

    fn recompute_columns(&mut self) -> bool {
        let specs = Self::specs_for_mode(self.mode);
        let bucket = Self::mode_bucket(self.mode);
        let prev_widths: Vec<(String, f32)> = self
            .columns
            .iter()
            .map(|c| (c.key.to_string(), c.width.as_f32()))
            .collect();

        // Ensure `self.columns` matches the mode schema before measuring per index.
        if prev_widths.len() != specs.len()
            || self.columns.iter().zip(specs.iter()).any(|(c, (k, t, _, _))| c.key.as_ref() != *k || c.name.as_ref() != *t)
        {
            self.columns = Self::build_columns(self.mode, &self.col_widths);
        }

        let cell_pad = 30.0;
        let primary_key = if self.mode == ActivityTabMode::Services { "svc_disp" } else { "app" };
        let mut widths: Vec<f32> = Vec::with_capacity(specs.len());
        let mut primary_ix = 0usize;

        for (ix, &(key, _, min_w, max_w)) in specs.iter().enumerate() {
            if key == primary_key {
                primary_ix = ix;
            }
            if let Some(&manual_w) = self.col_widths.get(key) {
                widths.push(manual_w.max(40.0));
                continue;
            }
            let measured = self
                .column_inner_px(ix)
                .map(|inner| (inner + cell_pad).clamp(min_w, max_w))
                .unwrap_or(min_w);
            let auto_key = format!("{bucket}:{key}");
            let w = if key == primary_key {
                // Primary name column adapts dynamically (with a sensible minimum) instead of ratcheting forever.
                measured
            } else {
                let hw = self.auto_widths.entry(auto_key).or_insert(min_w);
                *hw = hw.max(measured).clamp(min_w, max_w);
                *hw
            };
            widths.push(w);
        }

        // Expand flexible columns to fill remaining viewport width so the table leaves no dead void on the right.
        if self.viewport_w > 0.0 && !self.col_widths.contains_key(primary_key) {
            let sum: f32 = widths.iter().sum();
            let extra = (self.viewport_w - sum).max(0.0);
            if extra > 0.5 {
                if self.mode == ActivityTabMode::Services && !self.col_widths.contains_key("svc_id") && widths.len() > 1 {
                    let id_share = (extra * 0.30).min((340.0 - widths[1]).max(0.0));
                    widths[1] += id_share;
                    widths[primary_ix] += extra - id_share;
                } else if primary_ix < widths.len() {
                    widths[primary_ix] += extra;
                }
            }
        }

        let mut next_cols = Vec::with_capacity(specs.len());
        for ((key, title, _, _), w) in specs.into_iter().zip(widths.iter().copied()) {
            next_cols.push(Column::new(key, title).width(w.round()).sortable());
        }
        let changed = prev_widths.len() != next_cols.len()
            || prev_widths
                .iter()
                .zip(next_cols.iter())
                .any(|((pk, pw), nc)| pk != nc.key.as_ref() || (*pw - nc.width.as_f32()).abs() >= 2.0);
        self.columns = next_cols;
        changed
    }

    fn set_viewport_width(&mut self, w: f32) -> bool {
        let clamped = w.max(480.0);
        if (self.viewport_w - clamped).abs() < 2.0 {
            return false;
        }
        self.viewport_w = clamped;
        self.recompute_columns()
    }

    fn save_column_widths(&mut self, widths: &[f32]) {
        if widths.len() != self.columns.len() {
            return;
        }
        for (col, &w) in self.columns.iter_mut().zip(widths.iter()) {
            let clamped = w.max(40.0);
            col.width = px(clamped);
            self.col_widths.insert(col.key.to_string(), clamped);
        }
    }

    fn new(icon_cache: Rc<RefCell<AppIconCache>>) -> Self {
        let col_widths = HashMap::new();
        let columns = Self::build_columns(ActivityTabMode::AllProcesses, &col_widths);
        Self {
            mode: ActivityTabMode::AllProcesses,
            measured_pids: Default::default(),
            capture_live: false,
            unit: format::UnitMode::Bytes,
            decimals: format::Decimals::Auto,
            decimal_gb: true,
            all_procs: Vec::new(),
            procs: Vec::new(),
            all_groups: Vec::new(),
            groups: Vec::new(),
            all_svcs: Vec::new(),
            svcs: Vec::new(),
            today_app_bytes: HashMap::new(),
            today_app_focus: HashMap::new(),
            filter: String::new(),
            columns,
            col_widths,
            auto_widths: HashMap::new(),
            viewport_w: 0.0,
            sort_col: AppSortCol::Ram,
            sort_dir: ColumnSort::Descending,
            icon_cache,
        }
    }

    fn set_mode(&mut self, mode: ActivityTabMode) -> bool {
        if self.mode != mode {
            let was_svc = self.mode == ActivityTabMode::Services;
            let now_svc = mode == ActivityTabMode::Services;
            self.mode = mode;
            if was_svc != now_svc || mode == ActivityTabMode::NetworkActive {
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
            return self.recompute_columns();
        }
        false
    }

    fn set_sort(&mut self, col: AppSortCol, dir: ColumnSort) {
        self.sort_col = col;
        self.sort_dir = dir;
        self.rebuild();
    }

    fn set_data(&mut self, procs: Vec<ProcessEntry>, groups: Vec<AppGroupSummary>, svcs: Vec<ServiceEntry>) -> bool {
        self.all_procs = procs;
        self.all_groups = groups;
        self.all_svcs = svcs;
        self.rebuild();
        self.recompute_columns()
    }

    fn set_filter(&mut self, query: String) -> bool {
        self.filter = query.trim().to_ascii_lowercase();
        self.rebuild();
        self.recompute_columns()
    }

    fn row_process(&self, row_ix: usize) -> Option<&ProcessEntry> {
        matches!(self.mode, ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive)
            .then(|| self.procs.get(row_ix))
            .flatten()
    }

    fn row_group(&self, row_ix: usize) -> Option<&AppGroupSummary> {
        (self.mode == ActivityTabMode::ByApp)
            .then(|| self.groups.get(row_ix))
            .flatten()
    }

    fn row_service(&self, row_ix: usize) -> Option<&ServiceEntry> {
        (self.mode == ActivityTabMode::Services)
            .then(|| self.svcs.get(row_ix))
            .flatten()
    }

    fn selection_row(
        &self,
        selected_pid: Option<u32>,
        selected_group: Option<&str>,
        selected_service: Option<&str>,
    ) -> Option<usize> {
        match self.mode {
            ActivityTabMode::ByApp => selected_group.and_then(|grp| {
                self.groups
                    .iter()
                    .position(|g| g.name.eq_ignore_ascii_case(grp))
            }),
            ActivityTabMode::Services => {
                selected_service.and_then(|svc| self.svcs.iter().position(|s| s.name == svc))
            }
            ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive => {
                selected_pid.and_then(|pid| self.procs.iter().position(|p| p.pid == pid))
            }
            ActivityTabMode::Startup => None,
        }
    }

    fn lookup_today(&self, path: &str) -> (u64, u64) {
        self.today_app_bytes.get(&path.to_lowercase()).copied().unwrap_or_default()
    }

    fn lookup_focus(&self, path: &str) -> u64 {
        self.today_app_focus.get(&path.to_lowercase()).copied().unwrap_or(0)
    }

    fn row_matches_query(q: &str, fields: &[&str]) -> bool {
        if q.is_empty() {
            return true;
        }
        q.split_whitespace().all(|tok| {
            fields.iter().any(|f| f.to_ascii_lowercase().contains(tok))
        })
    }

    fn rebuild(&mut self) {
        let q = &self.filter;
        let dir = self.sort_dir;
        if self.mode == ActivityTabMode::Services {
            self.procs.clear();
            self.groups.clear();
            self.svcs = self
                .all_svcs
                .iter()
                .filter(|s| {
                    let pid_s = s.pid.to_string();
                    Self::row_matches_query(q, &[&s.display_name, &s.name, &pid_s])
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

        if self.mode == ActivityTabMode::ByApp {
            self.procs.clear();
            self.svcs.clear();
            let mut filtered: Vec<AppGroupSummary> = self
                .all_groups
                .iter()
                .filter(|g| Self::row_matches_query(q, &[&g.name, &g.path]))
                .cloned()
                .collect();
            let sort_col = self.sort_col;
            let lookup = |g: &AppGroupSummary| -> u64 {
                let (rx, tx) = self.lookup_today(&g.path);
                rx.saturating_add(tx)
            };
            filtered.sort_by(|a, b| {
                let ord = match sort_col {
                    AppSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    AppSortCol::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
                    AppSortCol::Down => a.down_bps.total_cmp(&b.down_bps),
                    AppSortCol::Up => a.up_bps.total_cmp(&b.up_bps),
                    AppSortCol::Disk => a.disk_bps.total_cmp(&b.disk_bps),
                    AppSortCol::Today => lookup(a).cmp(&lookup(b)),
                    AppSortCol::ScreenTime => self.lookup_focus(&a.path).cmp(&self.lookup_focus(&b.path)),
                    AppSortCol::Ram => a.total_ram.cmp(&b.total_ram),
                    AppSortCol::Pid => a.count.cmp(&b.count),
                    _ => a.total_ram.cmp(&b.total_ram),
                };
                match dir {
                    ColumnSort::Ascending => ord,
                    _ => ord.reverse(),
                }
            });
            self.groups = filtered;
            return;
        }

        self.svcs.clear();
        self.groups.clear();
        let mut filtered: Vec<ProcessEntry> = self
            .all_procs
            .iter()
            .filter(|p| {
                if self.mode == ActivityTabMode::NetworkActive && p.down_bps + p.up_bps <= 1.0 {
                    return false;
                }
                let pid_s = p.pid.to_string();
                Self::row_matches_query(q, &[&p.name, &p.path, &pid_s])
            })
            .cloned()
            .collect();
        let sort_col = self.sort_col;
        filtered.sort_by(|a, b| {
            let ord = match sort_col {
                AppSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                AppSortCol::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
                AppSortCol::Down => a.down_bps.total_cmp(&b.down_bps),
                AppSortCol::Up => a.up_bps.total_cmp(&b.up_bps),
                AppSortCol::Disk => (a.disk_read_bps + a.disk_write_bps).total_cmp(&(b.disk_read_bps + b.disk_write_bps)),
                AppSortCol::Ram => a.ram_bytes.cmp(&b.ram_bytes),
                AppSortCol::Pid => a.pid.cmp(&b.pid),
                _ => a.ram_bytes.cmp(&b.ram_bytes),
            };
            match dir {
                ColumnSort::Ascending => ord,
                _ => ord.reverse(),
            }
        });
        self.procs = filtered;
    }
}

impl TableDelegate for ActivityTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        match self.mode {
            ActivityTabMode::Services => self.svcs.len(),
            ActivityTabMode::ByApp => self.groups.len(),
            _ => self.procs.len(),
        }
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn fit_column(&mut self, col_ix: usize, _: &mut Window, _: &mut Context<TableState<Self>>) -> Option<Pixels> {
        self.column_inner_px(col_ix).map(|w| px(w + 6.0))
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
            let col_ix = if self.mode != ActivityTabMode::ByApp && col_ix >= 5 { col_ix + 2 } else { col_ix };
            match col_ix {
                0 => AppSortCol::Name,
                1 => AppSortCol::Cpu,
                2 => AppSortCol::Down,
                3 => AppSortCol::Up,
                4 => AppSortCol::Disk,
                5 => AppSortCol::Today,
                6 => AppSortCol::ScreenTime,
                7 => AppSortCol::Ram,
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

        let (name, path, cpu_pct, down_bps, up_bps, disk_bps, ram_bytes, id_label, measured, count_opt) =
            if self.mode == ActivityTabMode::ByApp {
                let Some(g) = self.groups.get(row_ix) else {
                    return div().into_any_element();
                };
                let net_ok = self.capture_live || g.down_bps + g.up_bps > 0.0;
                (
                    g.name.clone(),
                    g.path.clone(),
                    g.cpu_pct,
                    g.down_bps,
                    g.up_bps,
                    g.disk_bps,
                    g.total_ram,
                    format!("{} proc{}", g.count, if g.count == 1 { "" } else { "s" }),
                    net_ok,
                    Some(g.count),
                )
            } else {
                let Some(row) = self.procs.get(row_ix) else {
                    return div().into_any_element();
                };
                (
                    row.name.clone(),
                    row.path.clone(),
                    row.cpu_pct,
                    row.down_bps,
                    row.up_bps,
                    (row.disk_read_bps + row.disk_write_bps).max(0.0),
                    row.ram_bytes,
                    format!("{}", row.pid),
                    self.capture_live || self.measured_pids.contains(&row.pid),
                    None,
                )
            };

        if col_ix == 0 {
            let icon = {
                let mut cache = self.icon_cache.borrow_mut();
                studio_app_icon(&mut cache, &path, &name, 18.0, cx)
            };
            return h_flex()
                .gap_2()
                .items_center()
                .overflow_hidden()
                .child(icon)
                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(name))
                .when_some(count_opt.filter(|&c| c > 1), |row, c| {
                    row.child(meta_chip(&format!("{c}"), None, cx))
                })
                .into_any_element();
        }

        let col_ix = if count_opt.is_none() && col_ix >= 5 { col_ix + 2 } else { col_ix };
        let today = if col_ix == 5 { self.lookup_today(&path) } else { (0, 0) };
        let focus_secs = if col_ix == 6 { self.lookup_focus(&path) } else { 0 };
        let (label, color) = match col_ix {
            1 => (
                format!("{cpu_pct:.1}%"),
                if cpu_pct >= 25.0 { cx.theme().yellow } else { cx.theme().foreground },
            ),
            2 => {
                if !measured {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    let s = format::speed_with_base(down_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    let col = if down_bps > 16_384.0 {
                        cx.theme().chart_1
                    } else if down_bps <= 1.0 {
                        cx.theme().muted_foreground
                    } else {
                        cx.theme().foreground
                    };
                    (s, col)
                }
            }
            3 => {
                if !measured {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    let s = format::speed_with_base(up_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                    let col = if up_bps > 16_384.0 {
                        cx.theme().chart_2
                    } else if up_bps <= 1.0 {
                        cx.theme().muted_foreground
                    } else {
                        cx.theme().foreground
                    };
                    (s, col)
                }
            }
            4 => {
                let s = format::speed_with_base(disk_bps.max(0.0) as f64, self.unit, self.decimals, self.decimal_gb).to_string();
                let col = if disk_bps <= 1.0 { cx.theme().muted_foreground } else { cx.theme().foreground };
                (s, col)
            }
            5 => {
                if today.0 + today.1 == 0 {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    (
                        format!(
                            "↓{} ↑{}",
                            format::bytes_with_unit(today.0, self.decimal_gb),
                            format::bytes_with_unit(today.1, self.decimal_gb),
                        ),
                        cx.theme().foreground,
                    )
                }
            }
            6 => {
                if focus_secs == 0 {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    (format::duration_secs(focus_secs), cx.theme().foreground)
                }
            }
            7 => (format::bytes_with_unit(ram_bytes, self.decimal_gb), cx.theme().foreground),
            _ => (id_label, cx.theme().muted_foreground),
        };
        div()
            .text_sm()
            .map(|d| {
                if col_ix == 8 && count_opt.is_none() {
                    d.font_family(cx.theme().mono_font_family.clone())
                } else {
                    d.font_features(tabular_nums()).font_medium()
                }
            })
            .text_color(color)
            .truncate()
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

fn run_service_action(args: PCWSTR, require_local: bool) -> Result<(), String> {
    let local_exe = omnimeter_core::sys::exe_path()
        .parent()
        .map(|d| d.join(SERVICE_EXE))
        .unwrap_or_else(|| SERVICE_EXE.into());
    let installed_exe = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(|p| std::path::PathBuf::from(p).join("OmniMeter").join(SERVICE_EXE));
    let exe = if local_exe.exists() {
        local_exe
    } else if !require_local && installed_exe.as_ref().is_some_and(|p| p.exists()) {
        installed_exe.unwrap()
    } else {
        local_exe
    };
    if require_local && !exe.exists() {
        return Err(format!("Service binary missing: {}", exe.display()));
    }
    let file = HSTRING::from(exe.as_os_str());
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: args,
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
                return Err(format!("Service command exited with code {code}"));
            }
        }
    }
    Ok(())
}

pub(crate) fn manage_service_elevated(install: bool) -> Result<(), String> {
    let args = if install { w!("--install") } else { w!("--uninstall") };
    run_service_action(args, install)
}

pub(crate) fn start_service_elevated() -> Result<(), String> {
    run_service_action(w!("--start"), false)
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
    pub(crate) hist_selected_app: Option<(String, String)>,
    pub(crate) hist_apps_scroll_y: Pixels,
    pub(crate) st_scale: HistScale,
    pub(crate) st_anchor: NaiveDate,
    pub(crate) st_pinned_hour: Option<u32>,
    pub(crate) st_state_filter: usize,
    pub(crate) st_apps_tab: usize,
    pub(crate) st_category_filter: Option<config::AppCategory>,
    pub(crate) st_selected_app: Option<(String, String)>,
    pub(crate) st_apps_scroll_y: Pixels,
    pub(crate) activity_mode: ActivityTabMode,
    pub(crate) activity_filter: String,
    pub(crate) selected_pid: Option<u32>,
    pub(crate) selected_service: Option<String>,
    pub(crate) selected_app_group: Option<String>,
}

pub(crate) struct OmniStudio {
    pub(crate) page: StudioPage,
    pub(crate) cfg: Config,
    saved_cfg: Config,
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
    capture_palette_origin: bool,
    palette_origin: Option<(StudioPage, FocusHandle)>,
    pending_root_focus: bool,
    pending_navigation: Option<StudioPage>,
    pending_filter_pid: Option<u32>,
    pending_pin_peak: bool,
    studio_hwnd: Option<isize>,
    window_visible: bool,
    live_points_dirty: bool,
    pending_svc_check: bool,
    bounds_dirty_at: Option<Instant>,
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
    was_fresh: bool,
    maintenance_busy: bool,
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
    pub(crate) hist_hour_apps: Vec<AppHistoryRow>,
    pub(crate) hist_selected_app: Option<(String, String)>,
    pub(crate) hist_app_series: Vec<(String, u64, u64, u64, u64)>,
    pub(crate) hist_bar_hit: Rc<RefCell<Option<charts::BandHitTest>>>,
    pub(crate) hist_focus_bar: Option<usize>,
    hist_last_minute_key: i64,
    hist_last_date: NaiveDate,
    hist_pending_refresh_at: Option<Instant>,
    pub(crate) hist_rows: Vec<PeriodRow>,
    history_icons_checked: Option<Instant>,
    pub(crate) history_day_total: Option<(u64, u64)>,
    pub(crate) hist_db_today: (String, u64, u64),
    pub(crate) hist_refreshed_at: Instant,
    pub(crate) hist_apps: Vec<AppHistoryRow>,
    pub(crate) hist_apps_tab: usize,
    pub(crate) hist_app_sort: usize,
    pub(crate) history_trend_loading: bool,
    pub(crate) history_trend_anchor: gpui_kit::ScrollAnchor,
    pub(crate) screen_trend_anchor: gpui_kit::ScrollAnchor,
    pub(crate) history_loaded_period: Option<(HistScale, NaiveDate)>,
    pub(crate) screen_trend_loading: bool,
    pub(crate) screen_loaded_period: Option<(HistScale, NaiveDate)>,
    pub(crate) hist_category_filter: Option<config::AppCategory>,
    captured_period_bytes: u64,
    pub(crate) st_scale: HistScale,
    pub(crate) st_anchor: NaiveDate,
    pub(crate) st_pinned_hour: Option<u32>,
    pub(crate) st_hour_apps: Vec<tsdb::AppFocusRow>,
    pub(crate) st_hour_contexts: Vec<tsdb::ContextFocusRow>,
    pub(crate) st_selected_app: Option<(String, String)>,
    pub(crate) st_selected_context: Option<String>,
    pub(crate) st_app_series: Vec<tsdb::AppFocusTrendDay>,
    pub(crate) st_bar_hit: Rc<RefCell<Option<charts::BandHitTest>>>,
    pub(crate) st_focus_bar: Option<usize>,
    pub(crate) st_rows: Vec<tsdb::FocusPeriodRow>,
    pub(crate) st_apps: Vec<tsdb::AppFocusRow>,
    pub(crate) st_contexts: Vec<tsdb::ContextFocusRow>,
    pub(crate) st_day_total: tsdb::FocusDayTotals,
    pub(crate) st_db_today: (String, u64, u64, u64, u64),
    pub(crate) st_refreshed_at: Instant,
    pub(crate) st_busy: bool,
    pub(crate) st_chart_mode: usize,
    pub(crate) st_state_filter: usize,
    pub(crate) st_apps_tab: usize,
    pub(crate) st_category_filter: Option<config::AppCategory>,
    pub(crate) st_ctx_group_mode: usize,
    pub(crate) st_ctx_app_filter: Option<(String, String)>,
    pub(crate) st_ctx_collapsed: std::collections::HashSet<String>,
    pub(crate) st_apps_scroll: smooth_scroll::SmoothScroll,
    pub(crate) adapters: Vec<Adapter>,
    pub(crate) show_all_adapters: bool,
    pub(crate) sockets: Vec<TcpSocketRow>,
    pub(crate) pid_names: HashMap<u32, String>,
    pub(crate) svc_installed: bool,
    pub(crate) svc_running: bool,
    pub(crate) service_busy: bool,
    svc_check_busy: bool,
    pub(crate) history_busy: bool,
    db_minute_busy: bool,
    display_cpu: f32,
    display_ram: f32,
    display_gpu: f32,
    pub(crate) display_cpu_temp: f32,
    pub(crate) display_gpu_temp: f32,
    pub(crate) display_soc_temp: f32,
    pub(crate) display_board_temp: f32,
    pub(crate) display_bat_temp: f32,
    pub(crate) display_bat_health: f32,
    metric_animating: bool,
    metric_anim_last: Instant,
    pub(crate) bat_rate_samples: VecDeque<f32>,
    pub(crate) pinned_spike: Option<PinnedSpike>,
    pub(crate) live_scrub_range: Option<(usize, usize)>,
    pub(crate) live_drag_anchor: Option<usize>,
    pub(crate) live_crosshair_ix: Option<usize>,
    pub(crate) live_focus_ix: Option<usize>,
    pub(crate) net_chart_hit: Rc<(Cell<Bounds<Pixels>>, Cell<f32>)>,
    pub(crate) compute_chart_hit: Rc<(Cell<Bounds<Pixels>>, Cell<f32>)>,
    pub(crate) self_cost: OmniSelfCost,
    self_cost_checked: Option<Instant>,
    pub(crate) last_render_ms: f32,
    pub(crate) proc_mon: Option<ProcessMonitor>,
    diagnostics_busy: bool,
    pub(crate) proc_snapshot: Vec<ProcessEntry>,
    pub(crate) proc_sparklines: HashMap<u32, (VecDeque<f32>, VecDeque<f64>)>,
    pub(crate) app_groups: Vec<AppGroupSummary>,
    pub(crate) today_app_bytes: HashMap<String, (u64, u64)>,
    pub(crate) today_app_focus: HashMap<String, u64>,
    today_apps_checked: Option<Instant>,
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
    pub(crate) pending_service_action: Option<(String, omnimeter_sensors::processes::ServiceAction)>,
    pub(crate) palette_inspect: Option<PaletteInspect>,
    pub(crate) alert_events: Vec<tsdb::AlertEventRow>,
    pub(crate) alert_events_loaded: bool,
    pub(crate) update_check_busy: bool,
    pub(crate) update_check_status: Option<String>,
    pub(crate) designer_preview_hover: bool,
    pub(crate) designer_preview_dark: bool,
    last_system_dark: bool,
    pending_theme_window_sync: bool,
    pub(crate) pill_backdrop_dark: bool,
    pub(crate) pill_preview_zoom: f32,
    pub(crate) pill_studio_tab: usize,
    pub(crate) chip_move_handles: HashMap<omnimeter_core::config::MetricChip, (gpui_kit::FocusHandle, gpui_kit::FocusHandle)>,
    pub(crate) pill_radius_slider: Entity<SliderState>,
    applied_pill_radius: u8,
    pub(crate) custom_accent_hue_slider: Entity<SliderState>,
    pub(crate) custom_secondary_hue_slider: Entity<SliderState>,
    pub(crate) custom_accent_hex: Entity<InputState>,
    pub(crate) custom_secondary_hex: Entity<InputState>,
    pub(crate) custom_surface_hex: Entity<InputState>,
    applied_custom_theme: omnimeter_core::config::CustomTheme,
    settings_section: pages::SettingsSection,
    quota_usage: Vec<omnimeter_core::limits::Usage>,
    quota_checked: Option<Instant>,
    pub(crate) confirm_clear_history: bool,
    pub(crate) confirm_clear_context_history: bool,
    pub(crate) confirm_reset_defaults: bool,
    pub(crate) battery_env: omnimeter_sensors::battery_advisor::BatteryEnvProbe,
    pub(crate) icon_cache: Rc<RefCell<AppIconCache>>,
    pub(crate) scroll: smooth_scroll::SmoothScroll,
    page_scroll: HashMap<u8, Pixels>,
    pub(crate) nav_return: Option<NavReturn>,
    pub(crate) hist_apps_scroll: smooth_scroll::SmoothScroll,
    dither_tex: Arc<RenderImage>,
    prev_narrow: bool,
    pub(crate) status_toast: Option<String>,
    pub(crate) toast_open_folder: Option<std::path::PathBuf>,
    visible_toast: Option<(String, bool)>,
    toast_reveal: f32,
    motion_at: Instant,
    motion_panel: Option<(u8, usize, u8)>,
    panel_entered: Instant,
    pub(crate) status_is_err: bool,
    toast_seen_msg: Option<String>,
    toast_expires_at: Option<Instant>,
    _subs: Vec<Subscription>,
}

impl OmniStudio {
    fn new(initial_req: StudioNavRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_page = initial_req.page;
        let cfg = config::load();
        let cfg_mtime = config_file_mtime();
        theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
        let studio_hwnd = window_hwnd(window).map(|h| h.0 as isize);

        // Enforce unified shutdown when Studio window closes unless Keep Background is enabled.
        let view_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let keep_bg = view_close
                .update(cx, |this, _| {
                    this.capture_window_bounds(window);
                    this.persist_studio_ui_prefs();
                    this.cfg.keep_background_on_close
                })
                .unwrap_or(false);
            if !keep_bg {
                shutdown_all_processes();
            }
            true
        });
        cx.observe_window_activation(window, |this, window, cx| {
            if this.palette_open && !window.is_window_active() && !this.service_busy {
                this.close_palette(cx);
            }
        })
        .detach();
        cx.observe_window_visibility(window, |this, visibility, window, cx| {
            let now_visible = matches!(visibility, WindowVisibility::Visible)
                && !hwnd_is_hidden_or_minimized(this.studio_hwnd);
            let became_visible = now_visible && !this.window_visible;
            this.window_visible = now_visible;
            if became_visible {
                this.studio_hwnd = window_hwnd(window).map(|h| h.0 as isize).or(this.studio_hwnd);
                this.refresh_on_wake(cx);
            }
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| {
            let is_narrow = f32::from(window.viewport_size().width) < 860.0;
            if is_narrow != this.prev_narrow {
                this.prev_narrow = is_narrow;
                this.sidebar_collapsed = if is_narrow { true } else { this.cfg.studio_sidebar_collapsed };
                this.kick_sidebar_anim(window, cx);
                cx.notify();
            }
            if !this.is_ui_visible() || window.is_maximized() {
                return;
            }
            if this.capture_window_bounds(window) {
                this.bounds_dirty_at = Some(Instant::now());
            }
        })
        .detach();

        let icon_cache = Rc::new(RefCell::new(AppIconCache::default()));
        let init_unit = cfg.unit;
        let init_decimals = cfg.decimals;
        let init_decimal_gb = cfg.limits.decimal_gb;
        let activity_table = cx.new(|cx| {
            let mut del = ActivityTable::new(icon_cache.clone());
            del.unit = init_unit;
            del.decimals = init_decimals;
            del.decimal_gb = init_decimal_gb;
            TableState::new(del, window, cx)
                .col_selectable(false)
                .col_movable(false)
        });
        let activity_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Type to filter")
                .clean_on_escape()
        });
        let socket_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter PID, endpoint, or state...")
                .clean_on_escape()
        });
        let ping_initial = cfg.ping_target.clone();
        let ping_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Custom host / IP (e.g. 1.1.1.1)");
            st.set_value(ping_initial.clone(), window, cx);
            st
        });
        let trace_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Host / domain (e.g. one.one.one.one)");
            st.set_value(ping_initial, window, cx);
            st
        });
        let palette_cmd = cx.new(|cx| CommandState::new(window, cx));

        let sub_act = cx.subscribe_in(&activity_search, window, |this, inp, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = inp.read(cx).value().to_string();
                this.activity_table.update(cx, |t, cx| {
                    if t.delegate_mut().set_filter(q) {
                        t.refresh(cx);
                    } else {
                        cx.notify();
                    }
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
                    this.status_is_err = false;
                    this.status_toast = Some(format!("Ping probe set to {}", this.cfg.ping_target));
                }
            }
        });
        let sub_trace = cx.subscribe_in(&trace_input, window, |this, inp, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let host = inp.read(cx).value().to_string();
                this.run_traceroute_async(host, cx);
            }
        });

        let sub_table = cx.subscribe_in(&activity_table, window, |this, tbl, ev: &TableEvent, window, cx| {
            match ev {
                TableEvent::SelectRow(ix) => {
                    let ix = *ix;
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    tbl.read_with(cx, |t, _| {
                        let d = t.delegate();
                        if let Some(p) = d.row_process(ix) {
                            this.selected_pid = Some(p.pid);
                            this.selected_proc_snapshot = Some(p.clone());
                            this.selected_proc_exited = false;
                            this.selected_service = None;
                            this.selected_app_group = None;
                        } else if let Some(g) = d.row_group(ix) {
                            this.selected_app_group = Some(g.name.clone());
                            let best = this
                                .proc_snapshot
                                .iter()
                                .filter(|p| p.name.eq_ignore_ascii_case(&g.name))
                                .max_by_key(|p| p.ram_bytes);
                            this.selected_pid = best.map(|p| p.pid);
                            this.selected_proc_snapshot = best.cloned();
                            this.selected_proc_exited = false;
                            this.selected_service = None;
                        } else if let Some(s) = d.row_service(ix) {
                            this.selected_service = Some(s.name.clone());
                            this.selected_pid = None;
                            this.selected_proc_snapshot = None;
                            this.selected_proc_exited = false;
                            this.selected_app_group = None;
                        }
                    });
                    cx.notify();
                }
                TableEvent::DoubleClickedRow(ix) => {
                    let ix = *ix;
                    let group_filter = tbl.read_with(cx, |t, _| {
                        t.delegate()
                            .row_group(ix)
                            .filter(|g| g.count > 1)
                            .map(|g| g.name.clone())
                    });
                    if let Some(app_name) = group_filter {
                        this.jump_to_activity_app(&app_name, window, cx);
                        return;
                    }
                    enum DoubleTarget {
                        Insp(PaletteInspect),
                        Svc(ServiceEntry),
                    }
                    let target = tbl.read_with(cx, |t, _| {
                        let d = t.delegate();
                        if let Some(p) = d.row_process(ix) {
                            Some(DoubleTarget::Insp(PaletteInspect::Process(p.clone())))
                        } else if let Some(g) = d.row_group(ix) {
                            this.proc_snapshot
                                .iter()
                                .find(|p| p.name.eq_ignore_ascii_case(&g.name))
                                .cloned()
                                .map(|p| DoubleTarget::Insp(PaletteInspect::Process(p)))
                        } else {
                            d.row_service(ix).cloned().map(DoubleTarget::Svc)
                        }
                    });
                    match target {
                        Some(DoubleTarget::Insp(insp)) => this.open_palette_with(Some(insp), cx),
                        Some(DoubleTarget::Svc(s)) => {
                            let sname = s.name.clone();
                            this.open_palette_with(Some(PaletteInspect::Service { entry: s, binary_path: None }), cx);
                            cx.spawn(async move |view, cx| {
                                let expect = sname.clone();
                                let bin = cx.background_spawn(async move { processes::query_service_binary(&sname) }).await;
                                let _ = view.update(cx, |this, cx| {
                                    if let Some(PaletteInspect::Service { entry, binary_path }) = &mut this.palette_inspect {
                                        if entry.name == expect {
                                            *binary_path = bin;
                                            cx.notify();
                                        }
                                    }
                                });
                            }).detach();
                        }
                        None => {}
                    }
                }
                TableEvent::ColumnWidthsChanged(widths) => {
                    let widths_f32: Vec<f32> = widths.iter().map(|w| w.as_f32()).collect();
                    tbl.update(cx, |t, _| {
                        t.delegate_mut().save_column_widths(&widths_f32);
                    });
                }
                TableEvent::ClearSelection => {
                    this.selected_pid = None;
                    this.selected_proc_snapshot = None;
                    this.selected_proc_exited = false;
                    this.selected_service = None;
                    this.selected_app_group = None;
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    cx.notify();
                }
                _ => {}
            }
        });

        let (svc_installed, svc_running) = (false, false);
        let last_system_dark = omnimeter_core::sys::apps_are_dark();
        let designer_preview_dark = cfg
            .theme
            .is_dark_with(last_system_dark, cfg.custom_theme.dark);
        let applied_pill_radius = cfg.pill_appearance.radius;
        let pill_radius_slider = cx.new(|_| SliderState::new().min(0.).max(25.).step(1.)
            .default_value(f32::from(applied_pill_radius)));
        let sub_radius = cx.subscribe_in(&pill_radius_slider, window, |this, _, event: &SliderEvent, window, cx| {
            if matches!(event, SliderEvent::Change(_)) {
                cx.notify();
            }
            if let SliderEvent::Release(SliderValue::Single(radius)) = *event {
                this.cfg.pill_appearance.radius = radius.round() as u8;
                this.save_and_apply(window, cx);
                let saved_radius = f32::from(this.cfg.pill_appearance.radius);
                this.pill_radius_slider.update(cx, |slider, cx| slider.set_value(saved_radius, window, cx));
            }
        });

        let applied_custom_theme = cfg.custom_theme.sanitized();
        let (acc_h, _, _) = config::CustomTheme::rgb_to_hsl(applied_custom_theme.accent_rgb);
        let (sec_h, _, _) = config::CustomTheme::rgb_to_hsl(applied_custom_theme.secondary_rgb);
        let custom_accent_hue_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(359.)
                .step(1.)
                .default_value(acc_h.round().clamp(0., 359.))
        });
        let custom_secondary_hue_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(359.)
                .step(1.)
                .default_value(sec_h.round().clamp(0., 359.))
        });
        let mut make_hex_input = |initial_rgb: u32| {
            cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder("#RRGGBB");
                st.set_value(config::CustomTheme::format_hex(initial_rgb), window, cx);
                st
            })
        };
        let custom_accent_hex = make_hex_input(applied_custom_theme.accent_rgb);
        let custom_secondary_hex = make_hex_input(applied_custom_theme.secondary_rgb);
        let custom_surface_hex = make_hex_input(applied_custom_theme.surface_rgb);

        let hue_to_vivid_rgb = |current_rgb: u32, hue: f32, dark: bool| -> u32 {
            let (_, cur_s, cur_l) = config::CustomTheme::rgb_to_hsl(current_rgb);
            let s = if cur_s < 0.22 { 0.82 } else { cur_s.clamp(0.60, 0.94) };
            let l = if dark {
                if cur_s < 0.22 { 0.62 } else { cur_l.clamp(0.45, 0.72) }
            } else {
                if cur_s < 0.22 { 0.44 } else { cur_l.clamp(0.32, 0.56) }
            };
            config::CustomTheme::hsl_to_rgb(hue, s, l)
        };
        let sub_custom_acc_hue = cx.subscribe_in(
            &custom_accent_hue_slider,
            window,
            move |this, _, event: &SliderEvent, window, cx| match *event {
                SliderEvent::Change(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.accent_rgb = hue_to_vivid_rgb(next.accent_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, false, window, cx);
                }
                SliderEvent::Release(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.accent_rgb = hue_to_vivid_rgb(next.accent_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, true, window, cx);
                }
                _ => {}
            },
        );
        let sub_custom_sec_hue = cx.subscribe_in(
            &custom_secondary_hue_slider,
            window,
            move |this, _, event: &SliderEvent, window, cx| match *event {
                SliderEvent::Change(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.secondary_rgb = hue_to_vivid_rgb(next.secondary_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, false, window, cx);
                }
                SliderEvent::Release(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.secondary_rgb = hue_to_vivid_rgb(next.secondary_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, true, window, cx);
                }
                _ => {}
            },
        );
        #[derive(Clone, Copy)]
        enum HexField { Accent, Secondary, Surface }
        let subscribe_hex = |entity: &Entity<InputState>, field: HexField, window: &mut Window, cx: &mut Context<Self>| {
            cx.subscribe_in(entity, window, move |this, inp, ev: &InputEvent, window, cx| {
                let raw = inp.read(cx).value().to_string();
                let current_field_rgb = |c: config::CustomTheme| match field {
                    HexField::Accent => c.accent_rgb,
                    HexField::Secondary => c.secondary_rgb,
                    HexField::Surface => c.surface_rgb,
                };
                let set_field_rgb = |c: &mut config::CustomTheme, rgb: u32| match field {
                    HexField::Accent => c.accent_rgb = rgb,
                    HexField::Secondary => c.secondary_rgb = rgb,
                    HexField::Surface => c.surface_rgb = rgb,
                };
                match ev {
                    InputEvent::Change => {
                        let clean = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
                        if clean.len() == 6 {
                            if let Some(rgb) = config::CustomTheme::parse_hex(clean) {
                                let mut next = this.cfg.custom_theme.sanitized();
                                if current_field_rgb(next) != rgb {
                                    set_field_rgb(&mut next, rgb);
                                    this.preview_custom_theme_live(next, false, window, cx);
                                }
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        if let Some(rgb) = config::CustomTheme::parse_hex(&raw) {
                            let mut next = this.cfg.custom_theme.sanitized();
                            set_field_rgb(&mut next, rgb);
                            this.preview_custom_theme_live(next, true, window, cx);
                        } else {
                            let fallback = config::CustomTheme::format_hex(current_field_rgb(this.cfg.custom_theme));
                            inp.update(cx, |st, cx| st.set_value(fallback, window, cx));
                        }
                    }
                    _ => {}
                }
            })
        };
        let sub_custom_acc_hex = subscribe_hex(&custom_accent_hex, HexField::Accent, window, cx);
        let sub_custom_sec_hex = subscribe_hex(&custom_secondary_hex, HexField::Secondary, window, cx);
        let sub_custom_surf_hex = subscribe_hex(&custom_surface_hex, HexField::Surface, window, cx);
        let root_focus = cx.focus_handle();
        window.focus(&root_focus, cx);
        let is_narrow_init = f32::from(window.viewport_size().width) < 860.0;
        let initial_collapsed = cfg.studio_sidebar_collapsed || is_narrow_init;

        let scroll = smooth_scroll::SmoothScroll::new();
        let mut studio = Self {
            page: initial_page,
            saved_cfg: cfg.clone(),
            cfg,
            cfg_mtime,
            pending_ping_sync: false,
            sidebar_collapsed: initial_collapsed,
            sidebar_t: if initial_collapsed { 0.0 } else { 1.0 },
            sidebar_animating: false,
            sidebar_anim_last: Instant::now(),
            palette_open: false,
            palette_t: 0.0,
            palette_animating: false,
            palette_anim_last: Instant::now(),
            palette_last_refresh: Instant::now() - Duration::from_secs(10),
            root_focus,
            pending_navigation: None,
            pending_filter_pid: None,
            pending_pin_peak: false,
            studio_hwnd,
            window_visible: !hwnd_is_hidden_or_minimized(studio_hwnd),
            live_points_dirty: false,
            pending_svc_check: true,
            bounds_dirty_at: None,
            pending_root_focus: false,
            capture_palette_origin: false,
            palette_origin: None,
            pending_palette_focus: false,
            pending_palette_reset: false,
            pending_search_focus: None,
            palette_cmd,
            reader: BusReader::open(),
            cursor: None,
            snap: BusSnapshot::default(),
            live_window_secs: 60,
            live_paused: false,
            points: VecDeque::with_capacity(300),
            db_minute_cache: Vec::new(),
            db_minute_last: Instant::now() - Duration::from_secs(60),
            was_fresh: false,
            maintenance_busy: false,
            activity_table,
            activity_search,
            socket_search,
            trace_input,
            ping_error: None,
            trace_target_ran: String::new(),
            trace_hops: Vec::new(),
            trace_busy: false,
            trace_error: None,
            dns_result: None,
            dns_busy: false,
            dns_error: None,
            socket_limit: 64,
            socket_filter: SocketFilter::All,
            selected_socket: None,
            rdns_cache: HashMap::new(),
            rdns_pending: HashSet::new(),
            rdns_busy: false,
            ping_input,
            hist_scale: HistScale::Month,
            hist_metric: HistoryMetric::Network,
            hist_anchor: Local::now().date_naive(),
            hist_pinned_hour: None,
            hist_hour_apps: Vec::new(),
            hist_selected_app: None,
            hist_app_series: Vec::new(),
            hist_bar_hit: Rc::new(RefCell::new(None)),
            hist_focus_bar: None,
            hist_last_minute_key: Local::now().timestamp() / 60,
            hist_last_date: Local::now().date_naive(),
            hist_pending_refresh_at: None,
            hist_rows: Vec::new(),
            history_icons_checked: None,
            history_day_total: None,
            hist_db_today: (String::new(), 0, 0),
            hist_refreshed_at: Instant::now() - Duration::from_secs(60),
            hist_apps: Vec::new(),
            hist_apps_tab: 0,
            hist_app_sort: 0,
            history_trend_loading: false,
            history_trend_anchor: gpui_kit::ScrollAnchor::for_handle(scroll.handle.clone()),
            screen_trend_anchor: gpui_kit::ScrollAnchor::for_handle(scroll.handle.clone()),
            history_loaded_period: None,
            screen_trend_loading: false,
            screen_loaded_period: None,
            hist_category_filter: None,
            captured_period_bytes: 0,
            st_scale: HistScale::Day,
            st_anchor: Local::now().date_naive(),
            st_pinned_hour: None,
            st_hour_apps: Vec::new(),
            st_hour_contexts: Vec::new(),
            st_selected_app: None,
            st_selected_context: None,
            st_app_series: Vec::new(),
            st_bar_hit: Rc::new(RefCell::new(None)),
            st_focus_bar: None,
            st_rows: Vec::new(),
            st_apps: Vec::new(),
            st_contexts: Vec::new(),
            st_day_total: tsdb::FocusDayTotals::default(),
            st_db_today: (String::new(), 0, 0, 0, 0),
            st_refreshed_at: Instant::now() - Duration::from_secs(60),
            st_busy: false,
            st_chart_mode: 0,
            st_state_filter: 0,
            st_apps_tab: 0,
            st_category_filter: None,
            st_ctx_group_mode: 0,
            st_ctx_app_filter: None,
            st_ctx_collapsed: std::collections::HashSet::new(),
            st_apps_scroll: smooth_scroll::SmoothScroll::new(),
            adapters: omnimeter_sensors::network::list_adapters(),
            show_all_adapters: false,
            sockets: Vec::new(),
            pid_names: HashMap::new(),
            svc_installed,
            svc_running,
            service_busy: false,
            svc_check_busy: false,
            history_busy: false,
            db_minute_busy: false,
            display_cpu: 0.0,
            display_ram: 0.0,
            display_gpu: 0.0,
            display_cpu_temp: 0.0,
            display_gpu_temp: 0.0,
            display_soc_temp: 0.0,
            display_board_temp: 0.0,
            display_bat_temp: 0.0,
            display_bat_health: 0.0,
            metric_animating: false,
            metric_anim_last: Instant::now(),
            bat_rate_samples: VecDeque::with_capacity(16),
            pinned_spike: None,
            live_scrub_range: None,
            live_drag_anchor: None,
            live_crosshair_ix: None,
            live_focus_ix: None,
            net_chart_hit: Rc::new((Cell::new(Bounds::default()), Cell::new(36.0))),
            compute_chart_hit: Rc::new((Cell::new(Bounds::default()), Cell::new(36.0))),
            self_cost: OmniSelfCost::default(),
            self_cost_checked: None,
            last_render_ms: 0.0,
            proc_mon: Some(ProcessMonitor::default()),
            diagnostics_busy: false,
            proc_snapshot: Vec::new(),
            proc_sparklines: HashMap::new(),
            app_groups: Vec::new(),
            today_app_bytes: HashMap::new(),
            today_app_focus: HashMap::new(),
            today_apps_checked: None,
            svc_snapshot: Vec::new(),
            startup_items: Vec::new(),
            startup_busy: false,
            activity_mode: ActivityTabMode::AllProcesses,
            activity_paused: false,
            selected_pid: None,
            selected_proc_snapshot: None,
            selected_proc_exited: false,
            selected_service: None,
            selected_app_group: None,
            pending_kill: None,
            pending_service_action: None,
            palette_inspect: None,
            alert_events: Vec::new(),
            alert_events_loaded: false,
            update_check_busy: false,
            update_check_status: None,
            designer_preview_hover: false,
            designer_preview_dark,
            last_system_dark,
            pending_theme_window_sync: false,
            pill_backdrop_dark: true,
            pill_preview_zoom: 1.0,
            pill_studio_tab: 0,
            chip_move_handles: [
                omnimeter_core::config::MetricChip::Net,
                omnimeter_core::config::MetricChip::Ping,
                omnimeter_core::config::MetricChip::Cpu,
                omnimeter_core::config::MetricChip::Ram,
                omnimeter_core::config::MetricChip::Gpu,
                omnimeter_core::config::MetricChip::Disk,
                omnimeter_core::config::MetricChip::Battery,
                omnimeter_core::config::MetricChip::Focus,
            ]
            .into_iter()
            .map(|c| (c, (cx.focus_handle(), cx.focus_handle())))
            .collect(),
            pill_radius_slider,
            applied_pill_radius,
            custom_accent_hue_slider,
            custom_secondary_hue_slider,
            custom_accent_hex,
            custom_secondary_hex,
            custom_surface_hex,
            applied_custom_theme,
            settings_section: pages::SettingsSection::General,
            quota_usage: Vec::new(),
            quota_checked: None,
            confirm_clear_history: false,
            confirm_clear_context_history: false,
            confirm_reset_defaults: false,
            battery_env: Default::default(),
            icon_cache,
            scroll,
            page_scroll: HashMap::new(),
            nav_return: None,
            hist_apps_scroll: smooth_scroll::SmoothScroll::new(),
            dither_tex: shader_fx::build_bayer_dither_texture(5),
            prev_narrow: is_narrow_init,
            status_toast: None,
            toast_open_folder: None,
            visible_toast: None,
            toast_reveal: 0.0,
            motion_at: Instant::now(),
            motion_panel: None,
            panel_entered: Instant::now(),
            status_is_err: false,
            toast_seen_msg: None,
            toast_expires_at: None,
            _subs: vec![
                sub_act,
                sub_sock,
                sub_ping,
                sub_trace,
                sub_table,
                sub_radius,
                sub_custom_acc_hue,
                sub_custom_sec_hue,
                sub_custom_acc_hex,
                sub_custom_sec_hex,
                sub_custom_surf_hex,
            ],
        };
        studio.apply_nav_section(&initial_req);
        studio.pending_filter_pid = initial_req.filter_pid;
        studio.pending_navigation = None;
        studio.poll_bus(cx);
        studio.scan_battery_env_async(cx);
        studio.reload_history_async(cx);
        studio.reload_screentime_async(cx);
        studio.refresh_service_status_async(cx);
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
                            this.persist_studio_ui_prefs();
                            cx.quit();
                            return;
                        }
                    }
                    if let Ok(mut request) = STUDIO_NAVIGATION.lock() {
                        if let Some(req) = request.take() {
                            if req.section.as_deref() == Some("close_palette") {
                                if this.palette_open {
                                    this.close_palette(cx);
                                }
                            } else {
                                this.apply_nav_request(req, cx);
                                restore_studio_hwnd(this.studio_hwnd);
                                this.window_visible = true;
                                cx.notify();
                            }
                        }
                    }
                    if let Some(dirty_at) = this.bounds_dirty_at {
                        if dirty_at.elapsed() >= Duration::from_millis(700) {
                            this.bounds_dirty_at = None;
                            this.persist_studio_ui_prefs();
                        }
                    }
                    this.tick_toast_auto_dismiss(cx);
                    this.sync_config_from_disk(cx);
                    this.sync_system_theme(cx);
                    if !this.is_ui_visible() {
                        this.live_points_dirty = true;
                        this.pending_svc_check = true;
                        return;
                    }
                    this.poll_bus(cx);
                    if matches!(this.page, StudioPage::History | StudioPage::ScreenTime)
                        && (!this.hist_apps.is_empty() || !this.st_apps.is_empty())
                        && this.history_icons_checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(20))
                    {
                        this.history_icons_checked = Some(Instant::now());
                        this.refresh_history_icons(cx);
                    }
                    if ticks.is_multiple_of(4)
                        && this.page == StudioPage::Activity
                        && !this.palette_open
                        && !this.activity_paused
                    {
                        this.refresh_activity_snapshot(cx);
                    }
                    if matches!(
                        this.page,
                        StudioPage::Activity | StudioPage::History | StudioPage::Settings
                    ) && (ticks.is_multiple_of(6) || this.pending_svc_check)
                    {
                        this.pending_svc_check = false;
                        this.refresh_service_status_async(cx);
                    }
                    if ticks.is_multiple_of(6)
                        && this.cfg.limits.any()
                        && this.quota_checked.is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
                    {
                        this.refresh_quota_usage();
                    }
                    if ticks.is_multiple_of(6) && this.page == StudioPage::Diagnostics {
                        this.refresh_diagnostics(cx);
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

    fn refresh_history_icons(&self, cx: &mut Context<Self>) {
        cx.spawn(async |view, cx| {
            let paths = cx.background_spawn(async {
                ProcessMonitor::default().sample(&[]).into_iter().map(|process| process.path).collect::<Vec<_>>()
            }).await;
            let _ = view.update(cx, |this, cx| {
                this.icon_cache.borrow_mut().set_running_paths(paths);
                cx.notify();
            });
        }).detach();
    }

    fn refresh_activity_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(mut monitor) = self.proc_mon.take() else { return; };
        let capture_live = self.snap.is_fresh()
            && self.snap.apps_state == omnimeter_ipc::shm::AppsServiceState::Counting
            && self.snap.apps_exclude_lan == self.cfg.exclude_lan_from_live_speeds;
        let apps = if capture_live {
            self.snap.apps.clone()
        } else {
            Vec::new()
        };
        let measured_pids = apps.iter().map(|a| a.pid).collect();
        let include_services = self.activity_mode == ActivityTabMode::Services || self.palette_open || self.svc_snapshot.is_empty();
        let refresh_today = self.today_app_bytes.is_empty()
            || self.today_apps_checked.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        let exclude_lan_hist = self.cfg.exclude_lan_from_app_history;
        cx.spawn(async move |this, cx| {
            let (monitor, procs, services, groups, today_maps) = cx.background_spawn(async move {
                let mut procs = monitor.sample(&apps);
                procs.sort_by(|a,b| {
                    let active = |p: &ProcessEntry| p.down_bps + p.up_bps > 128.0;
                    active(b).cmp(&active(a)).then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
                });
                let groups = build_app_groups(&procs);
                let services = include_services.then(processes::list_services);
                let today_maps = refresh_today.then(|| (load_today_app_map(exclude_lan_hist), load_today_app_focus_map()));
                (monitor, procs, services, groups, today_maps)
            }).await;
            let _ = this.update(cx, |this,cx| {
                this.proc_mon = Some(monitor);
                if let Some(rows) = services { this.svc_snapshot = rows; }
                if let Some((map, focus_map)) = today_maps {
                    this.today_app_bytes = map;
                    this.today_app_focus = focus_map;
                    this.today_apps_checked = Some(Instant::now());
                }
                this.app_groups = groups.clone();
                let mut live_pids = HashSet::with_capacity(procs.len());
                for p in &procs {
                    live_pids.insert(p.pid);
                    let entry = this
                        .proc_sparklines
                        .entry(p.pid)
                        .or_insert_with(|| (VecDeque::with_capacity(24), VecDeque::with_capacity(24)));
                    if entry.0.len() >= 24 {
                        entry.0.pop_front();
                    }
                    entry.0.push_back(p.cpu_pct.max(0.0));
                    if entry.1.len() >= 24 {
                        entry.1.pop_front();
                    }
                    entry.1.push_back(f64::from((p.down_bps + p.up_bps).max(0.0)));
                }
                this.proc_sparklines.retain(|pid, _| live_pids.contains(pid));
                this.proc_snapshot = procs.clone();
                if let Some(svc) = &this.selected_service {
                    if !this.svc_snapshot.iter().any(|s| s.name == *svc) {
                        this.selected_service = None;
                    }
                }
                if let Some(grp) = &this.selected_app_group {
                    if !this.app_groups.iter().any(|g| g.name.eq_ignore_ascii_case(grp)) {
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
            });
        }).detach();
    }

    pub(crate) fn reload_startup_items(&mut self, cx: &mut Context<Self>) {
        if self.startup_busy {
            return;
        }
        self.startup_busy = true;
        cx.spawn(async move |this, cx| {
            let items = cx.background_spawn(async { processes::list_startup_items() }).await;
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
        // Close any standalone floating Command HUD so only one palette appears at a time.
        unsafe {
            let hud_title = windows::core::HSTRING::from(HUD_WINDOW_TITLE);
            if let Ok(existing) = FindWindowW(None, &hud_title) {
                if !existing.is_invalid() && IsWindowVisible(existing).as_bool() {
                    let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        if self.palette_open && inspect.is_none() {
            self.pending_palette_focus = true;
            cx.notify();
            return;
        }
        let fresh_open = !self.palette_open;
        if fresh_open {
            self.capture_palette_origin = true;
        }
        self.palette_open = true;
        if fresh_open && inspect.is_none() {
            self.status_toast = None;
            self.status_is_err = false;
            self.pending_palette_reset = true;
        } else if inspect.is_none() {
            self.pending_palette_focus = true;
        }
        self.palette_inspect = inspect;
        self.pending_root_focus = false;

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
        self.pending_kill = None;
        self.pending_palette_focus = false;
        self.pending_palette_reset = false;
        self.pending_root_focus = true;
        cx.notify();
    }

    pub(crate) fn should_animate(&self) -> bool {
        self.cfg.animations && omnimeter_core::sys::windows_animations_enabled()
    }

    fn kick_palette_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.palette_open { 1.0 } else { 0.0 };
        if !self.should_animate() {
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
                let duration = if this.palette_open { 0.16 } else { 0.12 };
                let delta = dt / duration;
                this.palette_t = if this.palette_open { (this.palette_t + delta).min(1.0) }
                    else { (this.palette_t - delta).max(0.0) };
                this.palette_animating = this.palette_t != target;
                keep_going = this.palette_animating;
                if !this.palette_open && !keep_going {
                    this.finalize_palette_close();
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
        if !self.should_animate() {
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
                    let k = 1.0 - (-dt / 0.064).exp();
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
            PaletteAction::Error(m) => {
                self.status_toast=Some(m);
                self.status_is_err=true;
                self.toast_open_folder = None;
            }
            PaletteAction::Message(cmd_id)
                if matches!(
                    cmd_id.as_str(),
                    "trim_ram" | "toggle_osd" | "refresh_net" | "open_data" | "start_focus" | "stop_focus" | "toggle_tracking" | "toggle_site_ctx"
                ) =>
            {
                let quick = PaletteAction::Message(cmd_id);
                self.close_palette(cx);
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { crate::hud::execute_quick_action(&quick) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.sync_config_from_disk(cx);
                        this.toast_open_folder = None;
                        match res {
                            Some(PaletteAction::Message(m)) => {
                                this.status_toast = Some(m);
                                this.status_is_err = false;
                            }
                            Some(PaletteAction::Error(e)) => {
                                this.status_toast = Some(e);
                                this.status_is_err = true;
                            }
                            _ => {}
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            PaletteAction::Message(m) => {
                self.sync_config_from_disk(cx);
                self.status_toast = Some(m);
                self.status_is_err = false;
                self.toast_open_folder = None;
                self.close_palette(cx);
            }
            PaletteAction::Navigate(pg) => {
                self.navigate_to_page(pg, cx);
                self.close_palette(cx);
            }
            PaletteAction::NavigateSection(pg, section) => {
                self.apply_nav_section(&StudioNavRequest {
                    page: pg,
                    filter_pid: None,
                    section: Some(section.to_string()),
                });
                self.navigate_to_page(pg, cx);
                self.close_palette(cx);
            }
            PaletteAction::PinPeak => {
                self.navigate_to_page(StudioPage::Overview, cx);
                if self.pin_peak_traffic() {
                    self.status_toast = Some("Pinned peak traffic interval on Live Monitor".into());
                    self.status_is_err = false;
                } else {
                    self.status_toast = Some("No traffic samples to pin yet".into());
                    self.status_is_err = true;
                }
                self.close_palette(cx);
            }
            PaletteAction::ExportHistoryCsv => {
                self.export_history_csv(cx);
                self.close_palette(cx);
            }
            PaletteAction::ExportDiagnosticsJson => {
                self.export_diagnostics_json(cx);
                self.close_palette(cx);
            }
            PaletteAction::ToggleLanExclusion => {
                self.cfg.exclude_lan_from_live_speeds = !self.cfg.exclude_lan_from_live_speeds;
                self.close_palette(cx);
                self.status_toast = Some(if self.cfg.exclude_lan_from_live_speeds {
                    "Live speed scope set to Internet (WAN only)".into()
                } else {
                    "Live speed scope set to All interface traffic".into()
                });
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleQuotaUnit => {
                self.cfg.limits.decimal_gb = !self.cfg.limits.decimal_gb;
                self.close_palette(cx);
                self.status_toast = Some(if self.cfg.limits.decimal_gb {
                    "Data units set to decimal GB (1000³)".into()
                } else {
                    "Data units set to binary GiB (1024³)".into()
                });
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleEtwService => {
                self.close_palette(cx);
                if !self.svc_installed {
                    self.trigger_service_action("install", cx);
                } else if self.svc_running {
                    if self.service_busy {
                        return;
                    }
                    self.service_busy = true;
                    self.status_is_err = false;
                    self.status_toast = Some("Stopping telemetry service...".into());
                    cx.spawn(async move |this, cx| {
                        let res = cx.background_spawn(async {
                            let res = processes::control_service(SERVICE_NAME_STR, processes::ServiceAction::Stop);
                            let (inst, run) = is_telemetry_service_running();
                            (res, inst, run)
                        }).await;
                        let _ = this.update(cx, |this, cx| {
                            this.service_busy = false;
                            this.svc_installed = res.1;
                            this.svc_running = res.2;
                            match res.0 {
                                Ok(msg) => {
                                    this.status_toast = Some(msg);
                                    this.status_is_err = false;
                                }
                                Err(e) => {
                                    this.status_toast = Some(e);
                                    this.status_is_err = true;
                                }
                            }
                            cx.notify();
                        });
                    }).detach();
                } else {
                    self.trigger_service_action("start", cx);
                }
            }
            PaletteAction::CycleTheme => {
                self.cfg.theme = next_theme_preset(self.cfg.theme);
                self.designer_preview_dark = self
                    .cfg
                    .theme
                    .is_dark_with(omnimeter_core::sys::apps_are_dark(), self.cfg.custom_theme.dark);
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                self.close_palette(cx);
                let name = theme_engine::theme_swatch_for(self.cfg.theme, self.cfg.custom_theme).name;
                self.status_toast = Some(format!("Theme switched to {name}"));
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
            PaletteAction::CyclePaletteSize => {
                self.cfg.palette_size = self.cfg.palette_size.next();
                let (pw, ph) = self.cfg.palette_dimensions(true);
                self.status_toast = Some(format!(
                    "Command Palette size: {} ({:.0}×{:.0})",
                    self.cfg.palette_size.label(),
                    pw,
                    ph
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::QuitAll => {
                shutdown_all_processes();
                cx.quit();
            }
            PaletteAction::FindTaskToEnd => {
                self.status_is_err = false;
                self.status_toast = Some("Type an app name after end, then choose the matching task.".into());
                self.palette_cmd.update(cx, |state, cx| {
                    state.set_query("end ", window, cx);
                    state.focus(window, cx);
                });
            }
            PaletteAction::KillAllByName(name) => {
                let target = PendingKill::AllByName(name);
                if self.pending_kill.as_ref() == Some(&target) {
                    self.pending_kill = None;
                    self.confirm_pending_kill(target, cx);
                } else {
                    self.pending_kill = Some(target);
                    self.status_is_err = false;
                }
            }
            PaletteAction::InspectProcess(p) => {
                self.palette_inspect = Some(PaletteInspect::Process(p));
                self.pending_kill = None;
                self.pending_root_focus = true;
                self.status_is_err = false;
            }
            PaletteAction::InspectService(s) => {
                let sname = s.name.clone();
                let expect = sname.clone();
                self.palette_inspect = Some(PaletteInspect::Service {
                    entry: s,
                    binary_path: None,
                });
                self.pending_kill = None;
                self.pending_root_focus = true;
                self.status_is_err = false;
                cx.spawn(async move |this, cx| {
                    let bin = cx.background_spawn(async move { processes::query_service_binary(&sname) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(PaletteInspect::Service { entry, binary_path }) = &mut this.palette_inspect {
                            if entry.name == expect {
                                *binary_path = bin;
                                cx.notify();
                            }
                        }
                    });
                }).detach();
            }
        }
        cx.notify();
    }

    fn confirm_pending_kill(&mut self, target: PendingKill, cx: &mut Context<Self>) {
        self.pending_kill = None;
        let pid_hint = match &target {
            PendingKill::Process { pid, .. } => Some(*pid),
            PendingKill::AllByName(_) => None,
        };
        self.status_is_err = false;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    match target {
                        PendingKill::AllByName(name) => processes::terminate_all_by_name(&name),
                        PendingKill::Process { pid, tree } => {
                            processes::terminate_process(pid, tree)
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(msg) => {
                        this.status_toast = Some(msg);
                        this.status_is_err = false;
                        this.palette_inspect = None;
                        if pid_hint.is_none() || this.selected_pid == pid_hint {
                            this.selected_pid = None;
                        }
                        this.refresh_activity_snapshot(cx);
                        this.pending_palette_focus = true;
                    }
                    Err(e) => {
                        this.status_toast = Some(e);
                        this.status_is_err = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_palette_inspect_cmd(&mut self, cmd: PaletteInspectCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.palette_inspect = None;
                self.pending_kill = None;
                self.pending_palette_focus = true;
            }
            PaletteInspectCmd::KillProcess { pid, tree } => {
                self.pending_kill = Some(PendingKill::Process { pid, tree });
                self.status_is_err = false;
            }
            PaletteInspectCmd::KillAllByName(name) => {
                self.pending_kill = Some(PendingKill::AllByName(name));
                self.status_is_err = false;
            }
            PaletteInspectCmd::CancelKill => {
                self.pending_kill = None;
            }
            PaletteInspectCmd::ConfirmKill(target) => {
                self.confirm_pending_kill(target, cx);
            }
            PaletteInspectCmd::OpenPath(path) => {
                processes::open_file_location(&path);
            }
            PaletteInspectCmd::CopyText(txt) => {
                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                self.status_toast = Some("Copied details to clipboard".into());
                self.status_is_err = false;
            }
            PaletteInspectCmd::FilterInActivity(pid) => {
                self.close_palette(cx);
                self.palette_inspect = None;
                self.activity_mode = ActivityTabMode::AllProcesses;
                self.selected_app_group = None;
                self.selected_service = None;
                self.activity_search.update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
                self.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
                    t.delegate_mut().set_filter(pid.to_string());
                    t.refresh(cx);
                });
                self.navigate_to_page(StudioPage::Activity, cx);
                self.selected_pid = Some(pid);
            }
            PaletteInspectCmd::ControlService { name, action } => {
                self.status_is_err = false;
                self.status_toast = Some(format!("Updating service {name}..."));
                let expect = name.clone();
                cx.spawn(async move |this, cx| {
                    let (res, svcs, bin) = cx.background_spawn(async move {
                        let res = processes::control_service(&name, action);
                        let svcs = processes::list_services();
                        let bin = processes::query_service_binary(&name);
                        (res, svcs, bin)
                    }).await;
                    let _ = this.update(cx, |this, cx| {
                        this.svc_snapshot = svcs;
                        match res {
                            Ok(msg) => {
                                this.status_toast = Some(msg);
                                this.status_is_err = false;
                                this.refresh_activity_snapshot(cx);
                                if let Some(updated) = this.svc_snapshot.iter().find(|s| s.name == expect).cloned() {
                                    this.palette_inspect = Some(PaletteInspect::Service {
                                        entry: updated,
                                        binary_path: bin,
                                    });
                                }
                            }
                            Err(e) => {
                                this.status_toast = Some(e);
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                }).detach();
            }
        }
        cx.notify();
    }

    pub(crate) fn launch_agent(&mut self) {
        let launch = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe.with_file_name("omnimeter.exe"))
                .arg("--background")
                .spawn()
        });
        self.status_is_err = launch.is_err();
        self.status_toast = Some(match launch {
            Ok(_) => "Background agent started".into(),
            Err(e) => format!("Could not start the agent: {e}"),
        });
    }

    pub(crate) fn trigger_service_action(&mut self, action: &'static str, cx: &mut Context<Self>) {
        if self.service_busy {
            return;
        }
        self.service_busy = true;
        self.status_is_err = false;
        self.status_toast = Some(match action {
            "start" => "Starting telemetry service...".into(),
            "uninstall" => "Removing telemetry service...".into(),
            _ => "Installing telemetry service...".into(),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (res, inst, run) = cx
                .background_spawn(async move {
                    let res = match action {
                        "start" => start_service_elevated(),
                        "uninstall" => manage_service_elevated(false),
                        _ => manage_service_elevated(true),
                    };
                    let (inst, run) = is_telemetry_service_running();
                    (res, inst, run)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.service_busy = false;
                this.svc_installed = inst;
                this.svc_running = run;
                this.status_is_err = res.is_err();
                this.status_toast = Some(match res {
                    Ok(()) => match action {
                        "start" => "Telemetry Service started".into(),
                        "uninstall" => "Telemetry Service removed".into(),
                        _ => "Telemetry Service installed".into(),
                    },
                    Err(e) => e,
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn sync_system_theme(&mut self, cx: &mut Context<Self>) {
        let sys_dark = omnimeter_core::sys::apps_are_dark();
        if sys_dark == self.last_system_dark {
            return;
        }
        self.last_system_dark = sys_dark;
        if self.cfg.theme == config::ThemePreset::System {
            self.designer_preview_dark = sys_dark;
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, None, cx);
            self.pending_theme_window_sync = true;
            cx.notify();
        }
    }

    fn sync_config_from_disk(&mut self, cx: &mut Context<Self>) {
        let Some(disk_mtime) = config_file_mtime() else { return };
        if self.cfg_mtime == Some(disk_mtime) {
            return;
        }
        self.cfg_mtime = Some(disk_mtime);
        let next = config::load();
        let theme_changed =
            next.theme != self.cfg.theme || next.custom_theme != self.cfg.custom_theme;
        let ping_changed = next.ping_target != self.cfg.ping_target;
        let previous=self.cfg.clone();
        self.saved_cfg = next.clone();
        self.cfg = next;
        self.refresh_config_dependents(&previous,cx);
        if theme_changed {
            self.last_system_dark = omnimeter_core::sys::apps_are_dark();
            self.designer_preview_dark = self
                .cfg
                .theme
                .is_dark_with(self.last_system_dark, self.cfg.custom_theme.dark);
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, None, cx);
            self.pending_theme_window_sync = true;
        }
        if ping_changed {
            self.pending_ping_sync = true;
        }
        cx.notify();
    }

    pub(crate) fn scan_battery_env(&mut self) {
        self.battery_env = omnimeter_sensors::battery_advisor::probe_battery_environment(&self.snap.specs);
    }

    pub(crate) fn scan_battery_env_async(&self, cx: &mut Context<Self>) {
        let specs = self.snap.specs.clone();
        cx.spawn(async move |this, cx| {
            let env = cx
                .background_spawn(async move {
                    omnimeter_sensors::battery_advisor::probe_battery_environment(&specs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.battery_env = env;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_service_status_async(&mut self, cx: &mut Context<Self>) {
        if self.svc_check_busy {
            return;
        }
        self.svc_check_busy = true;
        cx.spawn(async move |this, cx| {
            let (inst, run) = cx.background_spawn(async { is_telemetry_service_running() }).await;
            let _ = this.update(cx, |this, cx| {
                this.svc_check_busy = false;
                this.svc_installed = inst;
                this.svc_running = run;
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_config_dependents(&mut self, previous: &Config, cx: &mut Context<Self>) {
        if previous.limits != self.cfg.limits {
            self.quota_checked = None;
            if self.settings_section == pages::SettingsSection::Quotas { self.refresh_quota_usage(); }
        }
        let scope_changed = previous.exclude_lan_from_live_speeds != self.cfg.exclude_lan_from_live_speeds;
        if scope_changed || previous.clock_format != self.cfg.clock_format {
            self.rebuild_live_points();
        }
        if previous.exclude_lan_from_app_history != self.cfg.exclude_lan_from_app_history { self.reload_history(); }
        if previous.theme != self.cfg.theme || previous.custom_theme != self.cfg.custom_theme {
            self.designer_preview_dark = self
                .cfg
                .theme
                .is_dark_with(omnimeter_core::sys::apps_are_dark(), self.cfg.custom_theme.dark);
        }
        self.activity_table.update(cx, |table,cx| {
            let data=table.delegate_mut();
            data.unit=self.cfg.unit;
            data.decimals=self.cfg.decimals;
            data.decimal_gb=self.cfg.limits.decimal_gb;
            if scope_changed { data.measured_pids.clear(); }
            cx.notify();
        });
    }

    pub(crate) fn sync_custom_theme_widgets(
        &mut self,
        custom: config::CustomTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let custom = custom.sanitized();
        self.applied_custom_theme = custom;
        let (acc_h, _, _) = config::CustomTheme::rgb_to_hsl(custom.accent_rgb);
        let (sec_h, _, _) = config::CustomTheme::rgb_to_hsl(custom.secondary_rgb);
        self.custom_accent_hue_slider
            .update(cx, |s, cx| s.set_value(acc_h.round().clamp(0., 359.), window, cx));
        self.custom_secondary_hue_slider
            .update(cx, |s, cx| s.set_value(sec_h.round().clamp(0., 359.), window, cx));
        if !self.custom_accent_hex.focus_handle(cx).is_focused(window) {
            let hex = config::CustomTheme::format_hex(custom.accent_rgb);
            self.custom_accent_hex.update(cx, |s, cx| s.set_value(hex, window, cx));
        }
        if !self.custom_secondary_hex.focus_handle(cx).is_focused(window) {
            let hex = config::CustomTheme::format_hex(custom.secondary_rgb);
            self.custom_secondary_hex.update(cx, |s, cx| s.set_value(hex, window, cx));
        }
        if !self.custom_surface_hex.focus_handle(cx).is_focused(window) {
            let hex = config::CustomTheme::format_hex(custom.surface_rgb);
            self.custom_surface_hex.update(cx, |s, cx| s.set_value(hex, window, cx));
        }
    }

    pub(crate) fn preview_custom_theme_live(
        &mut self,
        next: config::CustomTheme,
        persist: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = next.sanitized();
        self.cfg.theme = config::ThemePreset::Custom;
        self.cfg.custom_theme = next;
        self.designer_preview_dark = next.dark;
        self.sync_custom_theme_widgets(next, window, cx);
        if persist {
            self.save_and_apply(window, cx);
        } else {
            theme_engine::apply_theme(config::ThemePreset::Custom, next, Some(window), cx);
            cx.notify();
        }
    }

    pub(crate) fn save_and_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match config::save_changes(&self.saved_cfg,&self.cfg) {
            Ok(merged) => {
                let previous=self.saved_cfg.clone();
                self.cfg=merged;
                self.saved_cfg=self.cfg.clone();
                self.cfg_mtime=config_file_mtime();
                self.refresh_config_dependents(&previous,cx);
                if self.cfg.start_with_windows != previous.start_with_windows {
                    omnimeter_core::sys::set_autostart(self.cfg.start_with_windows);
                }
                self.status_is_err = false;
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                cx.spawn(async move |this, cx| {
                    let ok = cx
                        .background_spawn(async {
                            control::send_command(&ControlCommand::ReloadConfig {
                                history_changed: false,
                            })
                            .is_ok_and(|r| r.ok)
                        })
                        .await;
                    if !ok {
                        let _ = this.update(cx, |this, cx| {
                            this.status_is_err = false;
                            this.status_toast = Some(
                                "Settings saved. The agent will load them when it is available."
                                    .into(),
                            );
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Err(e) => {
                let edited=self.cfg.clone();
                self.cfg=self.saved_cfg.clone();
                self.refresh_config_dependents(&edited,cx);
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                self.status_is_err=true;
                self.status_toast=Some(format!("Settings were not saved: {e}"));
            }
        }
        cx.notify();
    }

    pub(crate) fn load_alert_events_async(&mut self, cx: &mut Context<Self>) {
        self.alert_events_loaded = true;
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_spawn(async {
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| tsdb::recent_alert_events(&db, 25))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.alert_events = rows;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn clear_alert_events_async(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async {
                    tsdb::open_writer(&config::db_path())
                        .and_then(|db| tsdb::clear_alert_events(&db))
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(()) => {
                        this.alert_events.clear();
                        this.status_is_err = false;
                        this.status_toast = Some("Alert event timeline cleared".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Failed clearing alert events: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn check_version_status_async(&mut self, cx: &mut Context<Self>) {
        if self.update_check_busy {
            return;
        }
        self.update_check_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ver = env!("CARGO_PKG_VERSION");
            let svc_ok = cx
                .background_spawn(async { is_telemetry_service_running() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_check_busy = false;
                this.update_check_status = Some(format!(
                    "Running OmniMeter v{ver} (x64 Release) · Service: {}",
                    if svc_ok.1 { "running" } else if svc_ok.0 { "installed" } else { "not installed" }
                ));
                this.status_is_err = false;
                this.status_toast = Some(format!("Read local status for OmniMeter v{ver}"));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn validate_probe_host(raw: &str) -> Result<String, &'static str> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("Enter an IPv4/IPv6 address or hostname.");
        }
        if s.contains("://") || s.contains('/') || s.chars().any(char::is_whitespace) {
            return Err("Enter a bare IP address or hostname without spaces or URL schemes.");
        }
        if s.parse::<std::net::IpAddr>().is_ok() {
            return Ok(s.to_string());
        }
        let host = s.strip_suffix('.').unwrap_or(s);
        let valid_host = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|lbl| {
                !lbl.is_empty()
                    && lbl.len() <= 63
                    && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !lbl.starts_with('-')
                    && !lbl.ends_with('-')
            });
        if valid_host {
            Ok(s.to_string())
        } else {
            Err("Invalid target format. Use an IP address (e.g. 1.1.1.1) or hostname (e.g. cloudflare.com).")
        }
    }

    pub(crate) fn apply_ping_target(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        match Self::validate_probe_host(target) {
            Ok(valid) => {
                self.ping_error = None;
                self.cfg.ping_target = valid.clone();
                self.ping_input.update(cx, |s, cx| s.set_value(valid, window, cx));
                self.save_and_apply(window, cx);
            }
            Err(msg) => {
                self.ping_error = Some(format!(
                    "{msg} Keeping active probe target {}.",
                    self.cfg.ping_target
                ));
                self.status_is_err = true;
                self.status_toast = Some(msg.into());
                cx.notify();
            }
        }
    }

    pub(crate) fn run_traceroute_async(&mut self, host: String, cx: &mut Context<Self>) {
        let host = match Self::validate_probe_host(&host) {
            Ok(h) => h,
            Err(msg) => {
                self.trace_error = Some(msg.into());
                cx.notify();
                return;
            }
        };
        if self.trace_busy {
            return;
        }
        self.trace_busy = true;
        self.trace_target_ran = host.clone();
        self.trace_error = None;
        self.trace_hops.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { omnimeter_sensors::probe::traceroute(&host, 20) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.trace_busy = false;
                match res {
                    Ok(hops) => {
                        this.trace_hops = hops;
                        this.trace_error = None;
                    }
                    Err(e) => {
                        this.trace_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_dns_lookup_async(&mut self, host: String, cx: &mut Context<Self>) {
        let host = match Self::validate_probe_host(&host) {
            Ok(h) => h,
            Err(msg) => {
                self.dns_error = Some(msg.into());
                cx.notify();
                return;
            }
        };
        if self.dns_busy {
            return;
        }
        self.dns_busy = true;
        self.dns_error = None;
        self.dns_result = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let host_res = host.clone();
            let res = cx
                .background_spawn(async move { omnimeter_sensors::sockets::dns_lookup_timed(&host) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dns_busy = false;
                match res {
                    Ok((ips, ms)) => {
                        this.dns_result = Some((host_res, ips, ms));
                        this.dns_error = None;
                    }
                    Err(e) => {
                        this.dns_error = Some(format!("{host_res}: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_busy { return; }
        self.diagnostics_busy = true;
        let apps = self.snap.apps.clone();
        cx.spawn(async move |this, cx| {
            let (sockets, adapters, names) = cx.background_spawn(async move {
                let sockets = sockets::list_all_sockets();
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
                        names.insert(0, "No process owner".into());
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

    pub(crate) fn jump_to_activity_app(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let from_label = match self.page {
            StudioPage::History => "Usage History",
            StudioPage::ScreenTime => "Screen Time",
            StudioPage::Diagnostics => "Network & Ping",
            _ => "Previous View",
        };
        self.push_nav_return(from_label, cx);
        let q = query.trim().to_string();
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_pid = None;
        self.selected_service = None;
        self.selected_app_group = None;
        self.activity_search.update(cx, |inp, cx| inp.set_value(q.clone(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.clear_selection(cx);
            t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
            t.delegate_mut().set_filter(q);
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        cx.notify();
    }

    pub(crate) fn jump_to_diagnostics_pid(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.push_nav_return("Apps & Processes", cx);
        self.socket_filter = SocketFilter::All;
        self.selected_socket = None;
        self.socket_search.update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
        self.navigate_to_page(StudioPage::Diagnostics, cx);
        cx.notify();
    }

    pub(crate) fn open_activity_sorted(&mut self, sort_col: AppSortCol, cx: &mut Context<Self>) {
        self.push_nav_return("Live Monitor", cx);
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_pid = None;
        self.selected_service = None;
        self.selected_app_group = None;
        let procs = self.proc_snapshot.clone();
        let groups = self.app_groups.clone();
        let svcs = self.svc_snapshot.clone();
        self.activity_table.update(cx, |t, cx| {
            t.clear_selection(cx);
            let d = t.delegate_mut();
            d.set_mode(ActivityTabMode::AllProcesses);
            d.set_sort(sort_col, ColumnSort::Descending);
            d.set_data(procs, groups, svcs);
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        cx.notify();
    }

    pub(crate) fn toggle_live_pause(&mut self, cx: &mut Context<Self>) {
        self.live_paused = !self.live_paused;
        if !self.live_paused {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes(false);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        cx.notify();
    }

    pub(crate) fn toggle_activity_pause(&mut self, cx: &mut Context<Self>) {
        self.activity_paused = !self.activity_paused;
        if !self.activity_paused {
            self.refresh_activity_snapshot(cx);
        }
        cx.notify();
    }

    pub(crate) fn select_history_day(&mut self, date: NaiveDate, cx: &mut Context<Self>) {
        if date > Local::now().date_naive() {
            return;
        }
        self.hist_anchor = date;
        self.hist_scale = HistScale::Day;
        self.hist_pinned_hour = None;
        self.hist_hour_apps.clear();
        self.hist_selected_app = None;
        self.hist_app_series.clear();
        self.hist_apps_scroll.reset();
        self.reload_history_async(cx);
        cx.notify();
    }

    pub(crate) fn on_history_bar_click(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.hist_rows.get(ix).cloned() else {
            return;
        };
        match self.hist_scale {
            HistScale::Day => {
                let tail = row.key.split_whitespace().last().unwrap_or(&row.key);
                if let Ok(hr) = tail.parse::<u32>() {
                    if self.hist_pinned_hour == Some(hr) {
                        self.hist_pinned_hour = None;
                        self.hist_hour_apps.clear();
                    } else {
                        self.hist_pinned_hour = Some(hr);
                        self.load_hour_apps_async(self.hist_anchor, hr, cx);
                    }
                    self.hist_apps_scroll.reset();
                    cx.notify();
                }
            }
            HistScale::Month => {
                if let Ok(d) = NaiveDate::parse_from_str(&row.key, "%Y-%m-%d") {
                    self.select_history_day(d, cx);
                }
            }
            HistScale::Year => {
                if let Ok(d) = NaiveDate::parse_from_str(&format!("{}-01", row.key), "%Y-%m-%d") {
                    self.hist_anchor = d;
                    self.hist_scale = HistScale::Month;
                    self.hist_pinned_hour = None;
                    self.hist_hour_apps.clear();
                    self.hist_apps_scroll.reset();
                    self.reload_history_async(cx);
                    cx.notify();
                }
            }
            HistScale::All => {
                if let Ok(yr) = row.key.trim().parse::<i32>() {
                    if let Some(d) = NaiveDate::from_ymd_opt(yr, 1, 1) {
                        self.hist_anchor = d;
                        self.hist_scale = HistScale::Year;
                        self.hist_pinned_hour = None;
                        self.hist_hour_apps.clear();
                        self.hist_apps_scroll.reset();
                        self.reload_history_async(cx);
                        cx.notify();
                    }
                }
            }
        }
    }

    pub(crate) fn load_hour_apps_async(&mut self, day: NaiveDate, hour: u32, cx: &mut Context<Self>) {
        let exclude_lan = self.cfg.exclude_lan_from_app_history;
        cx.spawn(async move |this, cx| {
            let apps = cx
                .background_spawn(async move { query_hour_apps(day, hour, exclude_lan) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hist_scale == HistScale::Day
                    && this.hist_anchor == day
                    && this.hist_pinned_hour == Some(hour)
                {
                    this.hist_hour_apps = apps;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn load_app_history_async(&mut self, app_key: String, app_name: String, cx: &mut Context<Self>) {
        self.history_trend_loading = true;
        self.hist_selected_app = Some((app_key.clone(), app_name));
        self.hist_app_series.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let requested_key = app_key.clone();
            let series = cx.background_spawn(async move {
                tsdb::open_readonly(&config::db_path())
                    .map(|db| tsdb::app_history_series(&db, &app_key, 30))
                    .unwrap_or_default()
            }).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .hist_selected_app
                    .as_ref()
                    .is_some_and(|(key, _)| key == &requested_key)
                {
                    this.history_trend_loading = false;
                    this.hist_app_series = series;
                    cx.notify();
                }
            });
        }).detach();
    }

    pub(crate) fn export_history_hour_csv(&mut self, out: std::path::PathBuf, cx: &mut Context<Self>) {
        let Some(hr) = self.hist_pinned_hour.filter(|_| self.hist_scale == HistScale::Day) else {
            self.status_is_err = true;
            self.status_toast = Some("Select an hour bar in Day view before exporting an hourly breakdown.".into());
            cx.notify();
            return;
        };
        let mut csv = String::from("Hour,App,Key,Download Bytes,Upload Bytes,Total Bytes,WAN Download Bytes,WAN Upload Bytes,Disk Read Bytes,Disk Write Bytes\n");
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let hr_lbl = format::clock_hour_range(hr, self.cfg.use_24h_clock());
        for a in &self.hist_hour_apps {
            use std::fmt::Write as _;
            let _ = writeln!(
                csv,
                "{},{},{},{},{},{},{},{},{},{}",
                esc(&hr_lbl),
                esc(&a.name),
                esc(&a.key),
                a.rx,
                a.tx,
                a.rx.saturating_add(a.tx),
                a.wan_rx,
                a.wan_tx,
                a.disk_read,
                a.disk_write,
            );
        }
        match std::fs::write(&out, csv) {
            Ok(()) => {
                self.status_is_err = false;
                self.status_toast = Some(format!(
                    "Exported {} hour rows to {}",
                    self.hist_hour_apps.len(),
                    out.display()
                ));
            }
            Err(e) => {
                self.status_is_err = true;
                self.status_toast = Some(format!("Hourly CSV export failed: {e}"));
            }
        }
        cx.notify();
    }

    pub(crate) fn export_history_json(
        &mut self,
        out: std::path::PathBuf,
        total_rx: u64,
        total_tx: u64,
        cx: &mut Context<Self>,
    ) {
        let pinned_hr = if self.hist_scale == HistScale::Day {
            self.hist_pinned_hour
        } else {
            None
        };
        let payload = serde_json::json!({
            "scale": match self.hist_scale {
                HistScale::Day => "day",
                HistScale::Month => "month",
                HistScale::Year => "year",
                HistScale::All => "all",
            },
            "anchor": self.hist_anchor.format("%Y-%m-%d").to_string(),
            "pinned_hour": pinned_hr,
            "quota_unit": if self.cfg.limits.decimal_gb { "GB" } else { "GiB" },
            "total_rx_bytes": total_rx,
            "total_tx_bytes": total_tx,
            "buckets": self.hist_rows.iter().map(|r| serde_json::json!({
                "key": r.key,
                "rx_bytes": r.rx,
                "tx_bytes": r.tx,
                "wan_rx_bytes": r.wan_rx,
                "wan_tx_bytes": r.wan_tx,
            })).collect::<Vec<_>>(),
            "top_apps": self.hist_apps.iter().map(|a| serde_json::json!({
                "name": a.name,
                "key": a.key,
                "rx_bytes": a.rx,
                "tx_bytes": a.tx,
                "wan_rx_bytes": a.wan_rx,
                "wan_tx_bytes": a.wan_tx,
                "disk_read_bytes": a.disk_read,
                "disk_write_bytes": a.disk_write,
            })).collect::<Vec<_>>(),
            "hour_apps": pinned_hr.map(|_| self.hist_hour_apps.iter().map(|a| serde_json::json!({
                "name": a.name,
                "key": a.key,
                "rx_bytes": a.rx,
                "tx_bytes": a.tx,
                "wan_rx_bytes": a.wan_rx,
                "wan_tx_bytes": a.wan_tx,
                "disk_read_bytes": a.disk_read,
                "disk_write_bytes": a.disk_write,
            })).collect::<Vec<_>>()),
        });
        match serde_json::to_string_pretty(&payload)
            .map_err(std::io::Error::other)
            .and_then(|s| std::fs::write(&out, s))
        {
            Ok(()) => {
                cx.write_to_clipboard(ClipboardItem::new_string(out.to_string_lossy().to_string()));
                self.status_is_err = false;
                self.status_toast = Some(format!("Exported JSON & copied path: {}", out.display()));
            }
            Err(e) => {
                self.status_is_err = true;
                self.status_toast = Some(format!("JSON export failed: {e}"));
            }
        }
        cx.notify();
    }

    pub(crate) fn export_scoped_csv_async(&mut self, out: std::path::PathBuf, apps_report: bool, cx: &mut Context<Self>) {
        let (from, to) = match self.hist_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.hist_anchor);
                (k.clone(), k)
            }
            HistScale::Month => tsdb::month_bounds(self.hist_anchor.year(), self.hist_anchor.month()),
            HistScale::Year => (format!("{:04}-01-01", self.hist_anchor.year()), format!("{:04}-12-31", self.hist_anchor.year())),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move {
                let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                let count = if apps_report {
                    tsdb::export_apps_csv(&db, &out, &from, &to)
                } else {
                    tsdb::export_range_csv(&db, &out, &from, &to)
                }
                .map_err(|e| e.to_string())?;
                Ok::<(usize, std::path::PathBuf), String>((count, out))
            }).await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok((n, p)) => {
                        this.status_is_err = false;
                        this.status_toast = Some(format!("Exported {n} CSV rows to {}", p.display()));
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("CSV export failed: {e}"));
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn quota_banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.cfg.limits.any() || self.quota_usage.is_empty() {
            return None;
        }
        let tightest = omnimeter_core::limits::tightest(&self.quota_usage)?;
        let pct = (tightest.fraction() as f32 * 100.0).clamp(0.0, 100.0);
        let accent = brand::usage_accent(pct, cx);
        let decimal = self.cfg.limits.decimal_gb;
        let mut sorted = self.quota_usage.clone();
        sorted.sort_by(|a, b| b.fraction().total_cmp(&a.fraction()));
        let others: Vec<_> = sorted.into_iter().skip(1).collect();
        Some(
            hairline_panel(cx)
                .id("quota-banner")
                .cursor_pointer()
                .hover(|s| s.border_color(cx.theme().foreground.opacity(0.28)))
                .on_click(cx.listener(|this, _, _, cx| {
                    let from_label = match this.page {
                        StudioPage::History => "Usage History",
                        StudioPage::ScreenTime => "Screen Time",
                        StudioPage::Activity => "Apps & Processes",
                        _ => "Live Monitor",
                    };
                    this.push_nav_return(from_label, cx);
                    this.settings_section = pages::SettingsSection::Quotas;
                    this.navigate_to_page(StudioPage::Settings, cx);
                    cx.notify();
                }))
                .px_4()
                .py_3()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(meta_chip(&format!("{} Quota", tightest.period.name()), Some(accent), cx))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_features(tabular_nums())
                                        .font_medium()
                                        .text_color(cx.theme().foreground)
                                        .child(tightest.summary_with_unit(decimal)),
                                )
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(tightest.resets_text())),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_wrap()
                                .children(others.into_iter().map(|u| {
                                    meta_chip(&format!("{}: {}%", u.period.name(), u.percent()), None, cx)
                                }))
                                .child(
                                    Button::new("quota-banner-manage")
                                        .xsmall()
                                        .outline()
                                        .label("Limits")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_section = pages::SettingsSection::Quotas;
                                            this.navigate_to_page(StudioPage::Settings, cx);
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(Progress::new("live-quota-banner-bar").xsmall().color(accent).value(pct))
                .into_any_element(),
        )
    }

    fn export_history_csv(&mut self, cx: &mut Context<Self>) {
        self.status_is_err = false;
        self.status_toast = Some("Exporting history CSV...".into());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async {
                    tsdb::open_readonly(&config::db_path())
                        .map_err(|e| e.to_string())
                        .and_then(|db| {
                            let out = config::data_dir().join("omnimeter-export.csv");
                            tsdb::export_days_csv(&db, &out)
                                .map(|n| (n, out))
                                .map_err(|e| e.to_string())
                        })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok((n, out)) => {
                        this.status_is_err = false;
                        this.status_toast = Some(format!("Exported {n} rows to {}", out.display()));
                        this.toast_open_folder = Some(out);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Export error: {e}"));
                        this.toast_open_folder = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_diagnostics_json(&mut self, cx: &mut Context<Self>) {
        let ping_target = self.cfg.ping_target.clone();
        let pid_names = self.pid_names.clone();
        let cached_adapters = self.adapters.clone();
        let cached_sockets = self.sockets.clone();
        self.status_is_err = false;
        self.status_toast = Some("Exporting diagnostics JSON...".into());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let out = config::data_dir().join("omnimeter-diagnostics-export.json");
                    let adapters = if cached_adapters.is_empty() {
                        network::list_adapters()
                    } else {
                        cached_adapters
                    };
                    let sockets = if cached_sockets.is_empty() {
                        sockets::list_all_sockets()
                    } else {
                        cached_sockets
                    };
                    let payload = serde_json::json!({
                        "exported_at": Local::now().to_rfc3339(),
                        "ping_target": ping_target,
                        "adapters": adapters.iter().map(|a| serde_json::json!({
                            "name": a.name,
                            "description": a.description,
                            "up": a.up,
                            "ipv4": a.ipv4,
                            "gateways": a.gateways,
                            "dns_servers": a.dns_servers,
                            "link_speed_bps": a.link_speed,
                        })).collect::<Vec<_>>(),
                        "socket_count": sockets.len(),
                        "sockets": sockets.iter().take(256).map(|s| serde_json::json!({
                            "proto": format!("{:?}", s.proto),
                            "local": format!("{}:{}", s.local_addr, s.local_port),
                            "remote": format!("{}:{}", s.remote_addr, s.remote_port),
                            "state": format!("{:?}", s.state),
                            "pid": s.pid,
                            "process": pid_names.get(&s.pid),
                        })).collect::<Vec<_>>(),
                    });
                    serde_json::to_string_pretty(&payload)
                        .map_err(|e| e.to_string())
                        .and_then(|s| std::fs::write(&out, s).map_err(|e| e.to_string()))
                        .map(|()| out)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(out) => {
                        this.status_is_err = false;
                        this.status_toast =
                            Some(format!("Exported diagnostics to {}", out.display()));
                        this.toast_open_folder = Some(out);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Diagnostics export failed: {e}"));
                        this.toast_open_folder = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn jump_to_pid(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.push_nav_return("Network & Ping", cx);
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_service = None;
        self.selected_app_group = None;
        self.activity_search.update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
            t.delegate_mut().set_filter(pid.to_string());
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        self.selected_pid = Some(pid);
        self.selected_proc_snapshot = self.proc_snapshot.iter().find(|p| p.pid == pid).cloned();
        self.selected_proc_exited = self.selected_proc_snapshot.is_none();
        cx.notify();
    }

    pub(crate) fn resolve_socket_host(&mut self, ip: String, cx: &mut Context<Self>) {
        if ip == "*" || ip == "0.0.0.0" || ip == "::" || self.rdns_cache.contains_key(&ip) || !self.rdns_pending.insert(ip.clone()) {
            return;
        }
        self.rdns_busy = !self.rdns_pending.is_empty();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ip_key = ip.clone();
            let resolved = cx
                .background_spawn(async move { sockets::reverse_dns(&ip) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.rdns_pending.remove(&ip_key);
                this.rdns_busy = !this.rdns_pending.is_empty();
                if this.rdns_cache.len() >= 512 && !this.rdns_cache.contains_key(&ip_key) {
                    this.rdns_cache.clear();
                }
                this.rdns_cache
                    .insert(ip_key, resolved.unwrap_or_else(|| "No PTR record".into()));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_self_cost(&mut self, cx: &mut Context<Self>) {
        self.self_cost_checked = Some(Instant::now());
        if let Some(mut monitor) = self.proc_mon.take() {
            cx.spawn(async move |this, cx| {
                let (monitor, cost) = cx
                    .background_spawn(async move {
                        let procs = monitor.sample(&[]);
                        let cost = summarize_self_cost(&procs);
                        (monitor, cost)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.proc_mon = Some(monitor);
                    this.self_cost = cost;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(crate) fn pin_chart_index(&mut self, ix: usize) {
        let Some(pt) = self.points.get(ix) else { return };
        let scope = if self.cfg.exclude_lan_from_live_speeds {
            "Internet traffic"
        } else {
            "Interface traffic"
        };
        let adapter = if self.snap.iface_name.is_empty() {
            "Active adapter".to_string()
        } else {
            self.snap.iface_name.clone()
        };
        self.pinned_spike = Some(PinnedSpike {
            index: ix,
            ts_ms: pt.ts_ms,
            label: pt.t.clone(),
            down_bps: pt.down_mb * MB,
            up_bps: pt.up_mb * MB,
            scope,
            adapter,
        });
    }

    fn pin_peak_traffic(&mut self) -> bool {
        let peak_ix = self
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.down_mb.is_finite() || p.up_mb.is_finite())
            .max_by(|(_, a), (_, b)| {
                let ta = a.down_mb.max(0.0) + a.up_mb.max(0.0);
                let tb = b.down_mb.max(0.0) + b.up_mb.max(0.0);
                ta.total_cmp(&tb)
            })
            .map(|(i, _)| i);
        if let Some(ix) = peak_ix {
            self.pin_chart_index(ix);
            true
        } else {
            false
        }
    }

    pub(crate) fn open_pinned_spike_in_history(&mut self, cx: &mut Context<Self>) {
        self.push_nav_return("Live Monitor", cx);
        let pinned_label = self.pinned_spike.as_ref().map(|s| s.label.clone());
        let (date, hour) = self
            .pinned_spike
            .as_ref()
            .and_then(|s| Local.timestamp_millis_opt(s.ts_ms).single())
            .map(|dt| (dt.date_naive(), Some(dt.hour())))
            .unwrap_or_else(|| (Local::now().date_naive(), None));
        self.hist_scale = HistScale::Day;
        self.hist_anchor = date;
        self.hist_pinned_hour = hour;
        self.hist_hour_apps.clear();
        self.hist_selected_app = None;
        self.hist_app_series.clear();
        self.hist_apps_scroll.reset();
        self.navigate_to_page(StudioPage::History, cx);
        if let (Some(hr), Some(lbl)) = (hour, pinned_label) {
            let span = format::clock_hour_range(hr, self.cfg.use_24h_clock());
            self.status_is_err = false;
            self.status_toast = Some(format!(
                "Inspecting {span} in History from pinned {lbl} spike"
            ));
        }
        cx.notify();
    }

    pub(crate) fn is_ui_visible(&self) -> bool {
        self.window_visible && !hwnd_is_hidden_or_minimized(self.studio_hwnd)
    }

    pub(crate) fn recent_ping_headline(&self) -> (String, bool) {
        if !self.snap.is_fresh() {
            return ("Live data unavailable".into(), false);
        }
        match omnimeter_ipc::shm::TelemetrySample::recent_ping_for_target(
            &self.snap.samples,
            &self.cfg.ping_target,
            2,
        ) {
            Some((ms, 0)) => (format::latency(ms), false),
            Some((ms, missed)) => (format!("{} · {missed} missed", format::latency(ms)), true),
            None => {
                let any_probe = !omnimeter_ipc::shm::probe_readings(
                    &self.snap.samples,
                    &self.cfg.ping_target,
                    8,
                )
                .is_empty();
                (
                    if any_probe { "No recent reply" } else { "Waiting for probes" }.into(),
                    false,
                )
            }
        }
    }

    pub(crate) fn capture_window_bounds(&mut self, window: &Window) -> bool {
        if hwnd_is_hidden_or_minimized(self.studio_hwnd) || window.is_maximized() {
            return false;
        }
        let Some(rect) = window_restore_rect(window) else { return false };
        if self.cfg.studio_bounds == Some(rect) {
            return false;
        }
        self.cfg.studio_bounds = Some(rect);
        true
    }

    pub(crate) fn persist_studio_ui_prefs(&mut self) {
        if self.saved_cfg.studio_bounds == self.cfg.studio_bounds
            && self.saved_cfg.studio_sidebar_collapsed == self.cfg.studio_sidebar_collapsed
        {
            return;
        }
        if let Ok(merged) = config::save_changes(&self.saved_cfg, &self.cfg) {
            self.cfg = merged;
            self.saved_cfg = self.cfg.clone();
            self.cfg_mtime = config_file_mtime();
        }
    }

    fn apply_nav_section(&mut self, req: &StudioNavRequest) {
        let Some(sec) = req.section.as_deref() else { return };
        let key = sec.trim().to_ascii_lowercase();
        match req.page {
            StudioPage::Overview => {
                if key == "pin_peak" {
                    self.pending_pin_peak = true;
                }
            }
            StudioPage::Settings => {
                self.settings_section = match key.as_str() {
                    "monitoring" | "alerts" => pages::SettingsSection::Monitoring,
                    "wellbeing" | "screen_time" | "screentime" | "focus" => pages::SettingsSection::Wellbeing,
                    "quotas" | "limits" | "data_limits" => pages::SettingsSection::Quotas,
                    "maintenance" | "service" => pages::SettingsSection::Maintenance,
                    _ => pages::SettingsSection::General,
                };
            }
            StudioPage::Designer => {
                self.pill_studio_tab = match key.as_str() {
                    "metrics" | "chips" | "layout" => 1,
                    "themes" | "colors" | "presets" => 2,
                    _ => 0,
                };
            }
            _ => {}
        }
    }

    fn apply_nav_request(&mut self, req: StudioNavRequest, cx: &mut Context<Self>) {
        self.apply_nav_section(&req);
        if let Some(pid) = req.filter_pid {
            self.pending_filter_pid = Some(pid);
        }
        self.pending_navigation = Some(req.page);
        let _ = cx;
    }

    pub(crate) fn push_nav_return(&mut self, label: &'static str, cx: &App) {
        self.nav_return = Some(NavReturn {
            from_page: self.page,
            label,
            scroll_y: self.scroll.handle.offset().y,
            settings_section: self.settings_section,
            hist_scale: self.hist_scale,
            hist_anchor: self.hist_anchor,
            hist_pinned_hour: self.hist_pinned_hour,
            hist_apps_tab: self.hist_apps_tab,
            hist_app_sort: self.hist_app_sort,
            hist_category_filter: self.hist_category_filter,
            hist_selected_app: self.hist_selected_app.clone(),
            hist_apps_scroll_y: self.hist_apps_scroll.handle.offset().y,
            st_scale: self.st_scale,
            st_anchor: self.st_anchor,
            st_pinned_hour: self.st_pinned_hour,
            st_state_filter: self.st_state_filter,
            st_apps_tab: self.st_apps_tab,
            st_category_filter: self.st_category_filter,
            st_selected_app: self.st_selected_app.clone(),
            st_apps_scroll_y: self.st_apps_scroll.handle.offset().y,
            activity_mode: self.activity_mode,
            activity_filter: self.activity_search.read(cx).value().to_string(),
            selected_pid: self.selected_pid,
            selected_service: self.selected_service.clone(),
            selected_app_group: self.selected_app_group.clone(),
        });
    }

    pub(crate) fn pop_nav_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ret) = self.nav_return.take() else {
            return;
        };
        self.settings_section = ret.settings_section;
        self.hist_scale = ret.hist_scale;
        self.hist_anchor = ret.hist_anchor;
        self.hist_pinned_hour = ret.hist_pinned_hour;
        self.hist_apps_tab = ret.hist_apps_tab;
        self.hist_app_sort = ret.hist_app_sort;
        self.hist_category_filter = ret.hist_category_filter;
        self.hist_selected_app = ret.hist_selected_app;
        self.hist_apps_scroll.restore_y(ret.hist_apps_scroll_y);
        self.st_scale = ret.st_scale;
        self.st_anchor = ret.st_anchor;
        self.st_pinned_hour = ret.st_pinned_hour;
        self.st_state_filter = ret.st_state_filter;
        self.st_apps_tab = ret.st_apps_tab;
        self.st_category_filter = ret.st_category_filter;
        self.st_selected_app = ret.st_selected_app;
        self.st_apps_scroll.restore_y(ret.st_apps_scroll_y);
        self.activity_mode = ret.activity_mode;
        self.selected_pid = ret.selected_pid;
        self.selected_service = ret.selected_service;
        self.selected_app_group = ret.selected_app_group;
        let filter = ret.activity_filter;
        self.activity_search.update(cx, |s, cx| s.set_value(filter.clone(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.delegate_mut().set_mode(ret.activity_mode);
            t.delegate_mut().set_filter(filter);
            t.refresh(cx);
        });
        self.navigate_to_page(ret.from_page, cx);
        self.scroll.restore_y(ret.scroll_y);
        self.page_scroll.insert(ret.from_page as u8, ret.scroll_y);
        cx.notify();
    }

    pub(crate) fn nav_return_banner(&self, content_width: f32, cx: &Context<Self>) -> Option<gpui_kit::AnyElement> {
        let ret = self.nav_return.as_ref().filter(|r| r.from_page != self.page)?;
        let (pad, _) = page_spacing(content_width);
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .bg(cx.theme().background)
                .border_b_1()
                .border_color(cx.theme().border.opacity(0.65))
                .child(
                    h_flex()
                        .w_full()
                        .max_w(px(STUDIO_CONTENT_MAX))
                        .mx_auto()
                        .px(pad)
                        .py_1p5()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("omni-nav-back")
                                .xsmall()
                                .outline()
                                .icon(IconName::ChevronLeft)
                                .label(format!("Back to {}", ret.label))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.pop_nav_return(window, cx);
                                })),
                        )
                        .child(
                            Button::new("omni-nav-dismiss")
                                .xsmall()
                                .ghost()
                                .icon(IconName::X)
                                .accessibility_label("Dismiss return bar")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nav_return = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn navigate_to_page(&mut self, page: StudioPage, cx: &mut Context<Self>) {
        if page != self.page {
            self.page_scroll.insert(self.page as u8, self.scroll.handle.offset().y);
            let offset = self.page_scroll.get(&(page as u8)).copied().unwrap_or(px(0.));
            self.scroll.restore_y(offset);
        }
        self.page = page;
        self.confirm_clear_history = false;
        self.confirm_clear_context_history = false;
        self.confirm_reset_defaults = false;
        self.pending_kill = None;
        if page == StudioPage::Overview && self.live_points_dirty {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes(false);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        if matches!(page, StudioPage::Activity | StudioPage::History | StudioPage::Settings)
            && self.pending_svc_check
        {
            self.pending_svc_check = false;
            self.refresh_service_status_async(cx);
        }
        if page == StudioPage::History {
            self.reload_history_async(cx);
            self.refresh_quota_usage();
        } else if page == StudioPage::ScreenTime {
            self.reload_screentime_async(cx);
        } else if page == StudioPage::Diagnostics {
            self.refresh_diagnostics(cx);
        } else if page == StudioPage::Activity {
            self.refresh_activity_snapshot(cx);
        } else if matches!(page, StudioPage::Overview | StudioPage::Designer)
            || (page == StudioPage::Settings && self.settings_section == pages::SettingsSection::Quotas)
        {
            self.refresh_quota_usage();
        }
    }

    fn tick_toast_auto_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.status_toast != self.toast_seen_msg {
            self.toast_seen_msg = self.status_toast.clone();
            self.toast_expires_at = if self.status_toast.is_some() && !self.status_is_err {
                Some(Instant::now() + Duration::from_secs(4))
            } else {
                None
            };
        } else if self.status_is_err {
            self.toast_expires_at = None;
        } else if self.toast_expires_at.is_some_and(|exp| Instant::now() >= exp) {
            self.status_toast = None;
            self.toast_open_folder = None;
            self.toast_seen_msg = None;
            self.toast_expires_at = None;
            cx.notify();
        }
    }

    fn refresh_on_wake(&mut self, cx: &mut Context<Self>) {
        self.poll_bus(cx);
        if self.page == StudioPage::Overview && self.live_points_dirty {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes(false);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        if matches!(self.page, StudioPage::Activity | StudioPage::History | StudioPage::Settings) {
            self.pending_svc_check = false;
            self.refresh_service_status_async(cx);
        }
        if self.page == StudioPage::Activity {
            self.refresh_activity_snapshot(cx);
        } else if self.page == StudioPage::Diagnostics {
            self.refresh_diagnostics(cx);
        }
        cx.notify();
    }

    pub(crate) fn reload_history_async(&mut self, cx: &mut Context<Self>) {
        if self.history_busy {
            return;
        }
        self.history_busy = true;
        let scale = self.hist_scale;
        let anchor = self.hist_anchor;
        let pinned_hour = (scale == HistScale::Day).then_some(self.hist_pinned_hour).flatten();
        let selected_app_key = self.hist_selected_app.as_ref().map(|(k, _)| k.clone());
        let exclude_lan = self.cfg.exclude_lan_from_app_history;
        let selected_app_key_for_reply = selected_app_key.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let today_key_s = tsdb::day_key(Local::now().date_naive());
                    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
                        return (None, Vec::new(), Vec::new(), 0, (today_key_s, 0, 0), None, None, HashMap::new());
                    };
                    let today_db = tsdb::day_totals(&db, &today_key_s);
                    let day_total = if scale == HistScale::Day {
                        if tsdb::day_key(anchor) == today_key_s {
                            Some(today_db)
                        } else {
                            Some(tsdb::day_totals(&db, &tsdb::day_key(anchor)))
                        }
                    } else {
                        None
                    };
                    let rows = match scale {
                        HistScale::Day => tsdb::hours_of_day(&db, anchor),
                        HistScale::Month => tsdb::days_of_month(&db, anchor.year(), anchor.month()),
                        HistScale::Year => tsdb::months_of_year(&db, anchor.year()),
                        HistScale::All => tsdb::years_summary(&db),
                    };
                    let (from, to) = match scale {
                        HistScale::Day => {
                            let k = tsdb::day_key(anchor);
                            (k.clone(), k)
                        }
                        HistScale::Month => tsdb::month_bounds(anchor.year(), anchor.month()),
                        HistScale::Year => (format!("{:04}-01-01", anchor.year()), format!("{:04}-12-31", anchor.year())),
                        HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
                    };
                    let mut apps = tsdb::apps_between(&db, &from, &to);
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
                    let hour_apps = pinned_hour.map(|hr| query_hour_apps_from_conn(&db, anchor, hr, exclude_lan));
                    let app_series = selected_app_key.as_deref().map(|key| tsdb::app_history_series(&db, key, 30));
                    let focus_map = load_today_app_focus_map();
                    (day_total, rows, apps, captured, (today_key_s, today_db.0, today_db.1), hour_apps, app_series, focus_map)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.history_busy = false;
                if this.hist_scale != scale || this.hist_anchor != anchor {
                    this.reload_history_async(cx);
                    return;
                }
                this.history_loaded_period = Some((scale, anchor));
                this.history_day_total = res.0;
                this.hist_rows = res.1;
                this.hist_apps = res.2;
                this.captured_period_bytes = res.3;
                this.hist_db_today = res.4;
                if let Some(hour_apps) = res.5.filter(|_| this.hist_pinned_hour == pinned_hour) {
                    this.hist_hour_apps = hour_apps;
                }
                if let Some(app_series) = res.6 {
                    if this.hist_selected_app.as_ref().map(|(key, _)| key)
                        == selected_app_key_for_reply.as_ref()
                    {
                        this.hist_app_series = app_series;
                    }
                }
                this.today_app_focus = res.7;
                this.hist_refreshed_at = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn on_screentime_bar_click(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.st_rows.get(ix).cloned() else {
            return;
        };
        match self.st_scale {
            HistScale::Day => {
                let tail = row.key.split_whitespace().last().unwrap_or(&row.key);
                if let Ok(hr) = tail.parse::<u32>() {
                    if self.st_pinned_hour == Some(hr) {
                        self.st_pinned_hour = None;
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
                if let Ok(d) = NaiveDate::parse_from_str(&row.key, "%Y-%m-%d") {
                    self.st_anchor = d;
                    self.st_scale = HistScale::Day;
                    self.st_pinned_hour = None;
                    self.st_hour_apps.clear();
                    self.st_hour_contexts.clear();
                    self.st_apps_scroll.reset();
                    self.reload_screentime_async(cx);
                    cx.notify();
                }
            }
            HistScale::Year => {
                if let Ok(d) = NaiveDate::parse_from_str(&format!("{}-01", row.key), "%Y-%m-%d") {
                    self.st_anchor = d;
                    self.st_scale = HistScale::Month;
                    self.st_pinned_hour = None;
                    self.st_hour_apps.clear();
                    self.st_hour_contexts.clear();
                    self.st_apps_scroll.reset();
                    self.reload_screentime_async(cx);
                    cx.notify();
                }
            }
            HistScale::All => {
                if let Ok(yr) = row.key.trim().parse::<i32>() {
                    if let Some(d) = NaiveDate::from_ymd_opt(yr, 1, 1) {
                        self.st_anchor = d;
                        self.st_scale = HistScale::Year;
                        self.st_pinned_hour = None;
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
        let Some((first_ts, last_ts)) = local_hour_bounds(day, hour) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (apps, ctxs) = cx
                .background_spawn(async move {
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| {
                            (
                                tsdb::focus_apps_for_hour(&db, first_ts, last_ts),
                                tsdb::focus_contexts_for_hour(&db, first_ts, last_ts),
                            )
                        })
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.st_scale == HistScale::Day
                    && this.st_anchor == day
                    && this.st_pinned_hour == Some(hour)
                {
                    this.st_hour_apps = apps;
                    this.st_hour_contexts = ctxs;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn load_st_app_series_async(&mut self, app_key: String, app_name: String, cx: &mut Context<Self>) {
        self.screen_trend_loading = true;
        self.st_selected_app = Some((app_key.clone(), app_name));
        self.st_app_series.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let requested_key = app_key.clone();
            let series = cx
                .background_spawn(async move {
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

    pub(crate) fn jump_to_screentime_app(&mut self, app_key: String, app_name: String, cx: &mut Context<Self>) {
        self.st_scale = HistScale::Day;
        self.st_anchor = Local::now().date_naive();
        self.st_pinned_hour = None;
        self.st_hour_apps.clear();
        self.st_hour_contexts.clear();
        self.st_apps_tab = 0;
        self.navigate_to_page(StudioPage::ScreenTime, cx);
        self.load_st_app_series_async(app_key, app_name, cx);
    }

    pub(crate) fn send_wellbeing_control(&mut self, cmd: ControlCommand, toast: String, cx: &mut Context<Self>) {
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
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move { control::send_command(&cmd) }).await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(reply) if reply.ok => {
                        this.status_is_err = false;
                        this.status_toast = Some(toast);
                    }
                    Ok(reply) => {
                        this.status_is_err = true;
                        this.status_toast = Some(reply.message);
                    }
                    Err(e) => {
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
        let (from, to) = match self.st_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.st_anchor);
                (k.clone(), k)
            }
            HistScale::Month => tsdb::month_bounds(self.st_anchor.year(), self.st_anchor.month()),
            HistScale::Year => (format!("{:04}-01-01", self.st_anchor.year()), format!("{:04}-12-31", self.st_anchor.year())),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        let scale = self.st_scale;
        let anchor = self.st_anchor;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let db = db.unchecked_transaction().map_err(|e| e.to_string())?;
                    let count = match mode {
                        1 => tsdb::export_focus_apps_csv(&db, &out, &from, &to),
                        2 => tsdb::export_focus_contexts_csv(&db, &out, &from, &to),
                        3 => {
                            let (scale_name, buckets) = match scale {
                                HistScale::Day => ("day", tsdb::focus_hours_of_day(&db, anchor)),
                                HistScale::Month => ("month", tsdb::focus_days_of_month(&db, anchor.year(), anchor.month())),
                                HistScale::Year => ("year", tsdb::focus_months_of_year(&db, anchor.year())),
                                HistScale::All => ("all", tsdb::focus_years_summary(&db)),
                            };
                            let day = (scale == HistScale::Day).then(|| tsdb::focus_day_totals(&db, &from));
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
                                "top_apps": tsdb::focus_apps_between(&db, &from, &to),
                                "contexts": tsdb::focus_contexts_between(&db, &from, &to),
                            });
                            serde_json::to_vec_pretty(&payload)
                                .map_err(std::io::Error::other)
                                .and_then(|bytes| std::fs::write(&out, bytes))
                                .map(|()| buckets.len())
                        }
                        _ => tsdb::export_focus_range_csv(&db, &out, &from, &to),
                    }
                    .map_err(|e| e.to_string())?;
                    Ok::<(usize, std::path::PathBuf), String>((count, out))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok((n, p)) => {
                        this.status_is_err = false;
                        this.status_toast = Some(format!("Exported {n} {} rows to {}", if mode == 3 { "JSON" } else { "CSV" }, p.display()));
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
        if self.st_busy {
            return;
        }
        self.st_busy = true;
        let scale = self.st_scale;
        let anchor = self.st_anchor;
        let pinned_hour = (scale == HistScale::Day).then_some(self.st_pinned_hour).flatten();
        let selected_app_key = self.st_selected_app.as_ref().map(|(k, _)| k.clone());
        let selected_app_key_for_reply = selected_app_key.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let today_key_s = tsdb::day_key(Local::now().date_naive());
                    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
                        return (
                            tsdb::FocusDayTotals::default(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            (today_key_s, 0, 0, 0, 0),
                            None,
                            None,
                        );
                    };
                    let today_db = tsdb::focus_day_totals(&db, &today_key_s);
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
                        HistScale::Day => tsdb::focus_hours_of_day(&db, anchor),
                        HistScale::Month => tsdb::focus_days_of_month(&db, anchor.year(), anchor.month()),
                        HistScale::Year => tsdb::focus_months_of_year(&db, anchor.year()),
                        HistScale::All => tsdb::focus_years_summary(&db),
                    };
                    let (from, to) = match scale {
                        HistScale::Day => {
                            let k = tsdb::day_key(anchor);
                            (k.clone(), k)
                        }
                        HistScale::Month => tsdb::month_bounds(anchor.year(), anchor.month()),
                        HistScale::Year => (format!("{:04}-01-01", anchor.year()), format!("{:04}-12-31", anchor.year())),
                        HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
                    };
                    let apps = tsdb::focus_apps_between(&db, &from, &to);
                    let contexts = tsdb::focus_contexts_between(&db, &from, &to);
                    let hour_pair = pinned_hour.and_then(|hr| {
                        let (first_ts, last_ts) = local_hour_bounds(anchor, hr)?;
                        Some((
                            tsdb::focus_apps_for_hour(&db, first_ts, last_ts),
                            tsdb::focus_contexts_for_hour(&db, first_ts, last_ts),
                        ))
                    });
                    let app_series = selected_app_key
                        .as_deref()
                        .map(|key| tsdb::focus_app_history_series(&db, key, 30));
                    (
                        day_total,
                        rows,
                        apps,
                        contexts,
                        (
                            today_key_s,
                            today_db.active_secs,
                            today_db.battery_secs,
                            today_db.visible_secs,
                            today_db.bg_work_secs,
                        ),
                        hour_pair,
                        app_series,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.st_busy = false;
                if this.st_scale != scale || this.st_anchor != anchor {
                    this.reload_screentime_async(cx);
                    return;
                }
                this.screen_loaded_period = Some((scale, anchor));
                this.st_day_total = res.0;
                this.st_rows = res.1;
                this.st_apps = res.2;
                this.st_contexts = res.3;
                this.st_db_today = res.4;
                if let Some((hour_apps, hour_ctxs)) =
                    res.5.filter(|_| this.st_pinned_hour == pinned_hour)
                {
                    this.st_hour_apps = hour_apps;
                    this.st_hour_contexts = hour_ctxs;
                }
                if let Some(series) = res.6 {
                    if this.st_selected_app.as_ref().map(|(key, _)| key)
                        == selected_app_key_for_reply.as_ref()
                    {
                        this.st_app_series = series;
                    }
                }
                this.st_refreshed_at = Instant::now();
                cx.notify();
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

    pub(crate) fn maybe_reload_recent_minutes_async(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.db_minute_busy || (!force && self.db_minute_last.elapsed() < Duration::from_secs(5)) {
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

    pub(crate) fn reload_history(&mut self) {
        self.history_day_total = None;
        self.captured_period_bytes = 0;
        let today_key_s = tsdb::day_key(Local::now().date_naive());
        let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
            self.hist_rows.clear();
            self.hist_apps.clear();
            self.hist_hour_apps.clear();
            self.hist_db_today = (today_key_s, 0, 0);
            self.hist_refreshed_at = Instant::now();
            return;
        };
        let today_db = tsdb::day_totals(&db, &today_key_s);
        self.hist_db_today = (today_key_s, today_db.0, today_db.1);
        self.hist_refreshed_at = Instant::now();
        if self.hist_scale == HistScale::Day {
            self.history_day_total = Some(tsdb::day_totals(&db, &tsdb::day_key(self.hist_anchor)));
        }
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
            self.hist_apps
                .retain(|app| app.total() > 0 || app.disk_read > 0 || app.disk_write > 0);
            self.hist_apps.sort_by_key(|app| std::cmp::Reverse(app.total()));
        }
        self.captured_period_bytes = self.hist_apps.iter().map(|app| app.total()).sum();
        if self.hist_scale == HistScale::Day {
            if let Some(hr) = self.hist_pinned_hour {
                self.hist_hour_apps = query_hour_apps_from_conn(&db, self.hist_anchor, hr, self.cfg.exclude_lan_from_app_history);
            } else {
                self.hist_hour_apps.clear();
            }
        } else {
            self.hist_hour_apps.clear();
        }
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
        self.reload_history_async(cx);
    }

    fn maybe_reload_recent_minutes(&mut self, force: bool) {
        if !force && self.db_minute_last.elapsed() < Duration::from_secs(5) {
            return;
        }
        self.db_minute_last = Instant::now();
        if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
            self.db_minute_cache = tsdb::recent_minutes(&db, 65);
        }
    }

    fn rebuild_live_points(&mut self) {
        self.points = series::live_series(
            &self.snap.samples,
            &self.db_minute_cache,
            self.live_window_secs,
            self.cfg.exclude_lan_from_live_speeds,
            self.cfg.use_24h_clock(),
        );
    }

    fn poll_bus(&mut self, cx: &mut Context<Self>) {
        let now_local = Local::now();
        let now_min = now_local.timestamp() / 60;
        let now_day = now_local.date_naive();
        if now_min != self.hist_last_minute_key || now_day != self.hist_last_date {
            if now_day != self.hist_last_date && self.hist_anchor == self.hist_last_date {
                self.hist_anchor = now_day;
            }
            self.hist_last_minute_key = now_min;
            self.hist_last_date = now_day;
            self.hist_pending_refresh_at = Some(Instant::now() + Duration::from_secs(1));
        }
        if self.hist_pending_refresh_at.is_some_and(|at| Instant::now() >= at) {
            self.hist_pending_refresh_at = None;
            if self.page == StudioPage::History {
                self.reload_history_async(cx);
                self.refresh_quota_usage();
                cx.notify();
            } else if self.page == StudioPage::ScreenTime {
                self.reload_screentime_async(cx);
                cx.notify();
            }
        }
        if self.page == StudioPage::History
            && !self.history_busy
            && self.hist_refreshed_at.elapsed() >= Duration::from_secs(2)
        {
            self.reload_history_async(cx);
        }
        if self.page == StudioPage::ScreenTime
            && !self.st_busy
            && self.st_refreshed_at.elapsed() >= Duration::from_secs(2)
        {
            self.reload_screentime_async(cx);
        }
        if self.page == StudioPage::Overview && self.live_window_secs > 60 {
            self.maybe_reload_recent_minutes_async(false, cx);
        }
        if self.icon_cache.borrow_mut().drain_loaded() {
            cx.notify();
        }
        if ((self.page == StudioPage::Settings && self.settings_section == pages::SettingsSection::Quotas)
            || (self.cfg.limits.any()
                && matches!(self.page, StudioPage::Overview | StudioPage::History | StudioPage::Designer)))
            && self.quota_checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(3))
        {
            self.refresh_quota_usage();
            cx.notify();
        }
        if self.page == StudioPage::Settings && self.settings_section == pages::SettingsSection::Maintenance
            && self.self_cost_checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            self.refresh_self_cost(cx);
        }
        let fresh = self.snap.is_fresh();
        if self.was_fresh != fresh {
            self.was_fresh = fresh;
            cx.notify();
        }
        if self.reader.is_none() {
            self.reader = BusReader::open();
        }
        let Some(reader) = self.reader.as_ref() else { return };
        let read_res = if self.live_window_secs <= 300 {
            let max_tail = (self.live_window_secs + 12).min(3600);
            reader.read_tail_if_changed(self.cursor, max_tail, &mut self.snap)
        } else {
            reader.read_if_changed(self.cursor, &mut self.snap)
        };
        if let Ok(true) = read_res {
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
            }
            if self.page == StudioPage::Overview && !self.live_paused {
                if self.live_window_secs > 60 {
                    self.maybe_reload_recent_minutes_async(false, cx);
                }
                self.rebuild_live_points();
                self.live_points_dirty = false;
            } else if self.page == StudioPage::Overview {
                self.live_points_dirty = true;
            }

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
            .py_4()
            .gap_2()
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
                    .child(accent_icon(icon, accent, 27.0)),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .line_height(px(32.))
                    .font_features(tabular_nums())
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child(primary),
            )
            .child(div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().muted_foreground).child(sub))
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

}

impl Render for OmniStudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_theme_window_sync {
            self.pending_theme_window_sync = false;
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
        }
        let radius = self.cfg.pill_appearance.radius;
        if self.applied_pill_radius != radius {
            self.applied_pill_radius = radius;
            self.pill_radius_slider.update(cx, |slider, cx| slider.set_value(f32::from(radius), window, cx));
        }
        let synced_custom = self.cfg.custom_theme.sanitized();
        if self.applied_custom_theme != synced_custom {
            self.sync_custom_theme_widgets(synced_custom, window, cx);
        }
        if let Some(page) = self.pending_navigation.take() {
            self.navigate_to_page(page, cx);
            window.activate_window();
        }
        if self.pending_pin_peak {
            self.pending_pin_peak = false;
            self.poll_bus(cx);
            if self.pin_peak_traffic() {
                self.status_toast = Some("Pinned peak traffic interval on Live Monitor".into());
                self.status_is_err = false;
            } else {
                self.status_toast = Some("No traffic samples to pin yet".into());
                self.status_is_err = true;
            }
        }
        if let Some(pid) = self.pending_filter_pid.take() {
            let pid_text = pid.to_string();
            if self.page == StudioPage::Diagnostics {
                self.socket_filter = SocketFilter::All;
                self.selected_socket = None;
                self.socket_search.update(cx, |s, cx| s.set_value(pid_text, window, cx));
            } else {
                self.activity_mode = ActivityTabMode::AllProcesses;
                self.selected_pid = Some(pid);
                self.selected_service = None;
                self.selected_app_group = None;
                self.activity_search.update(cx, |s, cx| s.set_value(pid_text.clone(), window, cx));
                self.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
                    t.delegate_mut().set_filter(pid_text);
                    t.refresh(cx);
                });
            }
        }

        if self.pending_ping_sync {
            self.pending_ping_sync = false;
            let next_t = self.cfg.ping_target.clone();
            self.ping_input.update(cx, |s, cx| s.set_value(next_t, window, cx));
        }
        if std::mem::take(&mut self.capture_palette_origin) && self.palette_open {
            self.palette_origin = window.focused(cx).map(|handle| (self.page, handle));
        }
        if self.pending_palette_reset {
            self.pending_palette_reset = false;
            self.pending_palette_focus = false;
            self.palette_cmd.update(cx, |s, cx| {
                s.set_query("", window, cx);
                s.set_selected_index(None, window, cx);
                s.focus(window, cx);
            });
        } else if self.pending_palette_focus {
            self.pending_palette_focus = false;
            self.palette_cmd.update(cx, |s, cx| s.focus(window, cx));
        }
        if self.pending_root_focus {
            self.pending_root_focus = false;
            let origin = if self.palette_open { None } else { self.palette_origin.take() };
            let target = origin.as_ref()
                .filter(|(page, handle)| *page == self.page && handle.is_rendered(window))
                .map(|(_, handle)| handle)
                .unwrap_or(&self.root_focus);
            window.focus(target, cx);
        }
        if let Some(target) = self.pending_search_focus.take() {
            match target {
                StudioPage::Diagnostics => {
                    window.focus(&self.socket_search.focus_handle(cx), cx);
                }
                _ => {
                    window.focus(&self.activity_search.focus_handle(cx), cx);
                }
            }
        }
        self.kick_palette_anim(window, cx);
        let render_started = Instant::now();
        let latest_for_ease = self.snap.latest().unwrap_or_default();
        let ram_target = if latest_for_ease.memory_valid() && latest_for_ease.ram_total_bytes > 0 {
            (latest_for_ease.ram_used_bytes as f64 / latest_for_ease.ram_total_bytes as f64 * 100.0) as f32
        } else {
            f32::NAN
        };
        let ui_visible = self.is_ui_visible();
        let animate_now = ui_visible && self.should_animate();
        let ease_overview = animate_now && self.page == StudioPage::Overview;
        let ease_hardware = animate_now && self.page == StudioPage::Hardware;
        let now_ease = Instant::now();
        let dt_ease = now_ease
            .duration_since(self.metric_anim_last)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.metric_anim_last = now_ease;
        let ease_k = 1.0 - (-dt_ease / 0.052).exp();
        let mut anim_needs_frame = false;
        let ease_step = |cur: &mut f32, target: f32, anim_on: bool, need_next: &mut bool| {
            if !anim_on || !target.is_finite() || !cur.is_finite() {
                *cur = target;
            } else {
                let diff = target - *cur;
                if diff.abs() <= 0.15 {
                    *cur = target;
                } else {
                    *cur += diff * ease_k;
                    *need_next = true;
                }
            }
        };
        ease_step(&mut self.display_cpu, if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_CPU) != 0 { latest_for_ease.cpu_pct } else { f32::NAN }, ease_overview, &mut anim_needs_frame);
        ease_step(&mut self.display_ram, ram_target, ease_overview, &mut anim_needs_frame);
        ease_step(&mut self.display_gpu, if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_GPU) != 0 { latest_for_ease.gpu_pct } else { f32::NAN }, ease_overview, &mut anim_needs_frame);
        ease_step(&mut self.display_cpu_temp, if latest_for_ease.cpu_temp_c > 0.0 { latest_for_ease.cpu_temp_c } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        ease_step(&mut self.display_gpu_temp, if latest_for_ease.gpu_temp_c > 0.0 { latest_for_ease.gpu_temp_c } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        ease_step(&mut self.display_soc_temp, if latest_for_ease.soc_temp_c > 0.0 { latest_for_ease.soc_temp_c } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        ease_step(&mut self.display_board_temp, if latest_for_ease.board_temp_c > 0.0 { latest_for_ease.board_temp_c } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        ease_step(&mut self.display_bat_temp, if latest_for_ease.battery_temp_c > 0.0 { latest_for_ease.battery_temp_c } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        ease_step(&mut self.display_bat_health, if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0 { latest_for_ease.battery_health_pct } else { 0.0 }, ease_hardware, &mut anim_needs_frame);
        if anim_needs_frame && !self.metric_animating {
            self.metric_animating = true;
            let view = cx.entity().clone();
            window.on_next_frame(move |_, cx| {
                view.update(cx, |this, cx| {
                    this.metric_animating = false;
                    cx.notify();
                });
            });
        }
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        self.kick_sidebar_anim(window, cx);
        let animate_motion = self.should_animate();
        let now = Instant::now();
        let dt = now.duration_since(self.motion_at).as_secs_f32().clamp(0.001, 0.05);
        self.motion_at = now;
        let (subtab, metric) = match self.page {
            StudioPage::Activity => (self.activity_mode as usize, 0),
            StudioPage::Designer => (self.pill_studio_tab, 0),
            StudioPage::Settings => (self.settings_section as usize, 0),
            StudioPage::History => (self.hist_scale as usize, self.hist_metric as u8),
            StudioPage::ScreenTime => (self.st_scale as usize, self.st_chart_mode as u8),
            _ => (0, 0),
        };
        let panel = (self.page as u8, subtab, metric);
        if self.motion_panel.replace(panel).is_some_and(|previous| previous != panel) {
            self.panel_entered = now;
        }
        let panel_progress = if animate_motion {
            (now.duration_since(self.panel_entered).as_secs_f32() / 0.17).min(1.0)
        } else { 1.0 };
        let panel_opacity = 1.0 - 0.38 * (1.0 - panel_progress).powi(3);
        let toast_target = if let Some(msg) = self.status_toast.as_ref().filter(|_| !self.palette_open) {
            self.visible_toast = Some((msg.clone(), self.status_is_err));
            1.0
        } else { 0.0 };
        if animate_motion {
            self.toast_reveal += (toast_target - self.toast_reveal) * (1.0 - (-dt / 0.046).exp());
        }
        let toast_moving = animate_motion && (toast_target - self.toast_reveal).abs() > 0.012;
        if !toast_moving { self.toast_reveal = toast_target; }
        if self.toast_reveal == 0.0 { self.visible_toast = None; }
        if toast_moving || panel_progress < 1.0 {
            let view = cx.entity().clone();
            window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
        }
        let compact_sidebar = self.sidebar_collapsed;
        let content_width = (vw - studio_sidebar_width(self.sidebar_t)).min(STUDIO_CONTENT_MAX);
        if self.page == StudioPage::Activity && !self.sidebar_animating {
            let (pad, _) = page_spacing(content_width);
            let table_inner_w = (content_width - f32::from(pad) * 2.0 - 18.0).max(520.0);
            if (self.activity_table.read(cx).delegate().viewport_w - table_inner_w).abs() >= 2.0 {
                self.activity_table.update(cx, |t, cx| {
                    if t.delegate_mut().set_viewport_width(table_inner_w) {
                        t.refresh(cx);
                    }
                });
            }
        }
        let dither = self.dither_tex.clone();
        let ambient_accent = cx.theme().primary;
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds).filter(|_| self.snap.is_fresh());
        let rate = |i: usize| rates.map(|r| format::speed_with_base(r[i] as f64, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb).to_string()).unwrap_or_else(|| "—".into());
        let fresh = self.snap.is_fresh();
        let view_pal = cx.entity().clone();
        let view_close = cx.entity().clone();

        let telemetry_nav = [
            (StudioPage::Overview, "Live Monitor", IconName::Activity),
            (StudioPage::Activity, "Apps & Processes", IconName::Layers),
            (StudioPage::Hardware, "System & Health", IconName::Cpu),
            (StudioPage::History, "Usage History", IconName::CalendarDays),
            (StudioPage::ScreenTime, "Screen Time", IconName::Monitor),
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
            StudioPage::ScreenTime => "Screen Time",
            StudioPage::Diagnostics => "Network & Ping",
            StudioPage::Designer => "Pill Studio",
            StudioPage::Settings => "Preferences",
        };
        let status_label = if self.snap.iface_name.is_empty() || vw < 680.0 {
            if fresh { "Live".into() } else { "Standby".into() }
        } else {
            format!("{} · {}", if fresh { "Live" } else { "Standby" }, self.snap.iface_name)
        };
        let hdr_quota = self
            .quota_usage
            .iter()
            .max_by(|a, b| a.fraction().total_cmp(&b.fraction()))
            .filter(|u| u.fraction() >= 0.75);
        let hdr_today = if fresh {
            Some(format::bytes_with_unit(
                self.snap.today_rx + self.snap.today_tx,
                self.cfg.limits.decimal_gb,
            ))
        } else {
            None
        };

        let root_el = v_flex()
            .id("studio-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.palette_open
                    && this.pending_kill.is_some()
                    && ev.keystroke.key == "enter"
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                {
                    if let Some(target) = this.pending_kill.take() {
                        this.confirm_pending_kill(target, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    return;
                }
                if this.palette_open && this.pending_kill.is_some() && ev.keystroke.key == "escape" {
                    this.pending_kill = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.palette_open && this.palette_inspect.is_some() && ev.keystroke.key == "backspace" {
                    if this.pending_kill.is_some() {
                        this.pending_kill = None;
                    } else {
                        this.palette_inspect = None;
                        this.pending_palette_focus = true;
                    }
                    cx.notify();
                    return;
                }
                let mods = &ev.keystroke.modifiers;
                if ev.keystroke.key == "space"
                    && !mods.control
                    && !mods.alt
                    && !mods.platform
                    && !mods.shift
                {
                    let typing = this.palette_open
                        || this.activity_search.focus_handle(cx).is_focused(window)
                        || this.socket_search.focus_handle(cx).is_focused(window)
                        || this.ping_input.focus_handle(cx).is_focused(window)
                        || this.trace_input.focus_handle(cx).is_focused(window)
                        || this.custom_accent_hex.focus_handle(cx).is_focused(window)
                        || this.custom_secondary_hex.focus_handle(cx).is_focused(window)
                        || this.custom_surface_hex.focus_handle(cx).is_focused(window);
                    let focus_ok = window.focused(cx).is_none_or(|h| {
                        h == this.root_focus || h == this.activity_table.focus_handle(cx)
                    });
                    if !typing && focus_ok {
                        match this.page {
                            StudioPage::Overview => this.toggle_live_pause(cx),
                            StudioPage::Activity => this.toggle_activity_pause(cx),
                            _ => {}
                        }
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &QuitStudio, window, cx| {
                this.capture_window_bounds(window);
                this.persist_studio_ui_prefs();
                if !this.cfg.keep_background_on_close {
                    shutdown_all_processes();
                }
                cx.quit();
            }))
            .on_action(cx.listener(|this, _: &TogglePalette, _, cx| {
                this.toggle_palette(cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab1, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Overview, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab2, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Activity, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab3, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Hardware, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab4, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::History, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab5, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Diagnostics, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab6, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Designer, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab7, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Settings, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab8, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::ScreenTime, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                if this.page == StudioPage::Diagnostics {
                    this.pending_search_focus = Some(StudioPage::Diagnostics);
                } else {
                    if this.page != StudioPage::Activity {
                        this.navigate_to_page(StudioPage::Activity, cx);
                    }
                    this.pending_search_focus = Some(StudioPage::Activity);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseHud, window, cx| {
                if this.pending_kill.is_some() {
                    this.pending_kill = None;
                    cx.notify();
                } else if this.palette_open {
                    if this.palette_inspect.is_some() {
                        this.palette_inspect = None;
                        this.pending_palette_focus = true;
                        cx.notify();
                    } else {
                        this.close_palette(cx);
                    }
                } else if this.confirm_clear_history || this.confirm_clear_context_history || this.confirm_reset_defaults {
                    this.confirm_clear_history = false;
                    this.confirm_clear_context_history = false;
                    this.confirm_reset_defaults = false;
                    cx.notify();
                } else if this.selected_pid.is_some()
                    || this.selected_service.is_some()
                    || this.selected_app_group.is_some()
                    || this.selected_socket.is_some()
                    || this.pinned_spike.is_some()
                    || this.hist_pinned_hour.is_some()
                    || this.st_pinned_hour.is_some()
                {
                    this.selected_pid = None;
                    this.selected_service = None;
                    this.selected_app_group = None;
                    this.selected_socket = None;
                    this.pinned_spike = None;
                    this.hist_pinned_hour = None;
                    this.st_pinned_hour = None;
                    this.activity_table.update(cx, |t, cx| t.clear_selection(cx));
                    cx.notify();
                } else if this.page == StudioPage::Activity && !this.activity_search.read(cx).value().is_empty() {
                    this.activity_search.update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    this.activity_table.update(cx, |t, cx| {
                        if t.delegate_mut().set_filter(String::new()) {
                            t.refresh(cx);
                        } else {
                            cx.notify();
                        }
                    });
                    window.focus(&this.root_focus, cx);
                    cx.notify();
                } else if this.page == StudioPage::Diagnostics && !this.socket_search.read(cx).value().is_empty() {
                    this.socket_search.update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    window.focus(&this.root_focus, cx);
                    cx.notify();
                }
            }))
            // Responsive TitleBar (Wordmark + Breadcrumb + Clickable Live Telemetry pills + Command Palette trigger)
            .child(
                TitleBar::new()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .gap_2()
                            .items_center()
                            .h_full()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .flex_shrink_0()
                                    .child("OmniMeter"),
                            )
                            .when(vw >= 480.0, |bar| {
                                bar.child(
                                    div()
                                        .w(px(1.))
                                        .h(px(12.))
                                        .bg(cx.theme().border.opacity(0.75))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(page_title),
                                )
                            })
                            .when(vw >= 420.0, |bar| {
                                let net_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                let hover_bg = cx.theme().secondary_hover;
                                bar.child(
                                    h_flex()
                                        .id("hdr-net-status")
                                        .flex_shrink_0()
                                        .h(px(20.))
                                        .px_2()
                                        .gap_1p5()
                                        .items_center()
                                        .rounded_full()
                                        .bg(cx.theme().secondary.opacity(0.55))
                                        .border_1()
                                        .border_color(cx.theme().border.opacity(0.55))
                                        .hover(move |s| {
                                            s.bg(hover_bg)
                                                .border_color(net_col.opacity(0.55))
                                        })
                                        .cursor_pointer()
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Click to inspect Network & Ping").build(window, cx)
                                        })
                                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate_to_page(StudioPage::Diagnostics, cx);
                                            cx.notify();
                                        }))
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(net_col))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_medium()
                                                .text_color(cx.theme().foreground)
                                                .child(status_label),
                                        ),
                                )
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
                            .when(vw >= 1040.0 && (hdr_quota.is_some() || hdr_today.is_some()), |mut bar| {
                                if let Some(q) = hdr_quota {
                                    let pct = (q.fraction() * 100.0).clamp(0.0, 999.0);
                                    let q_col = if pct >= 95.0 { cx.theme().red } else { cx.theme().yellow };
                                    bar = bar.child(
                                        h_flex()
                                            .id("hdr-quota-pill")
                                            .h(px(22.))
                                            .px_2()
                                            .gap_1()
                                            .items_center()
                                            .rounded_md()
                                            .bg(q_col.opacity(0.14))
                                            .border_1()
                                            .border_color(q_col.opacity(0.45))
                                            .hover(move |s| s.bg(q_col.opacity(0.22)))
                                            .cursor_pointer()
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Data quota warning · Click for Data limits")
                                                    .build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_section = pages::SettingsSection::Quotas;
                                                this.navigate_to_page(StudioPage::Settings, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_features(tabular_nums())
                                                    .font_semibold()
                                                    .text_color(q_col)
                                                    .child(format!("Quota {pct:.0}%")),
                                            ),
                                    );
                                }
                                if let Some(today) = hdr_today {
                                    bar = bar.child(
                                        h_flex()
                                            .id("hdr-today-pill")
                                            .h(px(22.))
                                            .px_2()
                                            .items_center()
                                            .rounded_md()
                                            .bg(cx.theme().secondary.opacity(0.45))
                                            .border_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .cursor_pointer()
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Today's cumulative transfer · Click for Usage History")
                                                    .build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::History, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_features(tabular_nums())
                                                    .font_medium()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!("Today {today}")),
                                            ),
                                    );
                                }
                                if fresh && (self.snap.screen.focus_active || self.snap.screen.today_secs > 0) {
                                    let (screen_lbl, screen_col) = if self.snap.screen.focus_active {
                                        (
                                            format!("Focus {}", format::countdown_secs(self.snap.screen.focus_remaining_secs)),
                                            cx.theme().green,
                                        )
                                    } else {
                                        (
                                            format!("Screen {}", format::duration_compact(self.snap.screen.today_secs)),
                                            cx.theme().muted_foreground,
                                        )
                                    };
                                    bar = bar.child(
                                        h_flex()
                                            .id("hdr-screen-pill")
                                            .h(px(22.))
                                            .px_2()
                                            .items_center()
                                            .rounded_md()
                                            .bg(cx.theme().secondary.opacity(0.45))
                                            .border_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .cursor_pointer()
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Today's active Screen Time & Focus · Click for Screen Time")
                                                    .build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::ScreenTime, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_features(tabular_nums())
                                                    .font_medium()
                                                    .text_color(screen_col)
                                                    .child(screen_lbl),
                                            ),
                                    );
                                }
                                bar
                            })
                            .child(
                                Button::new("hdr-hud")
                                    .outline()
                                    .small()
                                    .icon(IconName::Search)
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
                        let sidebar_w = studio_sidebar_width(t);
                        let label_alpha = ((t - 0.22) / 0.78).clamp(0.0, 1.0);
                        let collapsed_pill_alpha = (1.0 - t * 1.35).clamp(0.0, 1.0);
                        let show_labels = t > 0.16;
                        // Size sidebar rhythm from actual remaining vertical space so collapsed mode
                        // does not over-crush icons at 520px and tall windows never stretch an empty void.
                        let est_footer_h = if t < 0.72 {
                            46.0
                        } else if self.page != StudioPage::Overview {
                            128.0
                        } else {
                            96.0
                        };
                        let nav_budget = (vh - 42.0 - est_footer_h).max(200.0);
                        let compact_h = nav_budget < 420.0;
                        let tight_h = nav_budget < 365.0;
                        let compact_footer = vh < 600.0;
                        let nav_item_h = if tight_h { 31.0 } else if compact_h { 35.0 } else { 40.0 };
                        let nav_hdr_h = if tight_h { 16.0 } else if compact_h { 18.0 } else { 24.0 };
                        let nav_gap = if tight_h { 2.0 } else if compact_h { 3.0 } else { 4.0 };
                        let nav_py = if tight_h { 6.0 } else if compact_h { 8.0 } else { 10.0 };
                        let nav_div_py = if tight_h { 3.0 } else if compact_h { 4.0 } else { 7.0 };
                        let render_group = |title: &'static str,
                                            items: Vec<(StudioPage, &'static str, IconName)>,
                                            cx: &mut Context<Self>| {
                            v_flex()
                                .w_full()
                                .gap(px(nav_gap))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .h(px(nav_hdr_h))
                                        .items_center()
                                        .when(show_labels, |h| {
                                            h.px(px(10.)).child(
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
                                        .focusable()
                                        .tab_stop(true)
                                        .focus_visible({
                                            let ring = cx.theme().ring;
                                            move |style| style.border_color(ring)
                                        })
                                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                                this.nav_return = None;
                                                this.navigate_to_page(pg, cx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }))
                                        .cursor_pointer()
                                        .w_full()
                                        .h(px(nav_item_h))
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
                                            this.nav_return = None;
                                            this.navigate_to_page(pg, cx);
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
                                                            .h(px(if tight_h { 14. } else { 16. }))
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
                                                    .text_sm()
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
                            .py(px(nav_py))
                            .bg(cx.theme().sidebar)
                            .border_r_1()
                            .border_color(cx.theme().sidebar_border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(if compact_h { 28. } else { 36. }))
                                    .mb(px(if compact_h { 2. } else { 6. }))
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_between()
                                    .overflow_hidden()
                                    .when(show_labels, |h| {
                                        h.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .pl(px(10.))
                                                .text_size(px(11.))
                                                .font_semibold()
                                                .text_color(cx.theme().muted_foreground.opacity(label_alpha))
                                                .whitespace_nowrap()
                                                .truncate()
                                                .child("WORKSPACE"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .when(!show_labels, |d| d.w(px(40.)))
                                            .when(show_labels, |d| d.w(px(32.)))
                                            .h(px(if compact_h { 28. } else { 32. }))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                SidebarToggleButton::new()
                                                    .collapsed(compact_sidebar)
                                                    .accessibility_label(if compact_sidebar {
                                                        "Expand navigation sidebar"
                                                    } else {
                                                        "Collapse navigation sidebar"
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.sidebar_collapsed = !this.sidebar_collapsed;
                                                        this.cfg.studio_sidebar_collapsed = this.sidebar_collapsed;
                                                        this.persist_studio_ui_prefs();
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .id("omni-nav-scroll")
                                    .w_full()
                                    .flex_shrink(1.0)
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .restrict_scroll_to_axis()
                                    .on_scroll(|_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(render_group("Monitoring", telemetry_nav.to_vec(), cx))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .px(px(10.))
                                            .py(px(nav_div_py))
                                            .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.45))),
                                    )
                                    .child(render_group("Studio", studio_nav.to_vec(), cx)),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .flex_shrink_0()
                                    .px(px(10.))
                                    .pt(px(nav_div_py + 2.0))
                                    .pb(px(nav_div_py))
                                    .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.45))),
                            )
                            .child(if t < 0.72 {
                                let orb_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                div()
                                    .id("rail-status-orb")
                                    .opacity(((0.72 - t) / 0.22).clamp(0.0, 1.0))
                                    .flex_shrink_0()
                                    .mt(px(2.))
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
                                        this.navigate_to_page(StudioPage::Diagnostics, cx);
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
                                    .flex_shrink_0()
                                    .mt(px(2.))
                                    .when(compact_footer, |c| c.px_2().py_1p5().gap_1())
                                    .when(!compact_footer, |c| c.p_2p5().gap_2())
                                    .rounded_xl()
                                    .opacity(card_alpha)
                                    .bg(cx.theme().muted)
                                    .border_1()
                                    .border_color(cx.theme().border.opacity(0.75 * card_alpha))
                                    .child(
                                        h_flex()
                                            .id("rail-diag-btn")
                                            .cursor_pointer()
                                            .rounded_md()
                                            .px_1()
                                            .py_0p5()
                                            .pb_1p5()
                                            .border_b_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Open Network & Ping").build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::Diagnostics, cx);
                                                cx.notify();
                                            }))
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(sync_col))
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(if fresh { "Live telemetry" } else { "Standby" })),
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
                                                    .child({
                                                        if !fresh {
                                                            "—".into()
                                                        } else {
                                                            match omnimeter_ipc::shm::TelemetrySample::recent_ping_for_target(&self.snap.samples, &self.cfg.ping_target, 2) {
                                                                Some((ms, 0)) => format::latency(ms),
                                                                Some((ms, missed)) => format!("{} · {missed}m", format::latency(ms)),
                                                                None => "—".into(),
                                                            }
                                                        }
                                                    }),
                                            ),
                                    )
                                    .when(self.page != StudioPage::Overview, |card| {
                                        card.child(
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
                                    })
                                    .child(
                                        h_flex()
                                            .id("rail-hist-btn")
                                            .cursor_pointer()
                                            .rounded_md()
                                            .px_1()
                                            .py_0p5()
                                            .pt_1p5()
                                            .border_t_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Open Usage History").build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::History, cx);
                                                cx.notify();
                                            }))
                                            .justify_between()
                                            .gap_1p5()
                                            .text_size(px(10.5))
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(div().truncate().child(if fresh { format!("Day {}", format::bytes_with_unit(self.snap.today_rx + self.snap.today_tx, self.cfg.limits.decimal_gb)) } else { "Day —".into() }))
                                            .child(div().truncate().child(if fresh { format!("Mo {}", format::bytes_with_unit(self.snap.month_rx + self.snap.month_tx, self.cfg.limits.decimal_gb)) } else { "Mo —".into() })),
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
                            .map(|host| {
                                host.child(
                                    v_flex().size_full()
                                        .when_some(self.nav_return_banner(content_width, cx), |host, bar| host.child(bar))
                                        .when(self.page == StudioPage::History, |host| host.child(self.render_history_period_bar(content_width, cx)))
                                        .when(self.page == StudioPage::ScreenTime, |host| host.child(self.render_screen_period_bar(content_width, cx)))
                                        .child(div()
                                        .id("studio-scroll")
                                        .w_full().flex_1().min_h_0()
                                        .track_scroll(&self.scroll.handle)
                                        .overflow_y_scroll()
                                        .restrict_scroll_to_axis()
                                        .child(
                                            div()
                                                .w_full()
                                                .min_h_full()
                                                .opacity(panel_opacity)
                                                .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                                                    if this.should_animate() {
                                                        this.scroll.on_wheel(ev, window, cx, |s| &mut s.scroll);
                                                    }
                                                }))
                                                .map(|this| match self.page {
                                                    StudioPage::Overview if !fresh => this.child(
                                                        v_flex()
                                                            .w_full()
                                                            .min_h(px(460.))
                                                            .items_center()
                                                            .justify_center()
                                                            .p_6()
                                                            .child(
                                                                hairline_panel(cx)
                                                                    .p_6()
                                                                    .gap_4()
                                                                    .w_full()
                                                                    .max_w(px(520.))
                                                                    .items_start()
                                                                    .child(accent_icon(IconName::Activity, cx.theme().yellow, 42.0))
                                                                    .child(div().text_2xl().font_semibold().child(if self.snap.samples.is_empty() { "Waiting for telemetry" } else { "Telemetry interrupted" }))
                                                                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child("Studio will resume live readings when the agent publishes a sample."))
                                                                    .child(h_flex().gap_2().flex_wrap()
                                                                        .child(Button::new("offline-start").primary().small().label("Start agent")
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.launch_agent();
                                                                                cx.notify();
                                                                            })))
                                                                        .child(Button::new("offline-history").outline().small().label("View usage history")
                                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                                            this.navigate_to_page(StudioPage::History, cx);
                                                                            cx.notify();
                                                                        })))),
                                                            ),
                                                    ),
                                                    StudioPage::Overview => this.child(self.render_overview(content_width, cx)),
                                                    StudioPage::Activity => this.child(self.render_activity(content_width, vh, cx)),
                                                    StudioPage::Hardware => this.child(self.render_hardware(content_width, cx)),
                                                    StudioPage::History => this.child(self.render_history(content_width, cx)),
                                                    StudioPage::ScreenTime => this.child(self.render_screentime(content_width, cx)),
                                                    StudioPage::Diagnostics => this.child(self.render_diagnostics(content_width, cx)),
                                                    StudioPage::Designer => this.child(self.render_designer(content_width, cx)),
                                                    StudioPage::Settings => this.child(self.render_settings(content_width, cx)),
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
                                ))
                            }),
                    ),
            )
            // Global In-Window Command Palette Modal Overlay (Smooth fade/slide open & close; Ctrl+K, Esc, backdrop, or [X])
            .when(self.palette_open || self.palette_t > 0.01, |root| {
                let t = self.palette_t.clamp(0.0, 1.0);
                let ease = t * t * (3.0 - 2.0 * t);
                let (pref_w, pref_h) = self.cfg.palette_dimensions(true);
                let top_pad = if vh < 620.0 { 42.0 } else { 58.0 };
                let modal_w = pref_w.min((vw - 24.0).max(340.0)).max(340.0);
                let modal_h = pref_h.min((vh - top_pad - 12.0).max(280.0)).max(280.0);
                let view_insp = cx.entity().clone();
                let view_query = cx.entity().clone();
                root.child(
                    div()
                        .id("palette-backdrop")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .bg(cx.theme().background.opacity(0.68 * ease))
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(top_pad + 8.0 * (1.0 - ease)))
                        .child(
                            div()
                                .id("palette-dialog-box")
                                .w(px(modal_w))
                                .h(px(modal_h))
                                .opacity(ease.max(0.02))
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    if this.palette_open {
                                        this.close_palette(cx);
                                    }
                                }))
                                .child(build_palette_panel(
                                    PalettePanelData {
                                        cmd_state: &self.palette_cmd,
                                        snap: &self.snap,
                                        cfg: &self.cfg,
                                        app_groups: &self.app_groups,
                                        procs: &self.proc_snapshot,
                                        svcs: &self.svc_snapshot,
                                        inspect: self.palette_inspect.as_ref(),
                                        pending_kill: self.pending_kill.as_ref(),
                                        icon_cache: &self.icon_cache,
                                        status_msg: self.status_toast.as_deref(),
                                        status_is_err: self.status_is_err,
                                        list_max_h: (modal_h - 154.0).max(180.0),
                                    },
                                    move |act, window, cx| {
                                        view_pal.update(cx, |this, cx| this.handle_palette_confirm(act, window, cx));
                                    },
                                    Rc::new(move |cmd, window, cx| {
                                        view_insp.update(cx, |this, cx| this.handle_palette_inspect_cmd(cmd, window, cx));
                                    }),
                                    move |cx| {
                                        view_query.update(cx, |this, cx| {
                                            this.pending_kill = None;
                                            cx.notify();
                                        });
                                    },
                                    move |_, cx| {
                                        view_close.update(cx, |this, cx| this.close_palette(cx));
                                    },
                                    cx,
                                )),
                        ),
                )
            })
            .when(latest.storage_status != 0, |root| root.child(
                div().px_4().py_2().text_sm().text_color(cx.theme().red)
                    .child(if latest.storage_status == 2 {
                        "History storage unavailable. History recording is paused until space or access is restored."
                    } else if latest.storage_status == 3 {
                        "Some history records need recovery. New history is saving. See the .pending folder in the data directory."
                    } else {
                        "History writes are pending. OmniMeter is retrying storage."
                    })
            ))
            // Clean Status Notification Bar (suppressed while Command Palette modal shows its own inline banner)
            .when_some(self.visible_toast.clone(), |this, (msg, is_error)| {
                let accent_col = if is_error { cx.theme().red } else { cx.theme().green };
                let badge_icon = if is_error { IconName::TriangleAlert } else { IconName::Check };
                this.child(
                    div().h(px(40.0 * self.toast_reveal)).flex_shrink_0().overflow_hidden()
                    .child(h_flex()
                        .h(px(40.0))
                        .opacity(self.toast_reveal)
                        .px_4()
                        .gap_3()
                        .justify_between()
                        .items_center()
                        .border_t_1()
                        .border_color(if is_error { cx.theme().red.opacity(0.35) } else { cx.theme().border })
                        .bg(cx.theme().sidebar)
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .size(px(20.))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(accent_col.opacity(0.16))
                                        .child(Icon::new(badge_icon).size(px(12.)).text_color(accent_col)),
                                )
                                .child(if msg.ends_with("...") || msg.ends_with('…') {
                                    div().flex_1().min_w_0().truncate().child(msg).into_any_element()
                                } else {
                                    gpui_kit::component::live_region::LiveRegion::new("studio-status-message", msg)
                                        .flex_1().min_w_0().truncate().into_any_element()
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_shrink_0()
                                .when(!is_error && self.toast_open_folder.is_some(), |row| {
                                    let folder_path = self.toast_open_folder.clone().unwrap();
                                    row.child(
                                        Button::new("toast-open-folder")
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::FolderOpen)
                                            .label("Open Folder")
                                            .on_click(cx.listener(move |_, _, _, _| {
                                                let arg = format!("/select,{}", folder_path.display());
                                                let _ = std::process::Command::new("explorer.exe")
                                                    .arg(arg)
                                                    .spawn();
                                            })),
                                    )
                                })
                                .child(Button::new("toast-close").outline().xsmall().label("Dismiss").on_click(cx.listener(|this, _, _, cx| {
                                    this.status_toast = None;
                                    this.status_is_err = false;
                                    this.toast_open_folder = None;
                                    this.toast_seen_msg = None;
                                    this.toast_expires_at = None;
                                    cx.notify();
                                }))),
                        )),
                )
            });
        self.last_render_ms = render_started.elapsed().as_secs_f32() * 1000.0;
        root_el
    }
}

fn window_hwnd(window: &Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return None };
    Some(HWND(handle.hwnd.get() as *mut _))
}

fn hwnd_is_hidden_or_minimized(hwnd_raw: Option<isize>) -> bool {
    let Some(raw) = hwnd_raw else { return false };
    let hwnd = HWND(raw as *mut _);
    unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() }
}

fn restore_studio_hwnd(hwnd_raw: Option<isize>) {
    let Some(raw) = hwnd_raw else { return };
    let hwnd = HWND(raw as *mut _);
    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

fn window_restore_rect(window: &Window) -> Option<(i32, i32, i32, i32)> {
    let b = window.window_bounds().get_bounds();
    let w = f32::from(b.size.width).round() as i32;
    let h = f32::from(b.size.height).round() as i32;
    if w < 640 || h < 520 {
        return None;
    }
    Some((
        f32::from(b.origin.x).round() as i32,
        f32::from(b.origin.y).round() as i32,
        w,
        h,
    ))
}

fn clamp_rect_to_displays(
    saved: (i32, i32, i32, i32),
    displays: &[(i32, i32, i32, i32)],
) -> Option<(i32, i32, i32, i32)> {
    let (sx, sy, sw, sh) = saved;
    if sw < 320 || sh < 240 || displays.is_empty() {
        return None;
    }
    let sx2 = sx.saturating_add(sw);
    let sy2 = sy.saturating_add(sh);
    let cx = sx + sw / 2;
    let cy = sy + sh / 2;
    let target = displays
        .iter()
        .copied()
        .max_by_key(|&(dx, dy, dw, dh)| {
            let ix = (sx2.min(dx + dw) - sx.max(dx)).max(0) as i64;
            let iy = (sy2.min(dy + dh) - sy.max(dy)).max(0) as i64;
            let area = ix * iy;
            let dcx = (cx - (dx + dw / 2)) as i64;
            let dcy = (cy - (dy + dh / 2)) as i64;
            let dist_sq = dcx * dcx + dcy * dcy;
            (area > 0, area, -dist_sq)
        })?;
    let (vx, vy, vw, vh) = target;
    let min_w = vw.min(640);
    let min_h = vh.min(520);
    let w = sw.clamp(min_w, vw);
    let h = sh.clamp(min_h, vh);
    let x = sx.clamp(vx, vx.saturating_add((vw - w).max(0)));
    let y = sy.clamp(vy, vy.saturating_add((vh - h).max(0)));
    Some((x, y, w, h))
}

fn restored_studio_bounds(saved: Option<(i32, i32, i32, i32)>, cx: &App) -> WindowBounds {
    if let Some(rect) = saved {
        let displays: Vec<(i32, i32, i32, i32)> = cx
            .displays()
            .into_iter()
            .map(|d| {
                let b = d.visible_bounds();
                (
                    f32::from(b.origin.x).round() as i32,
                    f32::from(b.origin.y).round() as i32,
                    f32::from(b.size.width).round() as i32,
                    f32::from(b.size.height).round() as i32,
                )
            })
            .filter(|(_, _, w, h)| *w >= 320 && *h >= 240)
            .collect();
        if let Some((x, y, w, h)) = clamp_rect_to_displays(rect, &displays) {
            return WindowBounds::Windowed(Bounds::new(
                Point::new(px(x as f32), px(y as f32)),
                size(px(w as f32), px(h as f32)),
            ));
        }
    }
    WindowBounds::centered(None, size(px(1240.), px(820.)), cx)
}

fn set_windows_icon(window: &Window) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED,
        SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON,
    };

    let Some(hwnd) = window_hwnd(window) else { return };
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (slot, x, y) in [(ICON_SMALL, SM_CXSMICON, SM_CYSMICON), (ICON_BIG, SM_CXICON, SM_CYICON)] {
            // Integer resource ID 1 is the shared icon embedded in all OmniMeter executables.
            let resource = PCWSTR(std::ptr::without_provenance(1));
            if let Ok(icon) = LoadImageW(module, resource, IMAGE_ICON,
                GetSystemMetricsForDpi(x, dpi), GetSystemMetricsForDpi(y, dpi), LR_SHARED)
            {
                SendMessageW(hwnd, WM_SETICON, WPARAM(slot as usize), LPARAM(icon.0 as isize));
            }
        }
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
        omnimeter_ipc::locking::SharedLock::new(&format!("Local\\OmniMeter.Studio{}",omnimeter_ipc::instance_suffix()))
    } else { None };
    let _instance_guard = if !is_hud {
        let Some(lock)=instance_lock.as_ref() else {
            omnimeter_core::sys::log("Could not open Studio instance lock");
            return;
        };
        match lock.acquire() {
            Some(guard)=>Some(guard),
            None=>{
                for _ in 0..20 {
                    if control::request_studio_target(&initial_req).is_ok_and(|r| r.ok) { return; }
                    std::thread::sleep(Duration::from_millis(100));
                }
                omnimeter_core::sys::log("Existing Studio did not accept navigation");
                return;
            }
        }
    } else { None };
    if !is_hud {
        control::spawn_studio_target_server(|req| {
            match STUDIO_NAVIGATION.lock() {
                Ok(mut pending) => {
                    *pending = Some(req);
                    control::ControlReply::ok("Studio navigation requested")
                }
                Err(_) => control::ControlReply::err("Studio navigation unavailable"),
            }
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
                    close_view.update(cx, |view, cx| view.start_close(window, cx)).is_err()
                });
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

fn local_hour_bounds(day: NaiveDate, hour: u32) -> Option<(i64, i64)> {
    let local = Local.from_local_datetime(&day.and_hms_opt(hour.min(23), 0, 0)?);
    let first = local.earliest()?;
    Some((
        first.timestamp(),
        local.latest().unwrap_or(first).timestamp(),
    ))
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

fn query_hour_apps(day: NaiveDate, hour: u32, exclude_lan: bool) -> Vec<AppHistoryRow> {
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return Vec::new();
    };
    query_hour_apps_from_conn(&db, day, hour, exclude_lan)
}

fn load_today_app_map(exclude_lan: bool) -> HashMap<String, (u64, u64)> {
    let mut map: HashMap<String, (u64, u64)> = HashMap::new();
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return map;
    };
    let k = tsdb::day_key(Local::now().date_naive());
    for app in tsdb::apps_between(&db, &k, &k) {
        let (rx, tx) = if exclude_lan { (app.wan_rx, app.wan_tx) } else { (app.rx, app.tx) };
        if rx + tx == 0 {
            continue;
        }
        let path = crate::app_icons::dos_device_path(&app.key).unwrap_or(app.key);
        let key = path.to_lowercase();
        map.entry(key).and_modify(|e| { e.0 += rx; e.1 += tx; }).or_insert((rx, tx));
    }
    map
}

fn load_today_app_focus_map() -> HashMap<String, u64> {
    let mut map: HashMap<String, u64> = HashMap::new();
    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
        return map;
    };
    let k = tsdb::day_key(Local::now().date_naive());
    for (raw_key, secs) in tsdb::today_app_focus_map(&db, &k) {
        if secs == 0 {
            continue;
        }
        let path = crate::app_icons::dos_device_path(&raw_key).unwrap_or(raw_key);
        map.entry(path.to_lowercase()).and_modify(|e| *e += secs).or_insert(secs);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::{build_app_groups, clamp_rect_to_displays, ActivityTabMode, ActivityTable, ProcessEntry};
    use crate::app_icons::AppIconCache;
    use std::cell::RefCell;
    use std::rc::Rc;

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

    #[test]
    fn activity_table_preserves_resized_column_widths_across_tabs() {
        let cache = Rc::new(RefCell::new(AppIconCache::default()));
        let mut table = ActivityTable::new(cache);
        assert_eq!(table.columns.len(), 7);
        table.set_mode(ActivityTabMode::ByApp);
        assert_eq!(table.columns.len(), 9);
        table.save_column_widths(&[325.0, 80.0, 110.0, 105.0, 115.0, 170.0, 120.0, 100.0, 95.0]);

        table.set_mode(ActivityTabMode::Services);
        assert_eq!(table.columns.len(), 4);
        table.save_column_widths(&[360.0, 240.0, 120.0, 96.0]);

        table.set_mode(ActivityTabMode::ByApp);
        assert_eq!(table.columns[0].width.as_f32(), 325.0);
        assert_eq!(table.columns[5].width.as_f32(), 170.0);
        assert_eq!(table.columns[6].width.as_f32(), 120.0);
        assert_eq!(table.columns[8].width.as_f32(), 95.0);

        table.set_mode(ActivityTabMode::Services);
        assert_eq!(table.columns[0].width.as_f32(), 360.0);
        assert_eq!(table.columns[1].width.as_f32(), 240.0);
    }

    #[test]
    fn activity_table_auto_fits_columns_to_items_and_viewport() {
        let cache = Rc::new(RefCell::new(AppIconCache::default()));
        let mut table = ActivityTable::new(cache);
        let procs = vec![
            ProcessEntry {
                pid: 4201,
                parent_pid: 1,
                name: "language_server_windows_x64.exe".into(),
                path: r"C:\Apps\language_server_windows_x64.exe".into(),
                threads: 24,
                ram_bytes: 540 * 1_048_576,
                private_bytes: 540 * 1_048_576,
                cpu_pct: 14.8,
                down_bps: 1_240_000.0,
                up_bps: 420_000.0,
                disk_read_bps: 22_600_000.0,
                disk_write_bps: 0.0,
            },
            ProcessEntry {
                pid: 4202,
                parent_pid: 1,
                name: "language_server_windows_x64.exe".into(),
                path: r"C:\Apps\language_server_windows_x64.exe".into(),
                threads: 12,
                ram_bytes: 210 * 1_048_576,
                private_bytes: 210 * 1_048_576,
                cpu_pct: 2.1,
                down_bps: 0.0,
                up_bps: 0.0,
                disk_read_bps: 0.0,
                disk_write_bps: 0.0,
            },
        ];
        let groups = build_app_groups(&procs);
        table.today_app_bytes.insert(
            r"c:\apps\language_server_windows_x64.exe".into(),
            (847 * 1_048_576, 2_700 * 1_048_576),
        );
        table.today_app_focus.insert(r"c:\apps\language_server_windows_x64.exe".into(), 3665);
        table.set_viewport_width(1100.0);
        table.set_data(procs, groups, Vec::new());

        // Process tab fills the full 1100px viewport via expanded Application / Process column.
        let proc_sum: f32 = table.columns.iter().map(|c| c.width.as_f32()).sum();
        assert!((proc_sum - 1100.0).abs() <= 2.0, "expected full width, got {proc_sum}");
        assert!(table.columns[0].width.as_f32() >= 340.0);
        assert!(table.columns[1].width.as_f32() >= 76.0);

        // ByApp tab gives Today, Screen Time, and Instances enough width for multi-unit strings without truncation.
        table.set_mode(ActivityTabMode::ByApp);
        assert!(table.columns[5].width.as_f32() >= 188.0);
        assert!(table.columns[6].width.as_f32() >= 104.0);
        assert!(table.columns[8].width.as_f32() >= 112.0);
        assert_eq!(
            table.selection_row(None, Some("language_server_windows_x64.exe"), None),
            Some(0)
        );
        table.set_mode(ActivityTabMode::AllProcesses);
        assert_eq!(table.selection_row(Some(4202), None, None), Some(1));
    }
}
