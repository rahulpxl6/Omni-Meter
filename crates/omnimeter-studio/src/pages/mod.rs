//! Studio page modules (`overview`, `activity`, `hardware`, `history`,
//! `diagnostics`, `designer`, `settings`) following the Architectural Hairline
//! Observatory & Grouped Rows design system.

pub(crate) mod activity;
pub(crate) mod designer;
pub(crate) mod diagnostics;
pub(crate) mod guide;
pub(crate) mod hardware;
pub(crate) mod history;
pub(crate) mod overview;
pub(crate) mod screentime;
pub(crate) mod settings;

use crate::brand::tabular_nums;
use crate::theme_engine::switch_active_color;
use chrono::{Datelike, Local, NaiveDate};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, hsla, px, App, Div, ElementId, Hsla, ParentElement, Styled};
use omnimeter_core::config::AppCategory;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    General,
    Monitoring,
    Wellbeing,
    Quotas,
    Maintenance,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideSection {
    Setup,
    Atlas,
    Workflows,
    Shortcuts,
}

pub(super) fn category_color(cat: AppCategory, is_dark: bool) -> Hsla {
    hsla(cat.hue(), 0.72, if is_dark { 0.64 } else { 0.44 }, 1.0)
}

pub(super) fn custom_category_color(label: &str, is_dark: bool) -> Hsla {
    let mut h: u32 = 2_166_136_261;
    for b in label.trim().to_ascii_lowercase().bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    let hue = ((h % 360) as f32) / 360.0;
    hsla(hue, 0.68, if is_dark { 0.66 } else { 0.44 }, 1.0)
}

pub(super) fn inline_label_pill(
    label: &str,
    col: Hsla,
    _is_dark: bool,
    cx: &App,
) -> gpui_kit::AnyElement {
    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .px_1p5()
        .py(px(1.))
        .rounded_sm()
        .bg(col.opacity(0.11))
        .border_1()
        .border_color(col.opacity(0.24))
        .child(div().w(px(5.)).h(px(5.)).rounded_full().bg(col))
        .child(
            div()
                .text_size(px(10.))
                .font_medium()
                .text_color(cx.theme().foreground.opacity(0.88))
                .child(label.to_string()),
        )
        .into_any_element()
}

