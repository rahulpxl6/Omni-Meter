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
        .px_2p5()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border.opacity(0.75))
        .bg(cx.theme().muted)
        .text_center()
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

pub(super) fn settings_row(
    title: &str,
    desc: &str,
    control: gpui_kit::AnyElement,
    hairline: Option<gpui_kit::Hsla>,
    cx: &gpui_kit::App,
) -> Div {
    h_flex()
        .w_full()
        .px_4()
        .py_3()
        .justify_between()
        .items_center()
        .gap_4()
        .flex_wrap()
        .when_some(hairline, |row, col| row.border_b_1().border_color(col))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(160.))
                .gap_0p5()
                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).child(title.to_string()))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(desc.to_string())),
        )
        .child(h_flex().min_w_0().max_w_full().items_center().gap_2().child(control))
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
