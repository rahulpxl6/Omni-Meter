use crate::brand::{studio_app_icon, tabular_nums};
use crate::pages::screentime::analytics::{ContextAppGroup, ContextCategoryGroup};
use crate::pages::{
    category_color, custom_category_color, inline_category_pill, inline_label_pill,
    ranked_entry_shell, segmented_tabs, SegSize,
};
use crate::{inset_well, meta_chip, OmniStudio};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Div, Hsla, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{self, AppCategory};
use omnimeter_core::format;
use omnimeter_storage as tsdb;

impl OmniStudio {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_st_context_row(
        &self,
        row_id: usize,
        rank: Option<usize>,
        c: &tsdb::ContextFocusRow,
        show_host_app: bool,
        show_category_chip: bool,
        bar_denom: u64,
        share_denom: u64,
        has_bottom_border: bool,
        hairline: Hsla,
        is_dark: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let share_pct =
            (c.foreground_secs as f32 / share_denom.max(1) as f32 * 100.0).clamp(0.0, 100.0);
        let bar_pct =
            (c.foreground_secs as f32 / bar_denom.max(1) as f32 * 100.0).clamp(0.0, 100.0);
        let cat = self
            .cfg
            .wellbeing
            .category_for_context(&c.context, &c.app_key, &c.app_name);
        let custom_ctx_match = self.cfg.wellbeing.custom_category_for_context(&c.context);
        let custom_cat_lbl = custom_ctx_match
            .as_ref()
            .map(|(_, l)| l.clone())
            .or_else(|| {
                self.cfg
                    .wellbeing
                    .custom_category_for_app(&c.app_key)
                    .map(str::to_string)
            });
        let cat_col = custom_cat_lbl
            .as_deref()
            .map(|lbl| custom_category_color(lbl, is_dark))
            .unwrap_or_else(|| category_color(cat, is_dark));
        let host_name = config::friendly_app_name_nonblocking(&c.app_key, &c.app_name);
        let app_key_lower = c.app_key.to_ascii_lowercase();
        let can_filter_host = show_host_app
            && !c.app_key.trim().is_empty()
            && self
                .st_ctx_app_filter
                .as_ref()
                .is_none_or(|(k, _)| k != &app_key_lower);
        let app_icon = if show_host_app {
            let mut cache = self.icon_cache.borrow_mut();
            Some(studio_app_icon(&mut cache, &c.app_key, &c.app_file, 20.0, cx).into_any_element())
        } else {
            None
        };
        let ctx_key = c.context.trim().to_ascii_lowercase();
        let is_editing = self
            .st_selected_context
            .as_ref()
            .is_some_and(|k| k == &ctx_key);
        let matched_override = self.cfg.wellbeing.matching_context_override(&ctx_key);
        let is_overridden = matched_override.is_some() || custom_ctx_match.is_some();
        let hover_bg = cx.theme().secondary_hover;
        let click_key = ctx_key.clone();
        let has_sub_chips = show_category_chip
            || c.visible_secs > 0
            || c.bg_audio_secs > 0
            || c.active_secs > c.foreground_secs;

        let mut row_body = v_flex()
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
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .truncate()
                                    .child(c.context.clone()),
                            )
                            .when(show_host_app, |r| {
                                r.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(format!("· {host_name}")),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(format::duration_secs(c.foreground_secs)),
                            )
                            .child(meta_chip(
                                &if share_pct > 0.0 && share_pct < 1.0 {
                                    "<1%".into()
                                } else {
                                    format!("{share_pct:.0}%")
                                },
                                None,
                                cx,
                            )),
                    ),
            )
            .when(has_sub_chips, |row| {
                row.child(
                    h_flex()
                        .w_full()
                        .gap_1p5()
                        .items_center()
                        .flex_wrap()
                        .when(show_category_chip, |chips| {
                            if let Some(ref custom_lbl) = custom_cat_lbl {
                                chips.child(inline_label_pill(custom_lbl, cat_col, is_dark, cx))
                            } else {
                                chips.child(inline_category_pill(cat, is_dark, cx))
                            }
                        })
                        .when(c.visible_secs > 0, |chips| {
                            chips.child(meta_chip(
                                &format!("Split {}", format::duration_compact(c.visible_secs)),
                                Some(cx.theme().chart_2),
                                cx,
                            ))
                        })
                        .when(c.bg_audio_secs > 0, |chips| {
                            chips.child(meta_chip(
                                &format!("Audio {}", format::duration_compact(c.bg_audio_secs)),
                                Some(cx.theme().yellow),
                                cx,
                            ))
                        })
                        .when(c.active_secs > c.foreground_secs, |chips| {
                            chips.child(meta_chip(
                                &format!(
                                    "Earlier data {}",
                                    format::duration_compact(c.active_secs - c.foreground_secs)
                                ),
                                None,
                                cx,
                            ))
                        }),
                )
            })
            .child(
                div()
                    .w_full()
                    .h(px(3.5))
                    .rounded_full()
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .w(gpui_kit::relative(bar_pct / 100.0))
                            .h_full()
                            .rounded_full()
                            .bg(cat_col.opacity(0.86)),
                    ),
            );

        if is_editing {
            let auto_key = ctx_key.clone();
            let auto_pat = matched_override.as_ref().map(|(p, _)| p.clone());
            let custom_pat = custom_ctx_match.as_ref().map(|(p, _)| p.clone());
            let has_custom_ctx = custom_ctx_match.is_some();
            row_body = row_body.child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .pt_1()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(cx.theme().muted_foreground)
                            .child(if is_overridden {
                                "Category (Custom):"
                            } else {
                                "Category:"
                            }),
                    )
                    .child({
                        let b = Button::new(("st-ctx-auto", row_id)).xsmall();
                        let b = if !is_overridden {
                            b.primary()
                        } else {
                            b.outline()
                        };
                        b.label("Auto")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.cfg.wellbeing.context_overrides.remove(&auto_key);
                                this.cfg
                                    .wellbeing
                                    .custom_context_categories
                                    .remove(&auto_key);
                                if let Some(pat) = auto_pat.as_deref() {
                                    this.cfg.wellbeing.context_overrides.remove(pat);
                                }
                                if let Some(pat) = custom_pat.as_deref() {
                                    this.cfg.wellbeing.custom_context_categories.remove(pat);
                                }
                                this.save_and_apply(window, cx);
                            }))
                    })
                    .children(
                        AppCategory::ALL
                            .into_iter()
                            .enumerate()
                            .map(|(ci, choice)| {
                                let active = is_overridden && !has_custom_ctx && cat == choice;
                                let k = ctx_key.clone();
                                let b = Button::new(("st-ctx-cat", row_id * 32 + ci)).xsmall();
                                let b = if active { b.primary() } else { b.outline() };
                                b.label(choice.label()).on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.cfg.wellbeing.custom_context_categories.remove(&k);
                                        this.cfg
                                            .wellbeing
                                            .context_overrides
                                            .insert(k.clone(), choice);
                                        this.save_and_apply(window, cx);
                                    },
                                ))
                            }),
                    )
                    .children(self.cfg.wellbeing.custom_categories.iter().enumerate().map(
                        |(ci, clbl)| {
                            let active = custom_ctx_match
                                .as_ref()
                                .is_some_and(|(_, l)| l.eq_ignore_ascii_case(clbl));
                            let k = ctx_key.clone();
                            let clbl_val = clbl.clone();
                            let b = Button::new(("st-ctx-custom-cat", row_id * 32 + ci)).xsmall();
                            let b = if active { b.primary() } else { b.outline() };
                            b.label(clbl.clone()).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.cfg.wellbeing.context_overrides.remove(&k);
                                    this.cfg
                                        .wellbeing
                                        .custom_context_categories
                                        .insert(k.clone(), clbl_val.clone());
                                    this.save_and_apply(window, cx);
                                },
                            ))
                        },
                    ))
                    .when(can_filter_host, |r| {
                        let fk = app_key_lower.clone();
                        let fnm = host_name.clone();
                        r.child(
                            Button::new(("st-ctx-only-app", row_id))
                                .xsmall()
                                .ghost()
                                .label(format!("Only {host_name}"))
                                .tooltip(format!("Filter Sites & Workspaces to {host_name}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.st_ctx_app_filter = Some((fk.clone(), fnm.clone()));
                                    this.st_apps_scroll.reset();
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }

        ranked_entry_shell(
            ("st-ctx-row", row_id),
            rank,
            app_icon,
            is_editing,
            has_bottom_border,
            hover_bg,
            hairline,
            row_body,
            cx,
        )
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            if this
                .st_selected_context
                .as_ref()
                .is_some_and(|k| k == &click_key)
            {
                this.st_selected_context = None;
            } else {
                this.st_selected_context = Some(click_key.clone());
            }
            cx.notify();
        }))
        .into_any_element()
    }
}

