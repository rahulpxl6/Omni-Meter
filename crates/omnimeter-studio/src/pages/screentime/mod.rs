use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::StackedTrafficChart;
use crate::pages::{
    archive_heading, category_color, chart_readout_slot, eff_viewport_w, info_popover,
    pick_save_csv_path, pick_save_json_path, segmented_tabs, step_chart_focus, SegSize,
};
use crate::{
    hairline_panel, meta_chip, page_header_for, page_spacing, HistScale, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, Anchor, AnyElement, Context, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Role, Styled,
};
use omnimeter_core::config::{self, AppCategory};
use omnimeter_core::format;
use omnimeter_ipc::control::ControlCommand;
use omnimeter_ipc::shm::{AppActivityState, StudioPage};
use omnimeter_storage as tsdb;
use std::collections::HashMap;

mod analytics;
mod contexts;
mod inspector;
mod rules;

use analytics::*;

impl OmniStudio {
    pub(crate) fn render_screen_period_bar(&self, content_width: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, _) = page_spacing(content_width);
        let scales = [
            (HistScale::Day, "Day"),
            (HistScale::Month, "Month"),
            (HistScale::Year, "Year"),
            (HistScale::All, "All Time"),
        ];
        let scale_ix = scales.iter().position(|(s, _)| *s == self.st_scale).unwrap_or(0);
        let today = Local::now().date_naive();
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
            HistScale::Month => {
                self.st_anchor.year() == today.year() && self.st_anchor.month() == today.month()
            }
            HistScale::Year => self.st_anchor.year() == today.year(),
            HistScale::All => true,
        };
        let can_step_prev = self.st_scale != HistScale::All;
        let can_step_next = match self.st_scale {
            HistScale::Day => self.st_anchor < today,
            HistScale::Month => {
                (self.st_anchor.year(), self.st_anchor.month()) < (today.year(), today.month())
            }
            HistScale::Year => self.st_anchor.year() < today.year(),
            HistScale::All => false,
        };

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
                                Button::new("st-prev")
                                    .small()
                                    .ghost()
                                    .icon(IconName::ChevronLeft)
                                    .tooltip("Previous period")
                                    .accessibility_label("Previous screen time period")
                                    .disabled(!can_step_prev)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.st_anchor = match this.st_scale {
                                            HistScale::Day => {
                                                this.st_anchor - chrono::Duration::days(1)
                                            }
                                            HistScale::Month => if this.st_anchor.month() == 1 {
                                                NaiveDate::from_ymd_opt(
                                                    this.st_anchor.year() - 1,
                                                    12,
                                                    1,
                                                )
                                            } else {
                                                NaiveDate::from_ymd_opt(
                                                    this.st_anchor.year(),
                                                    this.st_anchor.month() - 1,
                                                    1,
                                                )
                                            }
                                            .unwrap_or(this.st_anchor),
                                            HistScale::Year => NaiveDate::from_ymd_opt(
                                                this.st_anchor.year() - 1,
                                                1,
                                                1,
                                            )
                                            .unwrap_or(this.st_anchor),
                                            HistScale::All => this.st_anchor,
                                        };
                                        this.st_selected_app = None;
                                        this.scroll.reset();
                                        this.st_pinned_hour = None;
                                        this.st_hour_apps.clear();
                                        this.st_hour_contexts.clear();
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
                                    .tooltip("Next period")
                                    .accessibility_label("Next screen time period")
                                    .disabled(!can_step_next)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let now = Local::now().date_naive();
                                        let cand = match this.st_scale {
                                            HistScale::Day => {
                                                this.st_anchor + chrono::Duration::days(1)
                                            }
                                            HistScale::Month => if this.st_anchor.month() == 12 {
                                                NaiveDate::from_ymd_opt(
                                                    this.st_anchor.year() + 1,
                                                    1,
                                                    1,
                                                )
                                            } else {
                                                NaiveDate::from_ymd_opt(
                                                    this.st_anchor.year(),
                                                    this.st_anchor.month() + 1,
                                                    1,
                                                )
                                            }
                                            .unwrap_or(this.st_anchor),
                                            HistScale::Year => NaiveDate::from_ymd_opt(
                                                this.st_anchor.year() + 1,
                                                1,
                                                1,
                                            )
                                            .unwrap_or(this.st_anchor),
                                            HistScale::All => this.st_anchor,
                                        };
                                        this.st_anchor = cand.min(now);
                                        this.st_selected_app = None;
                                        this.scroll.reset();
                                        this.st_pinned_hour = None;
                                        this.st_hour_apps.clear();
                                        this.st_hour_contexts.clear();
                                        this.st_apps_scroll.reset();
                                        this.reload_screentime_async(cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        Button::new("st-today")
                            .small()
                            .when(is_current_period && self.st_scale == HistScale::Day, |b| {
                                b.primary()
                            })
                            .when(
                                !(is_current_period && self.st_scale == HistScale::Day),
                                |b| b.outline(),
                            )
                            .label("Today")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.st_scale = HistScale::Day;
                                this.st_anchor = Local::now().date_naive();
                                this.st_selected_app = None;
                                this.scroll.reset();
                                this.st_pinned_hour = None;
                                this.st_hour_apps.clear();
                                this.st_hour_contexts.clear();
                                this.st_apps_scroll.reset();
                                this.reload_screentime_async(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child({
                let rules_total = self.cfg.wellbeing.category_overrides.len()
                    + self.cfg.wellbeing.context_overrides.len()
                    + self.cfg.wellbeing.app_limits.len()
                    + self
                        .cfg
                        .wellbeing
                        .category_limits
                        .values()
                        .filter(|r| r.daily_mins > 0)
                        .count();
                let rules_label = if rules_total > 0 {
                    format!("Rules & Budgets ({rules_total})")
                } else {
                    "Rules & Budgets".into()
                };
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1p5()
                    .child(segmented_tabs(
                        "st-scale",
                        scale_ix,
                        SegSize::Small,
                        ["Day", "Month", "Year", "All"],
                        cx.listener(move |this, ix: &usize, _, cx| {
                            if let Some(&(s, _)) = scales.get(*ix) {
                                this.st_scale = s;
                                this.st_selected_app = None;
                                this.scroll.reset();
                                this.st_pinned_hour = None;
                                this.st_hour_apps.clear();
                                this.st_hour_contexts.clear();
                                this.st_apps_scroll.reset();
                                this.reload_screentime_async(cx);
                                cx.notify();
                            }
                        }),
                        cx,
                    ))
                    .child({
                        let b = Button::new("st-rules-toggle")
                            .small()
                            .icon(IconName::SlidersHorizontal)
                            .label(rules_label);
                        let b = if self.st_show_rules { b.primary() } else { b.outline() };
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.st_show_rules = !this.st_show_rules;
                            cx.notify();
                        }))
                    })
            });
        div()
            .w_full()
            .flex_shrink_0()
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(controls)
    }

    pub(crate) fn render_screentime(&self, content_width: f32, cx: &Context<Self>) -> AnyElement {
        if self.st_busy && self.screen_loaded_period != Some((self.st_scale, self.st_anchor)) {
            return div()
                .w_full()
                .p_6()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Loading selected period…")
                .into_any_element();
        }
        let (pad, gap) = page_spacing(content_width);
        let vw = content_width;
        let hairline = cx.theme().border.opacity(0.65);
        let is_dark = cx.theme().background.l < 0.5;
        let fresh = self.snap.is_fresh();
        let dec = self.cfg.limits.decimal_gb;

        let scale_ix = self.st_scale as usize;

        let now_local = Local::now();
        let today = now_local.date_naive();
        let (delta_active, delta_battery, delta_visible, delta_bg_work) = today_live_focus_delta(
            fresh,
            self.snap.screen.today_secs,
            self.snap.screen.battery_secs,
            self.snap.screen.visible_secs,
            self.snap.screen.bg_work_secs,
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
            delta_visible,
            delta_bg_work,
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
        let total_visible: u64 = if self.st_scale == HistScale::Day {
            let sum: u64 = live_rows.iter().map(|r| r.visible_secs).sum();
            let base = if includes_today {
                self.st_day_total.visible_secs.saturating_add(delta_visible)
            } else {
                self.st_day_total.visible_secs
            };
            sum.max(base)
        } else {
            live_rows.iter().map(|r| r.visible_secs).sum()
        };
        let total_bg_work: u64 = if self.st_scale == HistScale::Day {
            let sum: u64 = live_rows.iter().map(|r| r.bg_work_secs).sum();
            let base = if includes_today {
                self.st_day_total.bg_work_secs.saturating_add(delta_bg_work)
            } else {
                self.st_day_total.bg_work_secs
            };
            sum.max(base)
        } else {
            live_rows.iter().map(|r| r.bg_work_secs).sum()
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

        let use_24h = self.cfg.use_24h_clock();
        let bars: Vec<FocusBarPoint> = live_rows
            .iter()
            .map(|r| {
                let (label, full_period) = format_period_bucket(self.st_scale, self.st_anchor, &r.key, use_24h);
                let bat = r.battery_secs.min(r.active_secs);
                let ac = r.active_secs.saturating_sub(bat);
                let mut parts = Vec::new();
                if r.switches > 0 {
                    parts.push(format!("{} switches", r.switches));
                }
                if r.visible_secs > 0 {
                    parts.push(format!("{} split", format::duration_compact(r.visible_secs)));
                }
                if r.bg_work_secs > 0 {
                    parts.push(format!(
                        "{} background",
                        format::duration_compact(r.bg_work_secs)
                    ));
                }
                FocusBarPoint {
                    label,
                    full_period,
                    ac_secs: ac,
                    battery_secs: bat,
                    focused_secs: r.active_secs,
                    visible_secs: r.visible_secs,
                    bg_work_secs: r.bg_work_secs,
                    extra: parts.join(" · "),
                }
            })
            .collect();
        let active_buckets = bars
            .iter()
            .filter(|b| b.focused_secs.max(b.visible_secs).max(b.bg_work_secs) > 0)
            .count();

        let daily_limit_secs = u64::from(self.cfg.wellbeing.daily_screen_limit_mins) * 60;
        let kpi1_sub = if self.st_scale == HistScale::Day && includes_today && daily_limit_secs > 0 {
            let pct = ((total_active as f64 / daily_limit_secs as f64) * 100.0).round();
            format!("{pct:.0}% of {} cap · {total_switches} switches", format::duration_compact(daily_limit_secs))
        } else {
            format!("{total_switches} switches · {active_buckets} active")
        };
        let stat_active = self.kpi_cell(
            "FOCUSED TIME",
            format::duration_secs(total_active),
            kpi1_sub,
            cx.theme().primary,
            IconName::Monitor,
            cx,
        );

        let multi_val = if !self.cfg.wellbeing.enabled {
            "Disabled".into()
        } else if self.cfg.wellbeing.track_background_states {
            format::duration_secs(total_bg_work)
        } else {
            "Off".into()
        };
        let multi_sub = if self.cfg.wellbeing.track_background_states {
            format!("{} visible split", format::duration_compact(total_visible))
        } else {
            "Foreground tracking only".into()
        };
        let stat_fg = self.kpi_cell(
            "BACKGROUND WORK",
            multi_val,
            multi_sub,
            cx.theme().chart_2,
            IconName::Layers,
            cx,
        );

        let showing_hour = self.st_scale == HistScale::Day && self.st_pinned_hour.is_some();
        let raw_apps: &[tsdb::AppFocusRow] = if showing_hour {
            &self.st_hour_apps
        } else {
            &self.st_apps
        };
        let clean_apps: Vec<tsdb::AppFocusRow> = raw_apps
            .iter()
            .filter(|a| {
                (!self.cfg.wellbeing.ignore_os_shell_overlays || !config::is_system_overlay_exe(&a.key))
                    && (!self.cfg.wellbeing.exclude_self_app || !config::is_self_app_exe(&a.key))
            })
            .cloned()
            .collect();
        let active_apps: &[tsdb::AppFocusRow] = &clean_apps;
        let active_contexts: Vec<tsdb::ContextFocusRow> = if showing_hour {
            normalize_and_merge_contexts(&self.st_hour_contexts, &self.cfg.wellbeing)
        } else {
            normalize_and_merge_contexts(&self.st_contexts, &self.cfg.wellbeing)
        };
        let cats = aggregate_smart_categories(active_apps, &active_contexts, &self.cfg.wellbeing);
        let cats_total: u64 = cats.iter().map(|(_, s, _)| *s).sum::<u64>().max(1);
        let period_breakdown = if showing_hour {
            let period_apps = self
                .st_apps
                .iter()
                .filter(|a| {
                    (!self.cfg.wellbeing.ignore_os_shell_overlays
                        || !config::is_system_overlay_exe(&a.key))
                        && (!self.cfg.wellbeing.exclude_self_app
                            || !config::is_self_app_exe(&a.key))
                })
                .cloned()
                .collect::<Vec<_>>();
            let period_contexts =
                normalize_and_merge_contexts(&self.st_contexts, &self.cfg.wellbeing);
            aggregate_smart_categories(&period_apps, &period_contexts, &self.cfg.wellbeing)
        } else {
            cats.clone()
        };
        let focus_breakdown = compute_focus_score(&period_breakdown);
        let hour_breakdown = compute_focus_score(&cats);
        let focus_score_pct = focus_breakdown.map(|(s, _, _, _)| s);
        let uncategorized_secs: u64 = cats
            .iter()
            .filter(|(c, _, _)| *c == AppCategory::Other)
            .map(|(_, s, _)| *s)
            .sum();
        let has_uncat_apps = active_apps
            .iter()
            .any(|a| self.cfg.wellbeing.category_for(&a.key, &a.name) == AppCategory::Other);
        let has_uncat_ctx = active_contexts
            .iter()
            .any(|c| self.cfg.wellbeing.category_for_context(&c.context, &c.app_key, &c.app_name) == AppCategory::Other);
        let deep_work_secs: u64 = focus_breakdown.map(|(_, d, _, _)| d).unwrap_or(0);
        let work_pct = if total_active > 0 {
            ((deep_work_secs as f64
                / period_breakdown
                    .iter()
                    .map(|(_, secs, _)| *secs)
                    .sum::<u64>()
                    .max(1) as f64)
                * 100.0)
                .round() as u32
        } else {
            0
        };
        let peak_bucket = bars
            .iter()
            .filter(|b| b.focused_secs.max(b.visible_secs).max(b.bg_work_secs) > 0)
            .max_by_key(|b| b.focused_secs);

        let is_today = self.st_scale == HistScale::Day && self.st_anchor == today;
        let foc_val = format::duration_secs(longest_streak);
        let foc_sub = focus_score_pct.map_or_else(
            || "Focus score unavailable".to_owned(),
            |score| format!("Focus Score {score}% · {work_pct}% deep"),
        );
        let foc_col = if focus_score_pct.is_some_and(|score| score >= 65) {
            cx.theme().green
        } else {
            cx.theme().chart_1
        };
        let stat_focus = self.kpi_cell(
            "LONGEST FOCUS STREAK", foc_val, foc_sub, foc_col, IconName::Flame, cx,
        ).child(info_popover(
            "screen-focus-explainer",
            "How Focus Score works",
            "Explain Focus Score calculation",
            "Focus Score gives full weight to deep work and development categories, half weight to collaboration, and compares against leisure time. Neutral categories and Uncategorized time are excluded.".into(),
            cx,
        ));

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
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(if focus_active {
                                        format!(
                                            "Focus Session · {} remaining",
                                            format::countdown_secs(
                                                self.snap.screen.focus_remaining_secs
                                            )
                                        )
                                    } else {
                                        "Focus timer".into()
                                    }),
                            )
                            .when(self.cfg.wellbeing.bedtime_enabled, |r| {
                                r.child(meta_chip(
                                    &format!(
                                        "Bedtime {}",
                                        format::clock_window(
                                            u32::from(self.cfg.wellbeing.bedtime_start_hour),
                                            u32::from(self.cfg.wellbeing.bedtime_end_hour),
                                            use_24h,
                                        )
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
                                    .icon(IconName::Settings)
                                    .label("Settings")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.push_nav_return("Screen Time", cx);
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

        let browser_context_cats: HashMap<String, HashMap<AppCategory, u64>> = if self.cfg.wellbeing.smart_context_categories {
            let mut m: HashMap<String, HashMap<AppCategory, u64>> = HashMap::new();
            for c in &active_contexts {
                let ccat = self
                    .cfg
                    .wellbeing
                    .category_for_context(&c.context, &c.app_key, &c.app_name);
                *m.entry(c.app_key.to_ascii_lowercase())
                    .or_default()
                    .entry(ccat)
                    .or_insert(0) += c.active_secs;
            }
            m
        } else {
            HashMap::new()
        };
        let category_matched_apps: Vec<&tsdb::AppFocusRow> = active_apps
            .iter()
            .filter(|a| {
                self.st_category_filter.is_none_or(|wanted| {
                    let base = self.cfg.wellbeing.category_for(&a.key, &a.name);
                    if base == wanted {
                        return true;
                    }
                    if self.cfg.wellbeing.smart_context_categories
                        && base == AppCategory::Browsers
                        && !self.cfg.wellbeing.has_category_override(&a.key)
                    {
                        return browser_context_cats
                            .get(&a.key.to_ascii_lowercase())
                            .is_some_and(|cats| cats.contains_key(&wanted));
                    }
                    false
                })
            })
            .collect();
        let state_apps = filter_apps_by_state(&category_matched_apps, self.st_state_filter);
        let mut contexts_by_app_counts: HashMap<String, (usize, u64)> = HashMap::new();
        for c in &active_contexts {
            let entry = contexts_by_app_counts
                .entry(c.app_key.to_ascii_lowercase())
                .or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.saturating_add(c.active_secs);
        }
        let filtered_contexts: Vec<&tsdb::ContextFocusRow> = active_contexts
            .iter()
            .filter(|c| {
                self.st_category_filter.is_none_or(|wanted| {
                    self.cfg
                        .wellbeing
                        .category_for_context(&c.context, &c.app_key, &c.app_name)
                        == wanted
                }) && self.st_ctx_app_filter.as_ref().is_none_or(|(wanted_key, _)| {
                    c.app_key.eq_ignore_ascii_case(wanted_key)
                })
            })
            .collect();
        let ctx_cat_groups = if self.st_apps_tab == 1 && self.st_ctx_group_mode == 1 {
            group_contexts_by_category(&filtered_contexts, &self.cfg.wellbeing)
        } else {
            Vec::new()
        };
        let ctx_app_groups = if self.st_apps_tab == 1 && self.st_ctx_group_mode == 2 {
            group_contexts_by_app(&filtered_contexts, &self.cfg.wellbeing)
        } else {
            Vec::new()
        };
        let day_rhythm = if self.st_scale == HistScale::Day {
            compute_day_rhythm(&live_rows)
        } else {
            [0; 4]
        };
        let rhythm_total: u64 = day_rhythm.iter().sum();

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

        // Category Breakdown + Day Rhythm Card

        let cat_panel = hairline_panel(cx)
            .min_w_0()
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
                    .child(archive_heading(IconName::Layers, "Categories", cx))
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("st-smart-cats-toggle")
                                    .xsmall()
                                    .when(self.cfg.wellbeing.smart_context_categories, |b| b.outline())
                                    .when(!self.cfg.wellbeing.smart_context_categories, |b| b.ghost())
                                    .label(if self.cfg.wellbeing.smart_context_categories {
                                        "Smart Sites: On"
                                    } else {
                                        "Smart Sites: Off"
                                    })
                                    .tooltip("Attribute browser time by website category instead of lumping all tabs into Browsers")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.wellbeing.smart_context_categories = !this.cfg.wellbeing.smart_context_categories;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .when(uncategorized_secs > 0, |row| {
                                row.child(
                                    Button::new("st-fix-uncat")
                                        .xsmall()
                                        .warning()
                                        .label("Review uncategorized")
                                        .tooltip("Filter uncategorized apps or websites so you can assign proper categories")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.st_category_filter = Some(AppCategory::Other);
                                            this.st_apps_tab = if !has_uncat_apps && has_uncat_ctx { 1 } else { 0 };
                                            this.st_apps_scroll.reset();
                                            cx.notify();
                                        })),
                                )
                            })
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
                    ),
            )
            .when_some(hour_breakdown, |p, (score, deep_s, collab_s, leisure_s)| {
                let scored_total = deep_s.saturating_add(collab_s).saturating_add(leisure_s).max(1);
                let tiers = [
                    ("Deep Focus", deep_s, cx.theme().green),
                    ("Collab", collab_s, cx.theme().chart_2),
                    ("Leisure", leisure_s, cx.theme().red),
                ];
                p.child(
                    v_flex()
                        .pb_2()
                        .border_b_1()
                        .border_color(hairline)
                        .gap_1p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Focus Balance"))
                                .child(meta_chip(
                                    &format!("Pulse {score}%"),
                                    Some(if score >= 70 { cx.theme().green } else if score >= 45 { cx.theme().chart_2 } else { cx.theme().yellow }),
                                    cx,
                                )),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .overflow_hidden()
                                .bg(cx.theme().muted)
                                .gap(px(1.))
                                .children(tiers.into_iter().filter(|t| t.1 > 0).map(|(_, secs, col)| {
                                    let share = (secs as f32 / scored_total as f32).clamp(0.02, 1.0);
                                    div().w(gpui_kit::relative(share)).h_full().bg(col.opacity(0.88))
                                })),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .children(tiers.into_iter().filter(|t| t.1 > 0).map(|(lbl, secs, col)| {
                                    let pct = ((secs as f64 / scored_total as f64) * 100.0).round() as u32;
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
                                        .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child(format!("{lbl} {pct}%")))
                                })),
                        ),
                )
            })
            .when(cats.is_empty(), |p| {
                p.child(
                    div()
                        .flex_1()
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
                        .flex_1()
                        .gap_2()
                        .children(cats.iter().enumerate().map(|(ci, &(cat, secs, cnt))| {
                            let pct = (secs as f32 / cats_total as f32 * 100.0).clamp(0.0, 100.0);
                            let col = category_color(cat, is_dark);
                            let selected = self.st_category_filter == Some(cat);
                            let hover_bg = cx.theme().secondary_hover;
                            let cat_budget = if self.st_scale == HistScale::Day && includes_today {
                                self.cfg.wellbeing.category_limit_for(cat).map(|r| u64::from(r.daily_mins) * 60)
                            } else {
                                None
                            };
                            let budget_badge = cat_budget.map(|cap| {
                                let b_pct = secs as f64 / cap as f64;
                                let b_col = if b_pct >= 1.0 {
                                    Some(cx.theme().red)
                                } else if b_pct >= 0.8 {
                                    Some(cx.theme().yellow)
                                } else {
                                    None
                                };
                                (format!("/ {}", format::duration_compact(cap)), b_col)
                            });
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
                                                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(cat.label()))
                                                .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child(format!("({cnt})"))),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .flex_shrink_0()
                                                .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format::duration_secs(secs)))
                                                .when_some(budget_badge, |row, (txt, b_col)| {
                                                    row.child(meta_chip(&txt, b_col, cx))
                                                })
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
            })
            .when(rhythm_total > 0, |p| {
                let slots = [
                    ("Morning", format::clock_window(6, 12, use_24h), day_rhythm[0], cx.theme().chart_2),
                    ("Afternoon", format::clock_window(12, 18, use_24h), day_rhythm[1], cx.theme().primary),
                    ("Evening", format::clock_window(18, 24, use_24h), day_rhythm[2], cx.theme().yellow),
                    ("Night", format::clock_window(0, 6, use_24h), day_rhythm[3], cx.theme().chart_1),
                ];
                p.child(
                    v_flex()
                        .pt_2()
                        .mt_auto()
                        .border_t_1()
                        .border_color(hairline)
                        .gap_2()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Day Rhythm"))
                                        .child(info_popover(
                                            "st-daypart-info",
                                            "Ranges",
                                            "Explain daypart time windows",
                                            format!(
                                                "Morning {} · Afternoon {} · Evening {} · Night {}",
                                                format::clock_window(6, 12, use_24h),
                                                format::clock_window(12, 18, use_24h),
                                                format::clock_window(18, 24, use_24h),
                                                format::clock_window(0, 6, use_24h),
                                            ),
                                            cx,
                                        )),
                                )
                                .child(div().text_size(px(10.5)).font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format::duration_compact(rhythm_total))),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .overflow_hidden()
                                .bg(cx.theme().muted)
                                .gap(px(1.))
                                .children(slots.iter().filter(|s| s.2 > 0).map(|(_, _, secs, col)| {
                                    let share = (*secs as f32 / rhythm_total as f32).clamp(0.02, 1.0);
                                    div().w(gpui_kit::relative(share)).h_full().bg(col.opacity(0.88))
                                })),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .children(slots.into_iter().filter(|s| s.2 > 0).map(|(lbl, range_lbl, secs, col)| {
                                    let pct = ((secs as f64 / rhythm_total as f64) * 100.0).round() as u32;
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!("{lbl} ({range_lbl}) {pct}%")),
                                        )
                                })),
                        ),
                )
            });

        // Apps & Websites Tabbed Card
        let max_state_metric: u64 = if self.st_state_filter == 0 {
            state_apps
                .iter()
                .map(|(a, _)| {
                    let engaged = a
                        .active_secs
                        .saturating_add(a.visible_secs)
                        .saturating_add(a.bg_work_secs);
                    if engaged > 0 { engaged } else { a.minimized_secs }
                })
                .max()
                .unwrap_or(1)
                .max(1)
        } else {
            state_apps.iter().map(|(_, m)| *m).max().unwrap_or(1).max(1)
        };
        let period_state_secs: u64 = state_apps.iter().map(|(_, m)| *m).sum::<u64>().max(1);
        let state_duration_label = match self.st_state_filter {
            1 => "focused",
            2 => "background",
            3 => "minimized",
            4 => "visible split",
            _ => "",
        };
        let apps_panel = hairline_panel(cx)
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
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .child(segmented_tabs(
                                "st-apps-mode",
                                self.st_apps_tab,
                                SegSize::XSmall,
                                ["Top Apps", "Sites & Workspaces"],
                                cx.listener(|this, ix: &usize, _, cx| {
                                    this.st_apps_tab = (*ix).min(1);
                                    this.st_apps_scroll.reset();
                                    cx.notify();
                                }),
                                cx,
                            ))
                            .when_some(self.st_category_filter, |row, cat| {
                                row.child(meta_chip(cat.label(), Some(category_color(cat, is_dark)), cx))
                            })
                            .when_some(self.st_ctx_app_filter.as_ref(), |row, (_, app_lbl)| {
                                row.when(self.st_apps_tab == 1, |r| {
                                    r.child(meta_chip(app_lbl, Some(cx.theme().primary), cx))
                                })
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(meta_chip(
                                &if self.st_apps_tab == 0 {
                                    format!("{} apps", state_apps.len())
                                } else if self.st_ctx_group_mode == 1 {
                                    format!("{} categories · {} contexts", ctx_cat_groups.len(), filtered_contexts.len())
                                } else if self.st_ctx_group_mode == 2 {
                                    format!("{} apps · {} contexts", ctx_app_groups.len(), filtered_contexts.len())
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
                    .when(self.cfg.wellbeing.track_background_states, |p| {
                        p.child(
                            h_flex()
                                .w_full()
                                .px_4()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(segmented_tabs(
                                    "st-app-state-filter",
                                    self.st_state_filter.min(4),
                                    SegSize::XSmall,
                                    ["All apps", "Focused", "Background", "Minimized", "Visible split"],
                                    cx.listener(|this, ix: &usize, _, cx| {
                                        this.st_state_filter = (*ix).min(4);
                                        this.st_apps_scroll.reset();
                                        cx.notify();
                                    }),
                                    cx,
                                ))
                                .when(self.st_state_filter == 0, |row| {
                                    row.child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .text_size(px(10.5))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(h_flex().gap_1().items_center().child(div().w(px(6.)).h(px(6.)).rounded_full().bg(cx.theme().primary)).child("Focused"))
                                            .child(h_flex().gap_1().items_center().child(div().w(px(6.)).h(px(6.)).rounded_full().bg(cx.theme().chart_2)).child("Split"))
                                            .child(h_flex().gap_1().items_center().child(div().w(px(6.)).h(px(6.)).rounded_full().bg(cx.theme().yellow)).child("BG Work")),
                                    )
                                }),
                        )
                    })
                    .when(state_apps.is_empty(), |p| {
                        p.child(
                            v_flex()
                                .flex_1()
                                .justify_center()
                                .px_4()
                                .pt_2()
                                .pb_4()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if showing_hour {
                                    "No matching app activity recorded during this hour."
                                } else {
                                    "No application activity matches this filter yet."
                                }),
                        )
                    })
                    .when(!state_apps.is_empty(), |p| {
                        let count = state_apps.len();
                        let list_col = v_flex()
                            .w_full()
                            .children(state_apps.iter().enumerate().map(|(i, &(a, metric_secs))| {
                                let share_pct = (metric_secs as f32 / period_state_secs as f32 * 100.0).clamp(0.0, 100.0);
                                let row_engaged = a
                                    .active_secs
                                    .saturating_add(a.visible_secs)
                                    .saturating_add(a.bg_work_secs);
                                let bar_num = if self.st_state_filter == 0 {
                                    if row_engaged > 0 { row_engaged } else { a.minimized_secs }
                                } else {
                                    metric_secs
                                };
                                let bar_scale = (bar_num as f32 / max_state_metric as f32).clamp(0.0, 1.0);
                                let row_total = row_engaged.max(1);
                                let cat = self.cfg.wellbeing.category_for(&a.key, &a.name);
                                let cat_col = category_color(cat, is_dark);
                                let limit_rule = self.cfg.wellbeing.app_limit_for(&a.key).cloned();
                                let net_tot = a.net_rx.saturating_add(a.net_tx);
                                let app_icon = {
                                    let mut cache = self.icon_cache.borrow_mut();
                                    studio_app_icon(&mut cache, &a.key, &a.file, 22.0, cx)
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
                                let app_key_lower = a.key.to_ascii_lowercase();
                                let host_ctx_count = contexts_by_app_counts
                                    .get(&app_key_lower)
                                    .map(|(cnt, _)| *cnt)
                                    .unwrap_or(0);
                                let is_browser_host = AppCategory::classify(&a.key, &a.name) == AppCategory::Browsers;
                                let is_selected = self
                                    .st_selected_app
                                    .as_ref()
                                    .is_some_and(|(k, _)| k.eq_ignore_ascii_case(&a.key));
                                let hover_bg = cx.theme().secondary_hover;
                                let mut sub_bits = Vec::new();
                                if a.visible_secs > 0 && self.st_state_filter != 4 {
                                    sub_bits.push(format!("{} split", format::duration_compact(a.visible_secs)));
                                }
                                if a.bg_work_secs > 0 && self.st_state_filter != 2 {
                                    sub_bits.push(format!("{} bg", format::duration_compact(a.bg_work_secs)));
                                }
                                if a.minimized_secs > 0 && self.st_state_filter != 3 {
                                    sub_bits.push(format!("{} min", format::duration_compact(a.minimized_secs)));
                                }
                                if net_tot > 0 && eff_viewport_w(vw, cx) >= 620.0 {
                                    sub_bits.push(format!("Net {}", format::bytes_with_unit(net_tot, dec)));
                                }
                                let sub_str = sub_bits.join(" · ");
                                let bar_el = if self.st_state_filter == 0 && (a.visible_secs > 0 || a.bg_work_secs > 0) {
                                    let f_w = bar_scale * (a.active_secs as f32 / row_total as f32);
                                    let v_w = bar_scale * (a.visible_secs as f32 / row_total as f32);
                                    let b_w = bar_scale * (a.bg_work_secs as f32 / row_total as f32);
                                    h_flex()
                                        .w_full()
                                        .h(px(3.5))
                                        .rounded_full()
                                        .overflow_hidden()
                                        .bg(cx.theme().muted)
                                        .when(f_w > 0.0, |b| b.child(div().w(gpui_kit::relative(f_w)).h_full().bg(cx.theme().primary.opacity(0.9))))
                                        .when(v_w > 0.0, |b| b.child(div().w(gpui_kit::relative(v_w)).h_full().bg(cx.theme().chart_2.opacity(0.9))))
                                        .when(b_w > 0.0, |b| b.child(div().w(gpui_kit::relative(b_w)).h_full().bg(cx.theme().yellow.opacity(0.9))))
                                        .into_any_element()
                                } else {
                                    let fill_col = match self.st_state_filter {
                                        2 => cx.theme().yellow,
                                        3 => cx.theme().muted_foreground,
                                        _ => cat_col,
                                    };
                                    div()
                                        .w_full()
                                        .h(px(3.5))
                                        .rounded_full()
                                        .bg(cx.theme().muted)
                                        .child(div().w(gpui_kit::relative(bar_scale)).h_full().rounded_full().bg(fill_col.opacity(0.86)))
                                        .into_any_element()
                                };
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
                                                    .child(div().min_w_0().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(display_name.clone()))
                                                    .when_some(limit_rule, |row, rule| {
                                                        let cap_secs = u64::from(rule.daily_mins) * 60;
                                                        let over = self.st_scale == HistScale::Day && a.active_secs >= cap_secs;
                                                        let col = if over { Some(cx.theme().red) } else { Some(cx.theme().yellow) };
                                                        row.child(div().flex_shrink_0().child(meta_chip(&format!("Cap {}", format::duration_compact(cap_secs)), col, cx)))
                                                    }),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_shrink_0()
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format!("{} {}", format::duration_secs(metric_secs), if self.st_state_filter != 0 { state_duration_label } else if a.active_secs > 0 { "focused" } else if row_engaged > 0 { "split / bg" } else { "minimized" })))
                                                    .child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx))
                                                    .when(host_ctx_count > 0, |row| {
                                                        let jump_key = app_key_lower.clone();
                                                        let jump_lbl = display_name.clone();
                                                        let lbl = if is_browser_host {
                                                            format!("{host_ctx_count} sites")
                                                        } else {
                                                            format!("{host_ctx_count} ctx")
                                                        };
                                                        row.child(
                                                            Button::new(("st-app-ctxs", i))
                                                                .xsmall()
                                                                .ghost()
                                                                .label(lbl)
                                                                .tooltip(format!("Open sites & workspaces inside {jump_lbl}"))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.st_apps_tab = 1;
                                                                    this.st_ctx_group_mode = 0;
                                                                    this.st_ctx_app_filter = Some((jump_key.clone(), jump_lbl.clone()));
                                                                    this.st_apps_scroll.reset();
                                                                    cx.notify();
                                                                })),
                                                        )
                                                    })
                                                    .child({
                                                        let b = Button::new(("st-app-trend", i)).xsmall();
                                                        let b = if is_selected { b.primary() } else { b.outline() };
                                                        b.label(if is_selected { "Close trend" } else { "View trend" })
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                if this.st_selected_app.as_ref().is_some_and(|(k, _)| k.eq_ignore_ascii_case(&app_key_drill)) {
                                                                    this.st_selected_app = None;
                                                                    this.st_app_series.clear();
                                                                    this.screen_trend_loading = false;
                                                                    cx.notify();
                                                                } else {
                                                                    this.load_st_app_series_async(app_key_drill.clone(), app_name_drill.clone(), cx);
                                                                    let anchor = this.screen_trend_anchor.clone();
                                                                    window.on_next_frame(move |window, cx| anchor.scroll_to(window, cx));
                                                                }
                                                            }))
                                                    })
                                                    .child(
                                                        Button::new(("st-app-act", i))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::ArrowUpRight)
                                                            .accessibility_label(format!("Inspect {} in Apps & Processes", display_name))
                                                            .tooltip(format!("Inspect {} in Apps & Processes", display_name))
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
                                    .child(bar_el);
                                super::ranked_entry_shell(
                                    ("st-app-row", i),
                                    Some(i),
                                    Some(app_icon.into_any_element()),
                                    is_selected,
                                    i + 1 < count,
                                    hover_bg,
                                    hairline,
                                    row_body,
                                    cx,
                                )
                            }));

                        p.child(
                            self.archive_list("screen-app-list", list_col, true, count > 6, cx),
                        )
                    })
            })
            .when(self.st_apps_tab == 1, |panel| {
                self.render_st_contexts_tab(
                    panel,
                    showing_hour,
                    hairline,
                    is_dark,
                    &active_contexts,
                    &filtered_contexts,
                    ctx_cat_groups,
                    ctx_app_groups,
                    cx,
                )
            });

        let app_inspector_panel = self.render_st_app_inspector_panel(hairline, is_dark, dec, cx);
        let mut root = v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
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
                div().into_any_element(),
                cx,
            ))
            .when(showing_hour, |page| {
                page.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("The selected hour filters the breakdowns below. Summary cards and exports cover the full day."),
                )
            })
            // Capture and export controls
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex().items_center().flex_wrap().gap_2()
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
                    .child({
                        let view = cx.entity().downgrade();
                        let anchor_day = self.st_anchor;
                        let scale_scope = match self.st_scale {
                            HistScale::Day => "Day",
                            HistScale::Month => "Month",
                            HistScale::Year => "Year",
                            HistScale::All => "All Time",
                        };
                        Button::new("st-export-menu")
                            .outline()
                            .small()
                            .icon(IconName::Download)
                            .label("Export ▾")
                            .tooltip("Export Screen Time interval summary, apps, sites, or JSON snapshot")
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                                let v0 = view.clone();
                                let v1 = view.clone();
                                let v2 = view.clone();
                                let v3 = view.clone();
                                menu.label(format!("Screen Time · {scale_scope}"))
                                    .item(
                                        PopupMenuItem::new(format!("Interval Summary CSV ({scale_scope})"))
                                            .icon(IconName::Download)
                                            .on_click(move |_, _, cx| {
                                                let def = format!("omnimeter-screentime-{}.csv", anchor_day.format("%Y-%m-%d"));
                                                if let Some(out) = pick_save_csv_path(&def) {
                                                    let _ = v0.update(cx, |this, cx| {
                                                        this.export_screentime_async(out, 0, cx);
                                                    });
                                                }
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new(format!("Per-App Screen Time CSV ({scale_scope})"))
                                            .icon(IconName::Layers)
                                            .on_click(move |_, _, cx| {
                                                let def = format!("omnimeter-screentime-apps-{}.csv", anchor_day.format("%Y-%m-%d"));
                                                if let Some(out) = pick_save_csv_path(&def) {
                                                    let _ = v1.update(cx, |this, cx| {
                                                        this.export_screentime_async(out, 1, cx);
                                                    });
                                                }
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new(format!("Sites & Workspaces CSV ({scale_scope})"))
                                            .icon(IconName::AppWindow)
                                            .on_click(move |_, _, cx| {
                                                let def = format!("omnimeter-screentime-sites-{}.csv", anchor_day.format("%Y-%m-%d"));
                                                if let Some(out) = pick_save_csv_path(&def) {
                                                    let _ = v2.update(cx, |this, cx| {
                                                        this.export_screentime_async(out, 2, cx);
                                                    });
                                                }
                                            }),
                                    )
                                    .separator()
                                    .item(
                                        PopupMenuItem::new(format!("Period Snapshot JSON ({scale_scope})…"))
                                            .icon(IconName::FileText)
                                            .on_click(move |_, _, cx| {
                                                let def = format!("omnimeter-screentime-{}.json", anchor_day.format("%Y-%m-%d"));
                                                if let Some(out) = pick_save_json_path(&def) {
                                                    let _ = v3.update(cx, |this, cx| {
                                                        this.export_screentime_async(out, 3, cx);
                                                    });
                                                }
                                            }),
                                    )
                            })
                    }),
            )
            // 4-Card KPI Strip
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child({
                        let kpi_vw = eff_viewport_w(vw, cx);
                        if kpi_vw >= 880.0 {
                            h_flex()
                                .w_full()
                                .items_stretch()
                                .child(stat_active.border_r_1().border_color(hairline))
                                .child(stat_fg.border_r_1().border_color(hairline))
                                .child(stat_focus.border_r_1().border_color(hairline))
                                .child(stat_wellness)
                                .into_any_element()
                        } else if kpi_vw >= 540.0 {
                            v_flex()
                                .w_full()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_stretch()
                                        .border_b_1()
                                        .border_color(hairline)
                                        .child(stat_active.border_r_1().border_color(hairline))
                                        .child(stat_fg),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_stretch()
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
                        }
                    }),
            )
            .when(is_today || focus_active, |page| page.child(focus_card))
            .when(self.st_show_rules, |page| {
                page.child(self.render_st_rules_panel(
                    vw.min(STUDIO_CONTENT_MAX),
                    is_dark,
                    &cats,
                    cx,
                ))
            })
            // Right Now on Your PC: Live Multitasking Radar
            .when(
                is_today && self.cfg.wellbeing.enabled && !self.cfg.wellbeing.paused && fresh && !self.snap.screen.live_windows.is_empty(),
                |root_el| {
                    let focused_n = self.snap.screen.live_windows.iter().filter(|w| w.state == AppActivityState::Foreground).count();
                    let split_n = self.snap.screen.live_windows.iter().filter(|w| w.state == AppActivityState::VisibleSplit).count();
                    let bg_n = self.snap.screen.live_windows.iter().filter(|w| w.state.is_bg_work()).count();
                    let min_n = self.snap.screen.live_windows.iter().filter(|w| w.state == AppActivityState::Minimized).count();
                    root_el.child(
                        hairline_panel(cx)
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
                                            .items_center()
                                            .gap_2()
                                            .child(Icon::new(IconName::Activity).size(px(15.)).text_color(cx.theme().chart_2))
                                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Right Now on Your PC")),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .when(focused_n > 0, |r| r.child(meta_chip(&format!("{focused_n} Focused"), Some(cx.theme().primary), cx)))
                                            .when(split_n > 0, |r| r.child(meta_chip(&format!("{split_n} Visible Split"), Some(cx.theme().chart_2), cx)))
                                            .when(bg_n > 0, |r| r.child(meta_chip(&format!("{bg_n} BG Work / Audio"), Some(cx.theme().green), cx)))
                                            .when(min_n > 0, |r| r.child(meta_chip(&format!("{min_n} Minimized"), None, cx))),
                                    ),
                            )
                            .child({
                                let cols: usize = if eff_viewport_w(vw, cx) >= 980.0 {
                                    3
                                } else if eff_viewport_w(vw, cx) >= 580.0 {
                                    2
                                } else {
                                    1
                                };
                                let total_live = self.snap.screen.live_windows.len();
                                v_flex().w_full().gap_2().children((0..total_live).step_by(cols).map(|start| {
                                    let end = (start + cols).min(total_live);
                                    let missing = cols - (end - start);
                                    h_flex()
                                        .w_full()
                                        .items_stretch()
                                        .gap_2()
                                        .children((start..end).map(|wi| {
                                            let win = &self.snap.screen.live_windows[wi];
                                            let badge_col = state_badge_color(win.state, cx);
                                            let app_icon = {
                                                let mut cache = self.icon_cache.borrow_mut();
                                                studio_app_icon(&mut cache, &win.app_key, &win.app_key, 18.0, cx)
                                            };
                                            let mut detail_parts = Vec::new();
                                            if !win.context.is_empty() {
                                                detail_parts.push(win.context.clone());
                                            }
                                            if win.audio_active {
                                                detail_parts.push("Audio".to_string());
                                            }
                                            if win.cpu_pct >= 2.0 {
                                                detail_parts.push(format!("CPU {:.0}%", win.cpu_pct));
                                            }
                                            if win.net_bps >= 1024.0 {
                                                detail_parts.push(format!("Net {}", format::speed_short_with_base(f64::from(win.net_bps), self.cfg.unit, dec)));
                                            }
                                            if win.session_secs > 0 {
                                                detail_parts.push(format!(
                                                    "In state {}",
                                                    format::duration_compact(u64::from(win.session_secs)),
                                                ));
                                            }
                                            let sub_line = if detail_parts.is_empty() {
                                                "Active now".to_string()
                                            } else {
                                                detail_parts.join(" · ")
                                            };
                                            let card_tip = if win.context.is_empty() {
                                                format!("{} · {} ({})", win.app_name, win.state.label(), sub_line)
                                            } else {
                                                format!("{} — {} · {}", win.app_name, win.context, win.state.label())
                                            };
                                            v_flex()
                                                .id(("st-live-win", wi))
                                                .flex_1()
                                                .min_w_0()
                                                .px_3()
                                                .py_2p5()
                                                .gap_1p5()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(if win.state == AppActivityState::Foreground {
                                                    badge_col.opacity(0.65)
                                                } else {
                                                    hairline
                                                })
                                                .bg(if win.state == AppActivityState::Foreground {
                                                    badge_col.opacity(0.08)
                                                } else {
                                                    cx.theme().secondary.opacity(0.45)
                                                })
                                                .tooltip(move |w, cx| Tooltip::new(card_tip.clone()).build(w, cx))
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
                                                                .flex_1()
                                                                .min_w_0()
                                                                .child(div().flex_shrink_0().child(app_icon))
                                                                .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(win.app_name.clone())),
                                                        )
                                                        .child(div().flex_shrink_0().child(meta_chip(win.state.label(), Some(badge_col), cx))),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .text_size(px(11.))
                                                        .font_features(tabular_nums())
                                                        .text_color(cx.theme().muted_foreground)
                                                        .truncate()
                                                        .child(sub_line),
                                                )
                                        }))
                                        .children((0..missing).map(|_| div().flex_1().min_w_0()))
                                }))
                            }),
                    )
                },
            )
            // Stacked Screen Time Chart (Focused vs BG/Split | AC vs Battery)
            .child({
                let chart_focus_mode = self.st_chart_mode < 2;
                let chart_show_split = self.st_chart_mode == 1;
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
                                    .child(archive_heading(IconName::Activity, match self.st_scale {
                                        HistScale::Day => "Hourly Screen Time",
                                        HistScale::Month => "Daily Screen Time",
                                        HistScale::Year => "Monthly Screen Time",
                                        HistScale::All => "Annual Screen Time",
                                    }, cx))
                            .when_some(peak_bucket, |r, pk| {
                                r.child(meta_chip(
                                    &format!("Peak {} ({})", pk.label, format::duration_compact(pk.focused_secs)),
                                    None,
                                    cx,
                                ))
                            })
                                    .when(chart_focus_mode, |row| {
                                        row.child(meta_chip("Focused", Some(cx.theme().primary), cx))
                                            .child(meta_chip(if chart_show_split { "Visible split" } else { "Background work" }, Some(cx.theme().chart_2), cx))
                                    })
                                    .when(!chart_focus_mode, |row| {
                                        row.child(meta_chip("AC Power", Some(cx.theme().primary), cx))
                                            .child(meta_chip("On Battery", Some(cx.theme().chart_2), cx))
                                    })
                                    .when_some(self.st_pinned_hour.filter(|_| showing_hour), |row, hr| {
                                        row.child(meta_chip(&format!("Hour {}", format::clock_hour_point(hr, use_24h)), Some(cx.theme().primary), cx))
                                            .child(Button::new("st-clear-pin").xsmall().ghost().label("Clear").on_click(cx.listener(|this, _, _, cx| {
                                                this.st_pinned_hour = None;
                                                this.st_hour_apps.clear();
                                                this.st_hour_contexts.clear();
                                                cx.notify();
                                            })))
                                    }),
                            )
                            .child(segmented_tabs(
                                "st-chart-mode",
                                self.st_chart_mode.min(2),
                                SegSize::XSmall,
                                ["Background Work", "Visible Split", "AC vs Battery"],
                                cx.listener(|this, ix: &usize, _, cx| {
                                    this.st_chart_mode = (*ix).min(2);
                                    cx.notify();
                                }),
                                cx,
                            )),
                    )
                    .when(chart_focus_mode, |panel| {
                        panel.child(
                            h_flex()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Concurrent window states can overlap. Read each bar separately."),
                                )
                                .child(info_popover(
                                    "st-overlap-info",
                                    "How overlap works",
                                    "Explain overlapping window activity states",
                                    "Focused time tracks your active foreground window. Visible Split and Background Work run concurrently when windows are tiled or playing media/compiling in the background, so bars do not sum to clock time.".into(),
                                    cx,
                                )),
                        )
                    })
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
                        let max_bar_sum = bars
                            .iter()
                            .map(|b| {
                                if chart_focus_mode {
                                    b.focused_secs.max(if chart_show_split { b.visible_secs } else { b.bg_work_secs })
                                } else {
                                    b.ac_secs + b.battery_secs
                                }
                            })
                            .max()
                            .unwrap_or(0);
                        let fixed_max = (self.st_scale == HistScale::Day && max_bar_sum <= 3600).then_some(3600.0);
                        let (lbl_a, lbl_b) = if chart_focus_mode {
                            ("Focused", Some(if chart_show_split { "Visible split" } else { "Background work" }))
                        } else {
                            ("AC Power", Some("Battery"))
                        };
                        let bar_count = bars.len();
                        let focused_bar_ix = self.st_focus_bar.filter(|&i| i < bar_count);
                        let inspect_bar_ix = focused_bar_ix.or(pinned_hour_ix);
                        let chart_focus_ring = cx.theme().ring;
                        let readout_text: String = if let Some(b) = inspect_bar_ix.and_then(|i| bars.get(i)) {
                            let summary = if chart_focus_mode {
                                let (sec_lbl, sec_val) = if chart_show_split {
                                    ("Visible split", b.visible_secs)
                                } else {
                                    ("Background work", b.bg_work_secs)
                                };
                                format!(
                                    "Focused {} · {} {}",
                                    format::duration_compact(b.focused_secs),
                                    sec_lbl,
                                    format::duration_compact(sec_val)
                                )
                            } else {
                                format!(
                                    "AC {} · Battery {}",
                                    format::duration_compact(b.ac_secs),
                                    format::duration_compact(b.battery_secs)
                                )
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
                                    .id("st-chart-hit")
                                    .role(Role::Image)
                                    .aria_label("Screen time activity chart. Use Left and Right arrow keys to inspect buckets, Enter to filter.")
                                    .focusable()
                                    .tab_stop(true)
                                    .rounded_md()
                                    .border_1()
                                    .border_color(gpui_kit::transparent_black())
                                    .focus_visible(move |s| s.border_color(chart_focus_ring))
                                    .cursor_pointer()
                                    .w_full()
                                    .h(px(222.))
                                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                                        let key = ev.keystroke.key.as_str();
                                        let cur = this.st_focus_bar.filter(|&i| i < bar_count);
                                        if let Some(next) = step_chart_focus(cur, key, bar_count) {
                                            match next {
                                                Some(ix) => this.st_focus_bar = Some(ix),
                                                None => {
                                                    if this.st_pinned_hour.take().is_some() {
                                                        this.st_hour_apps.clear();
                                                        this.st_hour_contexts.clear();
                                                    } else {
                                                        this.st_focus_bar = None;
                                                    }
                                                }
                                            }
                                            cx.stop_propagation();
                                            cx.notify();
                                        } else if matches!(key, "enter" | "space") {
                                            if let Some(ix) = cur {
                                                this.on_screentime_bar_click(ix, cx);
                                                cx.stop_propagation();
                                            }
                                        }
                                    }))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                        let hit_ix = this.st_bar_hit.borrow().as_ref().and_then(|h| h.index_at(ev.position));
                                        if let Some(ix) = hit_ix {
                                            this.on_screentime_bar_click(ix, cx);
                                        }
                                    }))
                                    .child(
                                        StackedTrafficChart::new(
                                            format!("st-bar-{}-{}-{}", scale_ix, self.st_anchor, self.st_chart_mode),
                                            bars,
                                            |b| b.label.clone().into(),
                                            move |b| {
                                                if chart_focus_mode {
                                                    b.focused_secs as f64
                                                } else {
                                                    b.ac_secs as f64
                                                }
                                            },
                                            move |b| {
                                                if chart_focus_mode {
                                                    (if chart_show_split { b.visible_secs } else { b.bg_work_secs }) as f64
                                                } else {
                                                    b.battery_secs as f64
                                                }
                                            },
                                            |v| format::duration_compact(v.max(0.0).round() as u64).into(),
                                        )
                                        .series(lbl_a, lbl_b, fixed_max, !chart_focus_mode)
                                        .interactive(!self.palette_open && self.palette_t <= 0.01)
                                        .pinned_index(pinned_hour_ix)
                                        .focused_index(focused_bar_ix)
                                        .band_hit_test(self.st_bar_hit.clone())
                                        .tooltip_title(|b| {
                                            if b.extra.is_empty() {
                                                b.full_period.clone().into()
                                            } else {
                                                format!("{} · {}", b.full_period, b.extra).into()
                                            }
                                        }),
                                    ),
                            )
                            .child(chart_readout_slot(readout_text, inspect_bar_ix.is_some(), cx))
                            .into_any_element()
                    })
            });

        // Lower Stage: Categories (left) & Top Apps / Sites (right), plus full-width Calendar below in Month view
        let eff_vw = eff_viewport_w(vw, cx);
        let cal_card = if self.st_scale == HistScale::Month {
            let compact_cal = eff_vw < 720.0;
            let dense_cal = eff_vw < 480.0;
            Some(
                hairline_panel(cx)
                    .w_full()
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
                                format!("{} Calendar", self.st_anchor.format("%B %Y")),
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
                            .gap(if dense_cal { px(2.) } else if compact_cal { px(3.) } else { px(5.) })
                            .children(["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"].into_iter().map(|d| {
                                div().flex_1().min_w_0().text_center().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(if compact_cal { &d[..1] } else { d })
                            })),
                    )
                    .children(weeks.into_iter().map(|wk| {
                        let tile_h = if dense_cal { px(42.) } else { px(50.) };
                        h_flex().gap(if dense_cal { px(2.) } else if compact_cal { px(3.) } else { px(5.) }).children(wk.into_iter().map(|cell| {
                            if let Some((day, secs)) = cell {
                                let key = format!("{y:04}-{m:02}-{day:02}");
                                let is_future = key > tsdb::day_key(today);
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
                                        if is_future {
                                            "Future date".into()
                                        } else if secs > 0 {
                                            format::duration_secs(secs)
                                        } else {
                                            "No screen time".into()
                                        }
                                    )
                                } else {
                                    String::new()
                                };
                                let ring = cx.theme().ring;
                                div()
                                    .id(("st-cal-day", day as usize))
                                    .when(is_future, |d| d.opacity(0.4))
                                    .when(!is_future, |d| {
                                        let tip_aria = tip_lbl.clone();
                                        d.role(Role::Button)
                                            .when(!tip_aria.is_empty(), |el| el.aria_label(tip_aria))
                                            .cursor_pointer()
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible(move |s| s.border_color(ring))
                                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                                    if let Some(d) = NaiveDate::from_ymd_opt(y, m, day) {
                                                        this.st_anchor = d;
                                                        this.st_scale = HistScale::Day;
                                                        this.st_pinned_hour = None;
                                                        this.st_hour_apps.clear();
                                                        this.st_hour_contexts.clear();
                                                        this.st_apps_scroll.reset();
                                                        this.reload_screentime_async(cx);
                                                        cx.stop_propagation();
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .hover(|s| s.border_color(cx.theme().foreground.opacity(0.35)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(d) = NaiveDate::from_ymd_opt(y, m, day) {
                                                    this.st_anchor = d;
                                                    this.st_scale = HistScale::Day;
                                                    this.st_pinned_hour = None;
                                                    this.st_hour_apps.clear();
                                                    this.st_hour_contexts.clear();
                                                    this.st_apps_scroll.reset();
                                                    this.reload_screentime_async(cx);
                                                    cx.notify();
                                                }
                                            }))
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .h(tile_h)
                                    .p(if dense_cal { px(3.) } else { px(5.) })
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if is_today { cx.theme().primary } else { cx.theme().border.opacity(0.65) })
                                    .bg(tile_bg)
                                    .tooltip(move |w, cx| Tooltip::new(tip_lbl.clone()).build(w, cx))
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

        if let Some(inspector) = app_inspector_panel {
            root = root.child(
                div()
                    .id("screen-trend")
                    .anchor_scroll(Some(self.screen_trend_anchor.clone()))
                    .map(|detail| {
                        if self.screen_trend_loading {
                            detail.child(hairline_panel(cx).p_4().child("Loading 30-day activity…"))
                        } else {
                            detail.child(inspector)
                        }
                    }),
            );
        }

        if let Some(hour) = self.st_pinned_hour.filter(|_| showing_hour) {
            root = root.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(meta_chip(
                        &format!("Breakdown · {}", format::clock_hour_range(hour, use_24h)),
                        Some(cx.theme().primary),
                        cx,
                    ))
                    .child(
                        Button::new("clear-breakdown-hour")
                            .xsmall()
                            .outline()
                            .label("Clear selection")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.st_pinned_hour = None;
                                this.st_hour_apps.clear();
                                this.st_hour_contexts.clear();
                                this.st_apps_scroll.reset();
                                cx.notify();
                            })),
                    ),
            );
        }

        if eff_vw >= super::ARCHIVE_SPLIT_MIN_WIDTH {
            root = root.child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(gap)
                    .child(cat_panel.w(px((vw * 0.34).clamp(270., 380.))).flex_shrink_0())
                    .child(apps_panel.flex_1().min_w_0()),
            );
        } else {
            root = root.child(cat_panel).child(apps_panel);
        }

        if let Some(cal) = cal_card {
            root = root.child(cal);
        }

        root.into_any_element()
    }
}

