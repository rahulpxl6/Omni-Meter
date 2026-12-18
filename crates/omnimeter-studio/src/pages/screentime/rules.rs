use crate::brand::tabular_nums;
use crate::pages::{category_color, custom_category_color, segmented_tabs, SegSize};
use crate::{hairline_panel, meta_chip, OmniStudio};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{self, AppCategory, AppLimitRule, LimitAction};
use omnimeter_core::format;
use std::collections::HashMap;

enum ActiveRuleRow {
    AppCategory {
        key: String,
        label: String,
        cat: AppCategory,
    },
    SiteCategory {
        pattern: String,
        cat: AppCategory,
    },
    CustomAppCategory {
        key: String,
        label: String,
        cat_label: String,
    },
    CustomSiteCategory {
        pattern: String,
        cat_label: String,
    },
    AppBudget {
        key: String,
        label: String,
        rule: AppLimitRule,
    },
}

impl OmniStudio {
    pub(crate) fn render_st_rules_panel(
        &self,
        content_width: f32,
        is_dark: bool,
        cats: &[(AppCategory, u64, usize)],
        cx: &Context<Self>,
    ) -> AnyElement {
        let hairline = cx.theme().border;
        let today_by_cat: HashMap<AppCategory, u64> =
            cats.iter().map(|&(c, s, _)| (c, s)).collect();
        let rule_count = self.cfg.wellbeing.category_overrides.len()
            + self.cfg.wellbeing.context_overrides.len()
            + self.cfg.wellbeing.custom_app_categories.len()
            + self.cfg.wellbeing.custom_context_categories.len()
            + self.cfg.wellbeing.app_limits.len();
        let budget_count = self
            .cfg
            .wellbeing
            .category_limits
            .values()
            .filter(|r| r.daily_mins > 0)
            .count();
        let two_cols = content_width >= 760.0;

        let cat_items: Vec<AnyElement> = AppCategory::ALL
            .into_iter()
            .enumerate()
            .map(|(ci, cat)| {
                let col = category_color(cat, is_dark);
                let today_secs = today_by_cat.get(&cat).copied().unwrap_or(0);
                let cur_rule = self.cfg.wellbeing.category_limit_for(cat).cloned();
                let cur_mins = cur_rule.as_ref().map(|r| r.daily_mins).unwrap_or(0);
                let cur_action = cur_rule
                    .as_ref()
                    .map(|r| r.action)
                    .unwrap_or(LimitAction::Notify);
                let view_dur = cx.entity().downgrade();
                let view_act = cx.entity().downgrade();
                let budget_text = if cur_mins > 0 {
                    format::duration_compact(u64::from(cur_mins) * 60)
                } else {
                    "Off".into()
                };
                let pct = if cur_mins > 0 {
                    (today_secs as f64 / f64::from(cur_mins * 60)) * 100.0
                } else {
                    0.0
                };
                let status_col = if cur_mins > 0 && pct >= 100.0 {
                    Some(cx.theme().red)
                } else if cur_mins > 0 && pct >= 80.0 {
                    Some(cx.theme().yellow)
                } else {
                    None
                };
                h_flex()
                    .w_full()
                    .px_2p5()
                    .py_2()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if cur_mins > 0 {
                        col.opacity(0.42)
                    } else {
                        hairline.opacity(0.6)
                    })
                    .bg(if cur_mins > 0 {
                        col.opacity(0.06)
                    } else {
                        cx.theme().secondary.opacity(0.28)
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(140.))
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(col)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(cx.theme().foreground)
                                    .truncate()
                                    .child(cat.label()),
                            )
                            .when(today_secs > 0, |r| {
                                r.child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_features(tabular_nums())
                                        .text_color(
                                            status_col.unwrap_or(cx.theme().muted_foreground),
                                        )
                                        .child(format!(
                                            "· {}",
                                            format::duration_compact(today_secs)
                                        )),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child({
                                let btn = Button::new(("st-cat-bud-btn", ci))
                                    .xsmall()
                                    .accessibility_label(format!(
                                        "{} daily budget: {budget_text}",
                                        cat.label()
                                    ));
                                let btn = if cur_mins > 0 {
                                    btn.primary()
                                } else {
                                    btn.outline()
                                };
                                btn.label(format!("{budget_text} ▾")).dropdown_menu(
                                    move |menu, _, _| {
                                        let mut m =
                                            menu.label(format!("{} daily budget", cat.label()));
                                        for (mins, lbl) in [
                                            (0u32, "Off"),
                                            (15, "15 min"),
                                            (30, "30 min"),
                                            (45, "45 min"),
                                            (60, "1 hour"),
                                            (90, "1.5 hours"),
                                            (120, "2 hours"),
                                            (180, "3 hours"),
                                            (240, "4 hours"),
                                            (360, "6 hours"),
                                        ] {
                                            let vw = view_dur.clone();
                                            m = m.item(
                                                PopupMenuItem::new(lbl)
                                                    .checked(cur_mins == mins)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = vw.update(cx, |this, cx| {
                                                            if mins == 0 {
                                                                this.cfg
                                                                    .wellbeing
                                                                    .category_limits
                                                                    .remove(&cat);
                                                            } else {
                                                                let action = this
                                                                    .cfg
                                                                    .wellbeing
                                                                    .category_limits
                                                                    .get(&cat)
                                                                    .map(|r| r.action)
                                                                    .unwrap_or(LimitAction::Notify);
                                                                this.cfg
                                                                    .wellbeing
                                                                    .category_limits
                                                                    .insert(
                                                                        cat,
                                                                        AppLimitRule {
                                                                            daily_mins: mins,
                                                                            action,
                                                                        },
                                                                    );
                                                            }
                                                            this.save_and_apply(window, cx);
                                                        });
                                                    }),
                                            );
                                        }
                                        m
                                    },
                                )
                            })
                            .when(cur_mins > 0, |row| {
                                row.child(
                                    Button::new(("st-cat-act-btn", ci))
                                        .xsmall()
                                        .outline()
                                        .accessibility_label(format!(
                                            "{} budget action: {}",
                                            cat.label(),
                                            cur_action.label()
                                        ))
                                        .label(format!(
                                            "{} ▾",
                                            match cur_action {
                                                LimitAction::Notify => "Notify",
                                                LimitAction::Nudge => "Nudge",
                                                LimitAction::Minimize => "Minimize",
                                            }
                                        ))
                                        .dropdown_menu(move |menu, _, _| {
                                            let mut m = menu.label("When budget reached");
                                            for act in [
                                                LimitAction::Notify,
                                                LimitAction::Nudge,
                                                LimitAction::Minimize,
                                            ] {
                                                let vw = view_act.clone();
                                                m = m.item(
                                                    PopupMenuItem::new(act.label())
                                                        .checked(cur_action == act)
                                                        .on_click(move |_, window, cx| {
                                                            let _ = vw.update(cx, |this, cx| {
                                                                if let Some(rule) = this
                                                                    .cfg
                                                                    .wellbeing
                                                                    .category_limits
                                                                    .get_mut(&cat)
                                                                {
                                                                    rule.action = act;
                                                                    this.save_and_apply(window, cx);
                                                                }
                                                            });
                                                        }),
                                                );
                                            }
                                            m
                                        }),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        let budgets_grid = if two_cols {
            let split = cat_items.len().div_ceil(2);
            let mut left = Vec::with_capacity(split);
            let mut right = Vec::with_capacity(cat_items.len() - split);
            for (i, item) in cat_items.into_iter().enumerate() {
                if i < split {
                    left.push(item);
                } else {
                    right.push(item);
                }
            }
            h_flex()
                .w_full()
                .items_start()
                .gap_2()
                .child(v_flex().flex_1().min_w_0().gap_1p5().children(left))
                .child(v_flex().flex_1().min_w_0().gap_1p5().children(right))
                .into_any_element()
        } else {
            v_flex()
                .w_full()
                .gap_1p5()
                .children(cat_items)
                .into_any_element()
        };

        let mut active_rows: Vec<ActiveRuleRow> = Vec::new();
        for (key, &cat) in &self.cfg.wellbeing.category_overrides {
            active_rows.push(ActiveRuleRow::AppCategory {
                label: config::friendly_app_name_nonblocking(key, key),
                key: key.clone(),
                cat,
            });
        }
        for (pattern, &cat) in &self.cfg.wellbeing.context_overrides {
            active_rows.push(ActiveRuleRow::SiteCategory {
                pattern: pattern.clone(),
                cat,
            });
        }
        for (key, cat_label) in &self.cfg.wellbeing.custom_app_categories {
            active_rows.push(ActiveRuleRow::CustomAppCategory {
                label: config::friendly_app_name_nonblocking(key, key),
                key: key.clone(),
                cat_label: cat_label.clone(),
            });
        }
        for (pattern, cat_label) in &self.cfg.wellbeing.custom_context_categories {
            active_rows.push(ActiveRuleRow::CustomSiteCategory {
                pattern: pattern.clone(),
                cat_label: cat_label.clone(),
            });
        }
        for (key, rule) in &self.cfg.wellbeing.app_limits {
            if rule.daily_mins > 0 {
                active_rows.push(ActiveRuleRow::AppBudget {
                    label: config::friendly_app_name_nonblocking(key, key),
                    key: key.clone(),
                    rule: rule.clone(),
                });
            }
        }

        let rule_cat_view = cx.entity().downgrade();
        let selected_rule_cat = self.st_rule_cat;
        let selected_custom_cat = self.st_rule_custom_cat.clone();
        let selected_cat_label = selected_custom_cat
            .clone()
            .unwrap_or_else(|| selected_rule_cat.label().to_string());
        let selected_cat_col = selected_custom_cat
            .as_deref()
            .map(|lbl| custom_category_color(lbl, is_dark))
            .unwrap_or_else(|| category_color(selected_rule_cat, is_dark));
        let custom_labels = self.cfg.wellbeing.custom_categories.clone();

        hairline_panel(cx)
            .w_full()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Category Budgets & Custom Rules"))
                            .child(meta_chip(&format!("{budget_count} budgets"), Some(cx.theme().primary), cx))
                            .child(meta_chip(&format!("{rule_count} app/site rules"), None, cx)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("st-rules-prefs")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Settings)
                                    .label("Wellbeing Settings")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.push_nav_return("Screen Time", cx);
                                        this.settings_section = crate::pages::SettingsSection::Wellbeing;
                                        this.navigate_to_page(omnimeter_ipc::shm::StudioPage::Settings, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("st-rules-close")
                                    .xsmall()
                                    .primary()
                                    .label("Done")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.st_show_rules = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Category Daily Budgets
            .child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Daily Category Budgets"))
                            .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child("Soft toast reminders trigger at 80% and 100% and log to the Alert Event Timeline")),
                    )
                    .child(budgets_grid),
            )
            // Custom Category Labels
            .child(
                v_flex()
                    .w_full()
                    .pt_2()
                    .border_t_1()
                    .border_color(hairline)
                    .gap_2()
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Custom Category Labels"))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.))
                                    .child(Input::new(&self.st_custom_cat_input).small().aria_label("Create a custom Screen Time category label")),
                            )
                            .child(
                                Button::new("st-custom-cat-add")
                                    .small()
                                    .outline()
                                    .icon(IconName::Plus)
                                    .label("Add Category")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_custom_category_from_input(window, cx);
                                    })),
                            ),
                    )
                    .when(!custom_labels.is_empty(), |box_el| {
                        box_el.child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .children(custom_labels.iter().enumerate().map(|(ci, clbl)| {
                                    let col = custom_category_color(clbl, is_dark);
                                    let rem_lbl = clbl.clone();
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .pl_2()
                                        .pr_1()
                                        .py_0p5()
                                        .rounded_sm()
                                        .border_1()
                                        .border_color(col.opacity(0.4))
                                        .bg(col.opacity(0.1))
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
                                        .child(div().text_xs().text_color(cx.theme().foreground).child(clbl.clone()))
                                        .child(
                                            Button::new(("st-custom-cat-del", ci))
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::X)
                                                .accessibility_label(format!("Remove custom category {clbl}"))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.cfg.wellbeing.remove_custom_category(&rem_lbl);
                                                    if this
                                                        .st_rule_custom_cat
                                                        .as_deref()
                                                        .is_some_and(|s| s.eq_ignore_ascii_case(&rem_lbl))
                                                    {
                                                        this.st_rule_custom_cat = None;
                                                    }
                                                    if this
                                                        .st_custom_category_filter
                                                        .as_deref()
                                                        .is_some_and(|s| s.eq_ignore_ascii_case(&rem_lbl))
                                                    {
                                                        this.st_custom_category_filter = None;
                                                    }
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                })),
                        )
                    }),
            )
            // Custom Rule Builder
            .child(
                v_flex()
                    .w_full()
                    .pt_2()
                    .border_t_1()
                    .border_color(hairline)
                    .gap_2()
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Add Custom App or Site Category Rule"))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(segmented_tabs(
                                "st-rule-kind",
                                usize::from(self.st_rule_is_site),
                                SegSize::XSmall,
                                ["App (.exe)", "Site / Keyword"],
                                cx.listener(|this, ix: &usize, _, cx| {
                                    this.st_rule_is_site = *ix == 1;
                                    cx.notify();
                                }),
                                cx,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.))
                                    .child(Input::new(&self.st_rule_input).small().aria_label(if self.st_rule_is_site {
                                        "Site domain or window title keyword rule"
                                    } else {
                                        "Executable filename or path rule"
                                    })),
                            )
                            .child({
                                let menu_custom_labels = custom_labels.clone();
                                let sel_custom_menu = selected_custom_cat.clone();
                                Button::new("st-rule-cat-pick")
                                    .small()
                                    .outline()
                                    .accessibility_label(format!("Assign category: {selected_cat_label}"))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(selected_cat_col))
                                            .child(format!("{selected_cat_label} ▾")),
                                    )
                                    .dropdown_menu(move |menu, _, _| {
                                        let mut m = menu.label("Assign category");
                                        for cat in AppCategory::ALL {
                                            let vw = rule_cat_view.clone();
                                            m = m.item(
                                                PopupMenuItem::new(cat.label())
                                                    .checked(sel_custom_menu.is_none() && selected_rule_cat == cat)
                                                    .on_click(move |_, _, cx| {
                                                        let _ = vw.update(cx, |this, cx| {
                                                            this.st_rule_custom_cat = None;
                                                            this.st_rule_cat = cat;
                                                            cx.notify();
                                                        });
                                                    }),
                                            );
                                        }
                                        if !menu_custom_labels.is_empty() {
                                            m = m.separator().label("Custom categories");
                                            for clbl in &menu_custom_labels {
                                                let vw = rule_cat_view.clone();
                                                let lbl = clbl.clone();
                                                let checked = sel_custom_menu
                                                    .as_deref()
                                                    .is_some_and(|s| s.eq_ignore_ascii_case(&lbl));
                                                m = m.item(
                                                    PopupMenuItem::new(lbl.clone())
                                                        .checked(checked)
                                                        .on_click(move |_, _, cx| {
                                                            let lbl = lbl.clone();
                                                            let _ = vw.update(cx, |this, cx| {
                                                                this.st_rule_custom_cat = Some(lbl);
                                                                cx.notify();
                                                            });
                                                        }),
                                                );
                                            }
                                        }
                                        m
                                    })
                            })
                            .child(
                                Button::new("st-rule-save")
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("Save Rule")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_wellbeing_rule_from_input(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(cx.theme().muted_foreground)
                            .child("App rules match executable names (like unigetui.exe) or full paths; Site rules match domain names or title keywords."),
                    ),
            )
            // Active Custom Rules & Per-App Limits
            .child(
                v_flex()
                    .w_full()
                    .pt_2()
                    .border_t_1()
                    .border_color(hairline)
                    .gap_1p5()
                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Configured Rules & Per-App Limits"))
                    .when(active_rows.is_empty(), |p| {
                        p.child(
                            div()
                                .py_2()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No custom app/site category rules or per-app limits configured yet."),
                        )
                    })
                    .children(active_rows.into_iter().enumerate().map(|(ri, row)| {
                        let vw_edit = cx.entity().downgrade();
                        match row {
                            ActiveRuleRow::AppCategory { key, label, cat } => {
                                let k_del = key.clone();
                                let k_menu = key.clone();
                                let col = category_color(cat, is_dark);
                                h_flex()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .rounded_md()
                                    .bg(cx.theme().secondary.opacity(0.28))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(180.))
                                            .items_center()
                                            .gap_1p5()
                                            .child(meta_chip("App Rule", Some(cx.theme().chart_2), cx))
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(label.clone()))
                                            .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(key)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(
                                                Button::new(("st-rule-app-cat", ri))
                                                    .xsmall()
                                                    .outline()
                                                    .accessibility_label(format!("Change app category for {label}: {}", cat.label()))
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_1()
                                                            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
                                                            .child(format!("{} ▾", cat.label())),
                                                    )
                                                    .dropdown_menu(move |menu, _, _| {
                                                        let mut m = menu.label("Change app category");
                                                        for choice in AppCategory::ALL {
                                                            let vw = vw_edit.clone();
                                                            let kk = k_menu.clone();
                                                            m = m.item(
                                                                PopupMenuItem::new(choice.label())
                                                                    .checked(choice == cat)
                                                                    .on_click(move |_, window, cx| {
                                                                        let key = kk.clone();
                                                                        let _ = vw.update(cx, |this, cx| {
                                                                            this.cfg.wellbeing.category_overrides.insert(key, choice);
                                                                            this.save_and_apply(window, cx);
                                                                        });
                                                                    }),
                                                            );
                                                        }
                                                        m
                                                    }),
                                            )
                                            .child(
                                                Button::new(("st-rule-app-del", ri))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Trash)
                                                    .accessibility_label(format!("Delete app category rule for {label}"))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.wellbeing.category_overrides.remove(&k_del);
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ActiveRuleRow::SiteCategory { pattern, cat } => {
                                let p_del = pattern.clone();
                                let p_menu = pattern.clone();
                                let col = category_color(cat, is_dark);
                                h_flex()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .rounded_md()
                                    .bg(cx.theme().secondary.opacity(0.28))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(180.))
                                            .items_center()
                                            .gap_1p5()
                                            .child(meta_chip("Site / Pattern", Some(cx.theme().primary), cx))
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(pattern.clone())),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(
                                                Button::new(("st-rule-site-cat", ri))
                                                    .xsmall()
                                                    .outline()
                                                    .accessibility_label(format!("Change site category for {pattern}: {}", cat.label()))
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_1()
                                                            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
                                                            .child(format!("{} ▾", cat.label())),
                                                    )
                                                    .dropdown_menu(move |menu, _, _| {
                                                        let mut m = menu.label("Change site category");
                                                        for choice in AppCategory::ALL {
                                                            let vw = vw_edit.clone();
                                                            let pat = p_menu.clone();
                                                            m = m.item(
                                                                PopupMenuItem::new(choice.label())
                                                                    .checked(choice == cat)
                                                                    .on_click(move |_, window, cx| {
                                                                        let pat = pat.clone();
                                                                        let _ = vw.update(cx, |this, cx| {
                                                                            this.cfg.wellbeing.context_overrides.insert(pat, choice);
                                                                            this.save_and_apply(window, cx);
                                                                        });
                                                                    }),
                                                            );
                                                        }
                                                        m
                                                    }),
                                            )
                                            .child(
                                                Button::new(("st-rule-site-del", ri))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Trash)
                                                    .accessibility_label(format!("Delete site category rule for {pattern}"))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.wellbeing.context_overrides.remove(&p_del);
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ActiveRuleRow::CustomAppCategory { key, label, cat_label } => {
                                let k_del = key.clone();
                                let col = custom_category_color(&cat_label, is_dark);
                                h_flex()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .rounded_md()
                                    .bg(cx.theme().secondary.opacity(0.28))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(180.))
                                            .items_center()
                                            .gap_1p5()
                                            .child(meta_chip("App · Custom Label", Some(col), cx))
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(label))
                                            .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(key)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(meta_chip(&cat_label, Some(col), cx))
                                            .child(
                                                Button::new(("st-rule-capp-del", ri))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Trash)
                                                    .accessibility_label("Delete custom app category rule")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.wellbeing.custom_app_categories.remove(&k_del);
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ActiveRuleRow::CustomSiteCategory { pattern, cat_label } => {
                                let p_del = pattern.clone();
                                let col = custom_category_color(&cat_label, is_dark);
                                h_flex()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .rounded_md()
                                    .bg(cx.theme().secondary.opacity(0.28))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(180.))
                                            .items_center()
                                            .gap_1p5()
                                            .child(meta_chip("Site · Custom Label", Some(col), cx))
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(pattern)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(meta_chip(&cat_label, Some(col), cx))
                                            .child(
                                                Button::new(("st-rule-csite-del", ri))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Trash)
                                                    .accessibility_label("Delete custom site category rule")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.wellbeing.custom_context_categories.remove(&p_del);
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ActiveRuleRow::AppBudget { key, label, rule } => {
                                let k_del = key.clone();
                                let k_dur = key.clone();
                                let dur_str = format::duration_compact(u64::from(rule.daily_mins) * 60);
                                h_flex()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .rounded_md()
                                    .bg(cx.theme().secondary.opacity(0.28))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w(px(180.))
                                            .items_center()
                                            .gap_1p5()
                                            .child(meta_chip("App Limit", Some(cx.theme().yellow), cx))
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(label.clone()))
                                            .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(key)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(
                                                Button::new(("st-rule-lim-dur", ri))
                                                    .xsmall()
                                                    .outline()
                                                    .accessibility_label(format!("Daily limit for {label}: {dur_str}, {}", rule.action.label()))
                                                    .label(format!("{dur_str} · {} ▾", rule.action.label()))
                                                    .dropdown_menu(move |menu, _, _| {
                                                        let mut m = menu.label("Daily app limit");
                                                        for (mins, lbl) in [(15u32, "15m"), (30, "30m"), (45, "45m"), (60, "1h"), (90, "1.5h"), (120, "2h"), (180, "3h"), (240, "4h")] {
                                                            let vw = vw_edit.clone();
                                                            let kk = k_dur.clone();
                                                            m = m.item(
                                                                PopupMenuItem::new(lbl)
                                                                    .checked(rule.daily_mins == mins)
                                                                    .on_click(move |_, window, cx| {
                                                                        let kk = kk.clone();
                                                                        let _ = vw.update(cx, |this, cx| {
                                                                            if let Some(r) = this.cfg.wellbeing.app_limits.get_mut(&kk) {
                                                                                r.daily_mins = mins;
                                                                                this.save_and_apply(window, cx);
                                                                            }
                                                                        });
                                                                    }),
                                                            );
                                                        }
                                                        m = m.separator().label("Action");
                                                        for act in [LimitAction::Notify, LimitAction::Nudge, LimitAction::Minimize] {
                                                            let vw = vw_edit.clone();
                                                            let kk = k_dur.clone();
                                                            m = m.item(
                                                                PopupMenuItem::new(act.label())
                                                                    .checked(rule.action == act)
                                                                    .on_click(move |_, window, cx| {
                                                                        let kk = kk.clone();
                                                                        let _ = vw.update(cx, |this, cx| {
                                                                            if let Some(r) = this.cfg.wellbeing.app_limits.get_mut(&kk) {
                                                                                r.action = act;
                                                                                this.save_and_apply(window, cx);
                                                                            }
                                                                        });
                                                                    }),
                                                            );
                                                        }
                                                        m
                                                    }),
                                            )
                                            .child(
                                                Button::new(("st-rule-lim-del", ri))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Trash)
                                                    .accessibility_label(format!("Remove daily limit for {label}"))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.wellbeing.app_limits.remove(&k_del);
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            ),
                                    )
                                    .into_any_element()
                            }
                        }
                    })),
            )
            .into_any_element()
    }
}
