//! Studio sub-pages (`History`, `Diagnostics`, `Designer`, `Settings`)
//! following the Architectural Hairline Observatory & Grouped Rows design system.

use crate::brand::{rssi_accent, studio_app_icon, tabular_nums, temp_accent, usage_accent};
use crate::charts::{StackedTrafficChart, smooth_sparkline};
use crate::pill_preview::render_pill_simulation;
use crate::theme_engine::switch_active_color;
use crate::{
    hairline_panel, inset_well, interactive_card, meta_chip, page_header, page_spacing,
    surface_card, HistScale, OmniStudio, SocketFilter, STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::slider::{Slider, SliderValue};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, hsla, px, App, ClipboardItem, Context, Div, ElementId, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{
    self, Config, Connection, MeterLayout, MetricChip, MultiMonitorMode, PaletteShortcut, PillGrouping, PillShadow, PillShape, PillSpacing, Placement,
    ThemePreset, FONT_CHOICES,
};
use omnimeter_core::format::{self, UnitMode};
use omnimeter_core::limits;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_sensors::battery_advisor::{
    analyze_battery_health, execute_battery_fix, BatteryFixAction, BatteryHealthSeverity,
    ChargeCapStatus,
};
use omnimeter_sensors::network::AdapterKind;
use omnimeter_storage as tsdb;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
    SIGDN_FILESYSPATH,
};

fn pick_save_backup_path() -> Option<PathBuf> {
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(w!("Backup OmniMeter History Database"));
        let _ = base.SetDefaultExtension(w!("db"));
        let default_name = windows::core::HSTRING::from(format!(
            "omnimeter-backup-{}.db",
            Local::now().format("%Y%m%d")
        ));
        let _ = base.SetFileName(&default_name);
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("SQLite History Database (*.db)"),
            pszSpec: w!("*.db"),
        }];
        let _ = base.SetFileTypes(&filters);
        let _ = base.SetOptions(FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT);
        if base.Show(None).is_err() {
            return None;
        }
        let item = base.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn pick_open_restore_path() -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(w!("Restore OmniMeter Backup or SpeedMeter history.db"));
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: w!("SQLite History Databases (*.db;*.omnibak)"),
                pszSpec: w!("*.db;*.omnibak"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All Files (*.*)"),
                pszSpec: w!("*.*"),
            },
        ];
        let _ = base.SetFileTypes(&filters);
        let _ = base.SetOptions(FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
        if base.Show(None).is_err() {
            return None;
        }
        let item = base.GetResult().ok()?;
        let pwstr: windows::core::PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        let _ = PCWSTR::null();
        s.map(PathBuf::from)
    }
}

fn studio_switch(id: impl Into<ElementId>, checked: bool, cx: &App) -> Switch {
    Switch::new(id)
        .checked(checked)
        .color(switch_active_color(cx))
}

fn stepper_value_badge(text: impl Into<String>, cx: &App) -> Div {
    div()
        .min_w(px(54.))
        .px_2p5()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border.opacity(0.75))
        .bg(cx.theme().muted)
        .text_center()
        .text_xs()
        .font_features(tabular_nums())
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(text.into())
}

fn hex_hsla(rgb: u32) -> gpui_kit::Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-5 {
        return hsla(0.0, 0.0, l, 1.0);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - r).abs() < 1e-5 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < 1e-5 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    hsla(h, s, l, 1.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection { General, Monitoring, Quotas, Maintenance }

fn format_period_bucket(scale: HistScale, anchor: NaiveDate, key: &str) -> (String, String) {
    match scale {
        HistScale::Day => {
            if let Ok(h) = key.parse::<u32>() {
                let short = format!("{h:02}h");
                let span = format!("{h:02}:00 – {h:02}:59");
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

fn settings_row(
    title: &str,
    desc: &str,
    control: gpui_kit::AnyElement,
    hairline: Option<gpui_kit::Hsla>,
    cx: &gpui_kit::App,
) -> Div {
    h_flex()
        .w_full()
        .px_4()
        .py_3()
        .justify_between()
        .items_center()
        .gap_4()
        .flex_wrap()
        .when_some(hairline, |row, col| row.border_b_1().border_color(col))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(160.))
                .gap_0p5()
                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).child(title.to_string()))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(desc.to_string())),
        )
        .child(h_flex().min_w_0().max_w_full().items_center().gap_2().child(control))
}

struct HistBarPoint {
    label: String,
    full_period: String,
    rx: u64,
    tx: u64,
}