pub(super) fn inline_category_pill(
    cat: AppCategory,
    is_dark: bool,
    cx: &App,
) -> gpui_kit::AnyElement {
    inline_label_pill(cat.label(), category_color(cat, is_dark), is_dark, cx)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn ranked_entry_shell(
    id: (&'static str, usize),
    rank: Option<usize>,
    icon: Option<gpui_kit::AnyElement>,
    selected: bool,
    divider: bool,
    hover_bg: Hsla,
    hairline: Hsla,
    body: Div,
    cx: &App,
) -> gpui_kit::Stateful<Div> {
    let has_lead = rank.is_some() || icon.is_some();
    h_flex()
        .id(id)
        .flex_shrink_0()
        .w_full()
        .items_start()
        .px_2p5()
        .py_2()
        .gap_2p5()
        .rounded_md()
        .when(selected, |r| r.bg(cx.theme().primary.opacity(0.09)))
        .when(divider, |r| {
            r.border_b_1().border_color(hairline.opacity(0.55))
        })
        .hover(move |s| s.bg(hover_bg))
        .when(has_lead, |row| {
            row.child(
                h_flex()
                    .flex_shrink_0()
                    .h(px(22.))
                    .items_center()
                    .gap_2()
                    .when_some(rank, |lead, rk| {
                        lead.child(
                            div()
                                .w(px(28.))
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_features(tabular_nums())
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("#{:02}", rk + 1)),
                        )
                    })
                    .when_some(icon, |lead, ic| lead.child(div().flex_shrink_0().child(ic))),
            )
        })
        .child(body.flex_1().min_w_0())
}

pub(super) fn studio_switch(id: impl Into<ElementId>, checked: bool, cx: &App) -> Switch {
    Switch::new(id)
        .checked(checked)
        .color(switch_active_color(cx))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SegSize {
    XSmall,
    Small,
    Medium,
}

pub(crate) fn text_scale(cx: &App) -> f32 {
    (f32::from(cx.theme().font_size) / 16.0).clamp(1.0, 2.25)
}

pub(crate) fn eff_viewport_w(vw: f32, cx: &App) -> f32 {
    vw / text_scale(cx)
}

pub(crate) fn page_shortcut_label(pg: omnimeter_ipc::shm::StudioPage) -> &'static str {
    use omnimeter_ipc::shm::StudioPage;
    match pg {
        StudioPage::Overview => "Ctrl+1",
        StudioPage::Activity => "Ctrl+2",
        StudioPage::Hardware => "Ctrl+3",
        StudioPage::History => "Ctrl+4",
        StudioPage::Diagnostics => "Ctrl+5",
        StudioPage::Designer => "Ctrl+6",
        StudioPage::Settings => "Ctrl+7",
        StudioPage::ScreenTime => "Ctrl+8",
        StudioPage::Guide => "Ctrl+9",
    }
}

pub(super) fn segmented_tabs<I, S>(
    id: &'static str,
    selected_index: usize,
    size: SegSize,
    labels: I,
    on_select: impl Fn(&usize, &mut gpui_kit::Window, &mut App) + 'static,
    cx: &App,
) -> gpui_kit::AnyElement
where
    I: IntoIterator<Item = S>,
    S: Into<gpui_kit::SharedString>,
{
    use gpui_kit::component::Sizable as _;
    let labels: Vec<gpui_kit::SharedString> = labels.into_iter().map(Into::into).collect();
    if text_scale(cx) < 1.35 {
        let mut bar = gpui_kit::component::tab::TabBar::new(id)
            .segmented()
            .map(|t| match size {
                SegSize::XSmall => t.xsmall(),
                SegSize::Small => t.small(),
                SegSize::Medium => t,
            })
            .selected_index(selected_index)
            .on_click(on_select);
        for lbl in labels {
            bar = bar.child(gpui_kit::component::tab::Tab::new().label(lbl));
        }
        return bar.into_any_element();
    }
    let focus_ring = cx.theme().ring;
    let on_select = std::rc::Rc::new(on_select);
    h_flex()
        .id(gpui_kit::SharedString::from(format!("{id}-list")))
        .role(gpui_kit::Role::TabList)
        .flex_wrap()
        .gap_1()
        .p(px(2.))
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted)
        .children(labels.into_iter().enumerate().map(move |(ix, lbl)| {
            let active = ix == selected_index;
            let cb = on_select.clone();
            let hover_bg = if active {
                cx.theme().primary.opacity(0.20)
            } else {
                cx.theme().secondary_hover
            };
            div()
                .id((id, ix))
                .role(gpui_kit::Role::Tab)
                .aria_label(lbl.clone())
                .aria_selected(active)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.border_color(focus_ring))
                .cursor_pointer()
                .px_2p5()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if active {
                    cx.theme().primary.opacity(0.55)
                } else {
                    gpui_kit::Hsla::transparent_black()
                })
                .bg(if active {
                    cx.theme().primary.opacity(0.14)
                } else {
                    gpui_kit::Hsla::transparent_black()
                })
                .hover(move |s| s.bg(hover_bg))
                .on_key_down({
                    let cb = cb.clone();
                    move |ev: &gpui_kit::KeyDownEvent, window, cx| {
                        if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                            cb(&ix, window, cx);
                            cx.stop_propagation();
                        }
                    }
                })
                .on_click(move |_, window, cx| cb(&ix, window, cx))
                .child(
                    div()
                        .map(|d| match size {
                            SegSize::XSmall => d.text_xs(),
                            SegSize::Small | SegSize::Medium => d.text_sm(),
                        })
                        .when(active, |d| {
                            d.font_semibold().text_color(cx.theme().foreground)
                        })
                        .when(!active, |d| {
                            d.font_medium().text_color(cx.theme().muted_foreground)
                        })
                        .whitespace_nowrap()
                        .child(lbl),
                )
        }))
        .into_any_element()
}

