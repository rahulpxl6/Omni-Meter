use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::StackedTrafficChart;
use crate::{
    hairline_panel, inset_well, meta_chip, page_header, page_spacing, HistScale, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, ClipboardItem, Context, IntoElement, MouseButton, MouseDownEvent, ParentElement, Styled,
};
use omnimeter_core::config;
use omnimeter_core::format;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_storage as tsdb;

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

struct HistBarPoint {
    label: String,
    full_period: String,
    rx: u64,
    tx: u64,
}

impl OmniStudio {
    pub(super) fn run_backup(&mut self, path: std::path::PathBuf, restoring: bool, cx: &mut Context<Self>) {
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

        let dec = self.cfg.limits.decimal_gb;
        let dl_stat = self.kpi_cell("DOWNLOADED", format::bytes_with_unit(total_rx, dec), "Selected Period".into(), cx.theme().chart_1, IconName::ArrowDown, cx);
        let ul_stat = self.kpi_cell("UPLOADED", format::bytes_with_unit(total_tx, dec), "Selected Period".into(), cx.theme().chart_2, IconName::ArrowUp, cx);
        let tot_stat = self.kpi_cell(
            "TOTAL TRAFFIC",
            format::bytes_with_unit(total_rx + total_tx, dec),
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
                            .id("hist-chart-hit")
                            .cursor_pointer()
                            .w_full()
                            .h(px(228.))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                let hit_ix = this.hist_bar_hit.borrow().as_ref().and_then(|h| h.index_at(ev.position));
                                if let Some(ix) = hit_ix {
                                    this.on_history_bar_click(ix, cx);
                                }
                            }))
                            .child(StackedTrafficChart::new(
                                format!("hist-bar-{}-{}", scale_ix, self.hist_anchor),
                                bars,
                                |b| b.label.clone().into(),
                                |b| b.rx as f64,
                                |b| b.tx as f64,
                                move |v| format::bytes_with_unit(v.max(0.0) as u64, dec).into(),
                            )
                            .decimal_gb(dec)
                            .interactive(!self.palette_open && self.palette_t <= 0.01)
                            .pinned_index(pinned_hour_ix)
                            .band_hit_test(self.hist_bar_hit.clone())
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
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Top apps"))
                            .child(
                                div()
                                    .id("hist-top-apps-info")
                                    .cursor_pointer()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(Icon::new(IconName::Info).small())
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Share of captured app traffic. ETW app capture and interface counters measure different layers, so totals can differ when capture is paused.").build(window, cx)
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(meta_chip(
                                if self.cfg.exclude_lan_from_app_history { "Internet" } else { "All captured" },
                                None,
                                cx,
                            ))
                            .when(!self.hist_apps.is_empty(), |row| {
                                row.child(meta_chip(&format!("{} shown", self.hist_apps.len()), None, cx))
                            }),
                    ),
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
                        let app_filter = a
                            .key
                            .rsplit(['\\', '/'])
                            .next()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&a.name)
                            .to_string();
                        let hover_bg = cx.theme().secondary_hover;
                        v_flex()
                            .id(format!("hist-app-{i}"))
                            .cursor_pointer()
                            .px_2()
                            .py_2()
                            .gap_1p5()
                            .rounded_md()
                            .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.jump_to_activity_app(&app_filter, window, cx);
                            }))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .flex_1()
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
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format::bytes_with_unit(a.total(), dec)))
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
            let dense_cal = vw < 480.0;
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
                        .gap(if dense_cal { px(2.) } else if compact_cal { px(3.) } else { px(5.) })
                        .children(["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"].into_iter().map(|d| {
                            div().flex_1().min_w_0().text_center().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(if compact_cal { &d[..1] } else { d })
                        })),
                )
                .children(weeks.into_iter().map(|wk| {
                    let tile_h = if dense_cal { px(48.) } else if compact_cal { px(54.) } else { px(60.) };
                    h_flex().gap(if dense_cal { px(2.) } else if compact_cal { px(3.) } else { px(5.) }).children(wk.into_iter().map(|cell| {
                        if let Some((day, total)) = cell {
                            let is_today = y == today.year() && m == today.month() && day == today.day();
                            let intensity = (total as f32 / max_day_bytes as f32).clamp(0.0, 1.0);
                            let tile_bg = if total == 0 {
                                cx.theme().secondary
                            } else {
                                cx.theme().primary.opacity(0.14 + intensity * 0.44)
                            };
                            let tip_lbl = if let Some(dt) = NaiveDate::from_ymd_opt(y, m, day) {
                                format!("{} · {}", dt.format("%b %d, %Y"), if total > 0 { format::bytes_with_unit(total, dec) } else { "No recorded traffic".into() })
                            } else {
                                String::new()
                            };
                            div()
                                .id(format!("cal-day-{day}"))
                                .cursor_pointer()
                                .flex_1()
                                .min_w_0()
                                .h(tile_h)
                                .p(if dense_cal { px(3.) } else if compact_cal { px(4.) } else { px(6.) })
                                .rounded_md()
                                .border_1()
                                .border_color(if is_today { cx.theme().primary } else { cx.theme().border.opacity(0.65) })
                                .bg(tile_bg)
                                .hover(|s| s.border_color(cx.theme().foreground.opacity(0.35)))
                                .when(!tip_lbl.is_empty(), |d| d.tooltip(move |window, cx| Tooltip::new(tip_lbl.clone()).build(window, cx)))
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
                                                .text_size(if dense_cal { px(9.0) } else { px(10.5) })
                                                .font_features(tabular_nums())
                                                .truncate()
                                                .text_color(if total > 0 { cx.theme().foreground } else { cx.theme().muted_foreground })
                                                .child(if total > 0 { format::bytes_with_unit(total, dec) } else { "—".into() }),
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
}
