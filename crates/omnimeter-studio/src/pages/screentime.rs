use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::StackedTrafficChart;
use crate::pages::{
    archive_heading, category_color, chart_readout_slot, info_popover, pick_save_csv_path,
    pick_save_json_path, step_chart_focus,
};
use crate::{
    hairline_panel, inset_well, meta_chip, page_header_for, page_spacing, HistScale, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, Anchor, AnyElement, Context, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Styled,
};
use omnimeter_core::config::{self, AppCategory, AppLimitRule, LimitAction, ProductivityTier};
use omnimeter_core::format;
use omnimeter_ipc::control::ControlCommand;
use omnimeter_ipc::shm::{AppActivityState, StudioPage};
use omnimeter_storage as tsdb;
use std::collections::{BTreeMap, HashMap};

fn state_badge_color(state: AppActivityState, cx: &Context<OmniStudio>) -> Hsla {
    match state {
        AppActivityState::Foreground => cx.theme().primary,
        AppActivityState::VisibleSplit => cx.theme().chart_2,
        AppActivityState::BgAudio => cx.theme().green,
        AppActivityState::BgWorking => cx.theme().yellow,
        AppActivityState::Minimized | AppActivityState::BgOpen => cx.theme().muted_foreground,
    }
}

fn format_period_bucket(scale: HistScale, anchor: NaiveDate, key: &str, use_24h: bool) -> (String, String) {
    let _ = anchor;
    match scale {
        HistScale::Day => {
            if let Ok(h) = key.parse::<u32>() {
                return (format::clock_hour_short(h, use_24h), format::clock_hour_range(h, use_24h));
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
    focused_secs: u64,
    visible_secs: u64,
    bg_work_secs: u64,
    extra: String,
}

fn today_live_focus_delta(
    fresh: bool,
    snap_today_secs: u64,
    snap_battery_secs: u64,
    snap_visible_secs: u64,
    snap_bg_work_secs: u64,
    db_today: &(String, u64, u64, u64, u64),
    today: NaiveDate,
) -> (u64, u64, u64, u64) {
    if !fresh {
        return (0, 0, 0, 0);
    }
    let today_key = tsdb::day_key(today);
    if db_today.0 != today_key {
        return (0, 0, 0, 0);
    }
    (
        snap_today_secs.saturating_sub(db_today.1),
        snap_battery_secs.saturating_sub(db_today.2),
        snap_visible_secs.saturating_sub(db_today.3),
        snap_bg_work_secs.saturating_sub(db_today.4),
    )
}

#[allow(clippy::too_many_arguments)]
fn project_live_focus_rows(
    rows: &[tsdb::FocusPeriodRow],
    scale: HistScale,
    anchor: NaiveDate,
    today: NaiveDate,
    now_hour: u32,
    delta_active: u64,
    delta_battery: u64,
    delta_visible: u64,
    delta_bg_work: u64,
) -> (Vec<tsdb::FocusPeriodRow>, bool) {
    let includes_today = match scale {
        HistScale::Day => anchor == today,
        HistScale::Month => (anchor.year(), anchor.month()) == (today.year(), today.month()),
        HistScale::Year => anchor.year() == today.year(),
        HistScale::All => true,
    };
    let mut out = rows.to_vec();
    if !includes_today
        || (delta_active == 0 && delta_battery == 0 && delta_visible == 0 && delta_bg_work == 0)
    {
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
        row.visible_secs = row.visible_secs.saturating_add(delta_visible);
        row.bg_work_secs = row.bg_work_secs.saturating_add(delta_bg_work);
    } else {
        out.push(tsdb::FocusPeriodRow {
            key: target_key,
            active_secs: delta_active,
            visible_secs: delta_visible,
            bg_work_secs: delta_bg_work,
            battery_secs: delta_battery,
            ..Default::default()
        });
        out.sort_by(|a, b| a.key.cmp(&b.key));
    }
    (out, true)
}

fn aggregate_smart_categories(
    apps: &[tsdb::AppFocusRow],
    contexts: &[tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<(AppCategory, u64, usize)> {
    let mut ctx_by_app: HashMap<String, Vec<(AppCategory, u64)>> = HashMap::new();
    if wb.smart_context_categories && !contexts.is_empty() {
        for c in contexts {
            if c.foreground_secs == 0 {
                continue;
            }
            let cat = wb.category_for_context(&c.context, &c.app_key, &c.app_name);
            ctx_by_app
                .entry(c.app_key.to_ascii_lowercase())
                .or_default()
                .push((cat, c.foreground_secs));
        }
    }

    let mut totals: BTreeMap<AppCategory, u64> = BTreeMap::new();
    let mut contributors: BTreeMap<AppCategory, usize> = BTreeMap::new();

    for app in apps {
        if app.active_secs == 0 {
            continue;
        }
        let low_key = app.key.to_ascii_lowercase();
        let has_override = wb.category_overrides.contains_key(&low_key);
        let base_cat = wb.category_for(&app.key, &app.name);
        if wb.smart_context_categories && !has_override && base_cat == AppCategory::Browsers {
            if let Some(entries) = ctx_by_app.get(&low_key) {
                let ctx_sum: u64 = entries.iter().map(|(_, s)| *s).sum();
                if ctx_sum > 0 {
                    let budget = app.active_secs;
                    let mut by_cat: BTreeMap<AppCategory, u64> = BTreeMap::new();
                    let mut used = 0u64;
                    for &(cat, secs) in entries {
                        let scaled = if ctx_sum > budget {
                            (u128::from(secs) * u128::from(budget) / u128::from(ctx_sum)) as u64
                        } else {
                            secs
                        };
                        if scaled > 0 {
                            *by_cat.entry(cat).or_insert(0) += scaled;
                            used = used.saturating_add(scaled);
                        }
                    }
                    let remainder = budget.saturating_sub(used);
                    if remainder > 0 {
                        *by_cat.entry(AppCategory::Browsers).or_insert(0) += remainder;
                    }
                    for (cat, secs) in by_cat {
                        *totals.entry(cat).or_insert(0) += secs;
                        *contributors.entry(cat).or_insert(0) += 1;
                    }
                    continue;
                }
            }
        }
        *totals.entry(base_cat).or_insert(0) += app.active_secs;
        *contributors.entry(base_cat).or_insert(0) += 1;
    }

    let mut out: Vec<(AppCategory, u64, usize)> = totals
        .into_iter()
        .map(|(cat, secs)| (cat, secs, contributors.get(&cat).copied().unwrap_or(0)))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

fn compute_focus_score(cats: &[(AppCategory, u64, usize)]) -> Option<(u32, u64, u64, u64)> {
    let mut deep_focus = 0u64;
    let mut collab = 0u64;
    let mut leisure = 0u64;
    for &(cat, secs, _) in cats {
        match cat.productivity_tier() {
            ProductivityTier::FocusWork => deep_focus = deep_focus.saturating_add(secs),
            ProductivityTier::Collaborative => collab = collab.saturating_add(secs),
            ProductivityTier::Leisure => leisure = leisure.saturating_add(secs),
            ProductivityTier::Neutral => {}
        }
    }
    let scored_total = deep_focus.saturating_add(collab).saturating_add(leisure);
    if scored_total == 0 {
        return None;
    }
    let score = (((deep_focus as f64 + collab as f64 * 0.5) / scored_total as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32;
    Some((score, deep_focus, collab, leisure))
}

fn compute_day_rhythm(rows: &[tsdb::FocusPeriodRow]) -> [u64; 4] {
    // [Morning 06-11, Afternoon 12-17, Evening 18-23, Night 00-05]
    let mut slots = [0u64; 4];
    for r in rows {
        if let Ok(h) = r.key.parse::<u32>() {
            let idx = match h {
                6..=11 => 0,
                12..=17 => 1,
                18..=23 => 2,
                _ => 3,
            };
            slots[idx] = slots[idx].saturating_add(r.active_secs);
        }
    }
    slots
}

fn filter_apps_by_state<'a>(
    apps: &'a [&'a tsdb::AppFocusRow],
    state_filter: usize,
) -> Vec<(&'a tsdb::AppFocusRow, u64)> {
    let mut rows: Vec<(&'a tsdb::AppFocusRow, u64)> = apps
        .iter()
        .filter_map(|&a| {
            let metric = match state_filter {
                1 => a.active_secs,
                2 => a.bg_work_secs,
                4 => a.visible_secs,
                3 => a.minimized_secs,
                _ => {
                    if a.active_secs > 0 {
                        a.active_secs
                    } else {
                        let bg = a.visible_secs.saturating_add(a.bg_work_secs);
                        if bg > 0 { bg } else { a.minimized_secs }
                    }
                }
            };
            (metric > 0).then_some((a, metric))
        })
        .collect();
    rows.sort_by(|(a, ma), (b, mb)| {
        mb.cmp(ma)
            .then_with(|| {
                let ea = a.active_secs.saturating_add(a.visible_secs).saturating_add(a.bg_work_secs);
                let eb = b.active_secs.saturating_add(b.visible_secs).saturating_add(b.bg_work_secs);
                eb.cmp(&ea)
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

fn normalize_and_merge_contexts(
    raw: &[tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<tsdb::ContextFocusRow> {
    let mut merged: HashMap<(String, String), tsdb::ContextFocusRow> = HashMap::with_capacity(raw.len());
    for c in raw {
        if (wb.ignore_os_shell_overlays && config::is_system_overlay_exe(&c.app_key))
            || (wb.exclude_self_app && config::is_self_app_exe(&c.app_key))
        {
            continue;
        }
        let canon = config::canonical_context_name(&c.context);
        if canon.is_empty() {
            continue;
        }
        let key = (c.app_key.to_ascii_lowercase(), canon.to_ascii_lowercase());
        merged
            .entry(key)
            .and_modify(|existing| {
                existing.active_secs = existing.active_secs.saturating_add(c.active_secs);
                existing.switches = existing.switches.saturating_add(c.switches);
                existing.visible_secs = existing.visible_secs.saturating_add(c.visible_secs);
                existing.bg_audio_secs = existing.bg_audio_secs.saturating_add(c.bg_audio_secs);
                existing.foreground_secs =
                    existing.foreground_secs.saturating_add(c.foreground_secs);
                if existing.app_file.is_empty() && !c.app_file.is_empty() {
                    existing.app_file = c.app_file.clone();
                }
            })
            .or_insert_with(|| tsdb::ContextFocusRow {
                app_key: c.app_key.clone(),
                app_name: c.app_name.clone(),
                app_file: c.app_file.clone(),
                context: canon,
                active_secs: c.active_secs,
                switches: c.switches,
                visible_secs: c.visible_secs,
                bg_audio_secs: c.bg_audio_secs,
                foreground_secs: c.foreground_secs,
            });
    }
    let mut out: Vec<tsdb::ContextFocusRow> = merged.into_values().collect();
    out.sort_by(|a, b| {
        b.active_secs
            .cmp(&a.active_secs)
            .then_with(|| a.context.cmp(&b.context))
    });
    out
}

#[derive(Clone, Debug)]
struct ContextCategoryGroup<'a> {
    category: AppCategory,
    total_secs: u64,
    items: Vec<&'a tsdb::ContextFocusRow>,
}

#[derive(Clone, Debug)]
struct ContextAppGroup<'a> {
    group_key: String,
    app_key: String,
    app_name: String,
    app_file: String,
    app_cat: AppCategory,
    total_secs: u64,
    items: Vec<&'a tsdb::ContextFocusRow>,
}

fn group_contexts_by_category<'a>(
    ctxs: &[&'a tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<ContextCategoryGroup<'a>> {
    let mut map: HashMap<AppCategory, Vec<&'a tsdb::ContextFocusRow>> = HashMap::new();
    for &c in ctxs {
        let cat = wb.category_for_context(&c.context, &c.app_key, &c.app_name);
        map.entry(cat).or_default().push(c);
    }
    let mut groups: Vec<ContextCategoryGroup<'a>> = map
        .into_iter()
        .map(|(category, mut items)| {
            items.sort_by(|a, b| {
                b.foreground_secs
                    .cmp(&a.foreground_secs)
                    .then_with(|| a.context.cmp(&b.context))
            });
            let total_secs = items.iter().map(|c| c.foreground_secs).sum();
            ContextCategoryGroup {
                category,
                total_secs,
                items,
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.total_secs
            .cmp(&a.total_secs)
            .then_with(|| a.category.label().cmp(b.category.label()))
    });
    groups
}

fn group_contexts_by_app<'a>(
    ctxs: &[&'a tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<ContextAppGroup<'a>> {
    let mut map: HashMap<String, ContextAppGroup<'a>> = HashMap::new();
    for &c in ctxs {
        let gkey = if c.app_key.trim().is_empty() {
            c.app_name.trim().to_ascii_lowercase()
        } else {
            c.app_key.trim().to_ascii_lowercase()
        };
        let entry = map.entry(gkey.clone()).or_insert_with(|| ContextAppGroup {
            group_key: gkey,
            app_key: c.app_key.clone(),
            app_name: config::friendly_app_name(&c.app_key, &c.app_name),
            app_file: c.app_file.clone(),
            app_cat: AppCategory::classify(&c.app_key, &c.app_name),
            total_secs: 0,
            items: Vec::new(),
        });
        if entry.app_file.is_empty() && !c.app_file.is_empty() {
            entry.app_file = c.app_file.clone();
        }
        entry.total_secs = entry.total_secs.saturating_add(c.foreground_secs);
        entry.items.push(c);
    }
    let mut groups: Vec<ContextAppGroup<'a>> = map
        .into_values()
        .map(|mut g| {
            // Reflect explicit user override on host app if present; otherwise static app category.
            g.app_cat = if wb.category_overrides.contains_key(&g.app_key.to_ascii_lowercase()) {
                wb.category_for(&g.app_key, &g.app_name)
            } else {
                AppCategory::classify(&g.app_key, &g.app_name)
            };
            g.items.sort_by(|a, b| {
                b.foreground_secs
                    .cmp(&a.foreground_secs)
                    .then_with(|| a.context.cmp(&b.context))
            });
            g
        })
        .collect();
    groups.sort_by(|a, b| {
        b.total_secs
            .cmp(&a.total_secs)
            .then_with(|| a.app_name.cmp(&b.app_name))
    });
    groups
}

impl OmniStudio {
    #[allow(clippy::too_many_arguments)]
    fn render_st_context_row(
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
        let cat_col = category_color(cat, is_dark);
        let host_name = config::friendly_app_name(&c.app_key, &c.app_name);
        let app_key_lower = c.app_key.to_ascii_lowercase();
        let can_filter_host = show_host_app
            && !c.app_key.trim().is_empty()
            && self
                .st_ctx_app_filter
                .as_ref()
                .is_none_or(|(k, _)| k != &app_key_lower);
        let app_icon = if show_host_app {
            let mut cache = self.icon_cache.borrow_mut();
            Some(studio_app_icon(&mut cache, &c.app_key, &c.app_file, 18.0, cx))
        } else {
            None
        };
        let ctx_key = c.context.trim().to_ascii_lowercase();
        let is_editing = self
            .st_selected_context
            .as_ref()
            .is_some_and(|k| k == &ctx_key);
        let is_overridden = self.cfg.wellbeing.context_overrides.contains_key(&ctx_key);
        let hover_bg = cx.theme().secondary_hover;
        let click_key = ctx_key.clone();

        v_flex()
            .id(("st-ctx-row", row_id))
            .cursor_pointer()
            .px_2()
            .py_2()
            .gap_1p5()
            .rounded_md()
            .when(is_editing, |r| r.bg(cx.theme().primary.opacity(0.08)))
            .when(has_bottom_border, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.st_selected_context.as_ref().is_some_and(|k| k == &click_key) {
                    this.st_selected_context = None;
                } else {
                    this.st_selected_context = Some(click_key.clone());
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
                            .gap_2()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .when_some(rank, |r, rk| {
                                r.child(
                                    div()
                                        .text_xs()
                                        .font_features(tabular_nums())
                                        .text_color(cx.theme().muted_foreground)
                                        .w(px(24.))
                                        .child(format!("#{:02}", rk + 1)),
                                )
                            })
                            .when_some(app_icon, |r, icon| r.child(icon))
                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(c.context.clone()))
                            .when(show_host_app, |r| {
                                r.child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(format!("· {host_name}")))
                            })
                            .when(show_category_chip, |r| {
                                r.child(meta_chip(cat.label(), Some(cat_col), cx))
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
            .child(
                div()
                    .w_full()
                    .h(px(3.0))
                    .rounded_full()
                    .bg(cx.theme().muted)
                    .child(div().w(gpui_kit::relative(bar_pct / 100.0)).h_full().rounded_full().bg(cat_col.opacity(0.86))),
            )
            .when(
                c.visible_secs > 0 || c.bg_audio_secs > 0 || c.active_secs > c.foreground_secs,
                |row| {
                    row.child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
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
                },
            )
            .when(is_editing, |row| {
                let auto_key = ctx_key.clone();
                row.child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .pt_1()
                        .child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).child(if is_overridden {
                            "Category (Custom):"
                        } else {
                            "Category:"
                        }))
                        .child({
                            let b = Button::new(("st-ctx-auto", row_id)).xsmall();
                            let b = if !is_overridden { b.primary() } else { b.outline() };
                            b.label("Auto").on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.cfg.wellbeing.context_overrides.remove(&auto_key);
                                this.save_and_apply(window, cx);
                            }))
                        })
                        .children(AppCategory::ALL.into_iter().enumerate().map(|(ci, choice)| {
                            let active = is_overridden && cat == choice;
                            let k = ctx_key.clone();
                            let b = Button::new(("st-ctx-cat", row_id * 32 + ci)).xsmall();
                            let b = if active { b.primary() } else { b.outline() };
                            b.label(choice.label()).on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.cfg.wellbeing.context_overrides.insert(k.clone(), choice);
                                this.save_and_apply(window, cx);
                            }))
                        }))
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
                )
            })
            .into_any_element()
    }
}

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
            .child(
                TabBar::new("st-scale")
                    .segmented()
                    .small()
                    .selected_index(scale_ix)
                    .on_click(cx.listener(move |this, ix: &usize, _, cx| {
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
                    }))
                    .child(Tab::new().label("Day"))
                    .child(Tab::new().label("Month"))
                    .child(Tab::new().label("Year"))
                    .child(Tab::new().label("All")),
            );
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
                                    .icon(IconName::SlidersHorizontal)
                                    .label("Rules")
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
                        && !self.cfg.wellbeing.category_overrides.contains_key(&a.key.to_ascii_lowercase())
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
                                    .child(Tab::new().label("Top Apps"))
                                    .child(Tab::new().label("Sites & Workspaces"))
                            )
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
                                .child(
                                    TabBar::new("st-app-state-filter")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(self.st_state_filter.min(4))
                                        .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                            this.st_state_filter = (*ix).min(4);
                                            this.st_apps_scroll.reset();
                                            cx.notify();
                                        }))
                                        .child(Tab::new().label("All apps"))
                                        .child(Tab::new().label("Focused"))
                                        .child(Tab::new().label("Background"))
                                        .child(Tab::new().label("Minimized"))
                                        .child(Tab::new().label("Visible split")),
                                )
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
                                let app_key_lower = a.key.to_ascii_lowercase();
                                let host_ctx_count = contexts_by_app_counts
                                    .get(&app_key_lower)
                                    .map(|(cnt, _)| *cnt)
                                    .unwrap_or(0);
                                let is_browser_host = AppCategory::classify(&a.key, &a.name) == AppCategory::Browsers;
                                let hover_bg = cx.theme().secondary_hover;
                                let mut sub_bits = Vec::new();
                                if a.visible_secs > 0 && self.st_state_filter != 4 {
                                    sub_bits.push(format!("{} split", format::duration_compact(a.visible_secs)));
                                }
                                if a.bg_work_secs > 0 && self.st_state_filter != 2 {
                                    sub_bits.push(format!("{} background", format::duration_compact(a.bg_work_secs)));
                                }
                                if a.minimized_secs > 0 && self.st_state_filter != 3 {
                                    sub_bits.push(format!("{} minimized", format::duration_compact(a.minimized_secs)));
                                }
                                if net_tot > 0 && vw >= 620.0 {
                                    sub_bits.push(format!("Net {}", format::bytes_with_unit(net_tot, dec)));
                                }
                                let sub_str = std::iter::once(cat.label()).chain(sub_bits.iter().map(String::as_str)).collect::<Vec<_>>().join(" · ");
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
                                v_flex()
                                    .id(("st-app-row", i)).flex_shrink_0()
                                    .px_2()
                                    .py_2()
                                    .gap_1()
                                    .rounded_md()
                                    .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                                    .hover(move |s| s.bg(hover_bg))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).w(px(24.)).flex_shrink_0().child(format!("#{:02}", i + 1)))
                                                    .child(div().flex_shrink_0().child(app_icon))
                                                    .child(div().min_w_0().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(display_name.clone()))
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
                                                    .child(div().text_xs().font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format!("{} {}", format::duration_secs(metric_secs), if self.st_state_filter != 0 { state_duration_label } else if a.active_secs > 0 { "focused" } else if row_engaged > 0 { "split / background" } else { "minimized" })))
                                                    .when(self.st_state_filter != 0, |row| {
                                                        row.child(meta_chip(&if share_pct > 0.0 && share_pct < 1.0 { "<1%".into() } else { format!("{share_pct:.0}%") }, None, cx))
                                                    })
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
                                                    .child(Button::new(("st-app-trend", i)).xsmall().outline()
                                                        .label("View trend")
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.load_st_app_series_async(app_key_drill.clone(), app_name_drill.clone(), cx);
                                                            let anchor = this.screen_trend_anchor.clone();
                                                            window.on_next_frame(move |window, cx| anchor.scroll_to(window, cx));
                                                        })))
                                                    .child(
                                                        Button::new(("st-app-act", i))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::ArrowUpRight)
                                                            .tooltip(format!("Inspect {} in Apps & Processes", display_name))
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                this.jump_to_activity_app(&app_filter, window, cx);
                                                            })),
                                                    ),
                                            ),
                                    )
                                    .when(!sub_str.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .w_full()
                                                .pl(px(52.))
                                                .text_size(px(10.5))
                                                .font_features(tabular_nums())
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(sub_str),
                                        )
                                    })
                                    .child(bar_el)
                            }));

                        p.child(
                            self.archive_list("screen-app-list", list_col, true, count > 6, cx),
                        )
                    })
            })
            .when(self.st_apps_tab == 1, |panel| {
                let any_filter_active = self.st_category_filter.is_some() || self.st_ctx_app_filter.is_some();
                let all_group_keys: Vec<String> = match self.st_ctx_group_mode {
                    1 => ctx_cat_groups.iter().map(|g| format!("cat:{}", g.category.key())).collect(),
                    2 => ctx_app_groups.iter().map(|g| format!("app:{}", g.group_key)).collect(),
                    _ => Vec::new(),
                };
                let all_collapsed = !all_group_keys.is_empty()
                    && all_group_keys.iter().all(|k| self.st_ctx_collapsed.contains(k));
                let uncat_ctx_count = active_contexts
                    .iter()
                    .filter(|c| self.cfg.wellbeing.category_for_context(&c.context, &c.app_key, &c.app_name) == AppCategory::Other)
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
                            .child(
                                TabBar::new("st-ctx-group-mode")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(self.st_ctx_group_mode.min(2))
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        this.st_ctx_group_mode = (*ix).min(2);
                                        this.st_apps_scroll.reset();
                                        cx.notify();
                                    }))
                                    .child(Tab::new().label("Top List"))
                                    .child(Tab::new().label("By Category"))
                                    .child(Tab::new().label("By App")),
                            )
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
                            .when(uncat_ctx_count > 0 && self.st_category_filter != Some(AppCategory::Other), |row| {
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
                            })
                            .when(all_group_keys.len() > 1, |row| {
                                let keys = all_group_keys.clone();
                                row.child(
                                    Button::new("st-ctx-collapse-all")
                                        .xsmall()
                                        .ghost()
                                        .label(if all_collapsed { "Expand all" } else { "Collapse all" })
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
                        let hourly_unrecorded = showing_hour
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
                                        .child(if hourly_unrecorded {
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
                            list_col = list_col.children(filtered_contexts.iter().copied().enumerate().map(|(i, c)| {
                                self.render_st_context_row(
                                    i,
                                    Some(i),
                                    c,
                                    true,
                                    true,
                                    filtered_total,
                                    filtered_total,
                                    i + 1 < count,
                                    hairline,
                                    is_dark,
                                    cx,
                                )
                            }));
                        }

                        p.child(
                            self.archive_list("screen-context-list", list_col, true, filtered_contexts.len() > 7, cx),
                        )
                    })
            });

        let app_inspector_panel: Option<AnyElement> =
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
                let max_day = days_30.iter().map(|(_, s, _, _)| *s).max().unwrap_or(1).max(1);
                let total_30d_secs: u64 = days_30.iter().map(|(_, s, _, _)| *s).sum();
                let total_30d_net: u64 = days_30.iter().map(|(_, _, rx, tx)| *rx + *tx).sum();
                let active_days = days_30.iter().filter(|(_, s, _, _)| *s > 0).count();
                let peak_day = days_30.iter().filter(|(_, s, _, _)| *s > 0).max_by_key(|(_, s, _, _)| *s).map(|(d, s, _, _)| (*d, *s));
                let sel_display = config::friendly_app_name(&sel_key, &sel_name);
                let auto_cat = AppCategory::classify(&sel_key, &sel_display);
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
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(format!("30-Day Trend · {sel_display}")))
                                    .child(meta_chip(&format!("{} – {}", start_day.format("%b %d, %Y"), end_day.format("%b %d, %Y")), None, cx))
                                    .child(meta_chip(&format!("Screen {}", format::duration_secs(total_30d_secs)), Some(cx.theme().primary), cx))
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
                                                this.push_nav_return("Screen Time", cx);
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
                                    .children(days_30.into_iter().enumerate().map(|(di, (d, secs, rx, tx))| {
                                        let bar_h = if secs > 0 {
                                            ((secs as f32 / max_day as f32) * 58.0).clamp(4.0, 58.0).round()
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
                    )
                    // Category Selector + Auto Reset (P24)
                    .child({
                        let view = cx.entity().downgrade();
                        let k_menu = override_key.clone();
                        let k_auto = override_key.clone();
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child("Category:"))
                            .child(meta_chip(
                                &if is_overridden {
                                    format!("{} (Custom)", current_cat.label())
                                } else {
                                    format!("{} (Automatic)", auto_cat.label())
                                },
                                Some(category_color(current_cat, is_dark)),
                                cx,
                            ))
                            .child(
                                Button::new("st-cat-menu")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::SlidersHorizontal)
                                    .label("Change category ▾")
                                    .dropdown_menu(move |menu, _, _| {
                                        let v_auto = view.clone();
                                        let k_a = k_menu.clone();
                                        let mut m = menu
                                            .label("App category override")
                                            .item(
                                                PopupMenuItem::new(format!("Use automatic category ({})", auto_cat.label()))
                                                    .checked(!is_overridden)
                                                    .on_click(move |_, window, cx| {
                                                        let k = k_a.clone();
                                                        let _ = v_auto.update(cx, |this, cx| {
                                                            this.cfg.wellbeing.category_overrides.remove(&k);
                                                            this.save_and_apply(window, cx);
                                                        });
                                                    }),
                                            )
                                            .separator();
                                        for cat in AppCategory::ALL {
                                            let v_cat = view.clone();
                                            let k_c = k_menu.clone();
                                            m = m.item(
                                                PopupMenuItem::new(cat.label())
                                                    .checked(is_overridden && current_cat == cat)
                                                    .on_click(move |_, window, cx| {
                                                        let k = k_c.clone();
                                                        let _ = v_cat.update(cx, |this, cx| {
                                                            this.cfg.wellbeing.category_overrides.insert(k, cat);
                                                            this.save_and_apply(window, cx);
                                                        });
                                                    }),
                                            );
                                        }
                                        m
                                    }),
                            )
                            .when(is_overridden, |row| {
                                row.child(
                                    Button::new("st-cat-reset-auto")
                                        .xsmall()
                                        .ghost()
                                        .label("Use automatic category")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.wellbeing.category_overrides.remove(&k_auto);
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
                    .into_any_element()
            });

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
                    .child(if vw >= 880.0 {
                        h_flex()
                            .w_full()
                            .items_stretch()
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
                    }),
            )
            .when(is_today || focus_active, |page| page.child(focus_card))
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
                            .child(
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(self.snap.screen.live_windows.iter().enumerate().map(|(wi, win)| {
                                        let badge_col = state_badge_color(win.state, cx);
                                        let app_icon = {
                                            let mut cache = self.icon_cache.borrow_mut();
                                            studio_app_icon(&mut cache, &win.app_key, &win.app_key, 16.0, cx)
                                        };
                                        let title = if win.context.is_empty() {
                                            win.app_name.clone()
                                        } else {
                                            format!("{} · {}", win.app_name, win.context)
                                        };
                                        let mut detail_parts = Vec::new();
                                        if win.audio_active {
                                            detail_parts.push("Audio".to_string());
                                        }
                                        if win.cpu_pct >= 2.0 {
                                            detail_parts.push(format!("CPU {:.0}%", win.cpu_pct));
                                        }
                                        if win.net_bps >= 1024.0 {
                                            detail_parts.push(format!("Network {}", format::speed_short_with_base(f64::from(win.net_bps), self.cfg.unit, dec)));
                                        }
                                        if win.session_secs > 0 {
                                            detail_parts.push(format!(
                                                "In this state for {}",
                                                format::duration_compact(u64::from(win.session_secs)),
                                            ));
                                        }
                                        let tile_w = if vw >= 920.0 {
                                            px(236.)
                                        } else if vw >= 580.0 {
                                            px(210.)
                                        } else {
                                            px(180.)
                                        };
                                        v_flex()
                                            .id(("st-live-win", wi))
                                            .min_w(tile_w)
                                            .flex_1()
                                            .px_2p5()
                                            .py_2()
                                            .gap_1()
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
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .justify_between()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .child(app_icon)
                                                            .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(title)),
                                                    )
                                                    .child(meta_chip(win.state.label(), Some(badge_col), cx)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_features(tabular_nums())
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(detail_parts.join(" · ")),
                                            )
                                    })),
                            ),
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
                            .child(
                                TabBar::new("st-chart-mode")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(self.st_chart_mode.min(2))
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        this.st_chart_mode = (*ix).min(2);
                                        cx.notify();
                                    }))
                                    .child(Tab::new().label("Background Work"))
                                    .child(Tab::new().label("Visible Split"))
                                    .child(Tab::new().label("AC vs Battery")),
                            ),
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
        let cal_card = if self.st_scale == HistScale::Month {
            let compact_cal = vw < 720.0;
            let dense_cal = vw < 480.0;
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
                                        d.cursor_pointer()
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

        if vw >= super::ARCHIVE_SPLIT_MIN_WIDTH {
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

#[cfg(test)]
mod tests {
    use super::{
        aggregate_smart_categories, compute_day_rhythm, compute_focus_score, filter_apps_by_state,
        group_contexts_by_app, group_contexts_by_category, normalize_and_merge_contexts,
        project_live_focus_rows, today_live_focus_delta,
    };
    use crate::HistScale;
    use chrono::NaiveDate;
    use omnimeter_core::config::{AppCategory, WellbeingConfig};
    use omnimeter_storage as tsdb;

    #[test]
    fn screen_time_live_delta_and_category_aggregation_work() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let db_today = ("2026-12-03".to_string(), 600, 120, 90, 45);
        let (da, db, dv, dbg) = today_live_focus_delta(true, 675, 135, 110, 65, &db_today, today);
        assert_eq!((da, db, dv, dbg), (75, 15, 20, 20));

        let rows = vec![tsdb::FocusPeriodRow {
            key: "14".into(),
            active_secs: 600,
            battery_secs: 120,
            visible_secs: 90,
            bg_work_secs: 45,
            ..Default::default()
        }];
        let (projected, inc) = project_live_focus_rows(&rows, HistScale::Day, today, today, 14, da, db, dv, dbg);
        assert!(inc);
        assert_eq!(projected[0].active_secs, 675);
        assert_eq!(projected[0].battery_secs, 135);
        assert_eq!(projected[0].visible_secs, 110);
        assert_eq!(projected[0].bg_work_secs, 65);
        assert_eq!(compute_day_rhythm(&projected), [0, 675, 0, 0]);

        let mut wb = WellbeingConfig::default();
        wb.category_overrides.insert("c:\\games\\custom.exe".into(), AppCategory::CodeDev);
        wb.context_overrides.insert("custom-docs.example".into(), AppCategory::AiResearch);
        let apps = vec![
            tsdb::AppFocusRow {
                key: r"C:\Apps\brave.exe".into(),
                name: "Brave".into(),
                active_secs: 400,
                visible_secs: 100,
                ..Default::default()
            },
            tsdb::AppFocusRow {
                key: r"C:\Games\custom.exe".into(),
                name: "Custom Tool".into(),
                active_secs: 250,
                bg_work_secs: 300,
                minimized_secs: 600,
                ..Default::default()
            },
        ];
        let contexts = vec![
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "YouTube".into(),
                active_secs: 200,
                foreground_secs: 200,
                ..Default::default()
            },
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "GitHub".into(),
                active_secs: 100,
                foreground_secs: 100,
                ..Default::default()
            },
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "custom-docs.example".into(),
                active_secs: 40,
                foreground_secs: 40,
                ..Default::default()
            },
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "Netflix".into(),
                active_secs: 120,
                bg_audio_secs: 240,
                ..Default::default()
            },
        ];
        let smart_cats = aggregate_smart_categories(&apps, &contexts, &wb);
        assert!(smart_cats.iter().any(|(c, secs, _)| *c == AppCategory::CodeDev && *secs == 350));
        assert!(smart_cats.iter().any(|(c, secs, _)| *c == AppCategory::Entertainment && *secs == 200));
        assert!(smart_cats.iter().any(|(c, secs, _)| *c == AppCategory::AiResearch && *secs == 40));
        assert!(smart_cats.iter().any(|(c, secs, _)| *c == AppCategory::Browsers && *secs == 60));

        let (score, deep, collab, leisure) = compute_focus_score(&smart_cats).unwrap();
        assert_eq!((deep, collab, leisure), (390, 60, 200));
        assert_eq!(score, 65);

        let noisy_ctxs = vec![
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "Episode 9 | Re:ANIME".into(),
                active_secs: 60,
                foreground_secs: 60,
                ..Default::default()
            },
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\brave.exe".into(),
                app_name: "Brave".into(),
                context: "Episode 1 | Re:ANIME".into(),
                active_secs: 15,
                foreground_secs: 15,
                ..Default::default()
            },
            tsdb::ContextFocusRow {
                app_key: r"C:\Apps\omnimeter-studio.exe".into(),
                app_name: "OmniMeter Studio".into(),
                context: "Screen Time".into(),
                active_secs: 300,
                foreground_secs: 300,
                ..Default::default()
            },
        ];
        let merged = normalize_and_merge_contexts(&noisy_ctxs, &wb);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].context, "Re:ANIME");
        assert_eq!(merged[0].active_secs, 75);

        let app_refs: Vec<&tsdb::AppFocusRow> = apps.iter().collect();
        let all_states = filter_apps_by_state(&app_refs, 0);
        assert_eq!(all_states[0].1, 400);
        assert_eq!(all_states[1].1, 250);
        let bg_only = filter_apps_by_state(&app_refs, 2);
        assert_eq!(bg_only.len(), 1);
        assert_eq!(bg_only[0].1, 300);
        assert_eq!(filter_apps_by_state(&app_refs, 4)[0].1, 100);
        let min_only = filter_apps_by_state(&app_refs, 3);
        assert_eq!(min_only.len(), 1);
        assert_eq!(min_only[0].1, 600);

        let ctx_refs: Vec<&tsdb::ContextFocusRow> = contexts.iter().collect();
        let cat_groups = group_contexts_by_category(&ctx_refs, &wb);
        assert_eq!(cat_groups.len(), 3);
        assert!(cat_groups[0]
            .items
            .iter()
            .any(|row| row.context == "Netflix" && row.foreground_secs == 0));
        assert_eq!(cat_groups[0].category, AppCategory::Entertainment);
        assert_eq!(cat_groups[0].total_secs, 200);
        assert_eq!(cat_groups[1].category, AppCategory::CodeDev);
        assert_eq!(cat_groups[1].total_secs, 100);
        assert_eq!(cat_groups[2].category, AppCategory::AiResearch);
        assert_eq!(cat_groups[2].total_secs, 40);

        let app_groups = group_contexts_by_app(&ctx_refs, &wb);
        assert_eq!(app_groups.len(), 1);
        assert_eq!(app_groups[0].app_name, "Brave Browser");
        assert_eq!(app_groups[0].total_secs, 340);
        assert_eq!(app_groups[0].items.len(), 4);
        assert_eq!(app_groups[0].items[0].context, "YouTube");
    }
}
