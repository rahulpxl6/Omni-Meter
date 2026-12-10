use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::StackedTrafficChart;
use crate::pages::{
    archive_heading, category_color, chart_readout_slot, eff_viewport_w, pick_save_csv_path,
    pick_save_json_path, segmented_tabs, step_chart_focus, SegSize,
};
use crate::{
    hairline_panel, inset_well, meta_chip, page_header_for, page_spacing, HistScale,
    HistoryMetric, OmniStudio, STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, Anchor, AnyElement, Context, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Role, Styled,
};
use omnimeter_core::config::{self, AppCategory};
use omnimeter_core::format;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_storage as tsdb;
use std::collections::{HashMap, HashSet};

fn format_period_bucket(scale: HistScale, anchor: NaiveDate, key: &str, use_24h: bool) -> (String, String) {
    match scale {
        HistScale::Day => {
            if let Ok(h) = key.parse::<u32>() {
                let short = format::clock_hour_short(h, use_24h);
                let span = format::clock_hour_range(h, use_24h);
                return (short, span);
            }
            (key.to_string(), key.to_string())
        }
        HistScale::Month => {
            if let Ok(d) = NaiveDate::parse_from_str(key, "%Y-%m-%d") {
                return (d.format("%-d").to_string(), d.format("%a, %b %-d, %Y").to_string());
            }
            let tail = key.rsplit('-').next().unwrap_or(key);
            (tail.to_string(), key.to_string())
        }
        HistScale::Year => {
            let full = format!("{key}-01");
            if let Ok(d) = NaiveDate::parse_from_str(&full, "%Y-%m-%d") {
                return (d.format("%b").to_string(), d.format("%B %Y").to_string());
            }
            (key.to_string(), key.to_string())
        }
        HistScale::All => {
            let _ = anchor;
            (key.to_string(), format!("Year {key}"))
        }
    }
}

struct HistBarPoint {
    has_data: bool,
    label: String,
    full_period: String,
    v1: u64,
    v2: u64,
    extra: String,
}

#[derive(Clone, Debug)]
struct HistoryAppEntry {
    row: tsdb::AppHistoryRow,
    display_name: String,
    category: AppCategory,
    today_focus_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HistoryCategoryRow {
    category: AppCategory,
    rx: u64,
    tx: u64,
    disk_read: u64,
    disk_write: u64,
    app_count: usize,
}

impl HistoryCategoryRow {
    fn total(&self) -> u64 {
        self.rx.saturating_add(self.tx)
    }

