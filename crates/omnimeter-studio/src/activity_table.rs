use crate::app_icons::AppIconCache;
use crate::brand::{studio_app_icon, tabular_nums};
use crate::hud::AppGroupSummary;
use crate::meta_chip;
use gpui_kit::assets::IconName;
use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui_kit::component::{h_flex, ActiveTheme, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, IntoElement, ParentElement, Pixels, Styled, Window};
use omnimeter_core::format;
use omnimeter_sensors::processes::{ProcessEntry, ServiceEntry, ServiceState};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct ChartPoint {
    pub(crate) ts_ms: i64,
    pub(crate) t: String,
    pub(crate) down_mb: f64,
    pub(crate) up_mb: f64,
    pub(crate) cpu_pct: f64,
    pub(crate) gpu_pct: f64,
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
    pub(crate) measured_pids: std::collections::HashSet<u32>,
    pub(crate) capture_live: bool,
    pub(crate) unit: format::UnitMode,
    pub(crate) decimals: format::Decimals,
    pub(crate) decimal_gb: bool,
    pub(crate) mode: ActivityTabMode,
    pub(crate) all_procs: Vec<ProcessEntry>,
    pub(crate) procs: Vec<ProcessEntry>,
    pub(crate) all_groups: Vec<AppGroupSummary>,
    pub(crate) groups: Vec<AppGroupSummary>,
    pub(crate) all_svcs: Vec<ServiceEntry>,
    pub(crate) svcs: Vec<ServiceEntry>,
    pub(crate) today_app_bytes: HashMap<String, (u64, u64)>,
    pub(crate) today_app_focus: HashMap<String, u64>,
    pub(crate) filter: String,
    pub(crate) columns: Vec<Column>,
    pub(crate) col_widths: HashMap<String, f32>,
    pub(crate) auto_widths: HashMap<String, f32>,
    pub(crate) viewport_w: f32,
    pub(crate) sort_col: AppSortCol,
    pub(crate) sort_dir: ColumnSort,
    pub(crate) col_mask: u16,
    pub(crate) icon_cache: Rc<RefCell<AppIconCache>>,
}