pub(super) fn stepper_value_badge(text: impl Into<String>, cx: &App) -> Div {
    div()
        .min_w(px(54.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .px_2p5()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border.opacity(0.75))
        .bg(cx.theme().muted)
        .text_right()
        .text_xs()
        .font_features(tabular_nums())
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(text.into())
}

pub(super) fn hex_hsla(rgb: u32) -> gpui_kit::Hsla {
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
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-5 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < 1e-5 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    hsla(h, s, l, 1.0)
}

pub(super) const COMPACT_PAGE_MAX_WIDTH: f32 = 620.0;

/// Truncates a string in the middle on UTF-8 character boundaries (useful for file paths and long IDs).
pub(crate) fn truncate_middle(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars || max_chars < 5 {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let head = keep / 2;
    let tail = keep - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(total - tail).collect();
    format!("{start}…{end}")
}

/// Shared responsive settings row: moves the entire control group underneath the label
/// below the compact width threshold (`< 620 px`).
pub(super) fn settings_row_for(
    vw: f32,
    title: &str,
    desc: &str,
    control: gpui_kit::AnyElement,
    hairline: Option<gpui_kit::Hsla>,
    cx: &gpui_kit::App,
) -> Div {
    let text_col = v_flex()
        .min_w(px(200.))
        .gap_0p5()
        .child(
            div()
                .text_sm()
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(desc.to_string()),
        );
    if vw < COMPACT_PAGE_MAX_WIDTH {
        v_flex()
            .w_full()
            .px_4()
            .py_3()
            .gap_2p5()
            .when_some(hairline, |row, col| row.border_b_1().border_color(col))
            .child(text_col.w_full())
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(control),
            )
    } else {
        h_flex()
            .w_full()
            .px_4()
            .py_3()
            .justify_between()
            .items_center()
            .gap_4()
            .flex_wrap()
            .when_some(hairline, |row, col| row.border_b_1().border_color(col))
            .child(text_col.flex_1())
            .child(
                h_flex()
                    .min_w_0()
                    .max_w_full()
                    .items_center()
                    .justify_end()
                    .child(control),
            )
    }
}

fn pick_save_path(
    title: PCWSTR,
    default_ext: PCWSTR,
    default_name: &str,
    filter_name: PCWSTR,
    filter_spec: PCWSTR,
) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(title);
        let _ = base.SetDefaultExtension(default_ext);
        let default_name = windows::core::HSTRING::from(default_name);
        let _ = base.SetFileName(&default_name);
        let filters = [COMDLG_FILTERSPEC {
            pszName: filter_name,
            pszSpec: filter_spec,
        }];
        let _ = base.SetFileTypes(&filters);
        let _ = base.SetOptions(FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT);
        let owner = GetActiveWindow();
        if base.Show(owner).is_err() {
            return None;
        }
        let item = base.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        s.map(PathBuf::from)
    }
}

pub(super) fn pick_save_backup_path() -> Option<PathBuf> {
    let default_name = format!("omnimeter-backup-{}.db", Local::now().format("%Y%m%d"));
    pick_save_path(
        w!("Backup OmniMeter History Database"),
        w!("db"),
        &default_name,
        w!("SQLite History Database (*.db)"),
        w!("*.db"),
    )
}

pub(super) fn pick_save_encrypted_backup_path() -> Option<PathBuf> {
    let default_name = format!("omnimeter-backup-{}.ombak", Local::now().format("%Y%m%d"));
    pick_save_path(
        w!("Save Encrypted OmniMeter Backup"),
        w!("ombak"),
        &default_name,
        w!("Encrypted OmniMeter Backup (*.ombak)"),
        w!("*.ombak"),
    )
}