impl OmniStudio {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_st_contexts_tab(
        &self,
        panel: Div,
        showing_hour: bool,
        hairline: Hsla,
        is_dark: bool,
        active_contexts: &[tsdb::ContextFocusRow],
        filtered_contexts: &[&tsdb::ContextFocusRow],
        ctx_cat_groups: Vec<ContextCategoryGroup<'_>>,
        ctx_app_groups: Vec<ContextAppGroup<'_>>,
        cx: &Context<Self>,
    ) -> Div {
        let any_filter_active = self.st_category_filter.is_some()
            || self.st_custom_category_filter.is_some()
            || self.st_ctx_app_filter.is_some();
        let all_group_keys: Vec<String> = match self.st_ctx_group_mode {
            1 => ctx_cat_groups
                .iter()
                .map(|g| format!("cat:{}", g.category.key()))
                .collect(),
            2 => ctx_app_groups
                .iter()
                .map(|g| format!("app:{}", g.group_key))
                .collect(),
            _ => Vec::new(),
        };
        let all_collapsed = !all_group_keys.is_empty()
            && all_group_keys
                .iter()
                .all(|k| self.st_ctx_collapsed.contains(k));
        let uncat_ctx_count = active_contexts
            .iter()
            .filter(|c| {
                self.cfg
                    .wellbeing
                    .category_for_context(&c.context, &c.app_key, &c.app_name)
                    == AppCategory::Other
            })
            .count();
        let ctx_toolbar = h_flex()
            .w_full()
            .px_4()
            .justify_between()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(segmented_tabs(
                        "st-ctx-group-mode",
                        self.st_ctx_group_mode.min(2),
                        SegSize::XSmall,
                        ["Top List", "By Category", "By App"],
                        cx.listener(|this, ix: &usize, _, cx| {
                            this.st_ctx_group_mode = (*ix).min(2);
                            this.st_apps_scroll.reset();
                            cx.notify();
                        }),
                        cx,
                    ))
                    .when_some(self.st_ctx_app_filter.as_ref(), |row, (_, app_lbl)| {
                        row.child(
                            Button::new("st-ctx-clear-app")
                                .xsmall()
                                .outline()
                                .icon(IconName::X)
                                .label(format!("App: {app_lbl}"))
                                .tooltip("Clear host app filter")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.st_ctx_app_filter = None;
                                    this.st_apps_scroll.reset();
                                    cx.notify();
                                })),
                        )
                    })
                    .when(any_filter_active, |row| {
                        row.child(
                            Button::new("st-ctx-clear-all")
                                .xsmall()
                                .ghost()
                                .label("Show all")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.st_category_filter = None;
                                    this.st_custom_category_filter = None;
                                    this.st_ctx_app_filter = None;
                                    this.st_apps_scroll.reset();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .when(
                        uncat_ctx_count > 0 && self.st_category_filter != Some(AppCategory::Other),
                        |row| {
                            row.child(
                                Button::new("st-ctx-review-other")
                                    .xsmall()
                                    .warning()
                                    .label(format!("Uncategorized ({uncat_ctx_count})"))
                                    .tooltip("Filter to uncategorized sites & workspaces")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.st_category_filter = Some(AppCategory::Other);
                                        this.st_apps_scroll.reset();
                                        cx.notify();
                                    })),
                            )
                        },
                    )
                    .when(all_group_keys.len() > 1, |row| {
                        let keys = all_group_keys.clone();
                        row.child(
                            Button::new("st-ctx-collapse-all")
                                .xsmall()
                                .ghost()
                                .label(if all_collapsed {
                                    "Expand all"
                                } else {
                                    "Collapse all"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if all_collapsed {
                                        for k in &keys {
                                            this.st_ctx_collapsed.remove(k);
                                        }
                                    } else {
                                        for k in &keys {
                                            this.st_ctx_collapsed.insert(k.clone());
                                        }
                                    }
                                    this.st_apps_scroll.reset();
                                    cx.notify();
                                })),
                        )
                    }),
            );

        panel
            .when(!filtered_contexts.is_empty(), |p| {
                p.child(
                    div().px_4().text_xs().text_color(cx.theme().muted_foreground).child(
                        if self.st_ctx_group_mode == 0 {
                            "Shares use focused time for the sites and workspaces shown."
                        } else {
                            "Group shares use focused time for all shown groups. Site and workspace shares are within their group."
                        },
                    ),
                )
            })
            .when(!self.cfg.wellbeing.track_window_context, |p| {
                p.child(
                    inset_well(cx)
                        .mx_4()
                        .p_3()
                        .gap_2()
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                            "Recording sites, workspaces, and window titles is off. Previously saved activity is still available.",
                        ))
                        .child(
                            Button::new("st-enable-ctx")
                                .xsmall()
                                .primary()
                                .label("Record Sites & Titles")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cfg.wellbeing.track_window_context = true;
                                    this.save_and_apply(window, cx);
                                })),
                        ),
                )
            })
            .when(self.cfg.wellbeing.track_window_context || !active_contexts.is_empty(), |p| p.child(ctx_toolbar))
            .when(filtered_contexts.is_empty() && (self.cfg.wellbeing.track_window_context || !active_contexts.is_empty()), |p| {
                let loading_hour = showing_hour && self.st_hour_loading;
                let hourly_unrecorded = !loading_hour
                    && showing_hour
                    && self.cfg.wellbeing.track_window_context
                    && self.st_category_filter.is_none()
                    && self.st_ctx_app_filter.is_none();
                p.child(
                    v_flex()
                        .flex_1()
                        .justify_center()
                        .px_4()
                        .pt_4()
                        .pb_6()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(cx.theme().muted_foreground)
                                .child(if loading_hour {
                                    "Loading hour sites & workspaces…"
                                } else if hourly_unrecorded {
                                    "No website or workspace rows saved for this hour."
                                } else {
                                    "No matching websites or editor workspaces for this filter."
                                }),
                        )
                        .when(hourly_unrecorded, |col| {
                            col.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground.opacity(0.82))
                                    .child("Per-hour site & workspace activity is recorded for new and ongoing hours; earlier hours keep daily context totals."),
                            )
                            .child(
                                div()
                                    .pt_1()
                                    .child(
                                        Button::new("st-empty-clear-hour")
                                            .xsmall()
                                            .outline()
                                            .label("Show full day sites & workspaces")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.st_pinned_hour = None;
                                                this.st_hour_loading = false;
                                                this.st_hour_apps.clear();
                                                this.st_hour_contexts.clear();
                                                this.st_apps_scroll.reset();
                                                cx.notify();
                                            })),
                                    ),
                            )
                        }),
                )
            })
            .when(!filtered_contexts.is_empty(), |p| {
                let mut list_col = v_flex()
                    .w_full();
                let filtered_total: u64 = filtered_contexts.iter().map(|c| c.foreground_secs).sum::<u64>().max(1);
                if self.st_ctx_group_mode == 1 {
                    let group_cnt = ctx_cat_groups.len();
                    let mut next_row_id = 0usize;
                    list_col = list_col.children(ctx_cat_groups.into_iter().enumerate().map(|(gi, grp)| {
                        let gkey = format!("cat:{}", grp.category.key());
                        let collapsed = self.st_ctx_collapsed.contains(&gkey);
                        let cat_col = category_color(grp.category, is_dark);
                        let cat_share = (grp.total_secs as f32 / filtered_total as f32 * 100.0).clamp(0.0, 100.0);
                        let grp_bar_denom = grp.items.first().map(|c| c.foreground_secs).unwrap_or(1).max(1);
                        let grp_total = grp.total_secs.max(1);
                        let hover_bg = cx.theme().secondary_hover;
                        let toggle_key = gkey.clone();
                        let item_count = grp.items.len();
                        let mut children_els = Vec::with_capacity(if collapsed { 0 } else { item_count });
                        if !collapsed {
                            for (idx, c) in grp.items.iter().enumerate() {
                                let el = self.render_st_context_row(
                                    next_row_id,
                                    None,
                                    c,
                                    true,
                                    false,
                                    grp_bar_denom,
                                    grp_total,
                                    idx + 1 < item_count,
                                    hairline,
                                    is_dark,
                                    cx,
                                );
                                next_row_id += 1;
                                children_els.push(el);
                            }
                        }
                        let filt_cat = grp.category;
                        v_flex()
                            .w_full()
                            .when(gi + 1 < group_cnt, |g| g.pb_2().mb_1().border_b_1().border_color(hairline.opacity(0.6)))
                            .gap_1()
                            .child(
                                v_flex()
                                    .id(("st-ctx-cat-hdr", gi))
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1p5()
                                    .gap_1()
                                    .rounded_md()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.st_ctx_collapsed.contains(&toggle_key) {
                                            this.st_ctx_collapsed.remove(&toggle_key);
                                        } else {
                                            this.st_ctx_collapsed.insert(toggle_key.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(div().w(px(14.)).text_xs().text_center().text_color(cx.theme().muted_foreground).child(if collapsed { "▸" } else { "▾" }))
                                                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(cat_col))
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).truncate().child(grp.category.label()))
                                                    .child(meta_chip(&format!("{item_count} {}", if item_count == 1 { "item" } else { "items" }), None, cx)),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_shrink_0()
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::duration_secs(grp.total_secs)))
                                                    .child(meta_chip(&if cat_share > 0.0 && cat_share < 1.0 { "<1%".into() } else { format!("{cat_share:.0}%") }, Some(cat_col), cx))
                                                    .when(self.st_category_filter != Some(filt_cat), |r| {
                                                        r.child(
                                                            Button::new(("st-ctx-cat-iso", gi))
                                                                .xsmall()
                                                                .ghost()
                                                                .label("Filter")
                                                                .tooltip(format!("Filter Screen Time to {}", filt_cat.label()))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.st_category_filter = Some(filt_cat);
                                                                    this.st_apps_scroll.reset();
                                                                    cx.notify();
                                                                })),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(3.5))
                                            .rounded_full()
                                            .bg(cx.theme().muted)
                                            .child(div().w(gpui_kit::relative(cat_share / 100.0)).h_full().rounded_full().bg(cat_col.opacity(0.9))),
                                    ),
                            )
                            .when(!collapsed, |g| {
                                g.child(
                                    v_flex()
                                        .ml_3()
                                        .pl_2()
                                        .border_l_1()
                                        .border_color(cat_col.opacity(0.35))
                                        .children(children_els),
                                )
                            })
                    }));
                } else if self.st_ctx_group_mode == 2 {
                    let group_cnt = ctx_app_groups.len();
                    let mut next_row_id = 0usize;
                    list_col = list_col.children(ctx_app_groups.into_iter().enumerate().map(|(gi, grp)| {
                        let gkey = format!("app:{}", grp.group_key);
                        let collapsed = self.st_ctx_collapsed.contains(&gkey);
                        let app_share = (grp.total_secs as f32 / filtered_total as f32 * 100.0).clamp(0.0, 100.0);
                        let grp_bar_denom = grp.items.first().map(|c| c.foreground_secs).unwrap_or(1).max(1);
                        let grp_total = grp.total_secs.max(1);
                        let app_cat_col = category_color(grp.app_cat, is_dark);
                        let app_icon = {
                            let mut cache = self.icon_cache.borrow_mut();
                            studio_app_icon(&mut cache, &grp.app_key, &grp.app_file, 18.0, cx)
                        };
                        let hover_bg = cx.theme().secondary_hover;
                        let toggle_key = gkey.clone();
                        let item_count = grp.items.len();
                        let noun = if grp.app_cat == AppCategory::Browsers {
                            if item_count == 1 { "site" } else { "sites" }
                        } else if item_count == 1 {
                            "workspace"
                        } else {
                            "workspaces"
                        };
                        let mut children_els = Vec::with_capacity(if collapsed { 0 } else { item_count });
                        if !collapsed {
                            for (idx, c) in grp.items.iter().enumerate() {
                                let el = self.render_st_context_row(
                                    next_row_id,
                                    None,
                                    c,
                                    false,
                                    true,
                                    grp_bar_denom,
                                    grp_total,
                                    idx + 1 < item_count,
                                    hairline,
                                    is_dark,
                                    cx,
                                );
                                next_row_id += 1;
                                children_els.push(el);
                            }
                        }
                        let fk = grp.app_key.to_ascii_lowercase();
                        let fnm = grp.app_name.clone();
                        let can_isolate = !fk.is_empty()
                            && self.st_ctx_app_filter.as_ref().is_none_or(|(cur, _)| cur != &fk);
                        v_flex()
                            .w_full()
                            .when(gi + 1 < group_cnt, |g| g.pb_2().mb_1().border_b_1().border_color(hairline.opacity(0.6)))
                            .gap_1()
                            .child(
                                v_flex()
                                    .id(("st-ctx-app-hdr", gi))
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1p5()
                                    .gap_1()
                                    .rounded_md()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.st_ctx_collapsed.contains(&toggle_key) {
                                            this.st_ctx_collapsed.remove(&toggle_key);
                                        } else {
                                            this.st_ctx_collapsed.insert(toggle_key.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(div().w(px(14.)).text_xs().text_center().text_color(cx.theme().muted_foreground).child(if collapsed { "▸" } else { "▾" }))
                                                    .child(app_icon)
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).truncate().child(grp.app_name.clone()))
                                                    .child(meta_chip(&format!("{item_count} {noun}"), None, cx))
                                                    .child(meta_chip(grp.app_cat.label(), Some(app_cat_col), cx)),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_shrink_0()
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format::duration_secs(grp.total_secs)))
                                                    .child(meta_chip(&if app_share > 0.0 && app_share < 1.0 { "<1%".into() } else { format!("{app_share:.0}%") }, Some(app_cat_col), cx))
                                                    .when(can_isolate, |r| {
                                                        r.child(
                                                            Button::new(("st-ctx-app-iso", gi))
                                                                .xsmall()
                                                                .ghost()
                                                                .label("Focus")
                                                                .tooltip(format!("Show only {fnm} sites & workspaces"))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.st_ctx_app_filter = Some((fk.clone(), fnm.clone()));
                                                                    this.st_apps_scroll.reset();
                                                                    cx.notify();
                                                                })),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(3.5))
                                            .rounded_full()
                                            .bg(cx.theme().muted)
                                            .child(div().w(gpui_kit::relative(app_share / 100.0)).h_full().rounded_full().bg(app_cat_col.opacity(0.9))),
                                    ),
                            )
                            .when(!collapsed, |g| {
                                g.child(
                                    v_flex()
                                        .ml_3()
                                        .pl_2()
                                        .border_l_1()
                                        .border_color(app_cat_col.opacity(0.35))
                                        .children(children_els),
                                )
                            })
                    }));
                } else {
                    let count = filtered_contexts.len();
                    let visible_count = count.min(self.st_context_limit);
                    list_col = list_col.children(filtered_contexts[..visible_count].iter().copied().enumerate().map(|(i, c)| {
                        self.render_st_context_row(
                            i,
                            Some(i),
                            c,
                            true,
                            true,
                            filtered_total,
                            filtered_total,
                            i + 1 < visible_count,
                            hairline,
                            is_dark,
                            cx,
                        )
                    }));
                    if count > visible_count {
                        let rem = count - visible_count;
                        let step = super::ST_LIST_PAGE_STEP.min(rem);
                        list_col = list_col.child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .px_2p5()
                                .pt_2p5()
                                .pb_1()
                                .border_t_1()
                                .border_color(hairline.opacity(0.55))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("Showing {visible_count} of {count} contexts")),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .child(
                                            Button::new("st-ctx-more")
                                                .xsmall()
                                                .outline()
                                                .label(format!("Show {step} more"))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.st_context_limit = this.st_context_limit.saturating_add(super::ST_LIST_PAGE_STEP);
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("st-ctx-all")
                                                .xsmall()
                                                .ghost()
                                                .label(format!("Show all ({count})"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.st_context_limit = usize::MAX;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        );
                    }
                }

                p.child(
                    self.archive_list("screen-context-list", list_col, true, filtered_contexts.len() > 7, cx),
                )
            })
    }
}
