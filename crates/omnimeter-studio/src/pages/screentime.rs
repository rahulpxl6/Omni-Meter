use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::StackedTrafficChart;
use crate::pages::pick_save_csv_path;
use crate::{hairline_panel, inset_well, meta_chip, page_header, page_spacing, HistScale, OmniStudio, STUDIO_CONTENT_MAX};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, hsla, px, AnyElement, ClipboardItem, Context, Hsla, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ScrollEvent, Styled,
};
use omnimeter_core::config::{self, AppCategory, AppLimitRule, LimitAction};
use omnimeter_core::format;
use omnimeter_ipc::control::ControlCommand;
use omnimeter_ipc::shm::StudioPage;
use omnimeter_storage as tsdb;
use std::collections::BTreeMap;

fn category_color(cat: AppCategory, is_dark: bool) -> Hsla {
    hsla(cat.hue(), 0.72, if is_dark { 0.64 } else { 0.44 }, 1.0)
}

fn format_period_bucket(scale: HistScale, anchor: NaiveDate, key: &str) -> (String, String) {
    let _ = anchor;
    match scale {
        HistScale::Day => {
            if let Ok(h) = key.parse::<u32>() {
                return (format!("{h:02}h"), format!("{h:02}:00 – {h:02}:59"));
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
        HistScale::All => (key.to_string(), format!("Year {key}")),
    }
}

struct FocusBarPoint {
    label: String,
    full_period: String,
    ac_secs: u64,
    battery_secs: u64,
    extra: String,
}

fn today_live_focus_delta(
    fresh: bool,
    snap_today_secs: u64,
    snap_battery_secs: u64,
    db_today: &(String, u64, u64),
    today: NaiveDate,
) -> (u64, u64) {
    if !fresh {
        return (0, 0);
    }
    let today_key = tsdb::day_key(today);
    if db_today.0 != today_key {
        return (0, 0);
    }
    (
        snap_today_secs.saturating_sub(db_today.1),
        snap_battery_secs.saturating_sub(db_today.2),
    )
}

fn project_live_focus_rows(
    rows: &[tsdb::FocusPeriodRow],
    scale: HistScale,
    anchor: NaiveDate,
    today: NaiveDate,
    now_hour: u32,
    delta_active: u64,
    delta_battery: u64,
) -> (Vec<tsdb::FocusPeriodRow>, bool) {
    let includes_today = match scale {
        HistScale::Day => anchor == today,
        HistScale::Month => (anchor.year(), anchor.month()) == (today.year(), today.month()),
        HistScale::Year => anchor.year() == today.year(),
        HistScale::All => true,
    };
    let mut out = rows.to_vec();
    if !includes_today || (delta_active == 0 && delta_battery == 0) {
        return (out, includes_today);
    }
    let target_key = match scale {
        HistScale::Day => format!("{:02}", now_hour.min(23)),
        HistScale::Month => tsdb::day_key(today),
        HistScale::Year => today.format("%Y-%m").to_string(),
        HistScale::All => today.format("%Y").to_string(),
    };
    if let Some(row) = out.iter_mut().find(|r| r.key == target_key) {
        row.active_secs = row.active_secs.saturating_add(delta_active);
        row.battery_secs = row.battery_secs.saturating_add(delta_battery);
    } else {
        out.push(tsdb::FocusPeriodRow {
            key: target_key,
            active_secs: delta_active,
            battery_secs: delta_battery,
            ..Default::default()
        });
        out.sort_by(|a, b| a.key.cmp(&b.key));
    }
    (out, true)
}

fn aggregate_categories(
    apps: &[tsdb::AppFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<(AppCategory, u64, usize)> {
    let mut map: BTreeMap<AppCategory, (u64, usize)> = BTreeMap::new();
    for app in apps {
        let cat = wb.category_for(&app.key, &app.name);
        let entry = map.entry(cat).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(app.active_secs);
        entry.1 += 1;
    }
    let mut out: Vec<(AppCategory, u64, usize)> = map
        .into_iter()
        .map(|(cat, (secs, cnt))| (cat, secs, cnt))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

impl OmniStudio {
    pub(crate) fn render_screentime(&self, content_width: f32, cx: &Context<Self>) -> AnyElement {
        let (pad, gap) = page_spacing(content_width);
        let vw = content_width;
        let hairline = cx.theme().border.opacity(0.65);
        let is_dark = cx.theme().background.l < 0.5;
        let fresh = self.snap.is_fresh();
        let dec = self.cfg.limits.decimal_gb;

        let scales = [
            (HistScale::Day, "Day"),
            (HistScale::Month, "Month"),
            (HistScale::Year, "Year"),
            (HistScale::All, "All Time"),
        ];
        let scale_ix = scales.iter().position(|(s, _)| *s == self.st_scale).unwrap_or(0);

        let now_local = Local::now();
        let today = now_local.date_naive();
        let (delta_active, delta_battery) = today_live_focus_delta(
            fresh,
            self.snap.screen.today_secs,
            self.snap.screen.battery_secs,
            &self.st_db_today,
            today,
        );
        let (live_rows, includes_today) = project_live_focus_rows(
            &self.st_rows,
            self.st_scale,
            self.st_anchor,
            today,
            now_local.hour(),
            delta_active,
            delta_battery,
        );

        let total_active: u64 = if self.st_scale == HistScale::Day {
            let sum: u64 = live_rows.iter().map(|r| r.active_secs).sum();
            let base = if includes_today {
                self.st_day_total.active_secs.saturating_add(delta_active)
            } else {
                self.st_day_total.active_secs
            };
            sum.max(base)
        } else {
            live_rows.iter().map(|r| r.active_secs).sum()
        };
        let total_battery: u64 = if self.st_scale == HistScale::Day {
            let sum: u64 = live_rows.iter().map(|r| r.battery_secs).sum();
            let base = if includes_today {
                self.st_day_total.battery_secs.saturating_add(delta_battery)
            } else {
                self.st_day_total.battery_secs
            };
            sum.max(base)
        } else {
            live_rows.iter().map(|r| r.battery_secs).sum()
        };
        let total_late: u64 = live_rows.iter().map(|r| r.late_secs).sum();
        let total_switches: u32 = if self.st_scale == HistScale::Day && includes_today {
            self.snap.screen.switches.max(self.st_day_total.switches)
        } else {
            live_rows.iter().map(|r| r.switches).sum()
        };
        let longest_streak: u64 = {
            let row_max = live_rows.iter().map(|r| r.longest_streak_secs).max().unwrap_or(0);
            if includes_today && fresh {
                row_max.max(self.snap.screen.longest_streak_secs)
            } else {
                row_max
            }
        };

        let bars: Vec<FocusBarPoint> = live_rows
            .iter()
            .map(|r| {
                let (label, full_period) = format_period_bucket(self.st_scale, self.st_anchor, &r.key);
                let bat = r.battery_secs.min(r.active_secs);
                let ac = r.active_secs.saturating_sub(bat);
                FocusBarPoint {
                    label,
                    full_period,
                    ac_secs: ac,
                    battery_secs: bat,
                    extra: if r.switches > 0 {
                        format!("{} switches", r.switches)
                    } else {
                        String::new()
                    },
                }
            })
            .collect();
        let active_buckets = bars.iter().filter(|b| b.ac_secs + b.battery_secs > 0).count();

        let period_pill_label = match self.st_scale {
            HistScale::Day => {
                if self.st_anchor == today {
                    format!("Today · {}", self.st_anchor.format("%b %d"))
                } else {
                    self.st_anchor.format("%a, %b %d, %Y").to_string()
                }
            }
            HistScale::Month => self.st_anchor.format("%b %Y").to_string(),
            HistScale::Year => format!("{}", self.st_anchor.year()),
            HistScale::All => "All Time".into(),
        };
        let is_current_period = match self.st_scale {
            HistScale::Day => self.st_anchor == today,
            HistScale::Month => self.st_anchor.year() == today.year() && self.st_anchor.month() == today.month(),
            HistScale::Year => self.st_anchor.year() == today.year(),
            HistScale::All => true,
        };
        let can_step_prev = self.st_scale != HistScale::All;
        let can_step_next = match self.st_scale {
            HistScale::Day => self.st_anchor < today,
            HistScale::Month => (self.st_anchor.year(), self.st_anchor.month()) < (today.year(), today.month()),
            HistScale::Year => self.st_anchor.year() < today.year(),
            HistScale::All => false,
        };

        // 4-card KPI strip
        let daily_limit_secs = u64::from(self.cfg.wellbeing.daily_screen_limit_mins) * 60;
        let kpi1_sub = if self.st_scale == HistScale::Day && includes_today && daily_limit_secs > 0 {
            let pct = ((total_active as f64 / daily_limit_secs as f64) * 100.0).round();
            format!("{pct:.0}% of {} cap · {total_switches} switches", format::duration_compact(daily_limit_secs))
        } else {
            format!("{total_switches} switches · {active_buckets} active")
        };
        let stat_active = self.kpi_cell(
            "ACTIVE SCREEN TIME",
            format::duration_secs(total_active),
            kpi1_sub,
            cx.theme().primary,
            IconName::Monitor,
            cx,
        );

        let fg_val = if !self.cfg.wellbeing.enabled {
            "Disabled".into()
        } else if self.cfg.wellbeing.paused || (fresh && self.snap.screen.tracking_paused) {
            "Paused".into()
        } else if fresh && !self.snap.screen.fg_app_name.is_empty() {
            config::friendly_app_name(&self.snap.screen.fg_app_key, &self.snap.screen.fg_app_name)
        } else if fresh {
            "Idle".into()
        } else {
            "Waiting...".into()
        };
        let fg_sub = if fresh && !self.snap.screen.fg_context.is_empty() {
            format!(
                "{} · {}",
                self.snap.screen.fg_context,
                format::duration_secs(u64::from(self.snap.screen.current_session_secs))
            )
        } else if fresh && !self.snap.screen.fg_app_name.is_empty() {
            format!("Streak {}", format::duration_secs(u64::from(self.snap.screen.current_session_secs)))
        } else {
            "Foreground window".into()
        };
        let stat_fg = self.kpi_cell(
            "CURRENTLY ACTIVE",
            fg_val,
            fg_sub,
            cx.theme().chart_2,
            IconName::AppWindow,
            cx,
        );

        let (foc_val, foc_sub, foc_col) = if fresh && self.snap.screen.focus_active {
            (
                format::countdown_secs(self.snap.screen.focus_remaining_secs),
                format!("Focusing · {} done", self.snap.screen.focus_sessions_today),
                cx.theme().green,
            )
        } else {
            (
                format::duration_secs(longest_streak),
                format!(
                    "Longest · {} focus today",
                    if fresh { self.snap.screen.focus_sessions_today } else { 0 }
                ),
                cx.theme().chart_1,
            )
        };
        let stat_focus = self.kpi_cell("FOCUS & STREAKS", foc_val, foc_sub, foc_col, IconName::Flame, cx);

        let bat_share = if total_active > 0 {
            ((total_battery as f64 / total_active as f64) * 100.0).round() as u32
        } else {
            0
        };
        let eye_sub = if !self.cfg.wellbeing.enabled || self.cfg.wellbeing.paused {
            "Tracking paused".into()
        } else if self.cfg.wellbeing.eye_rest_interval_mins == 0 {
            if total_late > 0 {
                format!("Night {}", format::duration_compact(total_late))
            } else {
                "Eye break off".into()
            }
        } else if fresh {
            let mins = self.snap.screen.eye_break_in_secs.div_ceil(60);
            if total_late > 0 {
                format!("Eye {mins}m · Night {}", format::duration_compact(total_late))
            } else {
                format!("Eye break in {mins}m")
            }
        } else {
            format!("Eye break {}m", self.cfg.wellbeing.eye_rest_interval_mins)
        };
        let stat_wellness = self.kpi_cell(
            "BATTERY & WELLNESS",
            format!("{} ({bat_share}%)", format::duration_compact(total_battery)),
            eye_sub,
            cx.theme().yellow,
            IconName::BatteryCharging,
            cx,
        );

        let showing_hour = self.st_scale == HistScale::Day && self.st_pinned_hour.is_some();
        let active_apps: &[tsdb::AppFocusRow] = if showing_hour {
            &self.st_hour_apps
        } else {
            &self.st_apps
        };
        let cats = aggregate_categories(active_apps, &self.cfg.wellbeing);
        let cats_total: u64 = cats.iter().map(|(_, s, _)| *s).sum::<u64>().max(1);
        let work_secs: u64 = cats
            .iter()
            .filter(|(c, _, _)| *c == AppCategory::WorkDev)
            .map(|(_, s, _)| *s)
            .sum();
        let work_pct = if total_active > 0 {
            ((work_secs as f64 / cats_total as f64) * 100.0).round() as u32
        } else {
            0
        };
        let peak_bucket = bars
            .iter()
            .filter(|b| b.ac_secs + b.battery_secs > 0)
            .max_by_key(|b| b.ac_secs + b.battery_secs);

        // Focus Session Control Card
        let focus_active = fresh && self.snap.screen.focus_active;
        let focus_total = self.snap.screen.focus_total_secs.max(1);
        let focus_elapsed = focus_total.saturating_sub(self.snap.screen.focus_remaining_secs);
        let focus_pct = if focus_active {
            (focus_elapsed as f32 / focus_total as f32 * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let default_focus_mins = self.cfg.wellbeing.focus_minutes.clamp(1, 240);
        let focus_card = hairline_panel(cx)
            .w_full()
            .p_3p5()
            .gap_2p5()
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
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(if focus_active { IconName::Flame } else { IconName::Zap })
                                    .size(px(16.))
                                    .text_color(if focus_active { cx.theme().green } else { cx.theme().primary }),
                            )
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(
                                if focus_active {
                                    format!(
                                        "Focus Session · {} remaining",
                                        format::countdown_secs(self.snap.screen.focus_remaining_secs)
                                    )
                                } else {
                                    "Focus & Wellbeing".into()
                                },
                            ))
                            .when(work_secs > 0, |r| {
                                r.child(meta_chip(&format!("Deep Work {work_pct}%"), Some(cx.theme().chart_2), cx))
                            })
                            .when_some(peak_bucket, |r, pk| {
                                r.child(meta_chip(
                                    &format!("Peak {} ({})", pk.label, format::duration_compact(pk.ac_secs + pk.battery_secs)),
                                    None,
                                    cx,
                                ))
                            })
                            .when(self.cfg.wellbeing.bedtime_enabled, |r| {
                                r.child(meta_chip(
                                    &format!(
                                        "Bedtime {:02}:00–{:02}:00",
                                        self.cfg.wellbeing.bedtime_start_hour,
                                        self.cfg.wellbeing.bedtime_end_hour
                                    ),
                                    Some(cx.theme().yellow),
                                    cx,
                                ))
                            })
                            .when(self.cfg.wellbeing.daily_screen_limit_mins > 0, |r| {
                                let cap_s = u64::from(self.cfg.wellbeing.daily_screen_limit_mins) * 60;
                                let over = self.st_scale == HistScale::Day && total_active >= cap_s;
                                r.child(meta_chip(
                                    &format!("Daily Cap {}", format::duration_compact(cap_s)),
                                    if over { Some(cx.theme().red) } else { None },
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .when(!focus_active, |row| {
                                row.children([15u32, 25, 50].into_iter().map(|mins| {
                                    let is_default = mins == default_focus_mins;
                                    let btn = Button::new(("st-focus-preset", mins as usize)).xsmall();
                                    let btn = if is_default { btn.primary() } else { btn.outline() };
                                    btn.icon(IconName::Play)
                                        .label(format!("Focus {mins}m"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.send_wellbeing_control(
                                                ControlCommand::StartFocus { minutes: mins },
                                                format!("Started {mins}m Focus session"),
                                                cx,
                                            );
                                        }))
                                }))
                            })
                            .when(focus_active, |row| {
                                row.child(
                                    Button::new("st-focus-stop")
                                        .xsmall()
                                        .danger()
                                        .icon(IconName::Square)
                                        .label("Stop Focus")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.send_wellbeing_control(
                                                ControlCommand::StopFocus,
                                                "Focus session stopped".into(),
                                                cx,
                                            );
                                        })),
                                )
                            })
                            .child(
                                Button::new("st-open-settings")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::SlidersHorizontal)
                                    .label("Rules")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_section = crate::pages::SettingsSection::Wellbeing;
                                        this.navigate_to_page(StudioPage::Settings, cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .when(focus_active, |panel| {
                panel.child(Progress::new("st-focus-progress").xsmall().color(cx.theme().green).value(focus_pct))
            })
            .when(!focus_active && self.st_scale == HistScale::Day && includes_today && daily_limit_secs > 0, |panel| {
                let cap_pct = (total_active as f32 / daily_limit_secs as f32 * 100.0).clamp(0.0, 100.0);
                let col = if cap_pct >= 100.0 {
                    cx.theme().red
                } else if cap_pct >= 80.0 {
                    cx.theme().yellow
                } else {
                    cx.theme().primary
                };
                panel.child(Progress::new("st-daily-cap-progress").xsmall().color(col).value(cap_pct))
            });

        let filtered_apps: Vec<&tsdb::AppFocusRow> = active_apps
            .iter()
            .filter(|a| {
                self.st_category_filter
                    .is_none_or(|wanted| self.cfg.wellbeing.category_for(&a.key, &a.name) == wanted)
            })
            .collect();
        let filtered_contexts: Vec<&tsdb::ContextFocusRow> = self
            .st_contexts
            .iter()
            .filter(|c| {
                self.st_category_filter.is_none_or(|wanted| {
                    AppCategory::classify_context_for_app(&c.context, &c.app_key, &c.app_name) == wanted
                })
            })
            .collect();

        // Monthly Calendar Heatmap
        let y = self.st_anchor.year();
        let m = self.st_anchor.month();
        let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(self.st_anchor);
        let next_m = if m == 12 {
            NaiveDate::from_ymd_opt(y + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(y, m + 1, 1)
        }
        .unwrap_or(first);
        let days_in_m = (next_m - first).num_days().max(28) as u32;
        let leading_blanks = first.weekday().num_days_from_monday() as usize;
        let max_day_secs = live_rows.iter().map(|r| r.active_secs).max().unwrap_or(1).max(1);
        let mut cal_cells: Vec<Option<(u32, u64)>> = vec![None; leading_blanks];
        for day in 1..=days_in_m {
            let key = format!("{:04}-{:02}-{:02}", y, m, day);
            let secs = live_rows.iter().find(|r| r.key == key).map(|r| r.active_secs).unwrap_or(0);
            cal_cells.push(Some((day, secs)));
        }
        while !cal_cells.len().is_multiple_of(7) {
            cal_cells.push(None);
        }
        let weeks: Vec<Vec<Option<(u32, u64)>>> = cal_cells.chunks(7).map(|c| c.to_vec()).collect();

        // Category Breakdown Card
        let cat_panel = hairline_panel(cx)
            .min_w_0()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Categories"))
                    .when_some(self.st_category_filter, |row, _| {
                        row.child(
                            Button::new("st-cat-clear")
                                .xsmall()
                                .ghost()
                                .label("Show all")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.st_category_filter = None;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(cats.is_empty(), |p| {
                p.child(
                    div()
                        .py_3()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Category breakdown appears once active screen time is recorded."),
                )
            })
            .when(!cats.is_empty(), |p| {
                p.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .children(cats.iter().enumerate().map(|(ci, &(cat, secs, cnt))| {
                            let pct = (secs as f32 / cats_total as f32 * 100.0).clamp(0.0, 100.0);
                            let col = category_color(cat, is_dark);
                            let selected = self.st_category_filter == Some(cat);
                            let hover_bg = cx.theme().secondary_hover;
                            v_flex()
                                .id(("st-cat-row", ci))
                                .cursor_pointer()
                                .px_2()
                                .py_1p5()
                                .gap_1()
                                .rounded_md()
                                .border_1()
                                .border_color(if selected { col } else { cx.theme().border.opacity(0.0) })
                                .when(selected, |r| r.bg(col.opacity(0.10)))
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.st_category_filter = if this.st_category_filter == Some(cat) {
                                        None
                                    } else {
                                        Some(cat)
                                    };
                                    cx.notify();
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .min_w_0()
                                                .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(col))
                                                .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(cat.label()))
                                                .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child(format!("({cnt})"))),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .flex_shrink_0()
                                                .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format::duration_secs(secs)))
                                                .child(meta_chip(&format!("{pct:.0}%"), None, cx)),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(3.0))
                                        .rounded_full()
                                        .bg(cx.theme().muted)
                                        .child(div().w(gpui_kit::relative(pct / 100.0)).h_full().rounded_full().bg(col.opacity(0.88))),
                                )
                        })),
                )
            });

        // Apps & Websites Tabbed Card
        let period_app_secs: u64 = active_apps.iter().map(|a| a.active_secs).sum::<u64>().max(1);
        let contexts_total: u64 = self.st_contexts.iter().map(|c| c.active_secs).sum::<u64>().max(1);

        let apps_panel = hairline_panel(cx)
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
                            .gap_2()
                            .items_center()
                            .child(
                                TabBar::new("st-apps-mode")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(self.st_apps_tab)
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        this.st_apps_tab = (*ix).min(1);
                                        this.st_apps_scroll.reset();
                                        cx.notify();
                                    }))
                                    .child(Tab::new().label(if let Some(hr) = self.st_pinned_hour.filter(|_| showing_hour) {
                                        format!("Top Apps · {hr:02}:00")
                                    } else {
                                        "Top Apps".into()
                                    }))
                                    .child(Tab::new().label(format!("Sites & Workspaces ({})", filtered_contexts.len()))),
                            )
                            .when_some(self.st_category_filter, |row, cat| {
                                row.child(meta_chip(cat.label(), Some(category_color(cat, is_dark)), cx))
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(meta_chip(
                                &if self.st_apps_tab == 0 {
                                    format!("{} apps", filtered_apps.len())
                                } else {
                                    format!("{} contexts", filtered_contexts.len())
                                },
                                None,
                                cx,
                            )),
                    ),
            )
            .when(self.st_apps_tab == 0, |panel| {
                panel
                    .when(filtered_apps.is_empty(), |p| {
                        p.child(
                            div()
                                .py_4()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if showing_hour {
                                    "No screen time recorded during this hour."
                                } else {
                                    "No application screen time recorded for this period yet."
                                }),
                        )
                    })
                    .when(!filtered_apps.is_empty(), |p| {
                        let count = filtered_apps.len();
                        let needs_scroll = count > 7;
                        let list_col = v_flex()
                            .w_full()
                            .when(needs_scroll, |col| {
                                col.pr(px(12.)).on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                                    if this.cfg.animations {
                                        this.st_apps_scroll.on_wheel(ev, window, cx, |s| &mut s.st_apps_scroll);
                                    }
                                }))
                            })
                            .children(filtered_apps.iter().enumerate().map(|(i, a)| {
                                let share_pct = (a.active_secs as f32 / period_app_secs as f32 * 100.0).clamp(0.0, 100.0);
                                let cat = self.cfg.wellbeing.category_for(&a.key, &a.name);
                                let cat_col = category_color(cat, is_dark);
                                let limit_rule = self.cfg.wellbeing.app_limit_for(&a.key).cloned();
                                let net_tot = a.net_rx.saturating_add(a.net_tx);
                                let app_icon = {
                                    let mut cache = self.icon_cache.borrow_mut();
                                    studio_app_icon(&mut cache, &a.key, &a.file, 20.0, cx)
                                };
                                let display_name = config::friendly_app_name(&a.key, &a.name);
                                let app_key_drill = a.key.clone();
                                let app_name_drill = display_name.clone();
                                let app_filter = a
                                    .key
                                    .rsplit(['\\', '/'])
                                    .next()
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(&a.name)
                                    .to_string();
                                let is_selected = self.st_selected_app.as_ref().is_some_and(|(k, _)| k == &a.key);
                                let hover_bg = cx.theme().secondary_hover;
                                v_flex()
                                    .id(("st-app-row", i))
                                    .cursor_pointer()
                                    .px_2()
                                    .py_2()
                                    .gap_1p5()
                                    .rounded_md()
                                    .when(is_selected, |r| r.bg(cx.theme().primary.opacity(0.09)))
                                    .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.st_selected_app.as_ref().is_some_and(|(k, _)| k == &app_key_drill) {
                                            this.st_selected_app = None;
                                            this.st_app_series.clear();
                                            cx.notify();
                                        } else {
                                            this.load_st_app_series_async(app_key_drill.clone(), app_name_drill.clone(), cx);
                                        }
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
                                                    .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(display_name.clone()))
                                                    .child(meta_chip(cat.label(), Some(cat_col), cx))
                                                    .when_some(limit_rule, |row, rule| {
                                                        let cap_secs = u64::from(rule.daily_mins) * 60;
                                                        let over = self.st_scale == HistScale::Day && a.active_secs >= cap_secs;
                                                        let col = if over { Some(cx.theme().red) } else { Some(cx.theme().yellow) };
                                                        row.child(meta_chip(&format!("Cap {}", format::duration_compact(cap_secs)), col, cx))
                                                    }),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_shrink_0()
                                                    .when(net_tot > 0 && vw >= 620.0, |row| {
                                                        row.child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_features(tabular_nums())
                                                                .text_color(cx.theme().muted_foreground)
                                                                .child(format!("Net {}", format::bytes_with_unit(net_tot, dec))),
                                                        )
                                                    })
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::duration_secs(a.active_secs)))
                                                    .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx))
                                                    .child(
                                                        Button::new(("st-app-act", i))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::ArrowUpRight)
                                                            .tooltip(format!("Inspect {} in Apps & Processes", a.name))
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                this.jump_to_activity_app(&app_filter, window, cx);
                                                            })),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(3.0))
                                            .rounded_full()
                                            .bg(cx.theme().muted)
                                            .child(div().w(gpui_kit::relative(share_pct / 100.0)).h_full().rounded_full().bg(cat_col.opacity(0.86))),
                                    )
                            }));

                        p.child(
                            div()
                                .relative()
                                .w_full()
                                .when(needs_scroll, |d| {
                                    d.h(px(352.)).on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| {
                                        cx.stop_propagation();
                                    }))
                                })
                                .child(
                                    div()
                                        .id("st-apps-scroll")
                                        .w_full()
                                        .when(needs_scroll, |d| {
                                            d.h_full().track_scroll(&self.st_apps_scroll.handle).overflow_y_scroll()
                                        })
                                        .child(list_col),
                                )
                                .when(needs_scroll, |wrap| {
                                    wrap.child(
                                        div().absolute().inset_0().child(
                                            Scrollbar::new(&self.st_apps_scroll.handle)
                                                .id("st-apps-scrollbar")
                                                .axis(ScrollbarAxis::Vertical)
                                                .viewport_from_layout(),
                                        ),
                                    )
                                }),
                        )
                    })
            })
            .when(self.st_apps_tab == 1, |panel| {
                panel
                    .when(!self.cfg.wellbeing.track_window_context, |p| {
                        p.child(
                            inset_well(cx)
                                .p_3()
                                .gap_2()
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                                    "Website & project context attribution is currently disabled for privacy.",
                                ))
                                .child(
                                    Button::new("st-enable-ctx")
                                        .xsmall()
                                        .primary()
                                        .label("Enable Website & Workspace Tracking")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.wellbeing.track_window_context = true;
                                            this.save_and_apply(window, cx);
                                        })),
                                ),
                        )
                    })
                    .when(filtered_contexts.is_empty(), |p| {
                        p.child(
                            div()
                                .py_4()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No matching websites or editor workspaces for this filter."),
                        )
                    })
                    .when(!filtered_contexts.is_empty(), |p| {
                        let count = filtered_contexts.len();
                        let needs_scroll = count > 7;
                        let list_col = v_flex()
                            .w_full()
                            .when(needs_scroll, |col| {
                                col.pr(px(12.)).on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                                    if this.cfg.animations {
                                        this.st_apps_scroll.on_wheel(ev, window, cx, |s| &mut s.st_apps_scroll);
                                    }
                                }))
                            })
                            .children(filtered_contexts.into_iter().enumerate().map(|(i, c)| {
                                let share_pct = (c.active_secs as f32 / contexts_total as f32 * 100.0).clamp(0.0, 100.0);
                                let cat = AppCategory::classify_context_for_app(&c.context, &c.app_key, &c.app_name);
                                let cat_col = category_color(cat, is_dark);
                                let host_name = config::friendly_app_name(&c.app_key, &c.app_name);
                                let app_icon = {
                                    let mut cache = self.icon_cache.borrow_mut();
                                    studio_app_icon(&mut cache, &c.app_key, &c.app_file, 18.0, cx)
                                };
                                v_flex()
                                    .id(("st-ctx-row", i))
                                    .px_2()
                                    .py_2()
                                    .gap_1p5()
                                    .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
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
                                                    .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(c.context.clone()))
                                                    .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(format!("· {host_name}")))
                                                    .child(meta_chip(cat.label(), Some(cat_col), cx)),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_shrink_0()
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::duration_secs(c.active_secs)))
                                                    .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(3.0))
                                            .rounded_full()
                                            .bg(cx.theme().muted)
                                            .child(div().w(gpui_kit::relative(share_pct / 100.0)).h_full().rounded_full().bg(cat_col.opacity(0.86))),
                                    )
                            }));

                        p.child(
                            div()
                                .relative()
                                .w_full()
                                .when(needs_scroll, |d| {
                                    d.h(px(352.)).on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| {
                                        cx.stop_propagation();
                                    }))
                                })
                                .child(
                                    div()
                                        .id("st-ctx-scroll")
                                        .w_full()
                                        .when(needs_scroll, |d| {
                                            d.h_full().track_scroll(&self.st_apps_scroll.handle).overflow_y_scroll()
                                        })
                                        .child(list_col),
                                )
                                .when(needs_scroll, |wrap| {
                                    wrap.child(
                                        div().absolute().inset_0().child(
                                            Scrollbar::new(&self.st_apps_scroll.handle)
                                                .id("st-ctx-scrollbar")
                                                .axis(ScrollbarAxis::Vertical)
                                                .viewport_from_layout(),
                                        ),
                                    )
                                }),
                        )
                    })
            })
            .when_some(self.st_selected_app.clone(), |panel, (sel_key, sel_name)| {
                let series = self.st_app_series.clone();
                let end_day = Local::now().date_naive();
                let start_day = end_day - chrono::Duration::days(29);
                let by_day: std::collections::HashMap<&str, (u64, u64, u64, u64)> = series
                    .iter()
                    .map(|(day, active, bat, rx, tx)| (day.as_str(), (*active, *bat, *rx, *tx)))
                    .collect();
                let mut days_30: Vec<(NaiveDate, u64, u64, u64)> = Vec::with_capacity(30);
                for offset in 0..30 {
                    let d = start_day + chrono::Duration::days(offset);
                    let k = tsdb::day_key(d);
                    let (active, _bat, rx, tx) = by_day.get(k.as_str()).copied().unwrap_or((0, 0, 0, 0));
                    days_30.push((d, active, rx, tx));
                }
                let max_day = days_30.iter().map(|(_, s, _, _)| *s).max().unwrap_or(1).max(1);
                let total_30d_secs: u64 = days_30.iter().map(|(_, s, _, _)| *s).sum();
                let total_30d_net: u64 = days_30.iter().map(|(_, _, rx, tx)| *rx + *tx).sum();
                let active_days = days_30.iter().filter(|(_, s, _, _)| *s > 0).count();
                let peak_day = days_30.iter().filter(|(_, s, _, _)| *s > 0).max_by_key(|(_, s, _, _)| *s).map(|(d, s, _, _)| (*d, *s));
                let sel_display = config::friendly_app_name(&sel_key, &sel_name);
                let current_cat = self.cfg.wellbeing.category_for(&sel_key, &sel_display);
                let override_key = sel_key.to_ascii_lowercase();
                let is_overridden = self.cfg.wellbeing.category_overrides.contains_key(&override_key);
                let cur_rule = self.cfg.wellbeing.app_limits.get(&override_key).cloned();
                let cur_limit_mins = cur_rule.as_ref().map(|r| r.daily_mins).unwrap_or(0);
                let cur_action = cur_rule.as_ref().map(|r| r.action).unwrap_or(LimitAction::Notify);
                let app_filter = sel_key
                    .rsplit(['\\', '/'])
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&sel_name)
                    .to_string();
                let key_hist = sel_key.clone();
                let name_hist = sel_name.clone();
                let primary_col = cx.theme().primary;
                let bar_hover = cx.theme().secondary_hover;
                let muted_col = cx.theme().muted;

                panel.child(
                    inset_well(cx)
                        .mt_2()
                        .p_3()
                        .gap_2p5()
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
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(format!("30-Day Trend · {sel_display}")))
                                        .child(meta_chip(&format!("Screen {}", format::duration_secs(total_30d_secs)), Some(cx.theme().primary), cx))
                                        .when(total_30d_net > 0, |r| {
                                            r.child(meta_chip(&format!("Net {}", format::bytes_with_unit(total_30d_net, dec)), Some(cx.theme().chart_2), cx))
                                        })
                                        .child(meta_chip(&format!("{active_days}/30d active"), None, cx)),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            Button::new("st-drill-history")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::CalendarDays)
                                                .label("Open in Usage History")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.navigate_to_page(StudioPage::History, cx);
                                                    this.load_app_history_async(key_hist.clone(), name_hist.clone(), cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("st-drill-activity")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::Layers)
                                                .label("Activity")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.jump_to_activity_app(&app_filter, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("st-drill-close")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::X)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.st_selected_app = None;
                                                    this.st_app_series.clear();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        // Category Override Pills
                        .child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).mr_1().child("Category:"))
                                .child({
                                    let k = override_key.clone();
                                    let b = Button::new("st-cat-auto").xsmall();
                                    let b = if !is_overridden { b.primary() } else { b.outline() };
                                    b.label("Auto").on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.wellbeing.category_overrides.remove(&k);
                                        this.save_and_apply(window, cx);
                                    }))
                                })
                                .children(AppCategory::ALL.into_iter().enumerate().map(|(ci, cat)| {
                                    let active = current_cat == cat;
                                    let k = override_key.clone();
                                    let b = Button::new(("st-cat-set", ci)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(cat.label()).on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.wellbeing.category_overrides.insert(k.clone(), cat);
                                        this.save_and_apply(window, cx);
                                    }))
                                })),
                        )
                        // Per-App Daily Limit & Enforcement Mode
                        .child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).mr_1().child("Daily limit:"))
                                .children([(0u32, "Off"), (30, "30m"), (60, "1h"), (120, "2h"), (180, "3h"), (240, "4h")].into_iter().map(|(mins, lbl)| {
                                    let k = override_key.clone();
                                    let active = cur_limit_mins == mins;
                                    let b = Button::new(("st-lim-set", mins as usize)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                        if mins == 0 {
                                            this.cfg.wellbeing.app_limits.remove(&k);
                                        } else {
                                            let action = this
                                                .cfg
                                                .wellbeing
                                                .app_limits
                                                .get(&k)
                                                .map(|r| r.action)
                                                .unwrap_or(LimitAction::Notify);
                                            this.cfg
                                                .wellbeing
                                                .app_limits
                                                .insert(k.clone(), AppLimitRule { daily_mins: mins, action });
                                        }
                                        this.save_and_apply(window, cx);
                                    }))
                                }))
                                .when(cur_limit_mins > 0, |row| {
                                    row.child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).ml_2().child("Action:"))
                                        .children([LimitAction::Notify, LimitAction::Nudge, LimitAction::Minimize].into_iter().enumerate().map(|(ai, act)| {
                                            let k = override_key.clone();
                                            let active = cur_action == act;
                                            let b = Button::new(("st-act-set", ai)).xsmall();
                                            let b = if active { b.primary() } else { b.outline() };
                                            b.label(act.label()).on_click(cx.listener(move |this, _, window, cx| {
                                                if let Some(rule) = this.cfg.wellbeing.app_limits.get_mut(&k) {
                                                    rule.action = act;
                                                    this.save_and_apply(window, cx);
                                                }
                                            }))
                                        }))
                                }),
                        )
                        // 30-day spark bars
                        .child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .h(px(46.))
                                        .w_full()
                                        .items_end()
                                        .gap(px(3.))
                                        .children(days_30.into_iter().enumerate().map(|(di, (d, secs, rx, tx))| {
                                            let bar_h = if secs > 0 {
                                                ((secs as f32 / max_day as f32) * 42.0).clamp(4.0, 42.0).round()
                                            } else {
                                                2.0
                                            };
                                            let day_lbl = d.format("%b %d").to_string();
                                            let net = rx + tx;
                                            let tip = if secs > 0 {
                                                if net > 0 {
                                                    format!(
                                                        "{day_lbl} · {} · Net {}",
                                                        format::duration_secs(secs),
                                                        format::bytes_with_unit(net, dec)
                                                    )
                                                } else {
                                                    format!("{day_lbl} · {}", format::duration_secs(secs))
                                                }
                                            } else {
                                                format!("{day_lbl} · No screen time")
                                            };
                                            div()
                                                .id(("st-app-day", di))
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
                                                        .when(secs > 0, |b| b.rounded_t_sm().bg(primary_col.opacity(0.86)))
                                                        .when(secs == 0, |b| b.rounded_full().bg(muted_col.opacity(0.65))),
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
                                                format::duration_compact(pv),
                                            ))
                                        })
                                        .child("Today"),
                                ),
                        ),
                )
            });

        let mut root = v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                match self.st_scale {
                    HistScale::Day => "Screen Time by hour",
                    HistScale::Month => "Screen Time by day",
                    HistScale::Year => "Screen Time by month",
                    HistScale::All => "Screen Time by year",
                },
                IconName::Monitor,
                match self.st_scale {
                    HistScale::Day => self.st_anchor.format("%A, %B %d, %Y").to_string(),
                    HistScale::Month => self.st_anchor.format("%B %Y").to_string(),
                    HistScale::Year => format!("Year {}", self.st_anchor.year()),
                    HistScale::All => "All Recorded Digital Wellbeing".into(),
                },
                TabBar::new("st-scale")
                    .segmented()
                    .map(|t| if vw < 430.0 { t.xsmall() } else { t.small() })
                    .selected_index(scale_ix)
                    .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                        if let Some(&(s, _)) = scales.get(*ix) {
                            this.st_scale = s;
                            this.st_pinned_hour = None;
                            this.st_hour_apps.clear();
                            this.st_apps_scroll.reset();
                            this.reload_screentime_async(cx);
                            cx.notify();
                        }
                    }))
                    .child(Tab::new().label("Day"))
                    .child(Tab::new().label("Month"))
                    .child(Tab::new().label("Year"))
                    .child(Tab::new().label("All"))
                    .into_any_element(),
                cx,
            ))
            // Toolbar: Period Stepper + Quick Privacy Toggles + Exports
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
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
                                    .border_color(hairline)
                                    .bg(cx.theme().secondary.opacity(0.45))
                                    .child(
                                        Button::new("st-prev")
                                            .small()
                                            .ghost()
                                            .icon(IconName::ChevronLeft)
                                            .disabled(!can_step_prev)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.st_anchor = match this.st_scale {
                                                    HistScale::Day => this.st_anchor - chrono::Duration::days(1),
                                                    HistScale::Month => {
                                                        if this.st_anchor.month() == 1 {
                                                            NaiveDate::from_ymd_opt(this.st_anchor.year() - 1, 12, 1)
                                                        } else {
                                                            NaiveDate::from_ymd_opt(this.st_anchor.year(), this.st_anchor.month() - 1, 1)
                                                        }
                                                        .unwrap_or(this.st_anchor)
                                                    }
                                                    HistScale::Year => NaiveDate::from_ymd_opt(this.st_anchor.year() - 1, 1, 1).unwrap_or(this.st_anchor),
                                                    HistScale::All => this.st_anchor,
                                                };
                                                this.st_pinned_hour = None;
                                                this.st_hour_apps.clear();
                                                this.st_apps_scroll.reset();
                                                this.reload_screentime_async(cx);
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
                                        Button::new("st-next")
                                            .small()
                                            .ghost()
                                            .icon(IconName::ChevronRight)
                                            .disabled(!can_step_next)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let now = Local::now().date_naive();
                                                let cand = match this.st_scale {
                                                    HistScale::Day => this.st_anchor + chrono::Duration::days(1),
                                                    HistScale::Month => {
                                                        if this.st_anchor.month() == 12 {
                                                            NaiveDate::from_ymd_opt(this.st_anchor.year() + 1, 1, 1)
                                                        } else {
                                                            NaiveDate::from_ymd_opt(this.st_anchor.year(), this.st_anchor.month() + 1, 1)
                                                        }
                                                        .unwrap_or(this.st_anchor)
                                                    }
                                                    HistScale::Year => NaiveDate::from_ymd_opt(this.st_anchor.year() + 1, 1, 1).unwrap_or(this.st_anchor),
                                                    HistScale::All => this.st_anchor,
                                                };
                                                this.st_anchor = cand.min(now);
                                                this.st_pinned_hour = None;
                                                this.st_hour_apps.clear();
                                                this.st_apps_scroll.reset();
                                                this.reload_screentime_async(cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                Button::new("st-today")
                                    .small()
                                    .when(is_current_period && self.st_scale == HistScale::Day, |b| b.primary())
                                    .when(!(is_current_period && self.st_scale == HistScale::Day), |b| b.outline())
                                    .label("Today")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.st_scale = HistScale::Day;
                                        this.st_anchor = Local::now().date_naive();
                                        this.st_pinned_hour = None;
                                        this.st_apps_scroll.reset();
                                        this.reload_screentime_async(cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("st-pause-toggle")
                                    .small()
                                    .when(self.cfg.wellbeing.paused, |b| b.warning())
                                    .when(!self.cfg.wellbeing.paused, |b| b.outline())
                                    .icon(if self.cfg.wellbeing.paused { IconName::Play } else { IconName::Pause })
                                    .label(if self.cfg.wellbeing.paused { "Resume Tracking" } else { "Pause Tracking" })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.wellbeing.paused = !this.cfg.wellbeing.paused;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("st-ctx-toggle")
                                    .small()
                                    .when(self.cfg.wellbeing.track_window_context, |b| b.outline())
                                    .when(!self.cfg.wellbeing.track_window_context, |b| b.ghost())
                                    .label(if self.cfg.wellbeing.track_window_context {
                                        "Sites & Titles: On"
                                    } else {
                                        "Sites & Titles: Off"
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.wellbeing.track_window_context = !this.cfg.wellbeing.track_window_context;
                                        this.save_and_apply(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                Button::new("st-export-csv")
                                    .outline()
                                    .small()
                                    .icon(IconName::Download)
                                    .label("CSV")
                                    .tooltip("Export Screen Time interval summary CSV")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let def = format!("omnimeter-screentime-{}.csv", this.st_anchor.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            this.export_screentime_csv_async(out, 0, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("st-export-apps")
                                    .outline()
                                    .small()
                                    .icon(IconName::Layers)
                                    .label("Apps")
                                    .tooltip("Export per-app Screen Time CSV")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let def = format!("omnimeter-screentime-apps-{}.csv", this.st_anchor.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            this.export_screentime_csv_async(out, 1, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("st-export-sites")
                                    .outline()
                                    .small()
                                    .icon(IconName::AppWindow)
                                    .label("Sites")
                                    .tooltip("Export websites & workspaces CSV")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let def = format!("omnimeter-screentime-sites-{}.csv", this.st_anchor.format("%Y-%m-%d"));
                                        if let Some(out) = pick_save_csv_path(&def) {
                                            this.export_screentime_csv_async(out, 2, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("st-export-json")
                                    .outline()
                                    .small()
                                    .icon(IconName::FileText)
                                    .label("JSON")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let out = config::data_dir().join("omnimeter-screentime-export.json");
                                        let payload = serde_json::json!({
                                            "scale": match this.st_scale {
                                                HistScale::Day => "day",
                                                HistScale::Month => "month",
                                                HistScale::Year => "year",
                                                HistScale::All => "all",
                                            },
                                            "anchor": this.st_anchor.format("%Y-%m-%d").to_string(),
                                            "total_active_secs": total_active,
                                            "total_battery_secs": total_battery,
                                            "longest_streak_secs": longest_streak,
                                            "buckets": this.st_rows,
                                            "top_apps": this.st_apps,
                                            "contexts": this.st_contexts,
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
                            ),
                    ),
            )
            // 4-Card KPI Strip
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child(if vw >= 880.0 {
                        h_flex()
                            .w_full()
                            .child(stat_active.border_r_1().border_color(hairline))
                            .child(stat_fg.border_r_1().border_color(hairline))
                            .child(stat_focus.border_r_1().border_color(hairline))
                            .child(stat_wellness)
                            .into_any_element()
                    } else if vw >= 540.0 {
                        v_flex()
                            .w_full()
                            .child(
                                h_flex()
                                    .w_full()
                                    .border_b_1()
                                    .border_color(hairline)
                                    .child(stat_active.border_r_1().border_color(hairline))
                                    .child(stat_fg),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .child(stat_focus.border_r_1().border_color(hairline))
                                    .child(stat_wellness),
                            )
                            .into_any_element()
                    } else {
                        v_flex()
                            .w_full()
                            .child(stat_active.border_b_1().border_color(hairline))
                            .child(stat_fg.border_b_1().border_color(hairline))
                            .child(stat_focus.border_b_1().border_color(hairline))
                            .child(stat_wellness)
                            .into_any_element()
                    }),
            )
            .child(focus_card)
            // Stacked Active Screen Time Chart (AC Power vs On Battery)
            .child(
                hairline_panel(cx)
                    .min_h(px(292.))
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
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(match self.st_scale {
                                        HistScale::Day => "Hourly Active Screen Time",
                                        HistScale::Month => "Daily Active Screen Time",
                                        HistScale::Year => "Monthly Active Screen Time",
                                        HistScale::All => "Annual Active Screen Time",
                                    }))
                                    .child(meta_chip("AC Power", Some(cx.theme().primary), cx))
                                    .child(meta_chip("On Battery", Some(cx.theme().chart_2), cx))
                                    .when_some(self.st_pinned_hour.filter(|_| showing_hour), |row, hr| {
                                        row.child(meta_chip(&format!("Hour {hr:02}:00"), Some(cx.theme().primary), cx))
                                            .child(Button::new("st-clear-pin").xsmall().ghost().label("Clear").on_click(cx.listener(|this, _, _, cx| {
                                                this.st_pinned_hour = None;
                                                this.st_hour_apps.clear();
                                                cx.notify();
                                            })))
                                    }),
                            ),
                    )
                    .child(if bars.is_empty() || active_buckets == 0 {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("No active screen time recorded for this period yet. Use apps or switch windows to begin logging.")
                            .into_any_element()
                    } else {
                        let pinned_hour_ix = if self.st_scale == HistScale::Day {
                            self.st_pinned_hour.and_then(|hr| {
                                let needle = format!("{hr:02}");
                                self.st_rows.iter().position(|r| r.key == needle || r.key.ends_with(&format!(" {needle}")))
                            })
                        } else {
                            None
                        };
                        let fixed_max = (self.st_scale == HistScale::Day).then_some(3600.0);
                        div()
                            .id("st-chart-hit")
                            .cursor_pointer()
                            .w_full()
                            .h(px(222.))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                let hit_ix = this.st_bar_hit.borrow().as_ref().and_then(|h| h.index_at(ev.position));
                                if let Some(ix) = hit_ix {
                                    this.on_screentime_bar_click(ix, cx);
                                }
                            }))
                            .child(
                                StackedTrafficChart::new(
                                    format!("st-bar-{}-{}", scale_ix, self.st_anchor),
                                    bars,
                                    |b| b.label.clone().into(),
                                    |b| b.ac_secs as f64,
                                    |b| b.battery_secs as f64,
                                    |v| format::duration_compact(v.max(0.0).round() as u64).into(),
                                )
                                .stacked_series("AC Power", Some("Battery"), fixed_max)
                                .interactive(!self.palette_open && self.palette_t <= 0.01)
                                .pinned_index(pinned_hour_ix)
                                .band_hit_test(self.st_bar_hit.clone())
                                .tooltip_title(|b| {
                                    if b.extra.is_empty() {
                                        b.full_period.clone().into()
                                    } else {
                                        format!("{} · {}", b.full_period, b.extra).into()
                                    }
                                }),
                            )
                            .into_any_element()
                    }),
            );

        // Lower Stage: Categories + Calendar (left) & Top Apps / Sites (right)
        let cal_card = if self.st_scale == HistScale::Month {
            let compact_cal = vw < 720.0;
            let dense_cal = vw < 480.0;
            Some(
                hairline_panel(cx)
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
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(format!("{} Calendar", self.st_anchor.format("%B %Y"))))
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
                        let tile_h = if dense_cal { px(42.) } else { px(50.) };
                        h_flex().gap(if dense_cal { px(2.) } else if compact_cal { px(3.) } else { px(5.) }).children(wk.into_iter().map(|cell| {
                            if let Some((day, secs)) = cell {
                                let is_today = y == today.year() && m == today.month() && day == today.day();
                                let intensity = (secs as f32 / max_day_secs as f32).clamp(0.0, 1.0);
                                let tile_bg = if secs == 0 {
                                    cx.theme().secondary
                                } else {
                                    cx.theme().primary.opacity(0.14 + intensity * 0.44)
                                };
                                let tip_lbl = if let Some(dt) = NaiveDate::from_ymd_opt(y, m, day) {
                                    format!(
                                        "{} · {}",
                                        dt.format("%b %d, %Y"),
                                        if secs > 0 { format::duration_secs(secs) } else { "No screen time".into() }
                                    )
                                } else {
                                    String::new()
                                };
                                div()
                                    .id(("st-cal-day", day as usize))
                                    .cursor_pointer()
                                    .flex_1()
                                    .min_w_0()
                                    .h(tile_h)
                                    .p(if dense_cal { px(3.) } else { px(5.) })
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if is_today { cx.theme().primary } else { cx.theme().border.opacity(0.65) })
                                    .bg(tile_bg)
                                    .hover(|s| s.border_color(cx.theme().foreground.opacity(0.35)))
                                    .tooltip(move |w, cx| Tooltip::new(tip_lbl.clone()).build(w, cx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(d) = NaiveDate::from_ymd_opt(y, m, day) {
                                            this.st_anchor = d;
                                            this.st_scale = HistScale::Day;
                                            this.st_pinned_hour = None;
                                            this.st_hour_apps.clear();
                                            this.st_apps_scroll.reset();
                                            this.reload_screentime_async(cx);
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        v_flex()
                                            .h_full()
                                            .justify_between()
                                            .child(div().text_size(px(10.5)).font_medium().text_color(if is_today { cx.theme().primary } else { cx.theme().foreground }).child(day.to_string()))
                                            .when(secs > 0, |c| {
                                                c.child(div().text_size(px(9.5)).font_features(tabular_nums()).text_color(cx.theme().muted_foreground).truncate().child(format::duration_compact(secs)))
                                            }),
                                    )
                                    .into_any_element()
                            } else {
                                div().flex_1().min_w_0().h(tile_h).into_any_element()
                            }
                        }))
                    })),
            )
        } else {
            None
        };

        let left_col = v_flex()
            .flex_1()
            .min_w_0()
            .gap(gap)
            .child(cat_panel)
            .when_some(cal_card, |col, cal| col.child(cal));

        if vw >= 940.0 {
            root = root.child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(gap)
                    .child(div().w(px((vw * 0.34).clamp(270., 380.))).flex_shrink_0().child(left_col))
                    .child(div().flex_1().min_w_0().child(apps_panel)),
            );
        } else {
            root = root.child(left_col).child(apps_panel);
        }

        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{aggregate_categories, project_live_focus_rows, today_live_focus_delta};
    use crate::HistScale;
    use chrono::NaiveDate;
    use omnimeter_core::config::{AppCategory, WellbeingConfig};
    use omnimeter_storage as tsdb;

    #[test]
    fn screen_time_live_delta_and_category_aggregation_work() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let db_today = ("2026-12-03".to_string(), 600, 120);
        let (da, db) = today_live_focus_delta(true, 675, 135, &db_today, today);
        assert_eq!((da, db), (75, 15));

        let rows = vec![tsdb::FocusPeriodRow {
            key: "14".into(),
            active_secs: 600,
            battery_secs: 120,
            ..Default::default()
        }];
        let (projected, inc) = project_live_focus_rows(&rows, HistScale::Day, today, today, 14, da, db);
        assert!(inc);
        assert_eq!(projected[0].active_secs, 675);
        assert_eq!(projected[0].battery_secs, 135);

        let mut wb = WellbeingConfig::default();
        wb.category_overrides.insert("c:\\games\\custom.exe".into(), AppCategory::WorkDev);
        let apps = vec![
            tsdb::AppFocusRow {
                key: r"C:\Apps\brave.exe".into(),
                name: "Brave".into(),
                active_secs: 400,
                ..Default::default()
            },
            tsdb::AppFocusRow {
                key: r"C:\Games\custom.exe".into(),
                name: "Custom Tool".into(),
                active_secs: 250,
                ..Default::default()
            },
        ];
        let cats = aggregate_categories(&apps, &wb);
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[0], (AppCategory::Browsers, 400, 1));
        assert_eq!(cats[1], (AppCategory::WorkDev, 250, 1));
    }
}