pub(super) fn pick_folder(title: PCWSTR) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(title);
        let _ = base.SetOptions(FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS | FOS_PATHMUSTEXIST);
        let owner = GetActiveWindow();
        if base.Show(owner).is_err() {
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

pub(super) fn pick_save_json_path(default_name: &str) -> Option<PathBuf> {
    pick_save_path(
        w!("Export OmniMeter Screen Time"),
        w!("json"),
        default_name,
        w!("JSON (*.json)"),
        w!("*.json"),
    )
}

pub(super) fn pick_save_csv_path(default_name: &str) -> Option<PathBuf> {
    pick_save_path(
        w!("Export OmniMeter CSV Report"),
        w!("csv"),
        default_name,
        w!("Comma-Separated Values (*.csv)"),
        w!("*.csv"),
    )
}

fn pick_open_path(title: PCWSTR, filter_name: PCWSTR, filter_spec: PCWSTR) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(title);
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: filter_name,
                pszSpec: filter_spec,
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All Files (*.*)"),
                pszSpec: w!("*.*"),
            },
        ];
        let _ = base.SetFileTypes(&filters);
        let _ = base.SetOptions(FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
        let owner = GetActiveWindow();
        if base.Show(owner).is_err() {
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

pub(super) fn pick_open_restore_path() -> Option<PathBuf> {
    pick_open_path(
        w!("Restore OmniMeter Backup"),
        w!("OmniMeter Backups (*.db;*.ombak;*.omnibak)"),
        w!("*.db;*.ombak;*.omnibak"),
    )
}

pub(super) fn pick_open_csv_path() -> Option<PathBuf> {
    pick_open_path(
        w!("Import Windows SRUM CSV Report"),
        w!("Comma-Separated Values (*.csv)"),
        w!("*.csv"),
    )
}

pub(super) const ARCHIVE_SPLIT_MIN_WIDTH: f32 = 1040.0;

pub(super) struct CalendarCellInfo {
    pub day: u32,
    pub value: u64,
    pub recorded: bool,
    pub is_future: bool,
    pub is_today: bool,
    pub is_peak: bool,
    pub short_label: String,
    pub tooltip: String,
}

/// Shared section heading using the 15/22 semibold scale with an optional aligned 16 px icon.
pub(crate) fn section_heading(
    icon: Option<gpui_kit::assets::IconName>,
    title: impl Into<gpui_kit::SharedString>,
    cx: &App,
) -> Div {
    use gpui_kit::component::Icon;

    h_flex()
        .items_center()
        .gap_2()
        .when_some(icon, |row, ic| {
            row.child(
                Icon::new(ic)
                    .size(px(16.))
                    .flex_shrink_0()
                    .text_color(cx.theme().primary),
            )
        })
        .child(
            div()
                .min_w_0()
                .text_size(px(15.))
                .line_height(px(22.))
                .font_semibold()
                .text_color(cx.theme().foreground)
                .child(title.into()),
        )
}

pub(crate) fn archive_heading(
    icon: gpui_kit::assets::IconName,
    title: impl Into<gpui_kit::SharedString>,
    cx: &App,
) -> Div {
    section_heading(Some(icon), title, cx)
}

/// Focusable disclosure popover for definitions and technical explanations (keyboard Enter/Escape safe).
pub(crate) fn info_popover(
    id: &'static str,
    trigger_label: &'static str,
    access_label: &'static str,
    body: String,
    cx: &App,
) -> gpui_kit::component::popover::Popover {
    use gpui_kit::component::button::{Button, ButtonVariants as _};
    use gpui_kit::component::popover::Popover;
    use gpui_kit::component::Sizable as _;

    let _ = cx;
    Popover::new(id)
        .trigger(
            Button::new(format!("{id}-trigger"))
                .small()
                .ghost()
                .icon(gpui_kit::assets::IconName::Info)
                .label(trigger_label)
                .accessibility_label(access_label),
        )
        .content(move |_, _, cx| {
            div()
                .max_w(px(268.))
                .text_xs()
                .text_color(cx.theme().popover_foreground)
                .child(body.clone())
        })
}

/// Shared key-value definition row with clean label/value contrast and optional monospace technical string.
pub(crate) fn kv_row(
    label: &str,
    value: impl Into<String>,
    mono: bool,
    hairline: Option<Hsla>,
    cx: &App,
) -> Div {
    let val_str = value.into();
    h_flex()
        .w_full()
        .justify_between()
        .items_start()
        .flex_wrap()
        .gap_2()
        .py_1p5()
        .when_some(hairline, |r, c| r.border_b_1().border_color(c))
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .flex_shrink_0()
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(120.))
                .text_right()
                .text_size(px(12.))
                .line_height(px(18.))
                .font_medium()
                .text_color(cx.theme().foreground)
                .map(|d| {
                    if mono {
                        d.font_family(cx.theme().mono_font_family.clone())
                    } else {
                        d
                    }
                })
                .child(val_str),
        )
}

pub(crate) fn step_chart_focus(cur: Option<usize>, key: &str, len: usize) -> Option<Option<usize>> {
    if len == 0 {
        return matches!(key, "escape").then_some(None);
    }
    match key {
        "left" => Some(Some(cur.map(|i| i.saturating_sub(1)).unwrap_or(len - 1))),
        "right" => Some(Some(cur.map(|i| (i + 1).min(len - 1)).unwrap_or(0))),
        "home" => Some(Some(0)),
        "end" => Some(Some(len - 1)),
        "escape" => Some(None),
        _ => None,
    }
}