impl ActivityTable {
    pub(crate) fn mode_bucket(mode: ActivityTabMode) -> &'static str {
        match mode {
            ActivityTabMode::ByApp => "g",
            ActivityTabMode::Services => "s",
            _ => "p",
        }
    }

    pub(crate) fn est_text_px(text: &str, px_per_char: f32) -> f32 {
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

    pub(crate) fn column_inner_px(&self, col_ix: usize) -> Option<f32> {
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
                    let s = format::speed_with_base(
                        g.down_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "up") => {
                for g in &self.groups {
                    let s = format::speed_with_base(
                        g.up_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (ActivityTabMode::ByApp, "disk") => {
                for g in &self.groups {
                    let s = format::speed_with_base(
                        g.disk_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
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
                    max_w = max_w.max(Self::est_text_px(
                        &format::bytes_with_unit(g.total_ram, self.decimal_gb),
                        8.2,
                    ));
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
                    let s = format::speed_with_base(
                        p.down_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "up") => {
                for p in &self.procs {
                    let s = format::speed_with_base(
                        p.up_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "disk") => {
                for p in &self.procs {
                    let s = format::speed_with_base(
                        (p.disk_read_bps + p.disk_write_bps).max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
                    max_w = max_w.max(Self::est_text_px(&s, 8.2));
                }
            }
            (_, "ram") => {
                for p in &self.procs {
                    max_w = max_w.max(Self::est_text_px(
                        &format::bytes_with_unit(p.ram_bytes, self.decimal_gb),
                        8.2,
                    ));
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

    pub(crate) fn specs_for_mode_masked(
        mode: ActivityTabMode,
        col_mask: u16,
    ) -> Vec<(&'static str, &'static str, f32, f32)> {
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
        let has = |bit: u16| (col_mask & bit) != 0;
        let mut specs = vec![(
            "app",
            if grouped {
                "Application"
            } else {
                "Application / Process"
            },
            if grouped { 154.0 } else { 210.0 },
            560.0,
        )];
        if has(crate::ACT_COL_CPU) {
            specs.push(("cpu", "CPU", if grouped { 72.0 } else { 76.0 }, 96.0));
        }
        if has(crate::ACT_COL_DOWN) {
            specs.push(("down", "Down/s", if grouped { 78.0 } else { 96.0 }, 142.0));
        }
        if has(crate::ACT_COL_UP) {
            specs.push(("up", "Up/s", if grouped { 78.0 } else { 96.0 }, 142.0));
        }
        if has(crate::ACT_COL_DISK) {
            specs.push((
                "disk",
                "Process I/O",
                if grouped { 92.0 } else { 106.0 },
                148.0,
            ));
        }
        if grouped && has(crate::ACT_COL_TODAY) {
            specs.push(("today", "App today ↓ / ↑", 188.0, 245.0));
        }
        if grouped && has(crate::ACT_COL_SCREEN) {
            specs.push(("screen", "Screen time", 112.0, 152.0));
        }
        if has(crate::ACT_COL_RAM) {
            specs.push(("ram", "Memory", if grouped { 80.0 } else { 96.0 }, 128.0));
        }
        if has(crate::ACT_COL_PID) {
            specs.push((
                "pid",
                if grouped { "Instances" } else { "PID" },
                if grouped { 112.0 } else { 82.0 },
                if grouped { 140.0 } else { 112.0 },
            ));
        }
        specs
    }

    pub(crate) fn build_columns(
        mode: ActivityTabMode,
        saved_widths: &HashMap<String, f32>,
    ) -> Vec<Column> {
        Self::build_columns_masked(mode, crate::ACT_COL_ALL, saved_widths)
    }

    pub(crate) fn build_columns_masked(
        mode: ActivityTabMode,
        col_mask: u16,
        saved_widths: &HashMap<String, f32>,
    ) -> Vec<Column> {
        Self::specs_for_mode_masked(mode, col_mask)
            .into_iter()
            .map(|(key, title, def_w, _)| {
                let w = saved_widths.get(key).copied().unwrap_or(def_w).max(40.0);
                Column::new(key, title).width(w).sortable()
            })
            .collect()
    }

    pub(crate) fn recompute_columns(&mut self) -> bool {
        let specs = Self::specs_for_mode_masked(self.mode, self.col_mask);
        let bucket = Self::mode_bucket(self.mode);
        let prev_widths: Vec<(String, f32)> = self
            .columns
            .iter()
            .map(|c| (c.key.to_string(), c.width.as_f32()))
            .collect();

        // Ensure `self.columns` matches the mode schema before measuring per index.
        if prev_widths.len() != specs.len()
            || self
                .columns
                .iter()
                .zip(specs.iter())
                .any(|(c, (k, t, _, _))| c.key.as_ref() != *k || c.name.as_ref() != *t)
        {
            self.columns = Self::build_columns_masked(self.mode, self.col_mask, &self.col_widths);
        }

        let cell_pad = 30.0;
        let primary_key = if self.mode == ActivityTabMode::Services {
            "svc_disp"
        } else {
            "app"
        };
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

        // Expand flexible columns to fill remaining viewport width, or reclaim excess growth when viewport is tighter.
        if self.viewport_w > 0.0 && !self.col_widths.contains_key(primary_key) {
            let sum: f32 = widths.iter().sum();
            let extra = self.viewport_w - sum;
            if extra > 0.5 {
                if self.mode == ActivityTabMode::Services
                    && !self.col_widths.contains_key("svc_id")
                    && widths.len() > 1
                {
                    let id_share = (extra * 0.30).min((340.0 - widths[1]).max(0.0));
                    widths[1] += id_share;
                    widths[primary_ix] += extra - id_share;
                } else if primary_ix < widths.len() {
                    widths[primary_ix] += extra;
                }
            } else if extra < -0.5 {
                let mut deficit = -extra;
                if primary_ix < widths.len() {
                    let min_p = specs[primary_ix].2;
                    let reclaim = (widths[primary_ix] - min_p).max(0.0).min(deficit);
                    widths[primary_ix] -= reclaim;
                    deficit -= reclaim;
                }
                if deficit > 0.5 {
                    for (ix, &(key, _, min_w, _)) in specs.iter().enumerate() {
                        if deficit <= 0.5 {
                            break;
                        }
                        if ix == primary_ix || self.col_widths.contains_key(key) {
                            continue;
                        }
                        let slack = (widths[ix] - min_w).max(0.0);
                        let take = slack.min(deficit);
                        widths[ix] -= take;
                        deficit -= take;
                    }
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
                .any(|((pk, pw), nc)| {
                    pk != nc.key.as_ref() || (*pw - nc.width.as_f32()).abs() >= 2.0
                });
        self.columns = next_cols;
        changed
    }

    pub(crate) fn set_viewport_width(&mut self, w: f32) -> bool {
        let clamped = w.max(480.0);
        if (self.viewport_w - clamped).abs() < 2.0 {
            return false;
        }
        self.viewport_w = clamped;
        self.recompute_columns()
    }

    pub(crate) fn save_column_widths(&mut self, widths: &[f32]) {
        if widths.len() != self.columns.len() {
            return;
        }
        for (col, &w) in self.columns.iter_mut().zip(widths.iter()) {
            let clamped = w.max(40.0);
            col.width = px(clamped);
            self.col_widths.insert(col.key.to_string(), clamped);
        }
    }

    pub(crate) fn new(icon_cache: Rc<RefCell<AppIconCache>>) -> Self {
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
            col_mask: crate::ACT_COL_ALL,
            icon_cache,
        }
    }

    pub(crate) fn set_col_mask(&mut self, mask: u16) -> bool {
        let sanitized = if mask == 0 { crate::ACT_COL_ALL } else { mask };
        if self.col_mask == sanitized {
            return false;
        }
        self.col_mask = sanitized;
        self.recompute_columns()
    }

    pub(crate) fn set_mode(&mut self, mode: ActivityTabMode) -> bool {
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

    pub(crate) fn set_sort(&mut self, col: AppSortCol, dir: ColumnSort) {
        self.sort_col = col;
        self.sort_dir = dir;
        self.rebuild();
    }

    pub(crate) fn set_data(
        &mut self,
        procs: Vec<ProcessEntry>,
        groups: Vec<AppGroupSummary>,
        svcs: Vec<ServiceEntry>,
    ) -> bool {
        self.all_procs = procs;
        self.all_groups = groups;
        self.all_svcs = svcs;
        self.rebuild();
        self.recompute_columns()
    }

    pub(crate) fn set_filter(&mut self, query: String) -> bool {
        self.filter = query.trim().to_ascii_lowercase();
        self.rebuild();
        self.recompute_columns()
    }

    pub(crate) fn row_process(&self, row_ix: usize) -> Option<&ProcessEntry> {
        matches!(
            self.mode,
            ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive
        )
        .then(|| self.procs.get(row_ix))
        .flatten()
    }

    pub(crate) fn row_group(&self, row_ix: usize) -> Option<&AppGroupSummary> {
        (self.mode == ActivityTabMode::ByApp)
            .then(|| self.groups.get(row_ix))
            .flatten()
    }

    pub(crate) fn row_service(&self, row_ix: usize) -> Option<&ServiceEntry> {
        (self.mode == ActivityTabMode::Services)
            .then(|| self.svcs.get(row_ix))
            .flatten()
    }

    pub(crate) fn selection_row(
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

    pub(crate) fn lookup_today(&self, path: &str) -> (u64, u64) {
        self.today_app_bytes
            .get(&path.to_lowercase())
            .copied()
            .unwrap_or_default()
    }

    pub(crate) fn lookup_focus(&self, path: &str) -> u64 {
        self.today_app_focus
            .get(&path.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn row_matches_query(q: &str, fields: &[&str]) -> bool {
        if q.is_empty() {
            return true;
        }
        q.split_whitespace()
            .all(|tok| fields.iter().any(|f| f.to_ascii_lowercase().contains(tok)))
    }

    pub(crate) fn rebuild(&mut self) {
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
                    AppSortCol::SvcState => {
                        (a.state == ServiceState::Running).cmp(&(b.state == ServiceState::Running))
                    }
                    AppSortCol::Pid => a.pid.cmp(&b.pid),
                    _ => a
                        .display_name
                        .to_lowercase()
                        .cmp(&b.display_name.to_lowercase()),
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
                    AppSortCol::ScreenTime => {
                        self.lookup_focus(&a.path).cmp(&self.lookup_focus(&b.path))
                    }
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
                AppSortCol::Disk => (a.disk_read_bps + a.disk_write_bps)
                    .total_cmp(&(b.disk_read_bps + b.disk_write_bps)),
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
        self.columns
            .get(col_ix)
            .cloned()
            .unwrap_or_else(|| Column::new("name", "Name"))
    }

    fn fit_column(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Option<Pixels> {
        self.column_inner_px(col_ix).map(|w| px(w + 6.0))
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) {
        let key = self
            .columns
            .get(col_ix)
            .map(|c| c.key.as_ref())
            .unwrap_or("ram");
        self.sort_col = if self.mode == ActivityTabMode::Services {
            match key {
                "svc_disp" => AppSortCol::Name,
                "svc_id" => AppSortCol::SvcId,
                "svc_state" => AppSortCol::SvcState,
                _ => AppSortCol::Pid,
            }
        } else {
            match key {
                "app" => AppSortCol::Name,
                "cpu" => AppSortCol::Cpu,
                "down" => AppSortCol::Down,
                "up" => AppSortCol::Up,
                "disk" => AppSortCol::Disk,
                "today" => AppSortCol::Today,
                "screen" => AppSortCol::ScreenTime,
                "ram" => AppSortCol::Ram,
                _ => AppSortCol::Pid,
            }
        };
        self.sort_dir = sort;
        self.rebuild();
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if self.mode == ActivityTabMode::Services {
            let Some(svc) = self.svcs.get(row_ix) else {
                return div().into_any_element();
            };
            return match col_ix {
                0 => h_flex()
                    .gap_2p5()
                    .items_center()
                    .overflow_hidden()
                    .child(Icon::new(IconName::Server).small().text_color(
                        if svc.state == ServiceState::Running {
                            cx.theme().green
                        } else {
                            cx.theme().muted_foreground
                        },
                    ))
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(svc.display_name.clone()),
                    )
                    .into_any_element(),
                1 => div()
                    .text_xs()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(svc.name.clone())
                    .into_any_element(),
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
                    .child(if svc.pid > 0 {
                        format!("{}", svc.pid)
                    } else {
                        "—".into()
                    })
                    .into_any_element(),
            };
        }

        let (
            name,
            path,
            cpu_pct,
            down_bps,
            up_bps,
            disk_bps,
            ram_bytes,
            hard_faults_s,
            id_label,
            measured,
            count_opt,
        ) = if self.mode == ActivityTabMode::ByApp {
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
                g.hard_faults_per_sec,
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
                row.hard_faults_per_sec,
                format!("{}", row.pid),
                self.capture_live || self.measured_pids.contains(&row.pid),
                None,
            )
        };

        let col_key = self
            .columns
            .get(col_ix)
            .map(|c| c.key.as_ref())
            .unwrap_or("pid");

        if col_key == "app" {
            let icon = {
                let mut cache = self.icon_cache.borrow_mut();
                studio_app_icon(&mut cache, &path, &name, 18.0, cx)
            };
            return h_flex()
                .gap_2()
                .items_center()
                .overflow_hidden()
                .child(icon)
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .child(name),
                )
                .when_some(count_opt.filter(|&c| c > 1), |row, c| {
                    row.child(meta_chip(&format!("{c}"), None, cx))
                })
                .into_any_element();
        }

        let today = if col_key == "today" {
            self.lookup_today(&path)
        } else {
            (0, 0)
        };
        let focus_secs = if col_key == "screen" {
            self.lookup_focus(&path)
        } else {
            0
        };
        let (label, color) = match col_key {
            "cpu" => (
                format!("{cpu_pct:.1}%"),
                if cpu_pct >= 25.0 {
                    cx.theme().yellow
                } else {
                    cx.theme().foreground
                },
            ),
            "down" => {
                if !measured {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    let s = format::speed_with_base(
                        down_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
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
            "up" => {
                if !measured {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    let s = format::speed_with_base(
                        up_bps.max(0.0) as f64,
                        self.unit,
                        self.decimals,
                        self.decimal_gb,
                    )
                    .to_string();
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
            "disk" => {
                let s = format::speed_with_base(
                    disk_bps.max(0.0) as f64,
                    self.unit,
                    self.decimals,
                    self.decimal_gb,
                )
                .to_string();
                let col = if disk_bps <= 1.0 {
                    cx.theme().muted_foreground
                } else {
                    cx.theme().foreground
                };
                (s, col)
            }
            "today" => {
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
            "screen" => {
                if focus_secs == 0 {
                    ("—".into(), cx.theme().muted_foreground)
                } else {
                    (format::duration_secs(focus_secs), cx.theme().foreground)
                }
            }
            "ram" => {
                let base = format::bytes_with_unit(ram_bytes, self.decimal_gb);
                if hard_faults_s >= 0.5 {
                    let col = if hard_faults_s >= 20.0 {
                        cx.theme().yellow
                    } else {
                        cx.theme().foreground
                    };
                    (format!("{base} · {:.0}/s pf", hard_faults_s), col)
                } else {
                    (base, cx.theme().foreground)
                }
            }
            _ => (id_label, cx.theme().muted_foreground),
        };
        div()
            .text_sm()
            .map(|d| {
                if col_key == "pid" && count_opt.is_none() {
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

#[cfg(test)]
mod tests {
    use super::{ActivityTabMode, ActivityTable};
    use crate::app_icons::AppIconCache;
    use crate::hud::build_app_groups;
    use omnimeter_sensors::processes::ProcessEntry;
    use std::cell::RefCell;
    use std::rc::Rc;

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
                ..Default::default()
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
                ..Default::default()
            },
        ];
        let groups = build_app_groups(&procs);
        table.today_app_bytes.insert(
            r"c:\apps\language_server_windows_x64.exe".into(),
            (847 * 1_048_576, 2_700 * 1_048_576),
        );
        table
            .today_app_focus
            .insert(r"c:\apps\language_server_windows_x64.exe".into(), 3665);
        table.set_viewport_width(1100.0);
        table.set_data(procs, groups, Vec::new());

        // Process tab fills the full 1100px viewport via expanded Application / Process column.
        let proc_sum: f32 = table.columns.iter().map(|c| c.width.as_f32()).sum();
        assert!(
            (proc_sum - 1100.0).abs() <= 2.0,
            "expected full width, got {proc_sum}"
        );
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
