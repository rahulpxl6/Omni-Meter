use crate::brand::studio_app_icon;
use crate::pages::{category_color, custom_category_color};
use crate::{hairline_panel, meta_chip, OmniStudio};
use chrono::{Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Hsla, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{self, AppCategory, AppLimitRule, LimitAction};
use omnimeter_core::format;
use omnimeter_ipc::shm::StudioPage;
use omnimeter_storage as tsdb;

impl OmniStudio {
    pub(crate) fn render_st_app_inspector_panel(
        &self,
        hairline: Hsla,
        is_dark: bool,
        dec: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        self.st_selected_app.clone().map(|(sel_key, sel_name)| {
            let series = self.st_app_series.clone();
            let end_day = Local::now().date_naive();
            let start_day = end_day - chrono::Duration::days(29);
            let total_30d_split = series.iter().map(|r| r.visible_secs).sum::<u64>();
            let total_30d_bg = series.iter().map(|r| r.bg_work_secs).sum::<u64>();
            let total_30d_minimized = series.iter().map(|r| r.minimized_secs).sum::<u64>();
            let by_day: std::collections::HashMap<&str, (u64, u64, u64)> = series
                .iter()
                .map(|r| (r.day.as_str(), (r.active_secs, r.net_rx, r.net_tx)))
                .collect();
            let mut days_30: Vec<(NaiveDate, u64, u64, u64)> = Vec::with_capacity(30);
            for offset in 0..30 {
                let d = start_day + chrono::Duration::days(offset);
                let k = tsdb::day_key(d);
                let (active, rx, tx) = by_day.get(k.as_str()).copied().unwrap_or_default();
                days_30.push((d, active, rx, tx));
            }
            let max_day = days_30
                .iter()
                .map(|(_, s, _, _)| *s)
                .max()
                .unwrap_or(1)
                .max(1);
            let total_30d_secs: u64 = days_30.iter().map(|(_, s, _, _)| *s).sum();
            let total_30d_net: u64 = days_30.iter().map(|(_, _, rx, tx)| *rx + *tx).sum();
            let active_days = days_30.iter().filter(|(_, s, _, _)| *s > 0).count();
            let peak_day = days_30
                .iter()
                .filter(|(_, s, _, _)| *s > 0)
                .max_by_key(|(_, s, _, _)| *s)
                .map(|(d, s, _, _)| (*d, *s));
            let sel_display = config::friendly_app_name(&sel_key, &sel_name);
            let auto_cat = AppCategory::classify(&sel_key, &sel_display);
            let current_cat = self.cfg.wellbeing.category_for(&sel_key, &sel_display);
            let custom_label = self
                .cfg
                .wellbeing
                .custom_category_for_app(&sel_key)
                .map(str::to_string);
            let override_key = sel_key.to_ascii_lowercase();
            let exe_key = override_key
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&override_key)
                .to_string();
            let is_overridden =
                custom_label.is_some() || self.cfg.wellbeing.has_category_override(&sel_key);
            let cur_rule = self.cfg.wellbeing.app_limit_for(&sel_key).cloned();
            let cur_limit_mins = cur_rule.as_ref().map(|r| r.daily_mins).unwrap_or(0);
            let cur_action = cur_rule
                .as_ref()
                .map(|r| r.action)
                .unwrap_or(LimitAction::Notify);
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
            let sel_icon = {
                let mut cache = self.icon_cache.borrow_mut();
                studio_app_icon(&mut cache, &sel_key, &sel_key, 20.0, cx)
            };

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
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(cx.theme().foreground)
                                        .child(format!("30-Day Trend · {sel_display}")),
                                )
                                .child(meta_chip(
                                    &format!(
                                        "{} – {}",
                                        start_day.format("%b %d, %Y"),
                                        end_day.format("%b %d, %Y")
                                    ),
                                    None,
                                    cx,
                                ))
                                .child(meta_chip(
                                    &format!("Screen {}", format::duration_secs(total_30d_secs)),
                                    Some(cx.theme().primary),
                                    cx,
                                ))
                                .when(total_30d_split > 0, |r| {
                                    r.child(meta_chip(
                                        &format!(
                                            "Split {}",
                                            format::duration_compact(total_30d_split)
                                        ),
                                        Some(cx.theme().chart_2),
                                        cx,
                                    ))
                                })
                                .when(total_30d_bg > 0, |r| {
                                    r.child(meta_chip(
                                        &format!(
                                            "BG Work {}",
                                            format::duration_compact(total_30d_bg)
                                        ),
                                        Some(cx.theme().yellow),
                                        cx,
                                    ))
                                })
                                .when(total_30d_minimized > 0, |r| {
                                    r.child(meta_chip(
                                        &format!(
                                            "Minimized {}",
                                            format::duration_compact(total_30d_minimized)
                                        ),
                                        None,
                                        cx,
                                    ))
                                })
                                .when(total_30d_net > 0, |r| {
                                    r.child(meta_chip(
                                        &format!(
                                            "Net {}",
                                            format::bytes_with_unit(total_30d_net, dec)
                                        ),
                                        Some(cx.theme().chart_2),
                                        cx,
                                    ))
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
                                            this.push_nav_return("Screen Time", cx);
                                            this.navigate_to_page(StudioPage::History, cx);
                                            this.load_app_history_async(
                                                key_hist.clone(),
                                                name_hist.clone(),
                                                cx,
                                            );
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
                                        .tooltip("Close screen time trend")
                                        .accessibility_label("Close screen time trend")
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
                // 30-day spark bars (full-width)
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            h_flex()
                                .h(px(64.))
                                .w_full()
                                .items_end()
                                .gap(px(4.))
                                .children(days_30.into_iter().enumerate().map(
                                    |(di, (d, secs, rx, tx))| {
                                        let bar_h = if secs > 0 {
                                            ((secs as f32 / max_day as f32) * 58.0)
                                                .clamp(4.0, 58.0)
                                                .round()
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
                                                format!(
                                                    "{day_lbl} · {}",
                                                    format::duration_secs(secs)
                                                )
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
                                            .tooltip(move |w, cx| {
                                                Tooltip::new(tip.clone()).build(w, cx)
                                            })
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(bar_h))
                                                    .when(secs > 0, |b| {
                                                        b.rounded_t_sm()
                                                            .bg(primary_col.opacity(0.86))
                                                    })
                                                    .when(secs == 0, |b| {
                                                        b.rounded_full().bg(muted_col.opacity(0.65))
                                                    }),
                                            )
                                    },
                                )),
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
                )
                // Category Selector + Auto Reset (P24)
                .child({
                    let view = cx.entity().downgrade();
                    let k_menu = override_key.clone();
                    let k_menu_exe = exe_key.clone();
                    let k_auto = override_key.clone();
                    let k_auto_exe = exe_key.clone();
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(cx.theme().muted_foreground)
                                .child("Category:"),
                        )
                        .child(meta_chip(
                            &if let Some(ref clbl) = custom_label {
                                format!("{clbl} (Custom)")
                            } else if is_overridden {
                                format!("{} (Custom)", current_cat.label())
                            } else {
                                format!("{} (Automatic)", auto_cat.label())
                            },
                            Some(if let Some(ref clbl) = custom_label {
                                custom_category_color(clbl, is_dark)
                            } else {
                                category_color(current_cat, is_dark)
                            }),
                            cx,
                        ))
                        .child({
                            let custom_cats = self.cfg.wellbeing.custom_categories.clone();
                            let active_custom = custom_label.clone();
                            Button::new("st-cat-menu")
                                .xsmall()
                                .outline()
                                .icon(IconName::SlidersHorizontal)
                                .label("Change category ▾")
                                .dropdown_menu(move |menu, _, _| {
                                    let v_auto = view.clone();
                                    let k_a = k_menu.clone();
                                    let k_ae = k_menu_exe.clone();
                                    let mut m = menu
                                        .label("App category override")
                                        .item(
                                            PopupMenuItem::new(format!(
                                                "Use automatic category ({})",
                                                auto_cat.label()
                                            ))
                                            .checked(!is_overridden)
                                            .on_click(move |_, window, cx| {
                                                let k = k_a.clone();
                                                let ke = k_ae.clone();
                                                let _ = v_auto.update(cx, |this, cx| {
                                                    this.cfg
                                                        .wellbeing
                                                        .category_overrides
                                                        .remove(&k);
                                                    this.cfg
                                                        .wellbeing
                                                        .category_overrides
                                                        .remove(&ke);
                                                    this.cfg
                                                        .wellbeing
                                                        .custom_app_categories
                                                        .remove(&k);
                                                    this.cfg
                                                        .wellbeing
                                                        .custom_app_categories
                                                        .remove(&ke);
                                                    this.save_and_apply(window, cx);
                                                });
                                            }),
                                        )
                                        .separator();
                                    for cat in AppCategory::ALL {
                                        let v_cat = view.clone();
                                        let k_c = k_menu.clone();
                                        let ke_c = k_menu_exe.clone();
                                        m = m.item(
                                            PopupMenuItem::new(cat.label())
                                                .checked(
                                                    is_overridden
                                                        && active_custom.is_none()
                                                        && current_cat == cat,
                                                )
                                                .on_click(move |_, window, cx| {
                                                    let k = k_c.clone();
                                                    let ke = ke_c.clone();
                                                    let _ = v_cat.update(cx, |this, cx| {
                                                        this.cfg
                                                            .wellbeing
                                                            .custom_app_categories
                                                            .remove(&k);
                                                        this.cfg
                                                            .wellbeing
                                                            .custom_app_categories
                                                            .remove(&ke);
                                                        this.cfg
                                                            .wellbeing
                                                            .category_overrides
                                                            .insert(k, cat);
                                                        this.save_and_apply(window, cx);
                                                    });
                                                }),
                                        );
                                    }
                                    if !custom_cats.is_empty() {
                                        m = m.separator().label("Custom categories");
                                        for clbl in &custom_cats {
                                            let v_c = view.clone();
                                            let k_c = k_menu.clone();
                                            let ke_c = k_menu_exe.clone();
                                            let lbl = clbl.clone();
                                            let checked = active_custom
                                                .as_deref()
                                                .is_some_and(|a| a.eq_ignore_ascii_case(&lbl));
                                            m = m.item(
                                                PopupMenuItem::new(lbl.clone())
                                                    .checked(checked)
                                                    .on_click(move |_, window, cx| {
                                                        let k = k_c.clone();
                                                        let ke = ke_c.clone();
                                                        let lbl = lbl.clone();
                                                        let _ = v_c.update(cx, |this, cx| {
                                                            this.cfg
                                                                .wellbeing
                                                                .category_overrides
                                                                .remove(&k);
                                                            this.cfg
                                                                .wellbeing
                                                                .category_overrides
                                                                .remove(&ke);
                                                            this.cfg
                                                                .wellbeing
                                                                .custom_app_categories
                                                                .insert(k, lbl);
                                                            this.save_and_apply(window, cx);
                                                        });
                                                    }),
                                            );
                                        }
                                    }
                                    m
                                })
                        })
                        .when(is_overridden, |row| {
                            row.child(
                                Button::new("st-cat-reset-auto")
                                    .xsmall()
                                    .ghost()
                                    .label("Use automatic category")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.wellbeing.category_overrides.remove(&k_auto);
                                        this.cfg.wellbeing.category_overrides.remove(&k_auto_exe);
                                        this.cfg.wellbeing.custom_app_categories.remove(&k_auto);
                                        this.cfg
                                            .wellbeing
                                            .custom_app_categories
                                            .remove(&k_auto_exe);
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                        })
                })
                // Per-App Daily Limit & Enforcement Mode
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(cx.theme().muted_foreground)
                                .mr_1()
                                .child("Daily limit:"),
                        )
                        .children(
                            [
                                (0u32, "Off"),
                                (30, "30m"),
                                (60, "1h"),
                                (120, "2h"),
                                (180, "3h"),
                                (240, "4h"),
                            ]
                            .into_iter()
                            .map(|(mins, lbl)| {
                                let k = override_key.clone();
                                let ke = exe_key.clone();
                                let active = cur_limit_mins == mins;
                                let b = Button::new(("st-lim-set", mins as usize)).xsmall();
                                let b = if active { b.primary() } else { b.outline() };
                                b.label(lbl)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if mins == 0 {
                                            this.cfg.wellbeing.app_limits.remove(&k);
                                            this.cfg.wellbeing.app_limits.remove(&ke);
                                        } else {
                                            let action = this
                                                .cfg
                                                .wellbeing
                                                .app_limit_for(&k)
                                                .map(|r| r.action)
                                                .unwrap_or(LimitAction::Notify);
                                            this.cfg.wellbeing.app_limits.remove(&ke);
                                            this.cfg.wellbeing.app_limits.insert(
                                                k.clone(),
                                                AppLimitRule {
                                                    daily_mins: mins,
                                                    action,
                                                },
                                            );
                                        }
                                        this.save_and_apply(window, cx);
                                    }))
                            }),
                        )
                        .when(cur_limit_mins > 0, |row| {
                            row.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .ml_2()
                                    .child("Action:"),
                            )
                            .children(
                                [
                                    LimitAction::Notify,
                                    LimitAction::Nudge,
                                    LimitAction::Minimize,
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(ai, act)| {
                                    let k = override_key.clone();
                                    let ke = exe_key.clone();
                                    let active = cur_action == act;
                                    let b = Button::new(("st-act-set", ai)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(act.label()).on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            let rule_key =
                                                if this.cfg.wellbeing.app_limits.contains_key(&k) {
                                                    k.clone()
                                                } else {
                                                    ke.clone()
                                                };
                                            if let Some(rule) =
                                                this.cfg.wellbeing.app_limits.get_mut(&rule_key)
                                            {
                                                rule.action = act;
                                                this.save_and_apply(window, cx);
                                            }
                                        },
                                    ))
                                }),
                            )
                        }),
                )
                .into_any_element()
        })
    }
}
