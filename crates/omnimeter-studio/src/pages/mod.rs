//! Studio page modules (`overview`, `activity`, `hardware`, `history`,
//! `diagnostics`, `designer`, `settings`) following the Architectural Hairline
//! Observatory & Grouped Rows design system.

pub(crate) mod activity;
pub(crate) mod designer;
pub(crate) mod diagnostics;
pub(crate) mod hardware;
pub(crate) mod history;
pub(crate) mod overview;
pub(crate) mod screentime;
pub(crate) mod settings;

use crate::brand::tabular_nums;
use crate::theme_engine::switch_active_color;
use chrono::Local;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, hsla, px, App, Div, ElementId, Hsla, ParentElement, Styled};
use omnimeter_core::config::AppCategory;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
    SIGDN_FILESYSPATH,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    General,
    Monitoring,
    Wellbeing,
    Quotas,
    Maintenance,
}

pub(super) fn category_color(cat: AppCategory, is_dark: bool) -> Hsla {
    hsla(cat.hue(), 0.72, if is_dark { 0.64 } else { 0.44 }, 1.0)
}

pub(super) fn studio_switch(id: impl Into<ElementId>, checked: bool, cx: &App) -> Switch {
    Switch::new(id)
        .checked(checked)
        .color(switch_active_color(cx))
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
        .text_size(px(12.))
        .line_height(px(16.))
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
                .text_size(px(14.))
                .line_height(px(20.))
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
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

pub(super) fn pick_open_restore_path() -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let base: IFileDialog = windows::core::Interface::cast(&dlg).ok()?;
        let _ = base.SetTitle(w!("Restore OmniMeter Backup"));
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

pub(super) const ARCHIVE_SPLIT_MIN_WIDTH: f32 = 900.0;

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
            row.child(Icon::new(ic).size(px(16.)).flex_shrink_0().text_color(cx.theme().primary))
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
    use gpui_kit::component::Sizable as _;
    use gpui_kit::component::button::{Button, ButtonVariants as _};
    use gpui_kit::component::popover::Popover;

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
                .text_size(px(12.))
                .line_height(px(18.))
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
                .text_size(px(12.))
                .line_height(px(18.))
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

pub(crate) fn chart_readout_slot(
    text: String,
    highlighted: bool,
    cx: &App,
) -> Div {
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
        div()
            .relative()
            .w_full()
            .child(
                div()
                    .id(id)
                    .w_full()
                    .when(bounded, |d| {
                        d.max_h(gpui_kit::px(424.))
                            .pr(gpui_kit::px(12.))
                            .track_scroll(handle)
                            .overflow_y_scroll()
                            .on_scroll(cx.listener(
                                move |this, ev: &gpui_kit::ScrollEvent, window, cx| {
                                    if !this.should_animate() {
                                        return;
                                    }
                                    let get_scroll: fn(
                                        &mut Self,
                                    )
                                        -> &mut crate::smooth_scroll::SmoothScroll = if screen {
                                        |view| &mut view.st_apps_scroll
                                    } else {
                                        |view| &mut view.hist_apps_scroll
                                    };
                                    let scroll = get_scroll(this);
                                    let offset = f32::from(scroll.handle.offset().y);
                                    let end = -f32::from(scroll.handle.max_offset().y).max(0.0);
                                    let delta =
                                        f32::from(ev.delta.pixel_delta(window.line_height()).y);
                                    if (delta < 0.0 && offset > end + 0.5)
                                        || (delta > 0.0 && offset < -0.5)
                                    {
                                        scroll.on_wheel(ev, window, cx, get_scroll);
                                    }
                                },
                            ))
                    })
                    .child(list),
            )
            .when(bounded, |d| {
                d.child(
                    div().absolute().inset_0().child(
                        Scrollbar::new(handle)
                            .id(format!("{id}-bar"))
                            .axis(ScrollbarAxis::Vertical)
                            .viewport_from_layout(),
                    ),
                )
            })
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
}