impl OmniStudio {
    fn run_backup(&mut self, path: std::path::PathBuf, restoring: bool, cx: &mut Context<Self>) {
        if self.maintenance_busy { return; }
        self.maintenance_busy = true;
        self.status_toast = Some(if restoring { "Importing missing days…" } else { "Saving backup…" }.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move {
                let db = config::db_path();
                if restoring {
                    tsdb::open_writer(&db).and_then(|mut dst| tsdb::restore_from_path(&mut dst, &path, false))
                        .map(|s| {
                            let _ = control::send_command(&ControlCommand::HistoryImported);
                            format!("Imported {} days. Existing days were kept.", s.days_imported)
                        })
                } else {
                    tsdb::backup_to_path(&db, &path).map(|()| format!("Backup saved to {}", path.display()))
                }.map_err(|e| e.to_string())
            }).await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.status_is_err = result.is_err();
                if restoring && result.is_ok() {
                    this.reload_history();
                    this.maybe_reload_recent_minutes(true);
                }
                this.status_toast = Some(result.unwrap_or_else(|e| format!("History operation failed: {e}")));
                cx.notify();
            });
        }).detach();
    }


    pub(crate) fn render_history(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let scales = [
            (HistScale::Day, "Day"),
            (HistScale::Month, "Month"),
            (HistScale::Year, "Year"),
            (HistScale::All, "All Time"),
        ];
        let scale_ix = scales.iter().position(|(s, _)| *s == self.hist_scale).unwrap_or(1);
        let chart_rx: u64 = self.hist_rows.iter().map(|r| r.rx).sum();
        let chart_tx: u64 = self.hist_rows.iter().map(|r| r.tx).sum();
        let (total_rx, total_tx) = self.history_day_total.unwrap_or((chart_rx, chart_tx));
        let detailed_history_partial = self.hist_scale == HistScale::Day && (chart_rx < total_rx || chart_tx < total_tx);
        let bars: Vec<HistBarPoint> = self
            .hist_rows
            .iter()
            .map(|r| {
                let (label, full_period) = format_period_bucket(self.hist_scale, self.hist_anchor, &r.key);
                HistBarPoint {
                    label,
                    full_period,
                    rx: r.rx,
                    tx: r.tx,
                }
            })
            .collect();
        let active_buckets = bars.iter().filter(|b| b.rx + b.tx > 0).count();

        let today = Local::now().date_naive();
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
        let max_day_bytes = self.hist_rows.iter().map(|r| r.total()).max().unwrap_or(1).max(1);

        let mut calendar_cells: Vec<Option<(u32, u64)>> = vec![None; leading_blanks];
        for day in 1..=days_in_m {
            let key = format!("{:04}-{:02}-{:02}", y, m, day);
            let total = self.hist_rows.iter().find(|r| r.key == key).map(|r| r.total()).unwrap_or(0);
            calendar_cells.push(Some((day, total)));
        }
        while !calendar_cells.len().is_multiple_of(7) {
            calendar_cells.push(None);
        }
        let weeks: Vec<Vec<Option<(u32, u64)>>> = calendar_cells.chunks(7).map(|c| c.to_vec()).collect();

        let dl_stat = self.kpi_cell("DOWNLOADED", format::bytes(total_rx), "Selected Period".into(), cx.theme().chart_1, IconName::ArrowDown, cx);
        let ul_stat = self.kpi_cell("UPLOADED", format::bytes(total_tx), "Selected Period".into(), cx.theme().chart_2, IconName::ArrowUp, cx);
        let tot_stat = self.kpi_cell(
            "TOTAL TRAFFIC",
            format::bytes(total_rx + total_tx),
            if detailed_history_partial { "Daily archive total".into() } else { format!("{active_buckets} active intervals") },
            cx.theme().primary,
            IconName::Database,
            cx,
        );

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
            HistScale::Month => self.hist_anchor.year() == today.year() && self.hist_anchor.month() == today.month(),
            HistScale::Year => self.hist_anchor.year() == today.year(),
            HistScale::All => true,
        };
        let can_step_prev = self.hist_scale != HistScale::All;
        let can_step_next = match self.hist_scale {
            HistScale::Day => self.hist_anchor < today,
            HistScale::Month => (self.hist_anchor.year(), self.hist_anchor.month()) < (today.year(), today.month()),
            HistScale::Year => self.hist_anchor.year() < today.year(),
            HistScale::All => false,
        };

        let mut root = v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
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
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                Button::new("hist-prev")
                                    .outline()
                                    .small()
                                    .icon(IconName::ChevronLeft)
                                    .disabled(!can_step_prev)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hist_pinned_hour = None;
                                        this.step_history(-1);
                                        cx.notify();
                                    })),
                            )
                            .child(meta_chip(&period_pill_label, None, cx))
                            .child(
                                Button::new("hist-next")
                                    .outline()
                                    .small()
                                    .icon(IconName::ChevronRight)
                                    .disabled(!can_step_next)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hist_pinned_hour = None;
                                        this.step_history(1);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        Button::new("hist-today")
                            .small()
                            .when(is_current_period && self.hist_scale == HistScale::Day, |b| b.primary())
                            .when(!(is_current_period && self.hist_scale == HistScale::Day), |b| b.outline())
                            .label("Today")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let now = Local::now().date_naive();
                                if this.hist_scale == HistScale::All
                                    || (this.hist_scale == HistScale::Month
                                        && this.hist_anchor.year() == now.year()
                                        && this.hist_anchor.month() == now.month())
                                {
                                    this.hist_scale = HistScale::Day;
                                }
                                this.hist_anchor = now;
                                this.hist_pinned_hour = None;
                                this.reload_history();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("export-csv")
                            .outline()
                            .small()
                            .icon(IconName::Download)
                            .label("Export CSV")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
                                    let out = config::data_dir().join("omnimeter-export.csv");
                                    match tsdb::export_days_csv(&db, &out) {
                                        Ok(n) => {
                                            this.status_is_err = false;
                                            this.status_toast = Some(format!("Exported {n} rows to {}", out.display()));
                                        }
                                        Err(e) => {
                                            this.status_is_err = true;
                                            this.status_toast = Some(format!("Export error: {e}"));
                                        }
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("export-json")
                            .outline()
                            .small()
                            .icon(IconName::FileText)
                            .label("Export JSON")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let out = config::data_dir().join("omnimeter-history-export.json");
                                let payload = serde_json::json!({
                                    "scale": match this.hist_scale {
                                        HistScale::Day => "day",
                                        HistScale::Month => "month",
                                        HistScale::Year => "year",
                                        HistScale::All => "all",
                                    },
                                    "anchor": this.hist_anchor.format("%Y-%m-%d").to_string(),
                                    "quota_unit": if this.cfg.limits.decimal_gb { "GB" } else { "GiB" },
                                    "total_rx_bytes": total_rx,
                                    "total_tx_bytes": total_tx,
                                    "buckets": this.hist_rows.iter().map(|r| serde_json::json!({
                                        "key": r.key,
                                        "rx_bytes": r.rx,
                                        "tx_bytes": r.tx,
                                        "wan_rx_bytes": r.wan_rx,
                                        "wan_tx_bytes": r.wan_tx,
                                    })).collect::<Vec<_>>(),
                                    "top_apps": this.hist_apps.iter().map(|a| serde_json::json!({
                                        "name": a.name,
                                        "key": a.key,
                                        "rx_bytes": a.rx,
                                        "tx_bytes": a.tx,
                                        "wan_rx_bytes": a.wan_rx,
                                        "wan_tx_bytes": a.wan_tx,
                                    })).collect::<Vec<_>>(),
                                });
                                match serde_json::to_string_pretty(&payload)
                                    .map_err(std::io::Error::other)
                                    .and_then(|s| std::fs::write(&out, s))
                                {
                                    Ok(()) => {
                                        cx.write_to_clipboard(ClipboardItem::new_string(out.to_string_lossy().to_string()));
                                        this.status_is_err = false;
                                        this.status_toast = Some(format!("Exported JSON & copied path: {}", out.display()));
                                    }
                                    Err(e) => {
                                        this.status_is_err = true;
                                        this.status_toast = Some(format!("JSON export failed: {e}"));
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        TabBar::new("hist-scale")
                            .segmented()
                            .small()
                            .selected_index(scale_ix)
                            .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                                if let Some(&(s, _)) = scales.get(*ix) {
                                    this.hist_scale = s;
                                    this.hist_pinned_hour = None;
                                    this.reload_history();
                                    cx.notify();
                                }
                            }))
                            .child(Tab::new().label("Day"))
                            .child(Tab::new().label("Month"))
                            .child(Tab::new().label("Year"))
                            .child(Tab::new().label("All")),
                    )
                    .into_any_element(),
                cx,
            ))
            // Unified 3-column hairline summary band
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child(if vw >= 760.0 {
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
            .when(detailed_history_partial, |page| page.child(
                inset_well(cx).text_sm().text_color(cx.theme().muted_foreground)
                    .child("Hourly records are incomplete for this day. The totals above come from the daily archive."),
            ))
            // Stacked Traffic Chart stage (Coral Download + Steel-Sky Upload)
            .child(
                hairline_panel(cx)
                    .h(px(300.))
                    .p_4()
                    .gap_3()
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
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(match self.hist_scale {
                                        HistScale::Day => "Hourly Wire Traffic",
                                        HistScale::Month => "Daily Wire Traffic",
                                        HistScale::Year => "Monthly Wire Traffic",
                                        HistScale::All => "Annual Wire Traffic",
                                    }))
                                    .when_some(self.hist_pinned_hour.filter(|_| self.hist_scale == HistScale::Day), |row, hr| {
                                        row.child(meta_chip(&format!("Pinned {hr:02}:00"), Some(cx.theme().primary), cx))
                                            .child(Button::new("hist-clear-pin").xsmall().ghost().label("Clear").on_click(cx.listener(|this, _, _, cx| {
                                                this.hist_pinned_hour = None;
                                                cx.notify();
                                            })))
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(meta_chip("↓ Download", Some(cx.theme().primary), cx))
                                    .child(meta_chip("↑ Upload", Some(cx.theme().chart_2), cx)),
                            ),
                    )
                    .child(if bars.is_empty() {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("No traffic recorded for this period yet.")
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
                        div()
                            .w_full()
                            .h(px(228.))
                            .child(StackedTrafficChart::new(
                                format!("hist-bar-{}-{}", scale_ix, self.hist_anchor),
                                bars,
                                |b| b.label.clone().into(),
                                |b| b.rx as f64,
                                |b| b.tx as f64,
                                |v| format::bytes(v.max(0.0) as u64).into(),
                            )
                            .interactive(!self.palette_open && self.palette_t <= 0.01)
                            .pinned_index(pinned_hour_ix)
                            .tooltip_title(|b| b.full_period.clone().into()))
                            .into_any_element()
                    }),
            );

        let apps_section = hairline_panel(cx)
            .min_w_0()
            .p_4()
            .gap_3()
            .overflow_hidden()
            .child(
                v_flex()
                    .gap_1p5()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(h_flex().justify_between().items_center().gap_2()
                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Top apps"))
                        .when(!self.hist_apps.is_empty(), |row| row.child(meta_chip(
                            &format!("{} shown", self.hist_apps.len()), None, cx))))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground)
                        .child(if self.cfg.exclude_lan_from_app_history {
                            "Share of captured internet traffic"
                        } else {
                            "Share of all captured app traffic"
                        }))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground)
                        .child("App capture and interface counters measure different traffic. App totals can also be incomplete when capture is interrupted.")),
            )
            .when(self.hist_apps.is_empty(), |t| {
                let msg = if self.svc_running {
                    "No application traffic was recorded for this period and filter."
                } else if self.svc_installed {
                    "No app traffic was recorded for this period and filter. The capture service is currently stopped."
                } else {
                    "No app traffic was recorded for this period and filter. Install the capture service to record future traffic."
                };
                t.child(
                    v_flex()
                        .py_4()
                        .gap_2p5()
                        .items_start()
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(msg))
                        .when(!self.svc_installed || !self.svc_running, |box_col| {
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
            .when(!self.hist_apps.is_empty(), |panel| {
                let count = self.hist_apps.len();
                let period_total = self.captured_period_bytes.max(1) as f32;
                panel.child(
                    v_flex().overflow_hidden().children(self.hist_apps.iter().enumerate().map(|(i, a)| {
                        let share_pct = (a.total() as f32 / period_total * 100.0).clamp(0.0, 100.0);
                        let app_icon = {
                            let mut cache = self.icon_cache.borrow_mut();
                            studio_app_icon(&mut cache, &a.key, &a.file, 20.0, cx)
                        };
                        let hover_bg = cx.theme().secondary_hover;
                        v_flex()
                            .px_2()
                            .py_2()
                            .gap_1p5()
                            .rounded_md()
                            .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                            .hover(move |s| s.bg(hover_bg))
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
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).w(px(24.)).child(format!("#{:02}", i + 1)))
                                            .child(app_icon)
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(a.name.clone())),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .flex_shrink_0()
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format::bytes(a.total())))
                                            .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(3.0))
                                    .rounded_full()
                                    .bg(cx.theme().muted)
                                    .child(div().w(gpui_kit::relative(share_pct / 100.0)).h_full().rounded_full().bg(cx.theme().primary.opacity(0.84))),
                            )
                    })),
                )
            });

        if self.hist_scale == HistScale::Month {
            let compact_cal = vw < 720.0;
            let cal_card = hairline_panel(cx)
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
                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(format!("{} Calendar", self.hist_anchor.format("%B %Y"))))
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
                        .gap(if compact_cal { px(3.) } else { px(5.) })
                        .children(["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"].into_iter().map(|d| {
                            div().flex_1().min_w_0().text_center().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(if compact_cal { &d[..1] } else { d })
                        })),
                )
                .children(weeks.into_iter().map(|wk| {
                    let tile_h = if compact_cal { px(54.) } else { px(60.) };
                    h_flex().gap(if compact_cal { px(3.) } else { px(5.) }).children(wk.into_iter().map(|cell| {
                        if let Some((day, total)) = cell {
                            let is_today = y == today.year() && m == today.month() && day == today.day();
                            let intensity = (total as f32 / max_day_bytes as f32).clamp(0.0, 1.0);
                            let tile_bg = if total == 0 {
                                cx.theme().secondary
                            } else {
                                cx.theme().primary.opacity(0.14 + intensity * 0.44)
                            };
                            div()
                                .id(format!("cal-day-{day}"))
                                .cursor_pointer()
                                .flex_1()
                                .min_w_0()
                                .h(tile_h)
                                .p(if compact_cal { px(4.) } else { px(6.) })
                                .rounded_md()
                                .border_1()
                                .border_color(if is_today { cx.theme().primary } else { cx.theme().border.opacity(0.65) })
                                .bg(tile_bg)
                                .hover(|s| s.border_color(cx.theme().foreground.opacity(0.35)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(target) = NaiveDate::from_ymd_opt(y, m, day) {
                                        this.hist_anchor = target;
                                        this.hist_scale = HistScale::Day;
                                        this.reload_history();
                                        cx.notify();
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
                                                .when(is_today, |d| d.child(div().w(px(5.)).h(px(5.)).rounded_full().bg(cx.theme().primary))),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_features(tabular_nums())
                                                .truncate()
                                                .text_color(if total > 0 { cx.theme().foreground } else { cx.theme().muted_foreground })
                                                .child(if total > 0 { format::bytes(total) } else { "—".into() }),
                                        ),
                                )
                                .into_any_element()
                        } else {
                            div().flex_1().min_w_0().h(tile_h).into_any_element()
                        }
                    }))
                }));

            if vw >= 910.0 {
                root = root.child(
                    h_flex()
                        .gap(gap)
                        .items_start()
                        .child(cal_card.w(px(560.)).flex_shrink_0())
                        .child(apps_section.flex_1()),
                );
            } else {
                root = root
                    .child(cal_card.w_full().max_w(px(620.)))
                    .child(apps_section.w_full());
            }
        } else {
            root = root.child(apps_section.w_full());
        }
        root
    }

    pub(crate) fn render_diagnostics(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let latest = self.snap.latest().unwrap_or_default();
        let ping_targets = ["1.1.1.1", "8.8.8.8", "9.9.9.9"];
        let rssi_bars = if !self.snap.is_fresh() || self.snap.wifi_ssid.is_empty() {
            0
        } else if self.snap.wifi_rssi_dbm >= -55 {
            4
        } else if self.snap.wifi_rssi_dbm >= -67 {
            3
        } else if self.snap.wifi_rssi_dbm >= -78 {
            2
        } else {
            1
        };

        let sock_q = self.socket_search.read(cx).value().trim().to_ascii_lowercase();
        let sock_filter = self.socket_filter;
        let mut filtered_sockets: Vec<_> = self
            .sockets
            .iter()
            .filter(|s| match sock_filter {
                SocketFilter::All => true,
                SocketFilter::TcpV4 => s.proto == "TCPv4",
                SocketFilter::TcpV6 => s.proto == "TCPv6",
                SocketFilter::Udp => s.proto == "UDPv4",
                SocketFilter::Established => s.state == "ESTABLISHED",
                SocketFilter::Listening => s.state == "LISTEN",
            })
            .filter(|s| {
                if sock_q.is_empty() {
                    return true;
                }
                let pname = self
                    .pid_names
                    .get(&s.pid)
                    .map(|n| n.to_ascii_lowercase())
                    .unwrap_or_default();
                s.pid.to_string().contains(&sock_q)
                    || pname.contains(&sock_q)
                    || s.proto.to_ascii_lowercase().contains(&sock_q)
                    || s.local_addr.to_ascii_lowercase().contains(&sock_q)
                    || s.remote_addr.to_ascii_lowercase().contains(&sock_q)
                    || s.local_port.to_string().contains(&sock_q)
                    || s.remote_port.to_string().contains(&sock_q)
                    || s.state.to_ascii_lowercase().contains(&sock_q)
            })
            .collect();
        let matched_sockets = filtered_sockets.len();
        filtered_sockets.truncate(self.socket_limit);

        let fresh = self.snap.is_fresh();
        let reply = fresh && latest.ping_for_target(&self.cfg.ping_target).is_some();
        let ping_history = omnimeter_ipc::shm::probe_readings(&self.snap.samples, &self.cfg.ping_target, 60);
        let measured: Vec<_> = ping_history.iter().copied().filter(|v| v.is_finite()).collect();
        let ping_quality = if ping_history.is_empty() {
            "Waiting for probes".to_string()
        } else {
            let unanswered = ping_history.len() - measured.len();
            let loss = unanswered as f32 * 100.0 / ping_history.len() as f32;
            let jitter = omnimeter_sensors::probe::reply_jitter(&ping_history)
                .map(|ms| format!("Jitter {ms:.1} ms · "))
                .unwrap_or_default();
            format!("{jitter}Loss {loss:.1}% · {unanswered}/{} unanswered", ping_history.len())
        };
        let ping_max = measured.iter().copied().fold(0.0_f32, f32::max);
        let stats = if measured.is_empty() { "No replies in this window".to_string() } else {
            let min = measured.iter().copied().fold(f32::MAX, f32::min);
            let avg = measured.iter().sum::<f32>() / measured.len() as f32;
            format!("Min {} · Avg {} · Max {}", format::latency(min), format::latency(avg), format::latency(ping_max))
        };
        let ping_y_hi = (ping_max * 1.25).max(55.0);
        let ping_line_col = if !reply { cx.theme().muted_foreground } else if latest.ping_ms >= self.cfg.alerts.high_ping_ms {
            cx.theme().red
        } else if latest.ping_ms >= 50.0 {
            cx.theme().yellow
        } else {
            cx.theme().green
        };

        let ping_cell = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Activity).small().text_color(ping_line_col))
                            .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("ICMP LATENCY & JITTER")),
                    )
                    .child(meta_chip(
                        &self.cfg.ping_target,
                        Some(ping_line_col),
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .items_baseline()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap_3()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_features(tabular_nums())
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(if reply {
                                        format::latency(latest.ping_ms)
                                    } else if !fresh {
                                        "Live data unavailable".into()
                                    } else if ping_history.is_empty() {
                                        "Waiting for probes".into()
                                    } else {
                                        "No recent reply".into()
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(ping_quality),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .font_features(tabular_nums())
                            .text_color(cx.theme().muted_foreground)
                            .child(meta_chip(&stats, None, cx)),
                    ),
            )
            .child(
                inset_well(cx)
                    .h(px(62.))
                    .p_2()
                    .child(smooth_sparkline(
                        ping_history,
                        ping_line_col,
                        1.85,
                        0.22,
                        Some((0.0, ping_y_hi)),
                        vec![
                            (20.0, cx.theme().green.opacity(0.26)),
                            (50.0, cx.theme().yellow.opacity(0.32)),
                        ],
                        true,
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .children(ping_targets.into_iter().map(|t| {
                        let active = self.cfg.ping_target == t;
                        Button::new(format!("ping-t-{t}"))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(t)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_ping_target(t, window, cx);
                            }))
                    }))
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(&self.ping_input).small()))
                    .child(
                        Button::new("ping-apply")
                            .small()
                            .outline()
                            .label("Apply")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let t = this.ping_input.read(cx).value().to_string();
                                this.apply_ping_target(&t, window, cx);
                            })),
                    ),
            );

        let wifi_col = rssi_accent(self.snap.wifi_rssi_dbm, cx);
        let wifi_cell = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Wifi).small().text_color(if rssi_bars == 0 { cx.theme().muted_foreground } else { wifi_col }))
                            .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("WI-FI PHY & SIGNAL")),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_end()
                            .children((1..=4).map(|b| {
                                div()
                                    .w(px(4.))
                                    .h(px(4. + b as f32 * 3.5))
                                    .rounded_sm()
                                    .bg(if b <= rssi_bars { wifi_col } else { cx.theme().muted })
                            })),
                    ),
            )
            .child(
                div()
                    .text_2xl()
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .child(if rssi_bars == 0 {
                        "Wi-Fi unavailable".into()
                    } else {
                        self.snap.wifi_ssid.clone()
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .font_features(tabular_nums())
                    .text_color(cx.theme().muted_foreground)
                    .child(if rssi_bars == 0 { "No current Wi-Fi reading from Windows.".to_string() } else {
                        let rate = if self.snap.wifi_link_mbps > 0 { format!("{} Mbps", self.snap.wifi_link_mbps) } else { "unavailable".into() };
                        format!("Estimated signal {} dBm · Receive link rate {rate}", self.snap.wifi_rssi_dbm)
                    }),
            );

        let is_auto_conn = self.cfg.connection == Connection::Auto;

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Inspect adapters, response times and connections",
                IconName::Network,
                "Network & Ping",
                Button::new("bind-auto-wan")
                    .small()
                    .when(is_auto_conn, |b| b.primary())
                    .when(!is_auto_conn, |b| b.outline())
                    .label(if is_auto_conn { "Auto Primary (Active)" } else { "Switch to Auto Primary" })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.connection = Connection::Auto;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                cx,
            ))
            // Unified Latency + Wi-Fi Hairline Band
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child(if vw >= 860.0 {
                        h_flex()
                            .w_full()
                            .items_stretch()
                            .child(ping_cell.border_r_1().border_color(hairline))
                            .child(wifi_cell)
                            .into_any_element()
                    } else {
                        v_flex()
                            .w_full()
                            .child(ping_cell.border_b_1().border_color(hairline))
                            .child(wifi_cell)
                            .into_any_element()
                    }),
            )
            // Adapters hairline ledger (Up & physical interfaces prioritized first)
            .child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Network Adapters & VPN Tunnels"))
                    .child(hairline_panel(cx).overflow_hidden().children({
                        let mut sorted: Vec<_> = self.adapters.iter().collect();
                        sorted.sort_by_key(|a| (
                            !a.up,
                            matches!(a.kind, AdapterKind::Virtual),
                            a.name.to_lowercase(),
                        ));
                        let count = sorted.len();
                        sorted.into_iter().enumerate().map(move |(i, a)| {
                            let is_selected = matches!(&self.cfg.connection, Connection::Adapter { id, .. } if id == &a.id);
                            let id = a.id.clone();
                            let name = a.name.clone();
                            let kind_tag = match a.kind {
                                AdapterKind::WiFi => "Wi-Fi",
                                AdapterKind::Ethernet => "Ethernet",
                                AdapterKind::VpnTunnel => "Tunnel / VPN",
                                AdapterKind::Virtual => "Virtual",
                            };
                            let hover_bg = cx.theme().secondary_hover;
                            h_flex()
                                .id(format!("ad-row-{i}"))
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2p5()
                                .px_4()
                                .py_3()
                                .when(is_selected, |r| r.bg(cx.theme().primary.opacity(0.08)))
                                .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.65)))
                                .hover(move |s| s.bg(hover_bg))
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(if a.up { cx.theme().green } else { cx.theme().muted_foreground }))
                                        .child(div().text_sm().font_medium().text_color(cx.theme().foreground).child(a.name.clone()))
                                        .child(meta_chip(kind_tag, None, cx)),
                                )
                                .child(
                                    h_flex()
                                        .gap_3()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!("{} · {}", a.description, a.ipv4.as_deref().unwrap_or("offline"))),
                                        )
                                        .child(
                                            Button::new(format!("bind-ad-{i}"))
                                                .small()
                                                .when(is_selected, |b| b.primary().label("Active"))
                                                .when(!is_selected, |b| b.outline().label("Bind"))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.cfg.connection = Connection::Adapter { id: id.clone(), name: name.clone() };
                                                    this.save_and_apply(window, cx);
                                                })),
                                        ),
                                )
                        })
                    })),
            )
            // Sockets table (Protocol/State filters + Process Name + PID + Selected Inspector + Jump-to-PID)
            .child(
                v_flex()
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
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Active Network Connections"))
                                    .child(meta_chip(&format!("{} of {} matches", filtered_sockets.len(), matched_sockets), None, cx)),
                            )
                            .child(
                                div().w(px(250.)).child(
                                    Input::new(&self.socket_search)
                                        .small()
                                        .cleanable(!sock_q.is_empty())
                                        .prefix(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground)),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .children([
                                (SocketFilter::All, "All", "sf-all"),
                                (SocketFilter::TcpV4, "TCPv4", "sf-tcp4"),
                                (SocketFilter::TcpV6, "TCPv6", "sf-tcp6"),
                                (SocketFilter::Udp, "UDP", "sf-udp"),
                                (SocketFilter::Established, "Established", "sf-est"),
                                (SocketFilter::Listening, "Listening", "sf-lst"),
                            ].into_iter().map(|(flt, lbl, id)| {
                                let on = self.socket_filter == flt;
                                Button::new(id)
                                    .xsmall()
                                    .when(on, |b| b.primary())
                                    .when(!on, |b| b.outline())
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.socket_filter = flt;
                                        this.socket_limit = 64;
                                        cx.notify();
                                    }))
                            })),
                    )
                    .when_some(self.selected_socket.clone(), |col, sel| {
                        let proc_label = self
                            .pid_names
                            .get(&sel.pid)
                            .cloned()
                            .unwrap_or_else(|| "Service / Protected".into());
                        let has_remote = sel.remote_addr != "*"
                            && sel.remote_addr != "0.0.0.0"
                            && sel.remote_addr != "::";
                        let remote_disp = if !has_remote && sel.remote_port == 0 {
                            "Unbound / Any".to_string()
                        } else {
                            format!("{}:{}", sel.remote_addr, sel.remote_port)
                        };
                        let rdns = self.rdns_cache.get(&sel.remote_addr).cloned();
                        let remote_ip = sel.remote_addr.clone();
                        let pid_jump = sel.pid;
                        let copy_txt = format!(
                            "{} (PID {}) · {} · Local {}:{} -> Remote {}",
                            proc_label, sel.pid, sel.proto, sel.local_addr, sel.local_port, remote_disp
                        );
                        col.child(
                            h_flex()
                                .px_3()
                                .py_2()
                                .gap_2p5()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .rounded_lg()
                                .bg(cx.theme().primary.opacity(0.08))
                                .border_1()
                                .border_color(cx.theme().primary.opacity(0.35))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .text_xs()
                                        .child(meta_chip(sel.proto, Some(cx.theme().primary), cx))
                                        .child(div().font_semibold().text_color(cx.theme().foreground).child(format!("{proc_label} · PID {}", sel.pid)))
                                        .child(div().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).child(format!("{}:{} → {}", sel.local_addr, sel.local_port, remote_disp)))
                                        .when_some(rdns, |r, host| r.child(meta_chip(&host, Some(cx.theme().chart_2), cx))),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .when(has_remote && !self.rdns_cache.contains_key(&remote_ip), |r| {
                                            let ip = remote_ip.clone();
                                            r.child(
                                                Button::new("sock-rdns")
                                                    .xsmall()
                                                    .outline()
                                                    .disabled(self.rdns_busy)
                                                    .label(if self.rdns_busy { "Resolving…" } else { "Resolve Host" })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.resolve_socket_host(ip.clone(), cx);
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sock-copy")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::Copy)
                                                .label("Copy")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_txt.clone()));
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Copied socket endpoint details".into());
                                                    cx.notify();
                                                })),
                                        )
                                        .when(pid_jump > 0, |r| {
                                            r.child(
                                                Button::new("sock-jump-pid")
                                                    .xsmall()
                                                    .primary()
                                                    .icon(IconName::Layers)
                                                    .label("Inspect in Apps")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.jump_to_pid(pid_jump, window, cx);
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sock-deselect")
                                                .xsmall()
                                                .ghost()
                                                .label("Close")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.selected_socket = None;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                    })
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .py_2()
                                    .px_4()
                                    .gap_2()
                                    .bg(cx.theme().muted)
                                    .border_b_1()
                                    .border_color(hairline)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(div().w(px(148.)).child("PROCESS · PID"))
                                    .child(div().w(px(64.)).child("PROTO"))
                                    .child(div().flex_1().min_w_0().child("LOCAL ENDPOINT"))
                                    .child(div().flex_1().min_w_0().child("REMOTE ENDPOINT"))
                                    .child(div().w(px(108.)).text_right().child("STATE")),
                            )
                            .children(filtered_sockets.into_iter().enumerate().map(|(i, s)| {
                                let proc_name = self
                                    .pid_names
                                    .get(&s.pid)
                                    .cloned()
                                    .unwrap_or_else(|| "Service / Protected".into());
                                let st_dot = match s.state {
                                    "ESTABLISHED" => Some(cx.theme().green),
                                    "LISTEN" => Some(cx.theme().blue),
                                    "UDP" => Some(cx.theme().chart_2),
                                    _ => Some(cx.theme().yellow),
                                };
                                let remote = if (s.remote_addr == "0.0.0.0" || s.remote_addr == "*" || s.remote_addr == "::") && s.remote_port == 0 {
                                    "—".to_string()
                                } else {
                                    format!("{}:{}", s.remote_addr, s.remote_port)
                                };
                                let is_sel = self.selected_socket.as_ref() == Some(s);
                                let row_clone = s.clone();
                                let hover_bg = cx.theme().secondary_hover;
                                h_flex()
                                    .id(("sock-row", i))
                                    .cursor_pointer()
                                    .py_2()
                                    .px_4()
                                    .gap_2()
                                    .items_center()
                                    .text_xs()
                                    .when(is_sel, |r| r.bg(cx.theme().primary.opacity(0.10)))
                                    .hover(move |r| r.bg(hover_bg))
                                    .border_b_1()
                                    .border_color(hairline.opacity(0.45))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_socket = Some(row_clone.clone());
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .w(px(148.))
                                            .gap_1p5()
                                            .items_center()
                                            .min_w_0()
                                            .child(div().font_medium().text_color(cx.theme().foreground).truncate().child(proc_name))
                                            .child(
                                                div()
                                                    .font_features(tabular_nums())
                                                    .flex_shrink_0()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!("{}", s.pid)),
                                            ),
                                    )
                                    .child(div().w(px(64.)).child(meta_chip(s.proto, None, cx)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(cx.theme().foreground)
                                            .child(format!("{}:{}", s.local_addr, s.local_port)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(if remote == "—" { cx.theme().muted_foreground } else { cx.theme().foreground })
                                            .child(remote),
                                    )
                                    .child(div().w(px(108.)).flex().justify_end().child(meta_chip(s.state, st_dot, cx)))
                            })),
                    ),
            )
            .when(matched_sockets > self.socket_limit, |page| page.child(
                Button::new("sockets-more").outline().small().label("Show 64 more connections")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.socket_limit = this.socket_limit.saturating_add(64);
                        cx.notify();
                    }))
            ))
    }

    pub(crate) fn render_hardware(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let fresh = self.snap.is_fresh();
        let latest = self.snap.latest().unwrap_or_default();
        let specs = &self.snap.specs;
        let gpu0 = self.snap.gpus.first().cloned().unwrap_or_default();

        let uptime_fmt = {
            let s = specs.uptime_secs;
            let days = s / 86_400;
            let hrs = (s % 86_400) / 3600;
            let mins = (s % 3600) / 60;
            if days > 0 {
                format!("{days}d {hrs}h {mins}m")
            } else if hrs > 0 {
                format!("{hrs}h {mins}m")
            } else {
                format!("{mins}m")
            }
        };

        let has_bat = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0;
        let has_health = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
        let bat_health_col = if latest.battery_health_pct >= 80.0 {
            cx.theme().green
        } else if latest.battery_health_pct >= 60.0 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };

        let cpu_temp_headline = if latest.cpu_temp_c > 0.0 {
            format::temp_c(latest.cpu_temp_c)
        } else {
            "—".into()
        };
        let cpu_temp_col = if latest.cpu_temp_c > 0.0 {
            temp_accent(latest.cpu_temp_c, self.cfg.alerts.cpu_temp_c, cx)
        } else {
            cx.theme().chart_3
        };
        let gpu_temp_headline = if latest.gpu_temp_c > 0.0 {
            format::temp_c(latest.gpu_temp_c)
        } else {
            "Unavailable".into()
        };
        let gpu_temp_col = if latest.gpu_temp_c > 0.0 {
            temp_accent(latest.gpu_temp_c, self.cfg.alerts.gpu_temp_c, cx)
        } else {
            cx.theme().chart_4
        };

        let c_cpu = self.kpi_cell(
            "CPU TEMPERATURE",
            cpu_temp_headline,
            if latest.cpu_power_w > 0.0 {
                format!("{} · {} · {:.1} W (CPU sensor)", latest.cpu_temperature_label(), latest.sensor_age(latest.thermal_timestamp_ms), latest.cpu_power_w)
            } else {
                format!("{} · {}", latest.cpu_temperature_label(), latest.sensor_age(latest.thermal_timestamp_ms))
            },
            cpu_temp_col,
            IconName::Cpu,
            cx,
        );
        let c_gpu = self.kpi_cell(
            "GPU THERMAL",
            gpu_temp_headline,
            if latest.gpu_core_mhz > 0 {
                format!("{} · {} MHz · VRAM {}", latest.sensor_age(latest.gpu_timestamp_ms), latest.gpu_core_mhz, format::sensor_bytes(latest.vram_used_bytes))
            } else {
                format!("{} · VRAM {}", latest.sensor_age(latest.gpu_timestamp_ms), format::sensor_bytes(latest.vram_used_bytes))
            },
            gpu_temp_col,
            IconName::Flame,
            cx,
        );
        let c_bat = self.kpi_cell(
            "BATTERY HEALTH",
            if has_health {
                format!("{:.1}%", latest.battery_health_pct)
            } else if has_bat {
                format!("{:.0}%", latest.battery_pct)
            } else {
                "AC".into()
            },
            if has_health {
                let wear = (100.0 - latest.battery_health_pct).max(0.0);
                format!("{:.1}/{:.1}Wh · {} · {:.1}% wear", latest.battery_full_mwh as f32 / 1000.0, latest.battery_design_mwh as f32 / 1000.0, format::battery_cycles(latest.battery_cycles), wear)
            } else if has_bat {
                if latest.battery_ac_online != 0 { "AC Connected".into() } else { "On Battery".into() }
            } else {
                "Desktop / Direct AC".into()
            },
            if has_health { bat_health_col } else { cx.theme().green },
            IconName::BatteryCharging,
            cx,
        );
        let eff_title = if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER != 0 {
            latest.battery_power_text()
        } else if latest.cpu_power_w > 0.0 {
            format!("{:.1} W", latest.cpu_power_w)
        } else {
            "Unavailable".into()
        };
        let eff_sub = if has_bat && latest.battery_voltage_v > 0.1 {
            format!("{:.2}V · {} · {}", latest.battery_voltage_v, if latest.battery_ac_online != 0 { "AC" } else { "Bat" }, specs.power_plan)
        } else {
            specs.power_plan.clone()
        };
        let c_eff = self.kpi_cell(
            if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER == 0 && latest.cpu_power_w > 0.0 { "CPU POWER" } else { "BATTERY POWER" },
            eff_title,
            eff_sub,
            cx.theme().primary,
            IconName::Zap,
            cx,
        );

        let kpi_band = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if vw >= 910.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(c_cpu.border_r_1().border_color(hairline))
                    .child(c_gpu.border_r_1().border_color(hairline))
                    .child(c_bat.border_r_1().border_color(hairline))
                    .child(c_eff)
                    .into_any_element()
            } else if vw >= 640.0 {
                v_flex()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .border_b_1()
                            .border_color(hairline)
                            .child(c_cpu.border_r_1().border_color(hairline))
                            .child(c_gpu),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .child(c_bat.border_r_1().border_color(hairline))
                            .child(c_eff),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(c_cpu.border_b_1().border_color(hairline))
                    .child(c_gpu.border_b_1().border_color(hairline))
                    .child(c_bat.border_b_1().border_color(hairline))
                    .child(c_eff)
                    .into_any_element()
            });

        let compact_hw = |s: &str| -> String {
            s.replace("COMPUTER INC.", "")
                .replace("Single Language ", "")
                .replace("Windows 11 ", "Win 11 ")
                .replace("Windows 10 ", "Win 10 ")
                .replace("(TM)", "")
                .replace("(R)", "")
                .replace("  ", " ")
                .trim()
                .to_string()
        };

        // Compact Thermal sensor bars (with eased progress fill when animations are active)
        let mut thermal_rows: Vec<(String, String, f32, f32, gpui_kit::Hsla)> = Vec::new();
        if latest.cpu_temp_c > 0.0 {
            let disp = if self.cfg.animations && self.display_cpu_temp > 0.0 { self.display_cpu_temp } else { latest.cpu_temp_c };
            thermal_rows.push((
                "CPU sensor".into(),
                latest.cpu_temperature_label().into(),
                latest.cpu_temp_c,
                disp,
                temp_accent(latest.cpu_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        if latest.soc_temp_c > 0.0 {
            let disp = if self.cfg.animations && self.display_soc_temp > 0.0 { self.display_soc_temp } else { latest.soc_temp_c };
            thermal_rows.push((
                "SoC Fabric".into(),
                "Uncore".into(),
                latest.soc_temp_c,
                disp,
                temp_accent(latest.soc_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        if latest.gpu_temp_c > 0.0 {
            let disp = if self.cfg.animations && self.display_gpu_temp > 0.0 { self.display_gpu_temp } else { latest.gpu_temp_c };
            thermal_rows.push((
                "GPU temperature".into(),
                compact_hw(&gpu0.name),
                latest.gpu_temp_c,
                disp,
                temp_accent(latest.gpu_temp_c, self.cfg.alerts.gpu_temp_c, cx),
            ));
        }
        if latest.gpu_hotspot_c > 0.0 {
            thermal_rows.push((
                "GPU Hotspot".into(),
                "Junction".into(),
                latest.gpu_hotspot_c,
                latest.gpu_hotspot_c,
                temp_accent(latest.gpu_hotspot_c, self.cfg.alerts.gpu_temp_c + 10.0, cx),
            ));
        }
        if latest.board_temp_c > 0.0 {
            let disp = if self.cfg.animations && self.display_board_temp > 0.0 { self.display_board_temp } else { latest.board_temp_c };
            thermal_rows.push((
                "ACPI thermal zone".into(),
                "Hottest reported zone".into(),
                latest.board_temp_c,
                disp,
                temp_accent(latest.board_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        for d in &self.snap.disks {
            if d.temp_c > 0.0 {
                let model_short = d.model.trim();
                thermal_rows.push((
                    format!("Drive {}", d.mount),
                    model_short.to_string(),
                    d.temp_c,
                    d.temp_c,
                    temp_accent(d.temp_c, self.cfg.alerts.nvme_temp_c, cx),
                ));
            }
        }
        if latest.battery_temp_c > 0.0 {
            let disp = if self.cfg.animations && self.display_bat_temp > 0.0 { self.display_bat_temp } else { latest.battery_temp_c };
            thermal_rows.push((
                "Battery".into(),
                specs.battery_name.clone(),
                latest.battery_temp_c,
                disp,
                temp_accent(latest.battery_temp_c, 45.0, cx),
            ));
        }

        let hw_tip_badge = |id: &'static str, title: &'static str, body: String, col: gpui_kit::Hsla, cx: &Context<Self>| {
            div()
                .id(id)
                .cursor_pointer()
                .flex_shrink_0()
                .p_0p5()
                .rounded_sm()
                .text_color(cx.theme().muted_foreground)
                .hover(move |s| s.text_color(col).bg(col.opacity(0.12)))
                .tooltip(move |window, cx| {
                    let body_txt = body.clone();
                    Tooltip::element(move |_, cx| {
                        v_flex()
                            .max_w(px(290.))
                            .py_1()
                            .gap_1()
                            .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(title))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(body_txt.clone()))
                    })
                    .build(window, cx)
                })
                .child(Icon::new(IconName::Info).xsmall())
        };

        let sensor_tip = |label: &str, temp_c: f32| -> String {
            match label {
                "CPU sensor" => format!("{} reports {temp_c:.0}°C. Sensor scope and thermal limits depend on the processor and firmware.", latest.cpu_temperature_label()),
                "SoC Fabric" => format!("AMD driver-reported SoC temperature ({temp_c:.0}°C)."),
                "GPU temperature" => format!("Graphics temperature reported by the driver ({temp_c:.0}°C)."),
                "GPU Hotspot" => format!("Peak junction temperature inside the GPU silicon ({temp_c:.0}°C). Can run 10–15°C warmer than Edge under load."),
                "ACPI thermal zone" => format!("Hottest ACPI thermal zone reported by firmware ({temp_c:.0}°C). Firmware has not identified its physical location."),
                "Battery" => format!("Internal battery BMS thermistor ({temp_c:.0}°C). Li-Ion longevity degrades fastest above 35°C, especially while at 100% SoC."),
                _ => format!("Drive temperature reported by the storage controller ({temp_c:.0}°C). Volumes on the same device may share this sensor."),
            }
        };

        let thermal_section = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Thermals"))
                            .child(hw_tip_badge(
                                "hw-tip-thermals",
                                "Hardware Thermal Telemetry",
                                "Available readings depend on your hardware and drivers. CPU package readings can also come from a running LibreHardwareMonitor provider. ACPI zones are listed separately.".into(),
                                cx.theme().primary,
                                cx,
                            )),
                    )
                    .child(meta_chip(&format!("{} readings", thermal_rows.len()), None, cx)),
            )
            .when(thermal_rows.is_empty(), |col| {
                col.child(div().py_3().text_xs().text_color(cx.theme().muted_foreground).child("No thermal sensors exposed."))
            })
            .children(thermal_rows.into_iter().enumerate().map(|(i, (label, sub, temp_c, disp_c, col))| {
                let norm = ((disp_c - 20.0) / 80.0 * 100.0).clamp(0.0, 100.0);
                let tip_body = sensor_tip(&label, temp_c);
                let tip_title = label.clone();
                v_flex()
                    .id(format!("hw-therm-row-{i}"))
                    .gap_1()
                    .py_0p5()
                    .rounded_sm()
                    .tooltip(move |window, cx| {
                        let t_title = tip_title.clone();
                        let t_body = tip_body.clone();
                        Tooltip::element(move |_, cx| {
                            v_flex()
                                .max_w(px(280.))
                                .py_1()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(t_title.clone()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t_body.clone()))
                        })
                        .build(window, cx)
                    })
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .min_w_0()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).flex_shrink_0().child(label))
                                    .when(!sub.is_empty(), |r| {
                                        r.child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(format!("· {sub}")))
                                    }),
                            )
                            .child(meta_chip(&format::temp_c(temp_c), Some(col), cx)),
                    )
                    .child(Progress::new(format!("hw-temp-{i}")).xsmall().color(col).value(norm))
            }));

        let bat_eta = if has_bat && latest.battery_life_secs < 86_400 * 4 && latest.battery_life_secs > 0 {
            let h = latest.battery_life_secs / 3600;
            let m = (latest.battery_life_secs % 3600) / 60;
            format!("{h}h {m}m left")
        } else if latest.battery_charging != 0 {
            "Charging".into()
        } else if latest.battery_ac_online != 0 {
            "Plugged in · Not charging".into()
        } else {
            "—".into()
        };

        let wear_pct_val = (100.0 - latest.battery_health_pct).max(0.0);
        let lost_wh_val = ((latest.battery_design_mwh.saturating_sub(latest.battery_full_mwh)) as f32) / 1000.0;

        let battery_section = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Battery Health"))
                            .child(hw_tip_badge(
                                "hw-tip-bat",
                                "BMS Capacity & Longevity",
                                "Measured directly from ACPI Battery Management System via IOCTL_BATTERY_QUERY_INFORMATION. Hover any metric below for exact health & care details.".into(),
                                bat_health_col,
                                cx,
                            )),
                    )
                    .child(meta_chip(
                        if has_bat { &specs.battery_name } else { "AC Desktop" },
                        Some(if has_health { bat_health_col } else { cx.theme().green }),
                        cx,
                    )),
            )
            .when(!has_bat, |col| {
                col.child(div().py_3().text_xs().text_color(cx.theme().muted_foreground).child("No internal battery · Direct AC power."))
            })
            .when(has_bat, |col| {
                let row = |id: &'static str, k: &'static str, v: String, tip_title: &'static str, tip_body: String| {
                    h_flex()
                        .id(id)
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(hairline.opacity(0.5))
                        .tooltip(move |window, cx| {
                            let body = tip_body.clone();
                            Tooltip::element(move |_, cx| {
                                v_flex()
                                    .max_w(px(280.))
                                    .py_1()
                                    .gap_1()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(tip_title))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(body.clone()))
                            })
                            .build(window, cx)
                        })
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child(k))
                        .child(div().text_xs().font_features(tabular_nums()).font_medium().text_color(cx.theme().foreground).truncate().child(v))
                };
                col.when(has_health, |b| {
                    let ret_tip = format!(
                        "FullChargedCapacity ({:.2} Wh) ÷ DesignedCapacity ({:.2} Wh) = {:.1}%.\nReported shortfall from design: {:.2} Wh ({:.1}%).",
                        latest.battery_full_mwh as f32 / 1000.0,
                        latest.battery_design_mwh as f32 / 1000.0,
                        latest.battery_health_pct,
                        lost_wh_val,
                        wear_pct_val,
                    );
                    b.child(
                        v_flex()
                            .id("hw-bat-ret-row")
                            .gap_1()
                            .pb_1()
                            .tooltip(move |window, cx| {
                                let body = ret_tip.clone();
                                Tooltip::element(move |_, cx| {
                                    v_flex()
                                        .max_w(px(290.))
                                        .py_1()
                                        .gap_1()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child("Capacity Retention Formula"))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(body.clone()))
                                })
                                .build(window, cx)
                            })
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(div().text_xs().font_medium().text_color(cx.theme().foreground).child("Retention"))
                                    .child(meta_chip(
                                        &format!("{:.1}% · {:.1}% wear", latest.battery_health_pct, wear_pct_val),
                                        Some(bat_health_col),
                                        cx,
                                    )),
                            )
                            .child(Progress::new("hw-bat-health").xsmall().color(bat_health_col).value(
                                (if self.cfg.animations && self.display_bat_health > 0.0 { self.display_bat_health } else { latest.battery_health_pct }).clamp(0.0, 100.0)
                            )),
                    )
                })
                .child(row(
                    "hw-bat-chg",
                    "Charge",
                    format!("{:.0}% · {}", latest.battery_pct, bat_eta),
                    "State of Charge (SoC)",
                    "Current charge and charging state reported by Windows.".into(),
                ))
                .child(row(
                    "hw-bat-cap",
                    "Capacity",
                    if has_health {
                        format!(
                            "{:.1} / {:.1} Wh",
                            latest.battery_full_mwh as f32 / 1000.0,
                            latest.battery_design_mwh as f32 / 1000.0
                        )
                    } else {
                        "Unavailable".into()
                    },
                    "Full vs Factory Design",
                    format!(
                        "Factory design: {:.2} Wh · Current full capacity: {:.2} Wh · Capacity lost: {:.2} Wh.",
                        latest.battery_design_mwh as f32 / 1000.0,
                        latest.battery_full_mwh as f32 / 1000.0,
                        lost_wh_val,
                    ),
                ))
                .child(row(
                    "hw-bat-rem",
                    "Remaining",
                    if latest.battery_remaining_mwh > 0 || latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_REMAINING != 0 {
                        format!("{:.2} Wh ({} mWh)", latest.battery_remaining_mwh as f32 / 1000.0, latest.battery_remaining_mwh)
                    } else {
                        "Unavailable".into()
                    },
                    "Live Stored Energy",
                    "Instantaneous remaining watt-hours reported by the Embedded Controller fuel gauge.".into(),
                ))
                .child(
                    h_flex()
                        .id("hw-bat-cyc-row")
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(hairline.opacity(0.5))
                        .tooltip(move |window, cx| {
                            let msg = if latest.battery_cycles > 0 && has_health {
                                let per100 = (wear_pct_val / latest.battery_cycles as f32) * 100.0;
                                format!(
                                    "{} reported cycles. The capacity difference from design averages {:.1}% per 100 reported cycles. This single reading does not establish a cause or a trend.",
                                    latest.battery_cycles, per100
                                )
                            } else {
                                "Full charge-equivalent cycles tracked by the laptop battery Embedded Controller.".into()
                            };
                            Tooltip::element(move |_, cx| {
                                v_flex()
                                    .max_w(px(290.))
                                    .py_1()
                                    .gap_1()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child("Cycle Count & Wear Rate"))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(msg.clone()))
                            })
                            .build(window, cx)
                        })
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child("Cycles"))
                        .child(meta_chip(
                            &if latest.battery_cycles > 0 { format!("{} cycles", latest.battery_cycles) } else { "—".into() },
                            Some(cx.theme().primary),
                            cx,
                        )),
                )
                .child(row(
                    "hw-bat-elec",
                    "Electrical",
                    latest.battery_electrical_text(),
                    "Pack voltage and power",
                    "Windows reports voltage and charge or discharge power separately.".into(),
                ))
            });

        let dual_health = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if vw >= 880.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(thermal_section.border_r_1().border_color(hairline))
                    .child(battery_section)
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(thermal_section.border_b_1().border_color(hairline))
                    .child(battery_section)
                    .into_any_element()
            });

        let spec_row = |k: &'static str, v: String, highlight: bool| {
            h_flex()
                .justify_between()
                .items_start()
                .gap_3()
                .py_1p5()
                .border_b_1()
                .border_color(hairline.opacity(0.5))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child(k))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_right()
                        .text_xs()
                        .map(|d| if highlight { d.font_semibold().text_color(cx.theme().foreground) } else { d.font_medium().text_color(cx.theme().foreground.opacity(0.92)) })
                        .child(if v.is_empty() { "—".into() } else { v }),
                )
        };

        let fmt_cache = |kb: u32| -> String {
            if kb >= 1024 {
                format!("{:.0} MB", kb as f32 / 1024.0)
            } else if kb > 0 {
                format!("{kb} KB")
            } else {
                "—".into()
            }
        };

        let vendor_short = compact_hw(&specs.system_manufacturer);
        let os_short = compact_hw(&specs.os_version).replace("(Build ", "· ").replace(')', "");
        let dev_specs = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_0p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Device & OS"))
                    .when(!vendor_short.is_empty(), |r| r.child(meta_chip(&vendor_short, Some(cx.theme().primary), cx))),
            )
            .child(spec_row("Model", compact_hw(&specs.system_model), true))
            .child(spec_row("Board", specs.baseboard.clone(), false))
            .child(spec_row("BIOS", specs.bios_version.clone(), false))
            .child(spec_row("OS", os_short, true))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .py_1p5()
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child("Plan · Up"))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(meta_chip(&specs.power_plan, Some(cx.theme().green), cx))
                            .child(meta_chip(&uptime_fmt, None, cx)),
                    ),
            );

        let topo_str = if specs.cpu_e_cores > 0 {
            format!("{}C ({}P/{}E) · {}T", specs.cpu_phys_cores, specs.cpu_p_cores, specs.cpu_e_cores, specs.cpu_threads)
        } else {
            match (specs.cpu_phys_cores, specs.cpu_threads) {
                (0, 0) => "Topology unavailable".into(),
                (0, threads) => format!("{threads} threads"),
                (cores, threads) => format!("{cores}C / {threads}T"),
            }
        };
        let cache_str = format!("L1 {} · L2 {} · L3 {}", fmt_cache(specs.l1_cache_kb), fmt_cache(specs.l2_cache_kb), fmt_cache(specs.l3_cache_kb));

        let cpu_specs = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_0p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Compute & Memory"))
                    .child(meta_chip(&topo_str, Some(cx.theme().chart_3), cx)),
            )
            .child(spec_row("Processor", compact_hw(&specs.cpu_brand), true))
            .child(spec_row("Cache", cache_str, false))
            .child(spec_row(
                "Clocks",
                if fresh && latest.cpu_mhz > 0.0 {
                    format!("Base {} MHz · Live {:.0} MHz", specs.cpu_base_mhz, latest.cpu_mhz)
                } else {
                    format!("Base {} MHz", specs.cpu_base_mhz)
                },
                true,
            ))
            .child(spec_row("Memory", compact_hw(&specs.ram_summary), true));

        let io_specs = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Graphics & Storage"))
                    .child(meta_chip(&format!("{} GPU · {} volumes", self.snap.gpus.len(), self.snap.disks.len()), Some(cx.theme().chart_4), cx)),
            )
            .children(self.snap.gpus.iter().enumerate().map(|(i, g)| {
                let lbl = if i == 0 { "Primary GPU".into() } else { format!("GPU {}", i + 1) };
                v_flex()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(hairline.opacity(0.5))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(lbl))
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(meta_chip(&format!("VRAM {}", format::bytes(g.vram_total_bytes)), Some(cx.theme().chart_4), cx))
                                    .when(fresh && g.core_mhz > 0, |r| r.child(meta_chip(&format!("{} MHz", g.core_mhz), None, cx))),
                            ),
                    )
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(compact_hw(&g.name)))
            }))
            .children(self.snap.disks.iter().map(|d| {
                let model_short = d.model.trim();
                v_flex()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(hairline.opacity(0.5))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(d.mount.clone()))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("· {}", model_short))),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_shrink_0()
                                    .child(meta_chip(&format::bytes(d.total_bytes), None, cx))
                                    .when(fresh && d.temp_c > 0.0, |r| {
                                        r.child(meta_chip(&format::temp_c(d.temp_c), Some(temp_accent(d.temp_c, self.cfg.alerts.nvme_temp_c, cx)), cx))
                                    }),
                            ),
                    )
            }));

        let specs_panel = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if vw >= 1040.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(dev_specs.border_r_1().border_color(hairline))
                    .child(cpu_specs.border_r_1().border_color(hairline))
                    .child(io_specs)
                    .into_any_element()
            } else if vw >= 780.0 {
                v_flex()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .items_stretch()
                            .border_b_1()
                            .border_color(hairline)
                            .child(dev_specs.border_r_1().border_color(hairline))
                            .child(cpu_specs),
                    )
                    .child(io_specs)
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(dev_specs.border_b_1().border_color(hairline))
                    .child(cpu_specs.border_b_1().border_color(hairline))
                    .child(io_specs)
                    .into_any_element()
            });

        let scan = analyze_battery_health(&latest, specs, &self.battery_env);
        let score_col = if !has_health { cx.theme().muted_foreground } else if scan.score >= 85 {
            cx.theme().green
        } else if scan.score >= 70 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };
        let cap_chip_lbl = match scan.cap_status {
            ChargeCapStatus::ConfirmedCap(cap) => Some((format!("OEM {cap}% cap active"), cx.theme().green)),
            ChargeCapStatus::SuspectedCap80 => Some(("Possible charge limit".into(), cx.theme().green)),
            ChargeCapStatus::UncappedFullOnAc => Some(("100% charge on AC".into(), cx.theme().yellow)),
            ChargeCapStatus::NormalCycling | ChargeCapStatus::Unknown => None,
        };
        let cap_chip_lbl: Option<(String, gpui_kit::Hsla)> = cap_chip_lbl;
        let advisor_panel = hairline_panel(cx)
            .w_full()
            .p_3p5()
            .gap_2p5()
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
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Battery Longevity Analyzer"))
                            .child(meta_chip(&if has_health { format!("Estimate {}/100 · {}", scan.score, scan.grade_label) } else { scan.grade_label.into() }, Some(score_col), cx))
                            .when_some(cap_chip_lbl, |row, (lbl, col)| row.child(meta_chip(&lbl, Some(col), cx)))
                            .when_some(scan.oem_app_name.clone(), |row, app| row.child(meta_chip(&format!("{app} Installed"), Some(cx.theme().primary), cx)))
                            .child(hw_tip_badge(
                                "hw-tip-advisor",
                                "How Battery Scanning Works",
                                "Analyzes BMS design vs full capacity, wear per 100 cycles, AC hold voltage near 100%, reported battery temperature, active Windows power scheme, and installed OEM charge-control utilities.".into(),
                                cx.theme().primary,
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                Button::new("bat-scan-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::RefreshCw)
                                    .label("Scan")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.scan_battery_env();
                                        this.status_toast = Some("Battery health & OEM power state scanned".into());
                                        this.status_is_err = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("bat-report-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FileText)
                                    .label("Battery Report")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let dir = config::data_dir();
                                        match execute_battery_fix(&BatteryFixAction::GenerateBatteryReport, &dir) {
                                            Ok(msg) => {
                                                this.status_toast = Some(msg);
                                                this.status_is_err = false;
                                            }
                                            Err(err) => {
                                                this.status_toast = Some(err);
                                                this.status_is_err = true;
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("bat-win-settings-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::ExternalLink)
                                    .label("Power Settings")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let dir = config::data_dir();
                                        let _ = execute_battery_fix(&BatteryFixAction::OpenWindowsBatterySettings, &dir);
                                        this.status_toast = Some("Opened Windows Power & Battery Settings".into());
                                        this.status_is_err = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(scan.findings.into_iter().enumerate().map(|(i, finding)| {
                let (sev_icon, sev_col) = match finding.severity {
                    BatteryHealthSeverity::Optimal => (IconName::CircleCheck, cx.theme().green),
                    BatteryHealthSeverity::Advisory => (IconName::Info, cx.theme().primary),
                    BatteryHealthSeverity::Warning => (IconName::TriangleAlert, cx.theme().yellow),
                    BatteryHealthSeverity::Critical => (IconName::CircleAlert, cx.theme().red),
                };
                let tip_title = finding.title.clone();
                let tip_body = finding.tooltip.clone();
                let fix_action = finding.action.clone();
                let fix_label = finding.action_label;
                h_flex()
                    .id(format!("bat-finding-{i}"))
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(sev_col.opacity(0.28))
                    .bg(sev_col.opacity(0.06))
                    .tooltip(move |window, cx| {
                        let t = tip_title.clone();
                        let b = tip_body.clone();
                        Tooltip::element(move |_, cx| {
                            v_flex()
                                .max_w(px(310.))
                                .py_1()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(t.clone()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(b.clone()))
                        })
                        .build(window, cx)
                    })
                    .child(
                        h_flex()
                            .gap_2p5()
                            .items_start()
                            .flex_1()
                            .min_w_0()
                            .child(div().pt_0p5().flex_shrink_0().child(Icon::new(sev_icon).small().text_color(sev_col)))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(finding.title))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(finding.summary)),
                            ),
                    )
                    .when_some(fix_action.zip(fix_label), |row, (act, lbl)| {
                        row.child(
                            Button::new(format!("bat-fix-{i}"))
                                .primary()
                                .xsmall()
                                .label(lbl)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let dir = config::data_dir();
                                    match execute_battery_fix(&act, &dir) {
                                        Ok(msg) => {
                                            this.status_toast = Some(msg);
                                            this.status_is_err = false;
                                            this.scan_battery_env();
                                        }
                                        Err(err) => {
                                            this.status_toast = Some(err);
                                            this.status_is_err = true;
                                        }
                                    }
                                    cx.notify();
                                })),
                        )
                    })
            }));

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Temperatures, battery and device details",
                IconName::Cpu,
                "System & Health",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .when(fresh, |b| b.child(meta_chip(&format!("Up {uptime_fmt}"), Some(cx.theme().green), cx)))
                    .when(fresh && latest.nvme_max_temp_c > 0.0, |b| b.child(meta_chip(&format!("Disk temperature · {}", latest.sensor_age(latest.disk_temperature_timestamp_ms)), None, cx)))
                    .when(!specs.power_plan.is_empty(), |b| b.child(meta_chip(&specs.power_plan, None, cx)))
                    .into_any_element(),
                cx,
            ))
            .map(|page| {
                if fresh {
                    page.child(kpi_band).child(dual_health).child(advisor_panel).child(specs_panel)
                } else {
                    page.child(
                        hairline_panel(cx)
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_3()
                                    .child(
                                        v_flex()
                                            .gap_1()
                                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(if self.snap.latest().is_some() {
                                                "Live hardware sensors paused"
                                            } else {
                                                "Waiting for hardware readings"
                                            }))
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                                                "Live thermals, battery draw, and clocks resume automatically when the background agent is running.",
                                            )),
                                    )
                                    .child(
                                        Button::new("hw-start-agent")
                                            .primary()
                                            .small()
                                            .label("Start agent")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.launch_agent();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .when(!specs.cpu_brand.is_empty(), |p| p.child(specs_panel))
                }
            })
    }

    fn pill_appearance_panel(&self, cx: &Context<Self>) -> Div {
        let appearance = self.cfg.pill_appearance;
        let floating = self.cfg.placement == Placement::Floating;
        let border = Some(cx.theme().border.opacity(0.6));
        let radius = match self.pill_radius_slider.read(cx).value() {
            SliderValue::Single(value) => value,
            _ => f32::from(appearance.radius),
        };
        hairline_panel(cx)
            .child(h_flex().flex_wrap().gap_2().justify_between().items_center().p_4()
                .child(div().text_sm().font_semibold().child("Pill appearance"))
                .child(Button::new("reset-pill-style").small().outline().label("Reset appearance")
                    .disabled(appearance == config::PillAppearance::default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.pill_appearance = config::PillAppearance::default();
                        this.save_and_apply(window, cx);
                    }))))
            .child(settings_row(
                "Shape", "Choose the outline of the pill.",
                h_flex().gap_2().flex_wrap().children([(PillShape::Rounded, "Rounded rectangle"), (PillShape::Capsule, "Capsule"), (PillShape::Custom, "Custom")]
                    .into_iter().map(|(value, label)| Button::new(format!("pill-shape-{value:?}")).small()
                        .when(appearance.shape == value, |button| button.primary())
                        .when(appearance.shape != value, |button| button.outline())
                        .label(label).on_click(cx.listener(move |this, _, window, cx| {
                            this.cfg.pill_appearance.shape = value;
                            this.save_and_apply(window, cx);
                        })))).into_any_element(), border, cx,
            ))
            .when(appearance.shape == PillShape::Custom, |panel| panel.child(settings_row(
                "Corner radius", "Pills cap the radius at half their height.",
                h_flex().gap_2().items_center().child(div().w(px(130.)).child(Slider::new(&self.pill_radius_slider)))
                    .child(stepper_value_badge(format!("{radius:.0} px"), cx)).into_any_element(), border, cx,
            )))
            .child(settings_row(
                "Spacing", "Adjust padding and the gap between metrics.",
                h_flex().gap_2().flex_wrap().children([(PillSpacing::Compact, "Compact"), (PillSpacing::Balanced, "Balanced"), (PillSpacing::Spacious, "Spacious")]
                    .into_iter().map(|(value, label)| Button::new(format!("pill-spacing-{value:?}")).small()
                        .when(appearance.spacing == value, |button| button.primary())
                        .when(appearance.spacing != value, |button| button.outline())
                        .label(label).on_click(cx.listener(move |this, _, window, cx| {
                            this.cfg.pill_appearance.spacing = value;
                            this.save_and_apply(window, cx);
                        })))).into_any_element(), border, cx,
            ))
            .when(floating, |panel| panel
            .child(settings_row(
                "Shadow", "Separate the pill from the desktop background.",
                h_flex().gap_2().flex_wrap().children([(PillShadow::Off, "Off"), (PillShadow::Subtle, "Subtle"), (PillShadow::Medium, "Medium")]
                    .into_iter().map(|(value, label)| Button::new(format!("pill-shadow-{value:?}")).small()
                        .when(appearance.shadow == value, |button| button.primary())
                        .when(appearance.shadow != value, |button| button.outline())
                        .label(label).on_click(cx.listener(move |this, _, window, cx| {
                            this.cfg.pill_appearance.shadow = value;
                            this.save_and_apply(window, cx);
                        })))).into_any_element(), border, cx,
            ))
                .child(settings_row(
                    "Background opacity", "Adjust the fill behind the readings.",
                    h_flex().gap_2().items_center()
                        .child(Button::new("pill-opacity-less").small().outline().label("−").disabled(appearance.opacity <= 25)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = this.cfg.pill_appearance.opacity.saturating_sub(5).max(25);
                                this.save_and_apply(window, cx);
                            })))
                        .child(stepper_value_badge(format!("{}%", appearance.opacity), cx))
                        .child(Button::new("pill-opacity-more").small().outline().label("+").disabled(appearance.opacity >= 100)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = (this.cfg.pill_appearance.opacity + 5).min(100);
                                this.save_and_apply(window, cx);
                            }))).into_any_element(), border, cx,
                ))
                .child(settings_row(
                    "Border", "Draw an outline around the floating pill.",
                    studio_switch("pill-border", appearance.border, cx).on_click(cx.listener(|this, &value, window, cx| {
                        this.cfg.pill_appearance.border = value;
                        this.save_and_apply(window, cx);
                    })).into_any_element(), None, cx,
                )))
    }

    pub(crate) fn render_designer(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let live_preview = self.snap.is_fresh();
        let latest = self.snap.latest().filter(|_| live_preview).unwrap_or(omnimeter_ipc::shm::TelemetrySample {
            valid_mask: omnimeter_ipc::shm::UNAVAILABLE_INTERFACE,
            cpu_pct: f32::NAN, disk_read_bps: f32::NAN, disk_write_bps: f32::NAN,
            ..Default::default()
        });
        let swatches = crate::theme_engine::preset_swatches();

        let all_chips = [
            (MetricChip::Net, "Network Throughput + Curve", IconName::ArrowDownUp),
            (MetricChip::Ping, "ICMP Latency & Jitter", IconName::Activity),
            (MetricChip::Cpu, "CPU Utilization", IconName::Cpu),
            (MetricChip::Ram, "Memory usage", IconName::MemoryStick),
            (MetricChip::Gpu, "GPU Load & Temp", IconName::Flame),
            (MetricChip::Disk, "Storage Read/Write", IconName::HardDrive),
            (MetricChip::Battery, "Battery Level", IconName::BatteryCharging),
        ];

        let sim_dark = self.designer_preview_dark;
        let is_inline = self.cfg.layout == MeterLayout::Inline;
        let is_separate = self.cfg.pill_grouping == PillGrouping::Separate;
        let is_floating = self.cfg.placement == Placement::Floating;
        let show_network_options = self.cfg.chips.contains(&MetricChip::Net);
        let show_temperature_option = self.cfg.chips.iter().any(|chip| matches!(chip, MetricChip::Cpu | MetricChip::Gpu));
        let mut preview_cfg = self.cfg.clone();
        if preview_cfg.pill_appearance.shape == PillShape::Custom {
            if let SliderValue::Single(radius) = self.pill_radius_slider.read(cx).value() {
                preview_cfg.pill_appearance.radius = radius.round() as u8;
            }
        }
        let preview_width = if is_separate {
            self.cfg.chips.iter().map(|chip| omnimeter_core::pill_layout::PillMetrics::compute(&self.cfg, &[*chip], is_floating, None).width).sum::<f32>()
                + omnimeter_core::pill_layout::separate_pill_gap(&self.cfg) * self.cfg.chips.len().saturating_sub(1) as f32
        } else {
            omnimeter_core::pill_layout::PillMetrics::compute(&self.cfg, &self.cfg.chips, is_floating, None).width
        };
        let has_custom_pos = self.cfg.floating_pos.is_some() || !self.cfg.separate_positions.is_empty();

        let chips_panel = hairline_panel(cx)
            .flex_1()
            .overflow_hidden()
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .justify_between()
                    .items_center()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Metrics and display order"))
                    .child(meta_chip(
                        &format!("{} active · {}", self.cfg.chips.len(), if is_separate { "Separate" } else { "Unified" }),
                        Some(cx.theme().primary),
                        cx,
                    )),
            )
            .children(all_chips.into_iter().enumerate().map(|(i, (chip, label, icon))| {
                let chip_pos = self.cfg.chips.iter().position(|&c| c == chip);
                let on = chip_pos.is_some();
                let total_enabled = self.cfg.chips.len();
                h_flex()
                    .px_4()
                    .py_2p5()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .when(i < 6, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                    .child(
                        h_flex()
                            .gap_2p5()
                            .items_center()
                            .min_w_0()
                            .child(Icon::new(icon).small().text_color(if on { cx.theme().primary } else { cx.theme().muted_foreground }))
                            .child(div().text_sm().text_color(cx.theme().foreground).truncate().child(label)),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_shrink_0()
                            .when_some(chip_pos.filter(|_| total_enabled > 1), |row, idx| {
                                row.child(
                                    Button::new(format!("chip-up-{chip:?}"))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::ArrowUp)
                                        .disabled(idx == 0)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if idx > 0 && idx < this.cfg.chips.len() {
                                                this.cfg.chips.swap(idx, idx - 1);
                                                this.save_and_apply(window, cx);
                                            }
                                        })),
                                )
                                .child(
                                    Button::new(format!("chip-dn-{chip:?}"))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::ArrowDown)
                                        .disabled(idx + 1 >= total_enabled)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if idx + 1 < this.cfg.chips.len() {
                                                this.cfg.chips.swap(idx, idx + 1);
                                                this.save_and_apply(window, cx);
                                            }
                                        })),
                                )
                            })
                            .child(
                                studio_switch(format!("chip-{chip:?}"), on, cx)
                                    .on_click(cx.listener(move |this, &val, window, cx| {
                                        if val {
                                            if !this.cfg.chips.contains(&chip) {
                                                this.cfg.chips.push(chip);
                                            }
                                        } else if this.cfg.chips.len() > 1 {
                                            this.cfg.chips.retain(|&c| c != chip);
                                        }
                                        this.save_and_apply(window, cx);
                                    })),
                            ),
                    )
            }));

        let fx_panel = hairline_panel(cx)
            .flex_1()
            .overflow_hidden()
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .justify_between()
                    .items_center()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Placement, Layout & Typography")),
            )
            .child(settings_row(
                "Pill Placement",
                "Dock in free taskbar space or float on the desktop. A docked pill hides when the group cannot fit.",
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .child(Button::new("des-pos-right").small().when(self.cfg.placement == Placement::TaskbarRight, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarRight, |b| b.outline()).label("Right").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::TaskbarRight;
                        this.save_and_apply(window, cx);
                    })))
                    .child(Button::new("des-pos-left").small().when(self.cfg.placement == Placement::TaskbarLeft, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarLeft, |b| b.outline()).label("Left").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::TaskbarLeft;
                        this.save_and_apply(window, cx);
                    })))
                    .child(Button::new("des-pos-float").small().when(is_floating, |b| b.primary()).when(!is_floating, |b| b.outline()).label("Floating").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::Floating;
                        this.save_and_apply(window, cx);
                    })))
                    .when(is_floating || has_custom_pos, |row| {
                        row.child(Button::new("des-reset-pos").small().outline().icon(IconName::RotateCcw).label("Reset position").on_click(cx.listener(|this, _, window, cx| {
                            this.cfg.floating_pos = None;
                            this.cfg.separate_positions.clear();
                            this.status_toast = Some("Reset floating pill positions".into());
                            this.save_and_apply(window, cx);
                        })))
                    })
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .when(is_floating, |panel| panel.child(settings_row(
                "Always on top",
                "Keep floating pills above other windows.",
                studio_switch("des-float-topmost", self.cfg.floating_always_on_top, cx)
                    .on_click(cx.listener(|this, &enabled, window, cx| {
                        this.cfg.floating_always_on_top = enabled;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row(
                "Multi-Monitor Taskbars",
                "Mirror docked pills across secondary monitor taskbars (when not Floating)",
                studio_switch("des-multimon", self.cfg.multi_monitor == MultiMonitorMode::AllTaskbars, cx)
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.multi_monitor = if v { MultiMonitorMode::AllTaskbars } else { MultiMonitorMode::PrimaryOnly };
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row(
                "Taskbar offset",
                "Fine horizontal nudge inside Windows taskbar docking slot",
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Button::new("des-off-dec").outline().small().label("−").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset - 4).max(-40);
                        this.save_and_apply(window, cx);
                    })))
                    .child(stepper_value_badge(format!("{} px", self.cfg.offset), cx))
                    .child(Button::new("des-off-inc").outline().small().label("+").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset + 4).min(160);
                        this.save_and_apply(window, cx);
                    })))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .child(settings_row(
                "Pill Grouping",
                "Combine metrics inside one unified capsule or split into discrete micro-pills",
                h_flex()
                    .gap_1p5()
                    .child(
                        Button::new("grp-unified")
                            .small()
                            .when(!is_separate, |b| b.primary())
                            .when(is_separate, |b| b.outline())
                            .label("Unified Pill")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_grouping = PillGrouping::Unified;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        Button::new("grp-separate")
                            .small()
                            .when(is_separate, |b| b.primary())
                            .when(!is_separate, |b| b.outline())
                            .label("Separate Pills")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_grouping = PillGrouping::Separate;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row(
                "Density Mode",
                "Compact 2-row capsule vs ultra-slim single-line strip",
                h_flex()
                    .gap_1p5()
                    .child(
                        Button::new("lay-stack")
                            .small()
                            .when(!is_inline, |b| b.primary())
                            .when(is_inline, |b| b.outline())
                            .label("Stacked")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.layout = MeterLayout::Stacked;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        Button::new("lay-inline")
                            .small()
                            .when(is_inline, |b| b.primary())
                            .when(!is_inline, |b| b.outline())
                            .label("Inline")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.layout = MeterLayout::Inline;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row(
                "Pill Font & Size",
                "Explicit taskbar font choice and optical point scale",
                v_flex()
                    .items_end()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .children(FONT_CHOICES.iter().enumerate().map(|(fi, &fname)| {
                                let active = self.cfg.font == fname;
                                Button::new(format!("pill-font-{fi}"))
                                    .xsmall()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(fname)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.font = fname.into();
                                        this.save_and_apply(window, cx);
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(Button::new("fs-dec").outline().small().label("−").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.font_size = (this.cfg.font_size - 0.5).max(8.5);
                                this.save_and_apply(window, cx);
                            })))
                            .child(stepper_value_badge(format!("{:.1} pt", self.cfg.font_size), cx))
                            .child(Button::new("fs-inc").outline().small().label("+").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.font_size = (this.cfg.font_size + 0.5).min(16.0);
                                this.save_and_apply(window, cx);
                            }))),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(
                v_flex()
                    .p_4()
                    .gap_2p5()
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-spark", self.cfg.show_sparkline_in_taskbar, cx)
                            .label("Show network speed graph")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_sparkline_in_taskbar = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_temperature_option && !is_inline, |panel| panel.child(
                        studio_switch("toggle-temps-pill", self.cfg.show_temps_in_pill, cx)
                            .label("Show CPU / GPU temperatures inside pill")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_temps_in_pill = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-arrows", self.cfg.show_arrows, cx)
                            .label("Direction chevrons (↑ / ↓)")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_arrows = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-upfirst", self.cfg.upload_first, cx)
                            .label(if is_inline { "Show upload before download" } else { "Show upload above download" })
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.upload_first = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
,
            );

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Design your floating or taskbar pill",
                IconName::Palette,
                "Pill Studio",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(meta_chip(&format!("{:?} · {} · {:.1}pt", self.cfg.placement, self.cfg.font, self.cfg.font_size), None, cx))
                    .when(!is_floating, |bar| {
                        bar.child(
                            Button::new("sim-hover-btn")
                                .small()
                                .when(self.designer_preview_hover, |b| b.primary())
                                .when(!self.designer_preview_hover, |b| b.outline())
                                .label(if self.designer_preview_hover { "State: Hovered" } else { "State: Rest" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.designer_preview_hover = !this.designer_preview_hover;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("sim-theme-btn")
                            .small()
                            .outline()
                            .label(if sim_dark { "Pill preview: Dark" } else { "Pill preview: Light" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.designer_preview_dark = !this.designer_preview_dark;
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
                cx,
            ))
            // Authentic 1:1 Live Pill & Taskbar Simulation
            .child(
                surface_card(cx)
                    .p_4()
                    .gap_3()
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
                                    .child(Icon::new(IconName::Monitor).small().text_color(cx.theme().primary))
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(
                                        if !live_preview { "Pill preview · Waiting for live readings" } else if is_floating { "Floating pill preview" } else { "Taskbar pill preview" }
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 0, |row| {
                                        row.child(meta_chip("Docked · Fitting on taskbar", Some(cx.theme().green), cx))
                                    })
                                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 1, |row| {
                                        row.child(meta_chip("Docked · Hidden (taskbar full)", Some(cx.theme().yellow), cx))
                                    })
                                    .child(meta_chip(
                                        &format!("{preview_width:.0} px wide"),
                                        None,
                                        cx,
                                    )),
                            ),
                    )
                    .when(is_floating, |card| card.child(h_flex().justify_end().child(Button::new("pill-preview-backdrop").small().outline()
                        .label(if self.pill_backdrop_dark { "Backdrop: Dark" } else { "Backdrop: Light" })
                        .on_click(cx.listener(|this, _, _, cx| { this.pill_backdrop_dark = !this.pill_backdrop_dark; cx.notify(); })))))
                    .child(render_pill_simulation(
                        &preview_cfg,
                        &self.snap,
                        &latest,
                        sim_dark,
                        self.designer_preview_hover,
                        self.pill_backdrop_dark,
                        cx,
                    ))
                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 1, |card| {
                        card.child(
                            h_flex()
                                .px_3()
                                .py_2()
                                .gap_2()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .rounded_lg()
                                .bg(cx.theme().yellow.opacity(0.10))
                                .border_1()
                                .border_color(cx.theme().yellow.opacity(0.40))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(220.))
                                        .gap_0p5()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Taskbar Dock Paused to Avoid Overlapping Icons"))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child("No free interval fits the pill width on the active taskbar. Switch to Floating mode or tighten spacing/metrics.")),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Button::new("dock-fix-float")
                                                .xsmall()
                                                .primary()
                                                .label("Switch to Floating")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.placement = Placement::Floating;
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .when(self.cfg.pill_appearance.spacing != PillSpacing::Compact, |row| {
                                            row.child(
                                                Button::new("dock-fix-compact")
                                                    .xsmall()
                                                    .outline()
                                                    .label("Compact Spacing")
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.cfg.pill_appearance.spacing = PillSpacing::Compact;
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            )
                                        }),
                                ),
                        )
                    }),
            )
            .child(TabBar::new("pill-studio-sections").segmented().selected_index(self.pill_studio_tab)
                .on_click(cx.listener(|this, tab: &usize, _, cx| {
                    this.pill_studio_tab = *tab;
                    cx.notify();
                }))
                .child(Tab::new().label("Appearance"))
                .child(Tab::new().label("Metrics & layout"))
                .child(Tab::new().label("Themes")))
            .when(self.pill_studio_tab == 0, |view| view.child(self.pill_appearance_panel(cx)))
            // Curated Studio & HUD Themes
            .when(self.pill_studio_tab == 2, |view| view.child(
                v_flex()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Studio and floating pill theme"))
                            .child(meta_chip("Syncs Studio + Floating Pill", Some(cx.theme().primary), cx)),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_stretch()
                            .gap_3()
                            .children(swatches.into_iter().enumerate().map(|(i, (preset, name, desc, cols))| {
                                let selected = self.cfg.theme == preset;
                                interactive_card(format!("theme-card-{i}"), selected, cx)
                                    .min_w(px(176.))
                                    .flex_1()
                                    .h(px(88.))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.theme = preset;
                                        this.designer_preview_dark = preset != ThemePreset::FluentLight
                                            && !(preset == ThemePreset::System && !omnimeter_core::sys::apps_are_dark());
                                        this.save_and_apply(window, cx);
                                    }))
                                    .child(
                                        v_flex()
                                            .gap_1p5()
                                            .size_full()
                                            .justify_between()
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .items_center()
                                                    .child(
                                                        h_flex()
                                                            .gap_1p5()
                                                            .children(cols.into_iter().map(|hex| {
                                                                div()
                                                                    .w(px(11.))
                                                                    .h(px(11.))
                                                                    .rounded_full()
                                                                    .border_1()
                                                                    .border_color(cx.theme().border)
                                                                    .bg(hex_hsla(hex))
                                                            })),
                                                    )
                                                    .when(selected, |d| d.child(Icon::new(IconName::Check).small().text_color(cx.theme().primary))),
                                            )
                                            .child(
                                                v_flex()
                                                    .gap_0p5()
                                                    .min_w_0()
                                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(name))
                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(desc)),
                                            ),
                                    )
                            })),
                    ),
            ))
            .when(self.pill_studio_tab == 1, |view| view.child(if vw >= 870.0 {
                h_flex().gap(gap).items_start().child(chips_panel).child(fx_panel).into_any_element()
            } else {
                v_flex().gap(gap).child(chips_panel).child(fx_panel).into_any_element()
            }))
    }

    pub(crate) fn refresh_quota_usage(&mut self) {
        self.quota_checked = Some(std::time::Instant::now());
        self.quota_usage.clear();
        let limits = &self.cfg.limits;
        if !(limits.daily.on || limits.weekly.on || limits.monthly.on) { return; }
        if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
            let d = Local::now().date_naive();
            let day_k = tsdb::day_key(d);
            let today = tsdb::day_totals(&db, &day_k);
            let week = tsdb::sum_days(&db, &tsdb::day_key(limits::week_start(d)), &day_k);
            let month = tsdb::sum_days(&db, &tsdb::day_key(limits::month_start(d, self.cfg.limits.month_starts)), &day_k);
            self.quota_usage = limits::usages(&self.cfg.limits, d, today, (week.0 + today.0, week.1 + today.1), (month.0 + today.0, month.1 + today.1));
        }
    }

    pub(crate) fn render_settings(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Manage display, monitoring, data limits and history",
                IconName::Settings,
                "Preferences",
                TabBar::new("preference-sections").segmented().small()
                    .selected_index(self.settings_section as usize)
                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                        let sections = [SettingsSection::General, SettingsSection::Monitoring, SettingsSection::Quotas, SettingsSection::Maintenance];
                        if let Some(&section) = sections.get(*ix) {
                            this.settings_section = section;
                            this.confirm_clear_history = false;
                            if section == SettingsSection::Quotas { this.refresh_quota_usage(); }
                            cx.notify();
                        }
                    }))
                    .child(Tab::new().label("General"))
                    .child(Tab::new().label("Monitoring"))
                    .child(Tab::new().label("Data limits"))
                    .child(Tab::new().label("Maintenance"))
                    .into_any_element(),
                cx,
            ))
            // Section 1: General & Windows Integration
            .when(self.settings_section == SettingsSection::General, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Startup and appearance"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row(
                                "Start with Windows",
                                "Launch OmniMeter background agent automatically when signing in",
                                studio_switch("set-autostart", self.cfg.start_with_windows, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.start_with_windows = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Keep Pill running on Studio close",
                                "When disabled, closing Studio cleanly shuts down Agent, Pill, and HUD together",
                                studio_switch("set-keep-bg", self.cfg.keep_background_on_close, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.keep_background_on_close = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Show System Tray Icon",
                                "Display OmniMeter quick-menu icon inside the Windows notification area",
                                studio_switch("set-tray-icon", self.cfg.show_tray_icon, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.show_tray_icon = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Display Speed Units",
                                "Format bandwidth as Bytes/sec (MiB/s) or Bits/sec (Mbps)",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Button::new("unit-bytes").small().when(self.cfg.unit == UnitMode::Bytes, |b| b.primary()).when(self.cfg.unit != UnitMode::Bytes, |b| b.outline()).label("Bytes (MiB/s)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bytes;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("unit-bits").small().when(self.cfg.unit == UnitMode::Bits, |b| b.primary()).when(self.cfg.unit != UnitMode::Bits, |b| b.outline()).label("Bits (Mbps)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bits;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Speed precision",
                                "Choose how many decimal places speed readings display.",
                                h_flex().gap_1p5().flex_wrap().children([
                                    (format::Decimals::Auto, "Auto"),
                                    (format::Decimals::One, "1 decimal"),
                                    (format::Decimals::Two, "2 decimals"),
                                ].into_iter().map(|(precision, label)| {
                                    Button::new(format!("speed-precision-{precision:?}")).small()
                                        .when(self.cfg.decimals == precision, |b| b.primary())
                                        .when(self.cfg.decimals != precision, |b| b.outline())
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.decimals = precision;
                                            this.save_and_apply(window, cx);
                                        }))
                                })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Global Command Palette shortcut",
                                "Open the palette from any app. Ctrl+K also works inside Studio.",
                                h_flex().gap_1p5().flex_wrap().children([
                                    PaletteShortcut::CtrlAltSpace, PaletteShortcut::CtrlShiftSpace,
                                    PaletteShortcut::AltSpace, PaletteShortcut::Off,
                                ].into_iter().map(|shortcut| {
                                    Button::new(format!("palette-shortcut-{shortcut:?}")).small()
                                        .when(self.cfg.palette_shortcut == shortcut, |b| b.primary())
                                        .when(self.cfg.palette_shortcut != shortcut, |b| b.outline())
                                        .label(shortcut.label())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.palette_shortcut = shortcut;
                                            this.save_and_apply(window, cx);
                                        }))
                                })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Background texture",
                                "Add a fine grain to Studio and dark floating pills.",
                                studio_switch("set-dither-fx", self.cfg.dither_fx, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.dither_fx = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Animate changes",
                                "Ease pill network speeds and hover effects, and animate Studio panels. The pill respects Windows animation settings.",
                                studio_switch("set-anim", self.cfg.animations, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.animations = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                None,
                                cx,
                            )),
                    ),
            ))
            // Section 2: Sensors & Alerts
            .when(self.settings_section == SettingsSection::Monitoring, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Overlay, traffic scope and alerts"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row(
                                "Desktop performance overlay",
                                "Show a separate click-through overlay in the top-left corner.",
                                studio_switch("toggle-osd", self.cfg.show_osd, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.show_osd = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Exclude LAN from Live Speeds",
                                "Show internet-only live rates in the pill and Studio. Requires active traffic capture.",
                                studio_switch("set-wan-live", self.cfg.exclude_lan_from_live_speeds, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.exclude_lan_from_live_speeds = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Exclude LAN from App History",
                                "Show internet-only traffic in the app history list. Recorded interface totals stay the same.",
                                studio_switch("set-wan-hist", self.cfg.exclude_lan_from_app_history, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.exclude_lan_from_app_history = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Telemetry Toast Alerts",
                                "Show Windows toast notifications when thermals, latency, or sustained CPU cross thresholds",
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(studio_switch("set-alerts", self.cfg.alerts.enabled, cx).label(if self.cfg.alerts.enabled { "Enabled" } else { "Muted" }).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.alerts.enabled = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(
                                        Button::new("test-alert-btn")
                                            .outline()
                                            .small()
                                            .icon(IconName::Bell)
                                            .label("Test Alert")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.status_toast = Some(match control::send_command(&ControlCommand::TestAlert) {
                                                    Ok(_) => "Dispatched Windows test toast alert".into(),
                                                    Err(e) => e,
                                                });
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Alert Thresholds",
                                "Trigger bounds for CPU package °C, GPU core °C, and ICMP ping latency (5m cooldown)",
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("CPU"))
                                            .child(Button::new("al-c-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c - 5.0).max(60.0);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.cpu_temp_c), cx).text_color(temp_accent(self.cfg.alerts.cpu_temp_c, 95.0, cx)))
                                            .child(Button::new("al-c-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c + 5.0).min(105.0);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("GPU"))
                                            .child(Button::new("al-g-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c - 5.0).max(55.0);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.gpu_temp_c), cx))
                                            .child(Button::new("al-g-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c + 5.0).min(105.0);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Ping"))
                                            .child(Button::new("al-p-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms - 25.0).max(25.0);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{:.0}ms", self.cfg.alerts.high_ping_ms), cx))
                                            .child(Button::new("al-p-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms + 25.0).min(1000.0);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Battery 80% / 20% alerts",
                                "Notify when battery reaches 80% on AC or drops to 20% on battery.",
                                studio_switch("al-bat-charge", self.cfg.alerts.battery_charge_alerts, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.alerts.battery_charge_alerts = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Per-app hourly alert",
                                "Warn if any single application exceeds this hourly transfer.",
                                h_flex()
                                    .gap_1p5()
                                    .flex_wrap()
                                    .children([(0.0_f64, "Off"), (1.0, "1 GB"), (2.0, "2 GB"), (5.0, "5 GB"), (10.0, "10 GB")].into_iter().map(|(gb, lbl)| {
                                        let active = (self.cfg.alerts.app_hourly_gb_limit - gb).abs() < 0.05;
                                        Button::new(format!("al-app-{lbl}"))
                                            .small()
                                            .when(active, |b| b.primary())
                                            .when(!active, |b| b.outline())
                                            .label(lbl)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.cfg.alerts.app_hourly_gb_limit = gb;
                                                this.save_and_apply(window, cx);
                                            }))
                                    }))
                                    .into_any_element(),
                                None,
                                cx,
                            )),
                    ),
            ))
            // Section 3: Data Quotas & Retention (neatly separated aligned rows with inline steppers)
            .when(self.settings_section == SettingsSection::Quotas, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Data Quotas & Archive Retention"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row(
                                "Daily Traffic Limit",
                                "Alert when daily combined or download usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-day", self.cfg.limits.daily.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.daily.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-d-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb = (this.cfg.limits.daily.gb - 1.0).max(1.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} GiB", self.cfg.limits.daily.gb), cx))
                                    .child(Button::new("lim-d-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb += 1.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Weekly Traffic Limit",
                                "Alert when weekly usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-wk", self.cfg.limits.weekly.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.weekly.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-w-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb = (this.cfg.limits.weekly.gb - 5.0).max(5.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} GiB", self.cfg.limits.weekly.gb), cx))
                                    .child(Button::new("lim-w-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb += 5.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Monthly Traffic Limit & Billing Cycle",
                                "Configure monthly quota threshold and billing cycle reset day (1–28)",
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(studio_switch("lim-mon", self.cfg.limits.monthly.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.monthly.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("lim-m-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.monthly.gb = (this.cfg.limits.monthly.gb - 25.0).max(5.0);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{:.0} GiB", self.cfg.limits.monthly.gb), cx))
                                            .child(Button::new("lim-m-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.monthly.gb += 25.0;
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("ms-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.month_starts = this.cfg.limits.month_starts.saturating_sub(1).max(1);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("Day {}", self.cfg.limits.month_starts), cx))
                                            .child(Button::new("ms-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.month_starts = (this.cfg.limits.month_starts + 1).min(28);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Count downloads only",
                                "Exclude uploads when calculating quota usage.",
                                studio_switch("lim-dl-only", self.cfg.limits.download_only, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.download_only = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Quota unit (GB vs GiB)",
                                "Use decimal GB (1000³ bytes, matching ISP data plans) instead of binary GiB (1024³).",
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("lim-unit-gib")
                                            .small()
                                            .when(!self.cfg.limits.decimal_gb, |b| b.primary())
                                            .when(self.cfg.limits.decimal_gb, |b| b.outline())
                                            .label("GiB (1024³)")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.decimal_gb = false;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("lim-unit-gb")
                                            .small()
                                            .when(self.cfg.limits.decimal_gb, |b| b.primary())
                                            .when(!self.cfg.limits.decimal_gb, |b| b.outline())
                                            .label("GB (1000³)")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.decimal_gb = true;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Detailed history retention",
                                "Number of days to keep minute-by-minute traffic readings.",
                                h_flex()
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("ret-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.keep_minutes_days = this.cfg.keep_minutes_days.saturating_sub(7).max(7);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{}d", self.cfg.keep_minutes_days), cx))
                                            .child(Button::new("ret-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.keep_minutes_days = (this.cfg.keep_minutes_days + 7).min(3650);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .into_any_element(),
                                None,
                                cx,
                            ))
                        )
                            .children(self.quota_usage.iter().map(|u| {
                                let q_pct = (u.fraction() as f32 * 100.0).clamp(0.0, 100.0);
                                v_flex()
                                    .px_4()
                                    .py_2p5()
                                    .gap_1p5()
                                    .border_t_1()
                                    .border_color(hairline.opacity(0.6))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .text_xs()
                                            .child(div().font_features(tabular_nums()).font_medium().text_color(cx.theme().foreground).child(format!("{} Quota: {}", u.period.name(), u.summary())))
                                            .child(div().text_color(cx.theme().muted_foreground).child(u.resets_text())),
                                    )
                                    .child(Progress::new(format!("quota-prog-{:?}", u.period)).xsmall().color(usage_accent(q_pct, cx)).value(q_pct))
                            })),
                    ),
            )
            // Section 4: Backup, Restore & Maintenance
            .when(self.settings_section == SettingsSection::Maintenance, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Backup, Restore & Maintenance"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row(
                                "Backup & Restore Traffic Archive",
                                "Export a SQLite snapshot or import missing days from an OmniMeter or SpeedMeter backup. Existing days are kept.",
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(Button::new("backup-db-btn").primary().small().disabled(self.maintenance_busy).icon(IconName::Download).label("Back up history").on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(path) = pick_save_backup_path() { this.run_backup(path, false, cx); }
                                    })))
                                    .child(Button::new("restore-db-btn").outline().small().disabled(self.maintenance_busy).icon(IconName::Upload).label("Import missing days").on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(path) = pick_open_restore_path() { this.run_backup(path, true, cx); }
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "OmniMeter Self-Cost",
                                &format!(
                                    "Agent {} ({:.1}%) · Studio {} ({:.1}%) · Service {} · UI build {:.2} ms",
                                    format::bytes(self.self_cost.agent_ram_bytes),
                                    self.self_cost.agent_cpu_pct,
                                    format::bytes(self.self_cost.studio_ram_bytes),
                                    self.self_cost.studio_cpu_pct,
                                    format::bytes(self.self_cost.service_ram_bytes),
                                    self.last_render_ms,
                                ),
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(meta_chip(&format!("Total {}", format::bytes(self.self_cost.total_ram_bytes())), Some(cx.theme().primary), cx))
                                    .child(Button::new("self-cost-refresh").outline().small().icon(IconName::RefreshCw).label("Measure Now").on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_self_cost(cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(
                                h_flex()
                                    .p_4()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_3()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .flex_wrap()
                                            .child(Button::new("open-data-dir").outline().small().icon(IconName::HardDrive).label("Open Data Folder").on_click(cx.listener(|_, _, _, _| {
                                                let _ = std::process::Command::new("explorer.exe").arg(config::data_dir()).spawn();
                                            })))
                                            .child(Button::new("import-legacy-db").outline().small().icon(IconName::Database).label("Auto-Import SpeedMeter").on_click(cx.listener(|this, _, _, cx| {
                                                match tsdb::open_writer(&config::db_path()) {
                                                    Ok(mut db) => match tsdb::import_legacy_speedmeter_if_needed(&mut db) {
                                                        Ok(true) => {
                                                            this.reload_history();
                                                            let _ = control::send_command(&ControlCommand::HistoryImported);
                                                            this.status_toast = Some("Imported legacy SpeedMeter history into telemetry.db".into());
                                                        }
                                                        Ok(false) => {
                                                            this.status_toast = Some("Already imported or SpeedMeter history.db not found".into());
                                                        }
                                                        Err(e) => {
                                                            this.status_toast = Some(format!("Import error: {e}"));
                                                        }
                                                    },
                                                    Err(e) => this.status_toast = Some(format!("DB open error: {e}")),
                                                }
                                                cx.notify();
                                            })))
                                            .child({
                                                let action = if self.svc_installed { "uninstall" } else { "install" };
                                                let label = if self.service_busy {
                                                    "Working..."
                                                } else if self.svc_installed {
                                                    "Uninstall Service"
                                                } else {
                                                    "Install ETW Service"
                                                };
                                                Button::new("svc-toggle")
                                                    .small()
                                                    .when(self.svc_installed, |b| b.outline().icon(IconName::Server))
                                                    .when(!self.svc_installed, |b| b.primary().icon(IconName::Shield))
                                                    .label(label)
                                                    .disabled(self.service_busy)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.trigger_service_action(action, cx);
                                                    }))
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .flex_wrap()
                                            .child(
                                                Button::new("cfg-export-diag")
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::FileText)
                                                    .label("Export Diagnostics")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let out = omnimeter_core::config::data_dir().join("omnimeter-diagnostics.txt");
                                                        let mut report = format!(
                                                            "OmniMeter Diagnostics v{}\nService installed: {}, running: {}\nSelf-Cost: Agent {} ({:.1}% CPU), Studio {} ({:.1}% CPU, {:.2}ms render), Service {} ({:.1}% CPU)\nSystem: {} {}\nOS: {}\nCPU: {} ({}C/{}T)\nRAM: {}\nGPUs:\n",
                                                            env!("CARGO_PKG_VERSION"),
                                                            this.svc_installed,
                                                            this.svc_running,
                                                            format::bytes(this.self_cost.agent_ram_bytes),
                                                            this.self_cost.agent_cpu_pct,
                                                            format::bytes(this.self_cost.studio_ram_bytes),
                                                            this.self_cost.studio_cpu_pct,
                                                            this.last_render_ms,
                                                            format::bytes(this.self_cost.service_ram_bytes),
                                                            this.self_cost.service_cpu_pct,
                                                            this.snap.specs.system_manufacturer,
                                                            this.snap.specs.system_model,
                                                            this.snap.specs.os_version,
                                                            this.snap.specs.cpu_brand,
                                                            this.snap.specs.cpu_phys_cores,
                                                            this.snap.specs.cpu_threads,
                                                            this.snap.specs.ram_summary,
                                                        );
                                                        for g in &this.snap.gpus {
                                                            report.push_str(&format!("  - {} | {:.1}C | {} MHz | {} bytes\n", g.name, g.temp_c, g.mem_mhz, g.vram_total_bytes));
                                                        }
                                                        report.push_str("Disks:\n");
                                                        for d in &this.snap.disks {
                                                            report.push_str(&format!("  - {} ({}) | {:.1}C | {} bytes\n", d.mount, d.model, d.temp_c, d.total_bytes));
                                                        }
                                                        match std::fs::write(&out, report) {
                                                            Ok(()) => {
                                                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(out.to_string_lossy().to_string()));
                                                                this.status_is_err = false;
                                                                this.status_toast = Some(format!("Diagnostics saved & path copied: {}", out.display()));
                                                            }
                                                            Err(e) => {
                                                                this.status_is_err = true;
                                                                this.status_toast = Some(format!("Diagnostics export failed: {e}"));
                                                            }
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new("cfg-reset")
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::RotateCcw)
                                                    .label("Reset Defaults")
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.cfg = Config::default();
                                                        this.save_and_apply(window, cx);
                                                        this.pending_ping_sync = true;
                                                    })),
                                            )
                                            .when(!self.confirm_clear_history, |row| {
                                                row.child(
                                                    Button::new("clear-hist-ask")
                                                        .outline()
                                                        .small()
                                                        .icon(IconName::Trash)
                                                        .label("Clear History")
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.confirm_clear_history = true;
                                                            cx.notify();
                                                        })),
                                                )
                                            })
                                            .when(self.confirm_clear_history, |row| {
                                                row.child(
                                                    Button::new("clear-hist-confirm")
                                                        .danger()
                                                        .small()
                                                        .label("Confirm Delete All History")
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.confirm_clear_history = false;
                                                            match tsdb::open_writer(&config::db_path()) {
                                                                Ok(db) => match tsdb::clear_history(&db) {
                                                                    Ok(()) => {
                                                                        this.reload_history();
                                                                        let _ = control::send_command(&ControlCommand::ReloadConfig { history_changed: true });
                                                                        this.status_toast = Some("Cleared all recorded traffic history".into());
                                                                    }
                                                                    Err(e) => this.status_toast = Some(format!("Clear failed: {e}")),
                                                                },
                                                                Err(e) => this.status_toast = Some(format!("DB open error: {e}")),
                                                            }
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    Button::new("clear-hist-cancel")
                                                        .outline()
                                                        .small()
                                                        .label("Cancel")
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.confirm_clear_history = false;
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    ),
                            ),
                    ),
            ))
    }
}
