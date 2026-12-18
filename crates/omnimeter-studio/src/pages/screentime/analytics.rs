use crate::{HistScale, OmniStudio};
use chrono::{Datelike, NaiveDate};
use gpui_kit::component::ActiveTheme;
use gpui_kit::{Context, Hsla};
use omnimeter_core::config::{self, AppCategory, ProductivityTier};
use omnimeter_core::format;
use omnimeter_ipc::shm::AppActivityState;
use omnimeter_storage as tsdb;
use std::collections::{BTreeMap, HashMap};

pub(crate) fn state_badge_color(state: AppActivityState, cx: &Context<OmniStudio>) -> Hsla {
    match state {
        AppActivityState::Foreground => cx.theme().primary,
        AppActivityState::VisibleSplit => cx.theme().chart_2,
        AppActivityState::BgAudio => cx.theme().green,
        AppActivityState::BgWorking => cx.theme().yellow,
        AppActivityState::Minimized | AppActivityState::BgOpen => cx.theme().muted_foreground,
    }
}

pub(crate) fn format_period_bucket(
    scale: HistScale,
    anchor: NaiveDate,
    key: &str,
    use_24h: bool,
) -> (String, String) {
    let _ = anchor;
    match scale {
        HistScale::Day => {
            if let Ok(h) = key.parse::<u32>() {
                return (
                    format::clock_hour_short(h, use_24h),
                    format::clock_hour_range(h, use_24h),
                );
            }
            (key.to_string(), key.to_string())
        }
        HistScale::Month => {
            if let Ok(d) = NaiveDate::parse_from_str(key, "%Y-%m-%d") {
                return (
                    d.format("%-d").to_string(),
                    d.format("%a, %b %-d, %Y").to_string(),
                );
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

pub(crate) struct FocusBarPoint {
    pub(crate) label: String,
    pub(crate) full_period: String,
    pub(crate) ac_secs: u64,
    pub(crate) battery_secs: u64,
    pub(crate) focused_secs: u64,
    pub(crate) visible_secs: u64,
    pub(crate) bg_work_secs: u64,
    pub(crate) extra: String,
}

pub(crate) fn today_live_focus_delta(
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
pub(crate) fn project_live_focus_rows(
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

pub(crate) fn aggregate_smart_categories(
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
        let has_override = wb.has_category_override(&app.key);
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CategoryDisplayRow {
    pub(crate) label: String,
    pub(crate) built_in: Option<AppCategory>,
    pub(crate) secs: u64,
    pub(crate) count: usize,
}

pub(crate) fn aggregate_display_categories(
    apps: &[tsdb::AppFocusRow],
    contexts: &[tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<CategoryDisplayRow> {
    let mut ctx_by_app: HashMap<String, Vec<(String, Option<AppCategory>, u64)>> = HashMap::new();
    if wb.smart_context_categories && !contexts.is_empty() {
        for c in contexts {
            if c.foreground_secs == 0 {
                continue;
            }
            if let Some((_, custom_lbl)) = wb.custom_category_for_context(&c.context) {
                ctx_by_app
                    .entry(c.app_key.to_ascii_lowercase())
                    .or_default()
                    .push((custom_lbl, None, c.foreground_secs));
            } else {
                let cat = wb.category_for_context(&c.context, &c.app_key, &c.app_name);
                ctx_by_app
                    .entry(c.app_key.to_ascii_lowercase())
                    .or_default()
                    .push((cat.label().to_string(), Some(cat), c.foreground_secs));
            }
        }
    }

    let mut totals: BTreeMap<String, (Option<AppCategory>, u64, usize)> = BTreeMap::new();
    for app in apps {
        if app.active_secs == 0 {
            continue;
        }
        let low_key = app.key.to_ascii_lowercase();
        let has_override = wb.has_any_app_override(&app.key);
        let base_cat = wb.category_for(&app.key, &app.name);
        if wb.smart_context_categories && !has_override && base_cat == AppCategory::Browsers {
            if let Some(entries) = ctx_by_app.get(&low_key) {
                let ctx_sum: u64 = entries.iter().map(|(_, _, s)| *s).sum();
                if ctx_sum > 0 {
                    let budget = app.active_secs;
                    let mut by_lbl: BTreeMap<String, (Option<AppCategory>, u64)> = BTreeMap::new();
                    let mut used = 0u64;
                    for (lbl, built_in, secs) in entries {
                        let scaled = if ctx_sum > budget {
                            (u128::from(*secs) * u128::from(budget) / u128::from(ctx_sum)) as u64
                        } else {
                            *secs
                        };
                        if scaled > 0 {
                            let entry = by_lbl.entry(lbl.clone()).or_insert((*built_in, 0));
                            entry.1 = entry.1.saturating_add(scaled);
                            used = used.saturating_add(scaled);
                        }
                    }
                    let remainder = budget.saturating_sub(used);
                    if remainder > 0 {
                        let b_lbl = AppCategory::Browsers.label().to_string();
                        let entry = by_lbl
                            .entry(b_lbl)
                            .or_insert((Some(AppCategory::Browsers), 0));
                        entry.1 = entry.1.saturating_add(remainder);
                    }
                    for (lbl, (built_in, secs)) in by_lbl {
                        let agg = totals.entry(lbl).or_insert((built_in, 0, 0));
                        agg.1 = agg.1.saturating_add(secs);
                        agg.2 += 1;
                    }
                    continue;
                }
            }
        }
        if let Some(custom_lbl) = wb.custom_category_for_app(&app.key) {
            let agg = totals.entry(custom_lbl.to_string()).or_insert((None, 0, 0));
            agg.1 = agg.1.saturating_add(app.active_secs);
            agg.2 += 1;
        } else {
            let agg = totals
                .entry(base_cat.label().to_string())
                .or_insert((Some(base_cat), 0, 0));
            agg.1 = agg.1.saturating_add(app.active_secs);
            agg.2 += 1;
        }
    }

    let mut out: Vec<CategoryDisplayRow> = totals
        .into_iter()
        .map(|(label, (built_in, secs, count))| CategoryDisplayRow {
            label,
            built_in,
            secs,
            count,
        })
        .collect();
    out.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| a.label.cmp(&b.label)));
    out
}

pub(crate) fn compute_focus_score(
    cats: &[(AppCategory, u64, usize)],
) -> Option<(u32, u64, u64, u64)> {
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

pub(crate) fn compute_day_rhythm(rows: &[tsdb::FocusPeriodRow]) -> [u64; 4] {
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

pub(crate) fn filter_apps_by_state<'a>(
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
                        if bg > 0 {
                            bg
                        } else {
                            a.minimized_secs
                        }
                    }
                }
            };
            (metric > 0).then_some((a, metric))
        })
        .collect();
    rows.sort_by(|(a, ma), (b, mb)| {
        mb.cmp(ma)
            .then_with(|| {
                let ea = a
                    .active_secs
                    .saturating_add(a.visible_secs)
                    .saturating_add(a.bg_work_secs);
                let eb = b
                    .active_secs
                    .saturating_add(b.visible_secs)
                    .saturating_add(b.bg_work_secs);
                eb.cmp(&ea)
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub(crate) fn normalize_and_merge_contexts(
    raw: &[tsdb::ContextFocusRow],
    wb: &config::WellbeingConfig,
) -> Vec<tsdb::ContextFocusRow> {
    let mut merged: HashMap<(String, String), tsdb::ContextFocusRow> =
        HashMap::with_capacity(raw.len());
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
pub(crate) struct ContextCategoryGroup<'a> {
    pub(crate) category: AppCategory,
    pub(crate) total_secs: u64,
    pub(crate) items: Vec<&'a tsdb::ContextFocusRow>,
}

#[derive(Clone, Debug)]
pub(crate) struct ContextAppGroup<'a> {
    pub(crate) group_key: String,
    pub(crate) app_key: String,
    pub(crate) app_name: String,
    pub(crate) app_file: String,
    pub(crate) app_cat: AppCategory,
    pub(crate) total_secs: u64,
    pub(crate) items: Vec<&'a tsdb::ContextFocusRow>,
}

pub(crate) fn group_contexts_by_category<'a>(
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

pub(crate) fn group_contexts_by_app<'a>(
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
            app_name: config::friendly_app_name_nonblocking(&c.app_key, &c.app_name),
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
            g.app_cat = if wb.has_category_override(&g.app_key) {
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

#[cfg(test)]
mod tests {
    use super::{
        aggregate_display_categories, aggregate_smart_categories, compute_day_rhythm,
        compute_focus_score, filter_apps_by_state, group_contexts_by_app,
        group_contexts_by_category, normalize_and_merge_contexts, project_live_focus_rows,
        today_live_focus_delta,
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
        let (projected, inc) =
            project_live_focus_rows(&rows, HistScale::Day, today, today, 14, da, db, dv, dbg);
        assert!(inc);
        assert_eq!(projected[0].active_secs, 675);
        assert_eq!(projected[0].battery_secs, 135);
        assert_eq!(projected[0].visible_secs, 110);
        assert_eq!(projected[0].bg_work_secs, 65);
        assert_eq!(compute_day_rhythm(&projected), [0, 675, 0, 0]);

        let mut wb = WellbeingConfig::default();
        wb.category_overrides
            .insert("c:\\games\\custom.exe".into(), AppCategory::CodeDev);
        wb.context_overrides
            .insert("custom-docs.example".into(), AppCategory::AiResearch);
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
        assert!(smart_cats
            .iter()
            .any(|(c, secs, _)| *c == AppCategory::CodeDev && *secs == 350));
        assert!(smart_cats
            .iter()
            .any(|(c, secs, _)| *c == AppCategory::Entertainment && *secs == 200));
        assert!(smart_cats
            .iter()
            .any(|(c, secs, _)| *c == AppCategory::AiResearch && *secs == 40));
        assert!(smart_cats
            .iter()
            .any(|(c, secs, _)| *c == AppCategory::Browsers && *secs == 60));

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

        let mut wb_custom = WellbeingConfig::default();
        wb_custom
            .custom_app_categories
            .insert(r"c:\games\custom.exe".into(), "Side Hustle".into());
        wb_custom
            .custom_context_categories
            .insert("github".into(), "Open Source".into());
        let custom_rows = aggregate_display_categories(&apps, &contexts, &wb_custom);
        assert!(custom_rows
            .iter()
            .any(|r| r.label == "Side Hustle" && r.built_in.is_none() && r.secs == 250));
        assert!(custom_rows
            .iter()
            .any(|r| r.label == "Open Source" && r.built_in.is_none() && r.secs == 100));
        assert!(custom_rows
            .iter()
            .any(|r| r.label == AppCategory::Entertainment.label()
                && r.built_in == Some(AppCategory::Entertainment)
                && r.secs == 200));
    }
}