    fn disk_total(&self) -> u64 {
        self.disk_read.saturating_add(self.disk_write)
    }
}

fn lookup_app_focus_secs(today_focus: &HashMap<String, u64>, key: &str) -> u64 {
    let norm = crate::app_icons::dos_device_path(key)
        .unwrap_or_else(|| key.to_string())
        .to_ascii_lowercase();
    today_focus.get(&norm).copied().unwrap_or(0)
}

fn merge_history_apps(
    rows: &[tsdb::AppHistoryRow],
    wellbeing: &config::WellbeingConfig,
    today_focus: &HashMap<String, u64>,
) -> Vec<HistoryAppEntry> {
    let mut merged: Vec<HistoryAppEntry> = Vec::with_capacity(rows.len());
    let mut by_identity: HashMap<(String, String), usize> = HashMap::with_capacity(rows.len());
    let mut seen_focus_keys: HashSet<String> = HashSet::with_capacity(rows.len());

    for a in rows {
        let display_name = config::friendly_app_name(&a.key, &a.name);
        let identity = config::app_history_identity(&a.key, &a.file, &a.name);
        let focus_norm = crate::app_icons::dos_device_path(&a.key)
            .unwrap_or_else(|| a.key.clone())
            .to_ascii_lowercase();
        let focus_secs = if seen_focus_keys.insert(focus_norm) {
            lookup_app_focus_secs(today_focus, &a.key)
        } else {
            0
        };

        if let Some(&idx) = by_identity.get(&identity) {
            let entry = &mut merged[idx];
            if a.total() > entry.row.total() {
                entry.row.key = a.key.clone();
                if !a.file.is_empty() {
                    entry.row.file = a.file.clone();
                }
            } else if entry.row.file.is_empty() && !a.file.is_empty() {
                entry.row.file = a.file.clone();
            }
            entry.row.rx = entry.row.rx.saturating_add(a.rx);
            entry.row.tx = entry.row.tx.saturating_add(a.tx);
            entry.row.wan_rx = entry.row.wan_rx.saturating_add(a.wan_rx);
            entry.row.wan_tx = entry.row.wan_tx.saturating_add(a.wan_tx);
            entry.row.disk_read = entry.row.disk_read.saturating_add(a.disk_read);
            entry.row.disk_write = entry.row.disk_write.saturating_add(a.disk_write);
            entry.today_focus_secs = entry.today_focus_secs.saturating_add(focus_secs);
        } else {
            let idx = merged.len();
            let category = wellbeing.category_for(&a.key, &display_name);
            by_identity.insert(identity, idx);
            merged.push(HistoryAppEntry {
                row: a.clone(),
                display_name,
                category,
                today_focus_secs: focus_secs,
            });
        }
    }

    merged.sort_by(|a, b| {
        b.row
            .total()
            .cmp(&a.row.total())
            .then_with(|| b.today_focus_secs.cmp(&a.today_focus_secs))
            .then_with(|| a.display_name.to_ascii_lowercase().cmp(&b.display_name.to_ascii_lowercase()))
    });
    merged
}

fn aggregate_history_categories(entries: &[HistoryAppEntry]) -> Vec<HistoryCategoryRow> {
    let mut buckets: HashMap<AppCategory, HistoryCategoryRow> = HashMap::new();
    for e in entries {
        let b = buckets.entry(e.category).or_insert_with(|| HistoryCategoryRow {
            category: e.category,
            rx: 0,
            tx: 0,
            disk_read: 0,
            disk_write: 0,
            app_count: 0,
        });
        b.rx = b.rx.saturating_add(e.row.rx);
        b.tx = b.tx.saturating_add(e.row.tx);
        b.disk_read = b.disk_read.saturating_add(e.row.disk_read);
        b.disk_write = b.disk_write.saturating_add(e.row.disk_write);
        b.app_count += 1;
    }
    let mut out: Vec<HistoryCategoryRow> = buckets.into_values().collect();
    out.sort_by(|a, b| {
        b.total()
            .cmp(&a.total())
            .then_with(|| a.category.label().cmp(b.category.label()))
    });
    out
}

fn today_live_delta(
    fresh: bool,
    snap_today_rx: u64,
    snap_today_tx: u64,
    hist_db_today: &(String, u64, u64),
    today: NaiveDate,
) -> (u64, u64) {
    if !fresh {
        return (0, 0);
    }
    let today_key = tsdb::day_key(today);
    if hist_db_today.0 != today_key {
        return (0, 0);
    }
    (
        snap_today_rx.saturating_sub(hist_db_today.1),
        snap_today_tx.saturating_sub(hist_db_today.2),
    )
}

fn project_live_rows(
    rows: &[tsdb::PeriodRow],
    scale: HistScale,
    anchor: NaiveDate,
    today: NaiveDate,
    now_hour: u32,
    delta_rx: u64,
    delta_tx: u64,
) -> (Vec<tsdb::PeriodRow>, bool) {
    let includes_today = match scale {
        HistScale::Day => anchor == today,
        HistScale::Month => (anchor.year(), anchor.month()) == (today.year(), today.month()),
        HistScale::Year => anchor.year() == today.year(),
        HistScale::All => true,
    };
    let mut out = rows.to_vec();
    if !includes_today || (delta_rx == 0 && delta_tx == 0) {
        return (out, includes_today);
    }
    let target_key = match scale {
        HistScale::Day => format!("{:02}", now_hour.min(23)),
        HistScale::Month => tsdb::day_key(today),
        HistScale::Year => today.format("%Y-%m").to_string(),
        HistScale::All => today.format("%Y").to_string(),
    };
    if let Some(row) = out.iter_mut().find(|r| r.key == target_key) {
        row.rx = row.rx.saturating_add(delta_rx);
        row.tx = row.tx.saturating_add(delta_tx);
    } else {
        out.push(tsdb::PeriodRow {
            key: target_key,
            rx: delta_rx,
            tx: delta_tx,
            ..Default::default()
        });
        out.sort_by(|a, b| a.key.cmp(&b.key));
    }
    (out, includes_today)
}

impl OmniStudio {
    pub(super) fn run_backup(&mut self, path: std::path::PathBuf, restoring: bool, cx: &mut Context<Self>) {
        if self.maintenance_busy { return; }
        self.maintenance_busy = true;
        let context_days = self.cfg.wellbeing.context_retention_days;
        self.status_toast = Some(if restoring { "Importing missing days…" } else { "Saving backup…" }.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let db = config::db_path();
                    if restoring {
                        tsdb::open_writer(&db)
                            .and_then(|mut dst| {
                                let summary = tsdb::restore_from_path(&mut dst, &path, false)?;
                                if let Some(context_days) = context_days {
                                    tsdb::prune_context_history(&dst, context_days)?;
                                }
                                Ok(summary)
                            })
                            .map(|s| {
                                let _ = control::send_command(&ControlCommand::HistoryImported);
                                format!(
                                    "Imported {} days. Existing days were kept.",
                                    s.days_imported
                                )
                            })
                    } else {
                        tsdb::backup_to_path(&db, &path)
                            .map(|()| format!("Backup saved to {}", path.display()))
                    }
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.status_is_err = result.is_err();
                if restoring && result.is_ok() {
                    this.reload_history();
                    this.reload_screentime_async(cx);
                    this.maybe_reload_recent_minutes(true);
                }
                this.status_toast = Some(result.unwrap_or_else(|e| format!("History operation failed: {e}")));
                cx.notify();
            });
        }).detach();
    }


    pub(crate) fn render_history_period_bar(
        &self,
        content_width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let scales = [
            (HistScale::Day, "Day"),
            (HistScale::Month, "Month"),
            (HistScale::Year, "Year"),
            (HistScale::All, "All Time"),
        ];
        let scale_ix = scales.iter().position(|(s, _)| *s == self.hist_scale).unwrap_or(1);
        let today = Local::now().date_naive();
        let period_pill_label = match self.hist_scale {
            HistScale::Day => {
                if self.hist_anchor == today {
                    format!("Today · {}", self.hist_anchor.format("%b %d"))
                } else {
                    self.hist_anchor.format("%a, %b %d, %Y").to_string()
                }
            }
            HistScale::Month => self.hist_anchor.format("%b %Y").to_string(),
            HistScale::Year => format!("{}", self.hist_anchor.year()),
            HistScale::All => "All Time".into(),
        };
        let is_current_period = match self.hist_scale {
            HistScale::Day => self.hist_anchor == today,
            HistScale::Month => {
                self.hist_anchor.year() == today.year() && self.hist_anchor.month() == today.month()
            }
            HistScale::Year => self.hist_anchor.year() == today.year(),
            HistScale::All => true,
        };
        let can_step_prev = self.hist_scale != HistScale::All;
        let can_step_next = match self.hist_scale {
            HistScale::Day => self.hist_anchor < today,
            HistScale::Month => {
                (self.hist_anchor.year(), self.hist_anchor.month()) < (today.year(), today.month())
            }
            HistScale::Year => self.hist_anchor.year() < today.year(),
            HistScale::All => false,
        };

        let (pad, _) = page_spacing(content_width);
        let controls = h_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .px(pad)
            .py_2()
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .items_center()
                            .rounded_md()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().secondary.opacity(0.45))
                            .child(
                                Button::new("hist-prev")
                                    .ghost()
                                    .small()
                                    .icon(IconName::ChevronLeft)
                                    .tooltip("Previous period")
                                    .accessibility_label("Previous usage period")
                                    .disabled(!can_step_prev)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hist_selected_app = None;
                                        this.scroll.reset();
                                        this.hist_pinned_hour = None;
                                        this.hist_hour_apps.clear();
                                        this.hist_apps_scroll.reset();
                                        this.step_history(-1, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .px_2p5()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .font_medium()
                                    .text_color(cx.theme().foreground)
                                    .child(period_pill_label),
                            )
                            .child(
                                Button::new("hist-next")
                                    .ghost()
                                    .small()
                                    .icon(IconName::ChevronRight)
                                    .tooltip("Next period")
                                    .accessibility_label("Next usage period")
                                    .disabled(!can_step_next)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hist_selected_app = None;
                                        this.scroll.reset();
                                        this.hist_pinned_hour = None;
                                        this.hist_hour_apps.clear();
                                        this.hist_apps_scroll.reset();
                                        this.step_history(1, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        Button::new("hist-today")
                            .small()
                            .when(
                                is_current_period && self.hist_scale == HistScale::Day,
                                |b| b.primary(),
                            )
                            .when(
                                !(is_current_period && self.hist_scale == HistScale::Day),
                                |b| b.outline(),
                            )
                            .label("Today")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_history_day(Local::now().date_naive(), cx);
                                this.scroll.reset();
                            })),
                    ),
            )
            .child(segmented_tabs(
                "hist-scale",
                scale_ix,
                SegSize::Small,
                ["Day", "Month", "Year", "All"],
                cx.listener(move |this, ix: &usize, _, cx| {
                    if let Some(&(s, _)) = scales.get(*ix) {
                        this.hist_scale = s;
                        this.hist_selected_app = None;
                        this.scroll.reset();
                        this.hist_pinned_hour = None;
                        this.hist_hour_apps.clear();
                        this.hist_apps_scroll.reset();
                        this.reload_history_async(cx);
                        cx.notify();
                    }
                }),
                cx,
            ));
        div()
            .w_full()
            .flex_shrink_0()
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(controls)
    }

    pub(crate) fn render_history(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        if self.history_busy
            && self.history_loaded_period != Some((self.hist_scale, self.hist_anchor))
        {
            return div()
                .w_full()
                .p_6()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Loading selected period…");
        }
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let scale_ix = self.hist_scale as usize;
        let metric_ix = match self.hist_metric {
            HistoryMetric::Network => 0,
            HistoryMetric::ComputePeak => 1,
            HistoryMetric::MaxTemp => 2,
            HistoryMetric::PeakSpeed => 3,
        };
        let now_local = Local::now();
        let today = now_local.date_naive();
        let (live_delta_rx, live_delta_tx) = today_live_delta(
            self.snap.is_fresh(),
            self.snap.today_rx,
            self.snap.today_tx,
            &self.hist_db_today,
            today,
        );
        let (live_rows, includes_today) = project_live_rows(
            &self.hist_rows,
            self.hist_scale,
            self.hist_anchor,
            today,
            now_local.hour(),
            live_delta_rx,
            live_delta_tx,
        );
        let chart_rx: u64 = live_rows.iter().map(|r| r.rx).sum();
        let chart_tx: u64 = live_rows.iter().map(|r| r.tx).sum();
        let (total_rx, total_tx) = match self.history_day_total {
            Some((rx, tx)) if includes_today => (rx.saturating_add(live_delta_rx), tx.saturating_add(live_delta_tx)),
            Some((rx, tx)) => (rx, tx),
            None => (chart_rx, chart_tx),
        };
        let detailed_history_partial = self.hist_scale == HistScale::Day && (chart_rx < total_rx || chart_tx < total_tx);
        let use_24h = self.cfg.use_24h_clock();
        let chart_rows = if self.hist_scale == HistScale::Month {
            let (start, _) = tsdb::month_bounds(self.hist_anchor.year(), self.hist_anchor.month());
            let first = NaiveDate::parse_from_str(&start, "%Y-%m-%d").unwrap_or(self.hist_anchor);
            first
                .iter_days()
                .take_while(|date| date.month() == first.month())
                .map(|date| {
                    let key = tsdb::day_key(date);
                    live_rows
                        .iter()
                        .find(|row| row.key == key)
                        .cloned()
                        .unwrap_or(tsdb::PeriodRow {
                            key,
                            ..Default::default()
                        })
                })
                .collect::<Vec<_>>()
        } else {
            live_rows.clone()
        };
        let bars: Vec<HistBarPoint> = chart_rows
            .iter()
            .map(|r| {
                let (label, full_period) = format_period_bucket(self.hist_scale, self.hist_anchor, &r.key, use_24h);
                let (v1, v2, extra) = match self.hist_metric {
                    HistoryMetric::Network => (r.rx, r.tx, String::new()),
                    HistoryMetric::ComputePeak => (
                        r.cpu_peak.max(0.0).round() as u64,
                        r.gpu_peak.max(0.0).round() as u64,
                        format!("CPU {:.0}% · GPU {:.0}%", r.cpu_peak.max(0.0), r.gpu_peak.max(0.0)),
                    ),
                    HistoryMetric::MaxTemp => (
                        r.max_temp_c.max(0.0).round() as u64,
                        0,
                        if r.max_temp_c > 0.0 { format!("Peak {:.0}°C", r.max_temp_c) } else { "No thermal data".into() },
                    ),
                    HistoryMetric::PeakSpeed => (
                        r.peak_rx.max(0.0).round() as u64,
                        r.peak_tx.max(0.0).round() as u64,
                        String::new(),
                    ),
                };
                let has_data = self.hist_scale != HistScale::Month
                    || live_rows.iter().any(|saved| saved.key == r.key);
                let extra = if !has_data {
                    if r.key > tsdb::day_key(today) {
                        "Future date"
                    } else {
                        "No data"
                    }
                    .into()
                } else if self.hist_metric == HistoryMetric::Network && r.total() == 0 {
                    "0 B recorded".into()
                } else {
                    extra
                };
                HistBarPoint {
                    has_data,
                    label,
                    full_period,
                    v1,
                    v2,
                    extra,
                }
            })
            .collect();
        let active_buckets = bars.iter().filter(|b| b.v1 + b.v2 > 0).count();

        let y = self.hist_anchor.year();
        let m = self.hist_anchor.month();
        let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(self.hist_anchor);
        let next_m = if m == 12 {
            NaiveDate::from_ymd_opt(y + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(y, m + 1, 1)
        }
        .unwrap_or(first);
        let days_in_m = (next_m - first).num_days().max(28) as u32;
        let leading_blanks = first.weekday().num_days_from_monday() as usize;
        let max_day_bytes = live_rows.iter().map(|r| r.total()).max().unwrap_or(1).max(1);

        let mut calendar_cells: Vec<Option<(u32, u64)>> = vec![None; leading_blanks];
        for day in 1..=days_in_m {
            let key = format!("{:04}-{:02}-{:02}", y, m, day);
            let total = live_rows.iter().find(|r| r.key == key).map(|r| r.total()).unwrap_or(0);
            calendar_cells.push(Some((day, total)));
        }
        while !calendar_cells.len().is_multiple_of(7) {
            calendar_cells.push(None);
        }
        let weeks: Vec<Vec<Option<(u32, u64)>>> = calendar_cells.chunks(7).map(|c| c.to_vec()).collect();

        let dec = self.cfg.limits.decimal_gb;
        let dl_stat = self.kpi_cell(
            "DOWNLOADED",
            format::bytes_with_unit(total_rx, dec),
            "Data received".into(),
            cx.theme().chart_1,
            IconName::ArrowDown,
            cx,
        );
        let ul_stat = self.kpi_cell(
            "UPLOADED",
            format::bytes_with_unit(total_tx, dec),
            "Data sent".into(),
            cx.theme().chart_2,
            IconName::ArrowUp,
            cx,
        );
        let tot_stat = self.kpi_cell(
            "TOTAL TRAFFIC",
            format::bytes_with_unit(total_rx + total_tx, dec),
            if detailed_history_partial {
                "Daily archive total".into()
            } else if active_buckets == 1 {
                "1 active interval".into()
            } else {
                format!("{active_buckets} active intervals")
            },
            cx.theme().primary,
            IconName::Database,
            cx,
        );

        let mut root = v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child({
                let view = cx.entity().downgrade();
                let scale = self.hist_scale;
                let anchor_day = self.hist_anchor;
                let pinned_hour = if scale == HistScale::Day {
                    self.hist_pinned_hour
                } else {
                    None
                };
                let scale_scope = match scale {
                    HistScale::Day => "Day",
                    HistScale::Month => "Month",
                    HistScale::Year => "Year",
                    HistScale::All => "All Time",
                };
                let hour_label = pinned_hour
                    .map(|hr| format!("Selected Hour Breakdown CSV ({})", format::clock_hour_range(hr, use_24h)))
                    .unwrap_or_else(|| "Selected Hour Breakdown CSV (Select an hour first)".into());
                let export_btn = Button::new("hist-export-menu")
                    .outline()
                    .small()
                    .icon(IconName::Download)
                    .label("Export ▾")
                    .tooltip("Export traffic intervals, apps, or JSON snapshot")
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let v_csv = view.clone();
                        let v_apps = view.clone();
                        let v_hour = view.clone();
                        let v_json = view.clone();
                        menu.label(format!("Usage History · {scale_scope}"))
                            .item(
                                PopupMenuItem::new(format!("Intervals CSV ({scale_scope})"))
                                    .icon(IconName::Download)
                                    .on_click(move |_, _, cx| {
                                        let def = format!("omnimeter-{}.csv", anchor_day.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            let _ = v_csv.update(cx, |this, cx| {
                                                this.export_scoped_csv_async(out, false, cx);
                                            });
                                        }
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(format!("Per-App Breakdown CSV ({scale_scope})"))
                                    .icon(IconName::Layers)
                                    .on_click(move |_, _, cx| {
                                        let def = format!("omnimeter-apps-{}.csv", anchor_day.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            let _ = v_apps.update(cx, |this, cx| {
                                                this.export_scoped_csv_async(out, true, cx);
                                            });
                                        }
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(hour_label.clone())
                                    .icon(IconName::Clock)
                                    .disabled(pinned_hour.is_none())
                                    .on_click(move |_, _, cx| {
                                        let hr = pinned_hour.unwrap_or(0);
                                        let def = format!(
                                            "omnimeter-hour-{}-{hr:02}.csv",
                                            anchor_day.format("%Y-%m-%d")
                                        );
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            let _ = v_hour.update(cx, |this, cx| {
                                                this.export_history_hour_csv(out, cx);
                                            });
                                        }
                                    }),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new(format!("Period Snapshot JSON ({scale_scope})…"))
                                    .icon(IconName::FileText)
                                    .on_click(move |_, _, cx| {
                                        let def = format!("omnimeter-history-{}.json", anchor_day.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_json_path(&def) {
                                            let _ = v_json.update(cx, |this, cx| {
                                                this.export_history_json(out, total_rx, total_tx, cx);
                                            });
                                        }
                                    }),
                            )
                    })
                    .into_any_element();
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(page_header_for(
                        vw,
                        match self.hist_scale {
                            HistScale::Day => "Usage by hour",
                            HistScale::Month => "Usage by day",
                            HistScale::Year => "Usage by month",
                            HistScale::All => "Usage by year",
                        },
                        IconName::CalendarDays,
                        match self.hist_scale {
                            HistScale::Day => self.hist_anchor.format("%A, %B %d, %Y").to_string(),
                            HistScale::Month => self.hist_anchor.format("%B %Y").to_string(),
                            HistScale::Year => format!("Year {}", self.hist_anchor.year()),
                            HistScale::All => "All Recorded History".into(),
                        },
                        export_btn,
                        cx,
                    ))
                    .when_some(pinned_hour, |col, hr| {
                        col.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "Selected hour {} filters the breakdowns below; summary cards cover the full day.",
                                    format::clock_hour_range(hr, use_24h)
                                )),
                        )
                    })
            })
            // Unified 3-column hairline summary band
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child(if eff_viewport_w(vw, cx) >= 760.0 {
                        h_flex()
                            .w_full()
                            .child(dl_stat.border_r_1().border_color(hairline))
                            .child(ul_stat.border_r_1().border_color(hairline))
                            .child(tot_stat)
                            .into_any_element()
                    } else {
                        v_flex()
                            .w_full()
                            .child(dl_stat.border_b_1().border_color(hairline))
                            .child(ul_stat.border_b_1().border_color(hairline))
                            .child(tot_stat)
                            .into_any_element()
                    }),
            )
            .when_some(self.quota_banner(cx), |page, banner| page.child(banner))
            .when(detailed_history_partial, |page| page.child(
                inset_well(cx).text_sm().text_color(cx.theme().muted_foreground)
                    .child("Hourly records are incomplete for this day. The totals above come from the daily archive."),
            ))
            // Stacked Traffic Chart stage (Coral Download + Steel-Sky Upload)
            .child(
                hairline_panel(cx)
                    .min_h(px(300.))
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .min_w_0()
                                    .gap_2()
                                    .items_center()
                                    .child(archive_heading(IconName::Activity, match (self.hist_metric, self.hist_scale) {
                                        (HistoryMetric::Network, HistScale::Day) => "Hourly Network Traffic",
                                        (HistoryMetric::Network, HistScale::Month) => "Daily Network Traffic",
                                        (HistoryMetric::Network, HistScale::Year) => "Monthly Network Traffic",
                                        (HistoryMetric::Network, HistScale::All) => "Annual Network Traffic",
                                        (HistoryMetric::ComputePeak, _) => "Peak CPU & GPU Load",
                                        (HistoryMetric::MaxTemp, _) => "Peak Temperature (°C)",
                                        (HistoryMetric::PeakSpeed, _) => "Peak Transfer Speeds",
                                    }, cx))
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .map(|row| match self.hist_metric {
                                                HistoryMetric::Network => row
                                                    .child(meta_chip("↓ Download", Some(cx.theme().primary), cx))
                                                    .child(meta_chip("↑ Upload", Some(cx.theme().chart_2), cx)),
                                                HistoryMetric::ComputePeak => row
                                                    .child(meta_chip("CPU peak (%)", Some(cx.theme().primary), cx))
                                                    .child(meta_chip("GPU peak (%)", Some(cx.theme().chart_2), cx)),
                                                HistoryMetric::MaxTemp => row
                                                    .child(meta_chip("Peak Sensor °C", Some(cx.theme().primary), cx)),
                                                HistoryMetric::PeakSpeed => row
                                                    .child(meta_chip("Download peak", Some(cx.theme().primary), cx))
                                                    .child(meta_chip("Upload peak", Some(cx.theme().chart_2), cx)),
                                            }),
                                    )
                                    .when_some(self.hist_pinned_hour.filter(|_| self.hist_scale == HistScale::Day), |row, hr| {
                                        row.child(meta_chip(&format!("Hour {}", format::clock_hour_point(hr, use_24h)), Some(cx.theme().primary), cx))
                                            .child(Button::new("hist-clear-pin").xsmall().ghost().label("Clear").on_click(cx.listener(|this, _, _, cx| {
                                                this.hist_pinned_hour = None;
                                                this.hist_hour_apps.clear();
                                                cx.notify();
                                            })))
                                    }),
                            )
                            .child(
                                div().flex_shrink_0().child(segmented_tabs(
                                    "hist-metric",
                                    metric_ix,
                                    SegSize::XSmall,
                                    ["Traffic", "Compute", "Temp", "Peak Speed"],
                                    cx.listener(|this, ix: &usize, _, cx| {
                                        this.hist_metric = match *ix {
                                            1 => HistoryMetric::ComputePeak,
                                            2 => HistoryMetric::MaxTemp,
                                            3 => HistoryMetric::PeakSpeed,
                                            _ => HistoryMetric::Network,
                                        };
                                        cx.notify();
                                    }),
                                    cx,
                                )),
                            ),
                    )
                    .child(if bars.is_empty() || (active_buckets == 0 && self.hist_scale != HistScale::Month) {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(match self.hist_metric {
                                HistoryMetric::Network => "No traffic recorded for this period yet.",
                                HistoryMetric::ComputePeak => "No CPU/GPU peak samples recorded for this period yet.",
                                HistoryMetric::MaxTemp => "No thermal peak samples recorded for this period yet.",
                                HistoryMetric::PeakSpeed => "No throughput peaks recorded for this period yet.",
                            })
                            .into_any_element()
                    } else {
                        let pinned_hour_ix = if self.hist_scale == HistScale::Day {
                            self.hist_pinned_hour.and_then(|hr| {
                                let needle = format!("{hr:02}");
                                self.hist_rows.iter().position(|r| r.key == needle || r.key.ends_with(&format!(" {needle}")))
                            })
                        } else {
                            None
                        };
                        let bar_count = bars.len();
                        let focused_bar_ix = self.hist_focus_bar.filter(|&i| i < bar_count);
                        let inspect_bar_ix = focused_bar_ix.or(pinned_hour_ix);
                        let metric_mode = self.hist_metric;
                        let unit_mode = self.cfg.unit;
                        let unit_dec = self.cfg.decimals;
                        let chart_focus_ring = cx.theme().ring;
                        let readout_text: String = if let Some(b) = inspect_bar_ix.and_then(|i| bars.get(i)) {
                            let summary = match metric_mode {
                                HistoryMetric::Network => format!(
                                    "↓ {} · ↑ {}",
                                    format::bytes_with_unit(b.v1, dec),
                                    format::bytes_with_unit(b.v2, dec)
                                ),
                                HistoryMetric::ComputePeak => format!("CPU {}% · GPU {}%", b.v1, b.v2),
                                HistoryMetric::MaxTemp => {
                                    if b.v1 > 0 { format!("Peak {}°C", b.v1) } else { "No thermal peak".into() }
                                }
                                HistoryMetric::PeakSpeed => format!(
                                    "Peak ↓ {} · ↑ {}",
                                    format::speed_with_base(b.v1 as f64, unit_mode, unit_dec, dec),
                                    format::speed_with_base(b.v2 as f64, unit_mode, unit_dec, dec)
                                ),
                            };
                            format!("{} · {}", b.full_period, summary)
                        } else {
                            "Tab to focus chart · ←/→ inspect · Enter drill down · Esc clear".into()
                        };
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                div()
                                    .id("hist-chart-hit")
                                    .role(Role::Image)
                                    .aria_label("Usage history chart. Use Left and Right arrow keys to inspect buckets, Enter to select.")
                                    .focusable()
                                    .tab_stop(true)
                                    .rounded_md()
                                    .border_1()
                                    .border_color(gpui_kit::transparent_black())
                                    .focus_visible(move |s| s.border_color(chart_focus_ring))
                                    .cursor_pointer()
                                    .w_full()
                                    .h(px(228.))
                                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                                        let key = ev.keystroke.key.as_str();
                                        let cur = this.hist_focus_bar.filter(|&i| i < bar_count);
                                        if let Some(next) = step_chart_focus(cur, key, bar_count) {
                                            match next {
                                                Some(ix) => this.hist_focus_bar = Some(ix),
                                                None => {
                                                    if this.hist_pinned_hour.take().is_some() {
                                                        this.hist_hour_apps.clear();
                                                    } else {
                                                        this.hist_focus_bar = None;
                                                    }
                                                }
                                            }
                                            cx.stop_propagation();
                                            cx.notify();
                                        } else if matches!(key, "enter" | "space") {
                                            if let Some(ix) = cur {
                                                if this.hist_scale == HistScale::Month {
                                                    if let Some(day) = this.hist_anchor.with_day(ix as u32 + 1) {
                                                        this.select_history_day(day, cx);
                                                    }
                                                } else {
                                                    this.on_history_bar_click(ix, cx);
                                                }
                                                cx.stop_propagation();
                                            }
                                        }
                                    }))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                        let hit_ix = this.hist_bar_hit.borrow().as_ref().and_then(|h| h.index_at(ev.position));
                                        if let Some(ix) = hit_ix {
                                            if this.hist_scale == HistScale::Month {
                                                if let Some(day) = this.hist_anchor.with_day(ix as u32 + 1) {
                                                    this.select_history_day(day, cx);
                                                }
                                            } else {
                                                this.on_history_bar_click(ix, cx);
                                            }
                                        }
                                    }))
                                    .child({
                                    let chart = StackedTrafficChart::new(
                                        format!("hist-bar-{}-{}-{}", scale_ix, metric_ix, self.hist_anchor),
                                        bars,
                                        |b| b.label.clone().into(),
                                        |b| b.v1 as f64,
                                        |b| b.v2 as f64,
                                        move |v| match metric_mode {
                                            HistoryMetric::Network => format::bytes_with_unit(v.max(0.0) as u64, dec).into(),
                                            HistoryMetric::ComputePeak => format!("{:.0}%", v.max(0.0)).into(),
                                            HistoryMetric::MaxTemp => format!("{:.0}°C", v.max(0.0)).into(),
                                            HistoryMetric::PeakSpeed => format::speed_with_base(v.max(0.0), unit_mode, unit_dec, dec).to_string().into(),
                                        },
                                    )
                                    .decimal_gb(dec)
                                    .interactive(!self.palette_open && self.palette_t <= 0.01)
                                    .pinned_index(pinned_hour_ix)
                                    .focused_index(focused_bar_ix)
                                    .band_hit_test(self.hist_bar_hit.clone())
                                    .tooltip_has_values(|b| b.has_data)
                                    .tooltip_title(|b| {
                                        if b.extra.is_empty() {
                                            b.full_period.clone().into()
                                        } else {
                                            format!("{} · {}", b.full_period, b.extra).into()
                                        }
                                    });
                                    match metric_mode {
                                        HistoryMetric::Network => chart,
                                        HistoryMetric::ComputePeak => chart.independent_series("CPU peak", Some("GPU peak"), Some(100.0)),
                                        HistoryMetric::MaxTemp => chart.independent_series("Peak temperature", None, None),
                                        HistoryMetric::PeakSpeed => chart.independent_series("Download peak", Some("Upload peak"), None),
                                    }
                                    }),
                            )
                            .child(chart_readout_slot(readout_text, inspect_bar_ix.is_some(), cx))
                            .into_any_element()
                    }),
            );

        let is_dark = cx.theme().background.l < 0.5;
        let showing_hour = self.hist_scale == HistScale::Day && self.hist_pinned_hour.is_some();
        let raw_apps: &[tsdb::AppHistoryRow] = if showing_hour {
            &self.hist_hour_apps
        } else {
            &self.hist_apps
        };
        let merged_entries = merge_history_apps(raw_apps, &self.cfg.wellbeing, &self.today_app_focus);
        let mut cat_rows = aggregate_history_categories(&merged_entries);
        let mut filtered_entries: Vec<&HistoryAppEntry> = merged_entries
            .iter()
            .filter(|e| self.hist_category_filter.is_none_or(|c| e.category == c))
            .collect();
        let sort_labels = ["Total network", "Download", "Upload", "Process I/O"];
        let sort = self.hist_app_sort.min(sort_labels.len() - 1);
        let sort_value = |e: &HistoryAppEntry| match sort {
            1 => e.row.rx,
            2 => e.row.tx,
            3 => e.row.disk_read.saturating_add(e.row.disk_write),
            _ => e.row.total(),
        };
        filtered_entries.sort_by_key(|e| std::cmp::Reverse(sort_value(e)));
        let category_value = |row: &HistoryCategoryRow| match sort {
            1 => row.rx,
            2 => row.tx,
            3 => row.disk_total(),
            _ => row.total(),
        };
        cat_rows.sort_by_key(|row| std::cmp::Reverse(category_value(row)));
        let apps_period_bytes: u64 = if showing_hour || self.hist_category_filter.is_some() {
            filtered_entries.iter().map(|e| e.row.total()).sum()
        } else {
            self.captured_period_bytes
                .max(merged_entries.iter().map(|e| e.row.total()).sum())
        };
        let tab_ix = self.hist_apps_tab.min(1);
        let eff_vw = eff_viewport_w(vw, cx);
        let compact_cal = eff_vw < 720.0;
        let dense_cal = eff_vw < 480.0;
        let cal_gap_val: f32 = if dense_cal {
            2.0
        } else if compact_cal {
            3.0
        } else {
            5.0
        };
        let side_by_side = self.hist_scale == HistScale::Month && eff_vw >= super::ARCHIVE_SPLIT_MIN_WIDTH;

        let apps_section = hairline_panel(cx)
            .min_w_0()
            .pt_4()
            .gap_3()
            .overflow_hidden()
            .child(
                h_flex()
                    .mx_4()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child({
                                let apps_lbl = if let Some(hr) = self.hist_pinned_hour.filter(|_| showing_hour) {
                                    format!("Top Apps · {}", format::clock_hour_point(hr, use_24h))
                                } else {
                                    "Top Apps".into()
                                };
                                segmented_tabs(
                                    "hist-apps-mode",
                                    tab_ix,
                                    SegSize::XSmall,
                                    [apps_lbl, format!("Categories ({})", cat_rows.len())],
                                    cx.listener(|this, ix: &usize, _, cx| {
                                        this.hist_apps_tab = (*ix).min(1);
                                        this.hist_apps_scroll.reset();
                                        cx.notify();
                                    }),
                                    cx,
                                )
                            })
                            .child(super::info_popover(
                                "hist-top-apps-info",
                                "",
                                "Explain Top Apps and captured share",
                                "Share of captured app traffic. Click an hour bar in Day view to isolate that hour, click a row for its 30-day trend, click Categories to filter by type, or click the inspect arrow for live processes.".into(),
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .when_some(self.hist_category_filter, |row, filter_cat| {
                                row.child(
                                    Button::new("hist-cat-clear")
                                        .xsmall()
                                        .outline()
                                        .label(format!("{} ×", filter_cat.label()))
                                        .tooltip("Clear category filter")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.hist_category_filter = None;
                                            this.hist_apps_scroll.reset();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(meta_chip(
                                if self.cfg.exclude_lan_from_app_history { "Internet" } else { "All captured" },
                                None,
                                cx,
                            ))
                            .when(!filtered_entries.is_empty() || !cat_rows.is_empty(), |row| {
                                let lbl = if tab_ix == 1 {
                                    format!("{} cats", cat_rows.len())
                                } else {
                                    format!("{} apps", filtered_entries.len())
                                };
                                row.child(meta_chip(&lbl, None, cx))
                            }),
                    ),
            )
            .when(tab_ix == 0 && filtered_entries.is_empty(), |t| {
                let is_filtered_empty = self.hist_category_filter.is_some() && !merged_entries.is_empty();
                let msg = if is_filtered_empty {
                    "No applications recorded in this category for this period."
                } else if showing_hour {
                    "No application traffic was recorded during this specific hour."
                } else if self.svc_running {
                    "No application traffic was recorded for this period and filter."
                } else if self.svc_installed {
                    "No app traffic was recorded for this period and filter. The capture service is currently stopped."
                } else {
                    "No app traffic was recorded for this period and filter. Install the capture service to record future traffic."
                };
                t.child(
                    v_flex()
                        .flex_1()
                        .justify_center()
                        .px_4()
                        .pt_2()
                        .pb_4()
                        .gap_2p5()
                        .items_start()
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(msg))
                        .when(is_filtered_empty, |col| {
                            col.child(
                                Button::new("hist-empty-cat-clear")
                                    .xsmall()
                                    .outline()
                                    .label("Clear category filter")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.hist_category_filter = None;
                                        this.hist_apps_scroll.reset();
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(!is_filtered_empty && !showing_hour && (!self.svc_installed || !self.svc_running), |box_col| {
                            let action = if !self.svc_installed { "install" } else { "start" };
                            let label = if self.service_busy {
                                "Working..."
                            } else if !self.svc_installed {
                                "Install ETW Service"
                            } else {
                                "Start ETW Service"
                            };
                            box_col.child(
                                Button::new("hist-svc-recover")
                                    .small()
                                    .primary()
                                    .icon(IconName::Shield)
                                    .label(label)
                                    .disabled(self.service_busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.trigger_service_action(action, cx);
                                    })),
                            )
                        }),
                )
            })
            .when(!filtered_entries.is_empty() || !cat_rows.is_empty(), |panel| {
                panel.child(
                    h_flex().px_4().child(segmented_tabs(
                        "hist-app-sort",
                        sort.min(3),
                        SegSize::XSmall,
                        sort_labels,
                        cx.listener(|this, ix: &usize, _, cx| {
                            this.hist_app_sort = (*ix).min(3);
                            this.hist_apps_scroll.reset();
                            cx.notify();
                        }),
                        cx,
                    )),
                )
            })
            .when(tab_ix == 0 && !filtered_entries.is_empty(), |panel| {
                let count = filtered_entries.len();
                let period_total = if sort == 0 { apps_period_bytes } else { filtered_entries.iter().map(|e| sort_value(e)).sum() }.max(1) as f32;
                let max_entry_total = filtered_entries
                    .iter()
                    .map(|e| sort_value(e))
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let mut name_counts: HashMap<String, usize> = HashMap::with_capacity(count);
                for entry in &filtered_entries {
                    *name_counts.entry(entry.display_name.to_ascii_lowercase()).or_insert(0) += 1;
                }
                let list_col = v_flex()
                    .w_full()
                    .children(filtered_entries.iter().enumerate().map(|(i, entry)| {
                        let a = &entry.row;
                        let tot = a.total();
                        let disk_tot = a.disk_read.saturating_add(a.disk_write);
                        let selected_total = sort_value(entry);
                        let share_pct = (selected_total as f32 / period_total * 100.0).clamp(0.0, 100.0);
                        let bar_scale = (selected_total as f32 / max_entry_total as f32).clamp(0.0, 1.0);
                        let dl_w = if sort == 2 { 0.0 } else if sort == 0 { bar_scale * (a.rx as f32 / tot.max(1) as f32) } else { bar_scale };
                        let ul_w = if sort == 2 { bar_scale } else if sort == 0 { bar_scale * (a.tx as f32 / tot.max(1) as f32) } else { 0.0 };
                        let cat = entry.category;
                        let app_icon = {
                            let mut cache = self.icon_cache.borrow_mut();
                            studio_app_icon(&mut cache, &a.key, &a.file, 22.0, cx)
                        };
                        let app_key_drill = a.key.clone();
                        let app_name_drill = entry.display_name.clone();
                        let app_filter = a
                            .key
                            .rsplit(['\\', '/'])
                            .next()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&a.name)
                            .to_string();
                        let dup_hint = (name_counts.get(&entry.display_name.to_ascii_lowercase()).copied().unwrap_or(0) > 1)
                            .then(|| {
                                let raw_path = if a.file.is_empty() { &a.key } else { &a.file };
                                disambiguation_hint(raw_path, &a.name)
                            })
                            .flatten();
                        let today_focus = if includes_today && !showing_hour { entry.today_focus_secs } else { 0 };
                        let identity = config::app_history_identity(&a.key, &a.file, &a.name);
                        let is_selected = self.hist_selected_app.as_ref().is_some_and(|(k, name)| {
                            config::app_history_identity(k, "", name) == identity
                        });
                        let hover_bg = cx.theme().secondary_hover;
                        let row_tip = format!(
                            "{} · {} (↓ {} · ↑ {}){} · 30-day trend available",
                            entry.display_name,
                            format::bytes_with_unit(tot, dec),
                            format::bytes_with_unit(a.rx, dec),
                            format::bytes_with_unit(a.tx, dec),
                            if disk_tot > 0 {
                                format!(" · Process I/O {}", format::bytes_with_unit(disk_tot, dec))
                            } else {
                                String::new()
                            },
                        );
                        let mut sub_bits = Vec::new();
                        if tot > 0 {
                            sub_bits.push(format!(
                                "↓ {} · ↑ {}",
                                format::bytes_with_unit(a.rx, dec),
                                format::bytes_with_unit(a.tx, dec),
                            ));
                        }
                        if disk_tot > 0 {
                            sub_bits.push(format!("I/O {}", format::bytes_with_unit(disk_tot, dec)));
                        }
                        let sub_str = sub_bits.join(" · ");

                        let row_body = v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_h(px(22.))
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(div().min_w(px(72.)).text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(entry.display_name.clone()))
                                            .when_some(dup_hint, |row, hint| {
                                                row.child(div().min_w_0().flex_shrink(1.0).max_w(px(120.)).text_xs().text_color(cx.theme().muted_foreground).truncate().child(hint))
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_shrink_0()
                                            .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::bytes_with_unit(selected_total, dec)))
                                            .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx))
                                            .child({
                                                let b = Button::new(("hist-view-trend", i)).xsmall();
                                                let b = if is_selected { b.primary() } else { b.outline() };
                                                b.label(if is_selected { "Close trend" } else { "View trend" })
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        if this.hist_selected_app.as_ref().is_some_and(|(k, name)| {
                                                            config::app_history_identity(k, "", name) == identity
                                                        }) {
                                                            this.hist_selected_app = None;
                                                            this.hist_app_series.clear();
                                                            cx.notify();
                                                        } else {
                                                            this.load_app_history_async(app_key_drill.clone(), app_name_drill.clone(), cx);
                                                            let anchor = this.history_trend_anchor.clone();
                                                            window.on_next_frame(move |window, cx| anchor.scroll_to(window, cx));
                                                        }
                                                    }))
                                            })
                                            .child(
                                                Button::new(("hist-app-act", i))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::ArrowUpRight)
                                                    .accessibility_label(format!("Inspect {} in Apps & Processes", entry.display_name))
                                                    .tooltip(format!("Inspect {} in Apps & Processes", entry.display_name))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.jump_to_activity_app(&app_filter, window, cx);
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .child(super::inline_category_pill(cat, is_dark, cx))
                                            .when(!sub_str.is_empty(), |sub| {
                                                sub.child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(11.))
                                                        .font_features(tabular_nums())
                                                        .text_color(cx.theme().muted_foreground)
                                                        .truncate()
                                                        .child(sub_str),
                                                )
                                            }),
                                    )
                                    .when(today_focus > 0, |sub| {
                                        sub.child(
                                            div()
                                                .flex_shrink_0()
                                                .child(meta_chip(&format!("Screen {}", format::duration_compact(today_focus)), None, cx)),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(3.5))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(cx.theme().muted)
                                    .when(dl_w > 0.0, |b| b.child(div().w(gpui_kit::relative(dl_w)).h_full().bg(cx.theme().chart_1.opacity(0.9))))
                                    .when(ul_w > 0.0, |b| b.child(div().w(gpui_kit::relative(ul_w)).h_full().bg(cx.theme().chart_2.opacity(0.9)))),
                            );
                        super::ranked_entry_shell(
                            ("hist-app", i),
                            Some(i),
                            Some(app_icon.into_any_element()),
                            is_selected,
                            i + 1 < count,
                            hover_bg,
                            hairline,
                            row_body,
                            cx,
                        )
                        .tooltip(move |w, cx| Tooltip::new(row_tip.clone()).build(w, cx))
                    }));

                panel.child(
                    self.archive_list("history-app-list", list_col, false, count > 6, cx),
                )
            })
            .when(tab_ix == 1 && cat_rows.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .flex_1()
                        .justify_center()
                        .px_4()
                        .pt_2()
                        .pb_4()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Category breakdown appears once application traffic is recorded."),
                )
            })
            .when(tab_ix == 1 && !cat_rows.is_empty(), |panel| {
                let count = cat_rows.len();
                let cat_total_bytes: u64 = cat_rows.iter().map(category_value).sum::<u64>().max(1);
                let max_cat_bytes: u64 = cat_rows.iter().map(category_value).max().unwrap_or(1).max(1);
                let list_col = v_flex()
                    .w_full()
                    .children(cat_rows.iter().enumerate().map(|(ci, cr)| {
                        let tot = cr.total();
                        let disk_tot = cr.disk_total();
                        let selected_total = category_value(cr);
                        let share_pct = (selected_total as f32 / cat_total_bytes as f32 * 100.0).clamp(0.0, 100.0);
                        let bar_scale = (selected_total as f32 / max_cat_bytes as f32).clamp(0.0, 1.0);
                        let col = category_color(cr.category, is_dark);
                        let selected = self.hist_category_filter == Some(cr.category);
                        let hover_bg = cx.theme().secondary_hover;
                        let cat = cr.category;
                        let noun = if cr.app_count == 1 { "app" } else { "apps" };
                        let mut sub_bits = Vec::new();
                        if tot > 0 {
                            sub_bits.push(format!(
                                "↓ {} · ↑ {}",
                                format::bytes_with_unit(cr.rx, dec),
                                format::bytes_with_unit(cr.tx, dec),
                            ));
                        }
                        if disk_tot > 0 {
                            sub_bits.push(format!("Process I/O {}", format::bytes_with_unit(disk_tot, dec)));
                        }
                        let sub_str = sub_bits.join(" · ");
                        let tip = format!("Click to filter Top Apps to {}", cat.label());
                        let row_body = v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_h(px(22.))
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(cat.label()))
                                            .child(div().flex_shrink_0().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child(format!("({} {noun})", cr.app_count))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_shrink_0()
                                            .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::bytes_with_unit(selected_total, dec)))
                                            .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, Some(col), cx)),
                                    ),
                            )
                            .when(!sub_str.is_empty(), |row| {
                                row.child(
                                    div()
                                        .w_full()
                                        .text_size(px(11.))
                                        .font_features(tabular_nums())
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(sub_str),
                                )
                            })
                            .child(
                                div()
                                    .w_full()
                                    .h(px(3.5))
                                    .rounded_full()
                                    .bg(cx.theme().muted)
                                    .child(div().w(gpui_kit::relative(bar_scale)).h_full().rounded_full().bg(col.opacity(0.88))),
                            );
                        super::ranked_entry_shell(
                            ("hist-cat-row", ci),
                            None,
                            Some(div().w(px(10.)).h(px(10.)).rounded_full().bg(col).into_any_element()),
                            selected,
                            ci + 1 < count,
                            hover_bg,
                            hairline,
                            row_body,
                            cx,
                        )
                        .cursor_pointer()
                        .border_1()
                        .border_color(if selected { col } else { cx.theme().border.opacity(0.0) })
                        .when(selected, |r| r.bg(col.opacity(0.10)))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.hist_category_filter = if this.hist_category_filter == Some(cat) {
                                None
                            } else {
                                Some(cat)
                            };
                            this.hist_apps_tab = 0;
                            this.hist_apps_scroll.reset();
                            cx.notify();
                        }))
                    }));

                panel.child(self.archive_list("history-category-list", list_col, false, count > 6, cx))
            });

        let app_inspector_panel: Option<AnyElement> =
            self.hist_selected_app.clone().map(|(sel_key, sel_name)| {
                let series = self.hist_app_series.clone();
                let end_day = Local::now().date_naive();
                let start_day = end_day - chrono::Duration::days(29);
                let by_day: HashMap<&str, (u64, u64)> = series
                    .iter()
                    .map(|(day, rx, tx, _, _)| (day.as_str(), (*rx, *tx)))
                    .collect();
                let mut days_30: Vec<(NaiveDate, u64, u64)> = Vec::with_capacity(30);
                for offset in 0..30 {
                    let d = start_day + chrono::Duration::days(offset);
                    let k = tsdb::day_key(d);
                    let (rx, tx) = by_day.get(k.as_str()).copied().unwrap_or((0, 0));
                    days_30.push((d, rx, tx));
                }
                let max_day: u64 = days_30.iter().map(|(_, rx, tx)| rx + tx).max().unwrap_or(1).max(1);
                let total_30d: u64 = days_30.iter().map(|(_, rx, tx)| rx + tx).sum();
                let rx_30d: u64 = days_30.iter().map(|(_, rx, _)| *rx).sum();
                let tx_30d: u64 = days_30.iter().map(|(_, _, tx)| *tx).sum();
                let disk_30d: u64 = series.iter().map(|(_, _, _, dr, dw)| dr + dw).sum();
                let active_days = days_30.iter().filter(|(_, rx, tx)| rx + tx > 0).count();
                let peak_day = days_30
                    .iter()
                    .filter(|(_, rx, tx)| rx + tx > 0)
                    .max_by_key(|(_, rx, tx)| rx + tx)
                    .map(|(d, rx, tx)| (*d, rx + tx));
                let sel_display = config::friendly_app_name(&sel_key, &sel_name);
                let sel_cat = self.cfg.wellbeing.category_for(&sel_key, &sel_display);
                let sel_cat_col = category_color(sel_cat, is_dark);
                let sel_icon = {
                    let mut cache = self.icon_cache.borrow_mut();
                    studio_app_icon(&mut cache, &sel_key, &sel_key, 20.0, cx)
                };
                let app_filter = sel_key
                    .rsplit(['\\', '/'])
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&sel_name)
                    .to_string();

                hairline_panel(cx)
                    .w_full()
                    .p_4()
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
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(sel_icon)
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(format!("30-Day Trend · {sel_display}")))
                                    .child(meta_chip(sel_cat.label(), Some(sel_cat_col), cx))
                                    .child(meta_chip(&format!("{} – {}", start_day.format("%b %d, %Y"), end_day.format("%b %d, %Y")), None, cx))
                                    .child(meta_chip(&format!("Net {}", format::bytes_with_unit(total_30d, dec)), Some(cx.theme().primary), cx))
                                    .when(total_30d > 0, |r| {
                                        r.child(meta_chip(&format!("↓ {}", format::bytes_with_unit(rx_30d, dec)), Some(cx.theme().chart_1), cx))
                                            .child(meta_chip(&format!("↑ {}", format::bytes_with_unit(tx_30d, dec)), Some(cx.theme().chart_2), cx))
                                    })
                                    .when(disk_30d > 0, |r| {
                                        r.child(meta_chip(
                                            &format!(
                                                "Process I/O {}",
                                                format::bytes_with_unit(disk_30d, dec)
                                            ),
                                            None,
                                            cx,
                                        ))
                                    })
                                    .child(meta_chip(
                                        &format!("{active_days}/30d active"),
                                        None,
                                        cx,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        Button::new("hist-drill-st")
                                            .xsmall()
                                            .outline()
                                            .icon(IconName::Monitor)
                                            .label("Open in Screen Time")
                                            .on_click({
                                                let st_key = sel_key.clone();
                                                let st_name = sel_display.clone();
                                                cx.listener(move |this, _, _, cx| {
                                                    this.jump_to_screentime_app(st_key.clone(), st_name.clone(), cx);
                                                })
                                            }),
                                    )
                                    .child(
                                        Button::new("hist-drill-activity")
                                            .xsmall()
                                            .outline()
                                            .icon(IconName::Layers)
                                            .label("Open in Activity")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.jump_to_activity_app(&app_filter, window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("hist-drill-close")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::X)
                                            .tooltip("Close traffic trend")
                                            .accessibility_label("Close traffic trend")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.hist_selected_app = None;
                                                this.hist_app_series.clear();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(if total_30d == 0 {
                        div().text_xs().text_color(cx.theme().muted_foreground).child("No multi-day network traffic recorded in the last 30 days.").into_any_element()
                    } else {
                        let primary_col = cx.theme().primary;
                        let bar_hover = cx.theme().secondary_hover;
                        let muted_col = cx.theme().muted;
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .h(px(52.))
                                    .w_full()
                                    .items_end()
                                    .gap(px(3.))
                                    .children(days_30.into_iter().enumerate().map(|(di, (d, rx, tx))| {
                                        let tot = rx + tx;
                                        let bar_h = if tot > 0 {
                                            ((tot as f32 / max_day as f32) * 48.0).clamp(4.0, 48.0).round()
                                        } else {
                                            2.0
                                        };
                                        let day_lbl = d.format("%b %d").to_string();
                                        let tip = if tot > 0 {
                                            format!(
                                                "{day_lbl} · {} (↓ {} · ↑ {})",
                                                format::bytes_with_unit(tot, dec),
                                                format::bytes_with_unit(rx, dec),
                                                format::bytes_with_unit(tx, dec),
                                            )
                                        } else {
                                            format!("{day_lbl} · No recorded traffic")
                                        };
                                        div()
                                            .id(("hist-app-day", di))
                                            .flex_1()
                                            .h_full()
                                            .flex()
                                            .items_end()
                                            .rounded_sm()
                                            .hover(move |s| s.bg(bar_hover.opacity(0.65)))
                                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(bar_h))
                                                    .when(tot > 0, |b| b.rounded_t_sm().bg(primary_col.opacity(0.86)))
                                                    .when(tot == 0, |b| b.rounded_full().bg(muted_col.opacity(0.65))),
                                            )
                                    })),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .text_size(px(10.5))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(start_day.format("%b %d").to_string())
                                    .when_some(peak_day, |row, (pd, pv)| {
                                        row.child(format!(
                                            "Peak {} ({}) · {active_days}/30d active",
                                            pd.format("%b %d"),
                                            format::bytes_with_unit(pv, dec),
                                        ))
                                    })
                                    .child("Today"),
                            )
                            .into_any_element()
                    })
                    .into_any_element()
            });

        if let Some(inspector) = app_inspector_panel {
            root = root.child(
                div()
                    .id("history-trend")
                    .anchor_scroll(Some(self.history_trend_anchor.clone()))
                    .map(|detail| {
                        if self.history_trend_loading {
                            detail.child(hairline_panel(cx).p_4().child("Loading 30-day activity…"))
                        } else {
                            detail.child(inspector)
                        }
                    }),
            );
        }

        if self.hist_scale == HistScale::Month {
            let cal_gap = px(cal_gap_val);
            let cal_card = hairline_panel(cx)
                .p(if dense_cal { px(12.) } else { px(16.) })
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
                        .child(archive_heading(
                            IconName::CalendarDays,
                            format!("{} Calendar", self.hist_anchor.format("%B %Y")),
                            cx,
                        ))
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(div().child("Less"))
                                .children([0.14f32, 0.30, 0.50, 0.72, 0.94].into_iter().map(|op| {
                                    div().w(px(10.)).h(px(10.)).rounded_sm().bg(cx.theme().primary.opacity(op))
                                }))
                                .child(div().child("More")),
                        ),
                )
                .child(
                    h_flex()
                        .gap(cal_gap)
                        .children(["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"].into_iter().map(|d| {
                            div().flex_1().min_w_0().text_center().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(if compact_cal { &d[..1] } else { d })
                        })),
                )
                .child(
                    v_flex()
                        .w_full()
                        .gap(cal_gap)
                        .children(weeks.into_iter().map(|wk| {
                            let tile_h = if dense_cal { px(48.) } else if compact_cal { px(54.) } else { px(60.) };
                            h_flex().gap(cal_gap).children(wk.into_iter().map(|cell| {
                                if let Some((day, total)) = cell {
                                    let key = format!("{y:04}-{m:02}-{day:02}");
                                    let is_future = key > tsdb::day_key(today);
                                    let recorded = live_rows.iter().any(|row| row.key == key);
                                    let is_today = y == today.year()
                                        && m == today.month()
                                        && day == today.day();
                                    let intensity =
                                        (total as f32 / max_day_bytes as f32).clamp(0.0, 1.0);
                                    let tile_bg = if total == 0 {
                                        cx.theme().secondary
                                    } else {
                                        cx.theme().primary.opacity(0.14 + intensity * 0.44)
                                    };
                                    let tip_lbl =
                                        if let Some(dt) = NaiveDate::from_ymd_opt(y, m, day) {
                                            format!(
                                                "{} · {}",
                                                dt.format("%b %d, %Y"),
                                                if is_future {
                                                    "Future date".into()
                                                } else if recorded {
                                                    format::bytes_with_unit(total, dec)
                                                } else {
                                                    "No data".into()
                                                }
                                            )
                                        } else {
                                            String::new()
                                        };
                                    div()
                                        .id(("cal-day", day as usize))
                                        .when(is_future, |d| d.opacity(0.4))
                                        .when(!is_future, |d| {
                                            let ring = cx.theme().ring;
                                            let tip_aria = tip_lbl.clone();
                                            d.role(Role::Button)
                                                .when(!tip_aria.is_empty(), |el| el.aria_label(tip_aria))
                                                .cursor_pointer()
                                                .focusable()
                                                .tab_stop(true)
                                                .focus_visible(move |s| s.border_color(ring))
                                                .on_key_down(cx.listener(move |this, event: &gpui_kit::KeyDownEvent, _, cx| {
                                                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                                        if let Some(target) = NaiveDate::from_ymd_opt(y, m, day) {
                                                            this.select_history_day(target, cx);
                                                            cx.stop_propagation();
                                                        }
                                                    }
                                                }))
                                        })
                                        .flex_1()
                                        .min_w_0()
                                        .h(tile_h)
                                        .p(if dense_cal {
                                            px(3.)
                                        } else if compact_cal {
                                            px(4.)
                                        } else {
                                            px(6.)
                                        })
                                        .rounded_md()
                                        .border_1()
                                        .border_color(if is_today {
                                            cx.theme().primary
                                        } else {
                                            cx.theme().border.opacity(0.65)
                                        })
                                        .bg(tile_bg)
                                        .hover(|s| {
                                            s.border_color(cx.theme().foreground.opacity(0.35))
                                        })
                                        .when(!tip_lbl.is_empty(), |d| {
                                            d.tooltip(move |window, cx| {
                                                Tooltip::new(tip_lbl.clone()).build(window, cx)
                                            })
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(target) = NaiveDate::from_ymd_opt(y, m, day).filter(|_| !is_future) {
                                                this.select_history_day(target, cx);
                                            }
                                        }))
                                        .child(
                                            v_flex()
                                                .justify_between()
                                                .size_full()
                                                .child(
                                                    h_flex()
                                                        .justify_between()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_features(tabular_nums())
                                                                .font_medium()
                                                                .text_color(cx.theme().foreground)
                                                                .child(format!("{day:02}")),
                                                        )
                                                        .when(is_today, |d| {
                                                            d.child(
                                                                div()
                                                                    .w(px(5.))
                                                                    .h(px(5.))
                                                                    .rounded_full()
                                                                    .bg(cx.theme().primary),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(if dense_cal {
                                                            px(9.0)
                                                        } else {
                                                            px(10.5)
                                                        })
                                                        .font_features(tabular_nums())
                                                        .truncate()
                                                        .text_color(if total > 0 {
                                                            cx.theme().foreground
                                                        } else {
                                                            cx.theme().muted_foreground
                                                        })
                                                        .child(if recorded {
                                                            let (n, unit) = if dec {
                                                                format::bytes_parts_decimal(total)
                                                            } else {
                                                                format::bytes_parts(total)
                                                            };
                                                            let n = if n.contains('.') {
                                                                n.trim_end_matches('0').trim_end_matches('.')
                                                            } else {
                                                                &n
                                                            };
                                                            format!("{n}{unit}")
                                                        } else {
                                                            "—".into()
                                                        }),
                                                ),
                                        )
                                        .into_any_element()
                                } else {
                                    div().flex_1().min_w_0().h(tile_h).into_any_element()
                                }
                            }))
                        })),
                );

            if side_by_side {
                root = root.child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap(gap)
                        .child(
                            cal_card
                                .w(px((vw * 0.43).clamp(360., 500.)))
                                .flex_shrink_0(),
                        )
                        .child(apps_section.flex_1().min_w_0()),
                );
            } else {
                root = root.child(cal_card.w_full()).child(apps_section.w_full());
            }
        } else {
            root = root.child(apps_section.w_full());
        }

        root
    }
}