pub(crate) fn chart_readout_slot(text: String, highlighted: bool, cx: &App) -> Div {
    h_flex()
        .w_full()
        .min_h(px(20.))
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_features(crate::brand::tabular_nums())
                .text_color(if highlighted {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .child(text),
        )
}

impl crate::OmniStudio {
    pub(crate) fn archive_list(
        &self,
        id: &'static str,
        list: impl gpui_kit::IntoElement,
        screen: bool,
        bounded: bool,
        cx: &gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
        use gpui_kit::{InteractiveElement, ParentElement, StatefulInteractiveElement, Styled};
        let handle = if screen {
            &self.st_apps_scroll.handle
        } else {
            &self.hist_apps_scroll.handle
        };
        let get_scroll: fn(&mut Self) -> &mut crate::smooth_scroll::SmoothScroll = if screen {
            |view| &mut view.st_apps_scroll
        } else {
            |view| &mut view.hist_apps_scroll
        };
        div()
            .id(format!("{id}-wrap"))
            .relative()
            .w_full()
            .when(bounded, |wrap| {
                wrap.on_scroll(
                    cx.listener(move |this, ev: &gpui_kit::ScrollEvent, window, cx| {
                        let animate = this.should_animate();
                        get_scroll(this).on_wheel_locked(ev, window, cx, animate, get_scroll);
                    }),
                )
            })
            .child(
                div()
                    .id(id)
                    .w_full()
                    .px_4()
                    .pb_4()
                    .when(bounded, |d| {
                        d.max_h(gpui_kit::px(424.))
                            .pr(gpui_kit::px(22.))
                            .track_scroll(handle)
                            .overflow_y_scroll()
                            .restrict_scroll_to_axis()
                            .on_scroll(cx.listener(
                                move |this, ev: &gpui_kit::ScrollEvent, window, cx| {
                                    let animate = this.should_animate();
                                    get_scroll(this)
                                        .on_wheel_locked(ev, window, cx, animate, get_scroll);
                                },
                            ))
                    })
                    .child(list),
            )
            .when(bounded, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom(gpui_kit::px(6.))
                        .left_0()
                        .right(gpui_kit::px(4.))
                        .child(
                            Scrollbar::new(handle)
                                .id(format!("{id}-bar"))
                                .axis(ScrollbarAxis::Vertical)
                                .viewport_from_layout(),
                        ),
                )
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_month_calendar(
        &self,
        id_prefix: &'static str,
        anchor: NaiveDate,
        weeks: Vec<Vec<Option<CalendarCellInfo>>>,
        summary_chips: Vec<(String, Option<Hsla>)>,
        max_value: u64,
        compact: bool,
        dense: bool,
        screen_time: bool,
        hairline: Hsla,
        cx: &Context<Self>,
    ) -> Div {
        use gpui_kit::assets::IconName;
        use gpui_kit::component::tooltip::Tooltip;
        use gpui_kit::Role;

        let cal_gap = px(if dense {
            2.5
        } else if compact {
            3.5
        } else {
            6.0
        });
        let tile_h = px(if dense {
            48.0
        } else if compact {
            52.0
        } else {
            58.0
        });
        let y = anchor.year();
        let m = anchor.month();
        let max_denom = max_value.max(1) as f32;

        crate::hairline_panel(cx)
            .min_w_0()
            .p(if dense { px(12.) } else { px(16.) })
            .gap_3()
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .pb_2p5()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(archive_heading(
                                IconName::CalendarDays,
                                anchor.format("%B %Y").to_string(),
                                cx,
                            ))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .text_size(px(10.5))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(div().child("Less"))
                                    .children([0.08f32, 0.16, 0.24, 0.32, 0.40].into_iter().map(
                                        |op| {
                                            div()
                                                .w(px(10.))
                                                .h(px(10.))
                                                .rounded_sm()
                                                .border_1()
                                                .border_color(cx.theme().primary.opacity(0.24))
                                                .bg(cx.theme().primary.opacity(op))
                                        },
                                    ))
                                    .child(div().child("More")),
                            ),
                    )
                    .when(!summary_chips.is_empty(), |hdr| {
                        hdr.child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .children(
                                    summary_chips.into_iter().map(|(label, accent)| {
                                        crate::meta_chip(&label, accent, cx)
                                    }),
                                ),
                        )
                    }),
            )
            .child(
                h_flex().gap(cal_gap).children(
                    ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"]
                        .into_iter()
                        .map(|d| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_center()
                                .text_size(px(10.5))
                                .font_semibold()
                                .text_color(cx.theme().muted_foreground)
                                .child(if dense { &d[..1] } else { d })
                        }),
                ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(cal_gap)
                    .children(weeks.into_iter().map(|wk| {
                        h_flex().gap(cal_gap).children(wk.into_iter().map(|slot| {
                            if let Some(cell) = slot {
                                let day = cell.day;
                                let intensity = (cell.value as f32 / max_denom).clamp(0.0, 1.0);
                                let tile_bg =
                                    if cell.is_future {
                                        cx.theme().secondary.opacity(0.28)
                                    } else if cell.value > 0 {
                                        let alpha = (0.10 + intensity * 0.26)
                                            .max(if cell.is_today { 0.16 } else { 0.10 });
                                        cx.theme().primary.opacity(alpha)
                                    } else if cell.is_today {
                                        cx.theme().primary.opacity(0.08)
                                    } else {
                                        cx.theme().secondary.opacity(0.55)
                                    };
                                let border_col = if cell.is_today {
                                    cx.theme().primary
                                } else if cell.is_peak && cell.value > 0 {
                                    cx.theme().chart_3.opacity(0.75)
                                } else if cell.value > 0 {
                                    cx.theme().primary.opacity(0.28)
                                } else if cell.is_future {
                                    hairline.opacity(0.32)
                                } else {
                                    hairline.opacity(0.55)
                                };
                                let day_col = if cell.is_today {
                                    cx.theme().primary
                                } else if cell.value > 0 {
                                    cx.theme().foreground
                                } else {
                                    cx.theme().muted_foreground
                                };
                                let tip = cell.tooltip;
                                let ring = cx.theme().ring;

                                div()
                                    .id((id_prefix, day as usize))
                                    .when(cell.is_future, |d| d.opacity(0.38))
                                    .when(!cell.is_future, |d| {
                                        let tip_aria = tip.clone();
                                        d.role(Role::Button)
                                            .when(!tip_aria.is_empty(), |el| {
                                                el.aria_label(tip_aria)
                                            })
                                            .cursor_pointer()
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible(move |s| s.border_color(ring))
                                            .hover(|s| {
                                                s.border_color(cx.theme().foreground.opacity(0.45))
                                            })
                                            .on_key_down(cx.listener(
                                                move |this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                                                    if matches!(
                                                        ev.keystroke.key.as_str(),
                                                        "enter" | "space"
                                                    ) {
                                                        if let Some(target) =
                                                            NaiveDate::from_ymd_opt(y, m, day)
                                                        {
                                                            if screen_time {
                                                                this.select_screentime_day(
                                                                    target, cx,
                                                                );
                                                            } else {
                                                                this.select_history_day(target, cx);
                                                            }
                                                            cx.stop_propagation();
                                                        }
                                                    }
                                                },
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(target) =
                                                    NaiveDate::from_ymd_opt(y, m, day)
                                                {
                                                    if screen_time {
                                                        this.select_screentime_day(target, cx);
                                                    } else {
                                                        this.select_history_day(target, cx);
                                                    }
                                                }
                                            }))
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .h(tile_h)
                                    .p(if dense {
                                        px(3.)
                                    } else if compact {
                                        px(4.)
                                    } else {
                                        px(7.)
                                    })
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(border_col)
                                    .bg(tile_bg)
                                    .when(!tip.is_empty(), |d| {
                                        d.tooltip(move |w, cx| {
                                            Tooltip::new(tip.clone()).build(w, cx)
                                        })
                                    })
                                    .child(
                                        v_flex()
                                            .justify_between()
                                            .size_full()
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .justify_between()
                                                    .items_center()
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .font_features(tabular_nums())
                                                            .when(
                                                                cell.is_today
                                                                    || cell.is_peak
                                                                    || cell.value > 0,
                                                                |d| d.font_semibold(),
                                                            )
                                                            .when(
                                                                !(cell.is_today
                                                                    || cell.is_peak
                                                                    || cell.value > 0),
                                                                |d| d.font_medium(),
                                                            )
                                                            .text_color(day_col)
                                                            .child(day.to_string()),
                                                    )
                                                    .when(cell.is_today, |d| {
                                                        d.child(
                                                            div()
                                                                .w(px(5.))
                                                                .h(px(5.))
                                                                .rounded_full()
                                                                .bg(cx.theme().primary),
                                                        )
                                                    })
                                                    .when(
                                                        !cell.is_today
                                                            && cell.is_peak
                                                            && cell.value > 0,
                                                        |d| {
                                                            d.child(
                                                                div()
                                                                    .w(px(5.))
                                                                    .h(px(5.))
                                                                    .rounded_full()
                                                                    .bg(cx.theme().chart_3),
                                                            )
                                                        },
                                                    ),
                                            )
                                            .when(cell.value > 0, |c| {
                                                c.child(
                                                    div()
                                                        .w_full()
                                                        .text_size(if dense {
                                                            px(9.0)
                                                        } else if compact {
                                                            px(10.0)
                                                        } else {
                                                            px(11.)
                                                        })
                                                        .font_features(tabular_nums())
                                                        .font_semibold()
                                                        .text_color(cx.theme().foreground)
                                                        .truncate()
                                                        .child(cell.short_label),
                                                )
                                            })
                                            .when(
                                                cell.value == 0 && cell.recorded && !cell.is_future,
                                                |c| {
                                                    c.child(
                                                        div()
                                                            .w(px(4.))
                                                            .h(px(4.))
                                                            .rounded_full()
                                                            .bg(cx
                                                                .theme()
                                                                .muted_foreground
                                                                .opacity(0.35)),
                                                    )
                                                },
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                div().flex_1().min_w_0().h(tile_h).into_any_element()
                            }
                        }))
                    })),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(cx.theme().muted_foreground)
                    .child("Click any recorded day or press Enter to drill into hourly detail"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{step_chart_focus, truncate_middle};

    #[test]
    fn step_chart_focus_moves_and_clamps() {
        assert_eq!(step_chart_focus(None, "right", 5), Some(Some(0)));
        assert_eq!(step_chart_focus(None, "left", 5), Some(Some(4)));
        assert_eq!(step_chart_focus(Some(4), "right", 5), Some(Some(4)));
        assert_eq!(step_chart_focus(Some(0), "left", 5), Some(Some(0)));
        assert_eq!(step_chart_focus(Some(2), "home", 5), Some(Some(0)));
        assert_eq!(step_chart_focus(Some(2), "end", 5), Some(Some(4)));
        assert_eq!(step_chart_focus(Some(2), "escape", 5), Some(None));
        assert_eq!(step_chart_focus(Some(2), "a", 5), None);
        assert_eq!(step_chart_focus(None, "right", 0), None);
    }

    #[test]
    fn truncate_middle_handles_ascii_and_multibyte_safely() {
        assert_eq!(truncate_middle("short.exe", 20), "short.exe");
        assert_eq!(
            truncate_middle(r"C:\Users\Developer\AppData\Local\Programs\App\app.exe", 21),
            "C:\\Users\\D…pp\\app.exe"
        );
        let cjk = "C:\\ユーザー\\文档\\長いファイル名.exe";
        let shortened = truncate_middle(cjk, 15);
        assert!(shortened.chars().count() == 15 && shortened.contains('…'));
    }

    #[test]
    fn page_shortcut_labels_match_switch_tab_order() {
        use super::page_shortcut_label;
        use omnimeter_ipc::shm::StudioPage;
        assert_eq!(page_shortcut_label(StudioPage::Overview), "Ctrl+1");
        assert_eq!(page_shortcut_label(StudioPage::Activity), "Ctrl+2");
        assert_eq!(page_shortcut_label(StudioPage::Hardware), "Ctrl+3");
        assert_eq!(page_shortcut_label(StudioPage::History), "Ctrl+4");
        assert_eq!(page_shortcut_label(StudioPage::Diagnostics), "Ctrl+5");
        assert_eq!(page_shortcut_label(StudioPage::Designer), "Ctrl+6");
        assert_eq!(page_shortcut_label(StudioPage::Settings), "Ctrl+7");
        assert_eq!(page_shortcut_label(StudioPage::ScreenTime), "Ctrl+8");
        assert_eq!(page_shortcut_label(StudioPage::Guide), "Ctrl+9");
    }
}