fn is_generic_or_version_dir(name: &str) -> bool {
    let trim = name.trim();
    if trim.is_empty() {
        return true;
    }
    let low = trim.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "app" | "application" | "bin" | "x64" | "x86" | "win64" | "release" | "debug"
            | "program files" | "program files (x86)" | "windowsapps" | "platform" | "system32"
    ) {
        return true;
    }
    let has_digit = low.chars().any(|c| c.is_ascii_digit());
    let has_alpha = low.chars().any(|c| c.is_ascii_alphabetic());
    has_digit
        && !has_alpha
        && low
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
}

fn disambiguation_hint(path_str: &str, fallback_name: &str) -> Option<String> {
    let p = std::path::Path::new(path_str);
    if let Some(folder) = p.parent().and_then(|par| par.file_name()).and_then(|n| n.to_str()) {
        if !is_generic_or_version_dir(folder) {
            return Some(format!("· {folder}"));
        }
    }
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .or_else(|| {
            let trimmed = fallback_name.trim();
            (!trimmed.is_empty()).then_some(trimmed.strip_suffix(".exe").unwrap_or(trimmed))
        })?;
    let clean = stem.trim();
    (!clean.is_empty()).then(|| format!("· {clean}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_delta_tracks_unflushed_today_traffic() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let db_today = ("2026-12-02".to_string(), 600_u64, 100_u64);
        assert_eq!(today_live_delta(true, 750, 140, &db_today, today), (150, 40));
        assert_eq!(today_live_delta(false, 750, 140, &db_today, today), (0, 0));
        assert_eq!(
            today_live_delta(true, 750, 140, &("2026-12-01".to_string(), 600, 100), today),
            (0, 0)
        );
    }

    #[test]
    fn project_live_rows_adds_or_updates_current_bucket_only_when_today_in_scope() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let prev_month = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        let existing = vec![tsdb::PeriodRow {
            key: "2026-12-02".into(),
            rx: 1000,
            tx: 200,
            ..Default::default()
        }];

        let (updated, inc) = project_live_rows(&existing, HistScale::Month, today, today, 14, 250, 50);
        assert!(inc);
        assert_eq!(updated[0].rx, 1250);
        assert_eq!(updated[0].tx, 250);

        let (fresh_month, inc_fresh) = project_live_rows(&[], HistScale::Month, today, today, 14, 300, 40);
        assert!(inc_fresh);
        assert_eq!(fresh_month.len(), 1);
        assert_eq!(fresh_month[0].key, "2026-12-02");
        assert_eq!(fresh_month[0].rx, 300);

        let (past_month, inc_past) = project_live_rows(&[], HistScale::Month, prev_month, today, 14, 300, 40);
        assert!(!inc_past);
        assert!(past_month.is_empty());

        let (hour_rows, inc_day) = project_live_rows(
            &[tsdb::PeriodRow { key: "14".into(), rx: 10, tx: 5, ..Default::default() }],
            HistScale::Day,
            today,
            today,
            14,
            90,
            15,
        );
        assert!(inc_day);
        assert_eq!((hour_rows[0].rx, hour_rows[0].tx), (100, 20));
    }

    #[test]
    fn merge_history_apps_combines_store_versions_and_cleans_names() {
        let rows = vec![
            tsdb::AppHistoryRow {
                key: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.0\app\chatgpt.exe".into(),
                name: "chatgpt.exe".into(),
                file: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.0\app\chatgpt.exe".into(),
                rx: 700,
                tx: 62,
                wan_rx: 700,
                wan_tx: 62,
                disk_read: 100,
                disk_write: 50,
            },
            tsdb::AppHistoryRow {
                key: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.1\app\chatgpt.exe".into(),
                name: "chatgpt.exe".into(),
                file: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.1\app\chatgpt.exe".into(),
                rx: 250,
                tx: 51,
                wan_rx: 250,
                wan_tx: 51,
                disk_read: 40,
                disk_write: 10,
            },
            tsdb::AppHistoryRow {
                key: r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe".into(),
                name: "brave.exe".into(),
                file: r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe".into(),
                rx: 2_000,
                tx: 400,
                wan_rx: 2_000,
                wan_tx: 400,
                disk_read: 0,
                disk_write: 0,
            },
        ];
        let mut focus = HashMap::new();
        focus.insert(
            r"c:\program files\windowsapps\openai.chatgpt_1.0\app\chatgpt.exe".to_string(),
            120,
        );
        focus.insert(
            r"c:\program files\bravesoftware\brave-browser\application\brave.exe".to_string(),
            900,
        );
        let wellbeing = config::WellbeingConfig::default();

        let merged = merge_history_apps(&rows, &wellbeing, &focus);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].display_name, "Brave Browser");
        assert_eq!(merged[0].category, AppCategory::Browsers);
        assert_eq!(merged[0].today_focus_secs, 900);

        assert_eq!(merged[1].display_name, "ChatGPT");
        assert_eq!(merged[1].category, AppCategory::AiResearch);
        assert_eq!(merged[1].row.rx, 950);
        assert_eq!(merged[1].row.tx, 113);
        assert_eq!(merged[1].row.disk_read, 140);
        assert_eq!(merged[1].row.disk_write, 60);
        assert_eq!(merged[1].today_focus_secs, 120);

        let cats = aggregate_history_categories(&merged);
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[0].category, AppCategory::Browsers);
        assert_eq!(cats[0].total(), 2_400);
        assert_eq!(cats[1].category, AppCategory::AiResearch);
        assert_eq!(cats[1].total(), 1_063);
    }

    #[test]
    fn disambiguation_hint_skips_version_folders() {
        assert_eq!(
            disambiguation_hint(
                r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18.26100.4-0\MsMpEng.exe",
                "MsMpEng.exe"
            )
            .as_deref(),
            Some("· MsMpEng")
        );
        assert_eq!(
            disambiguation_hint(
                r"C:\Tools\BetaChannel\Brave\brave.exe",
                "brave.exe"
            )
            .as_deref(),
            Some("· Brave")
        );
    }
}
