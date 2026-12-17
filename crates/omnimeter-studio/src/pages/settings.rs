use super::{
    pick_folder, pick_open_restore_path, pick_save_backup_path, pick_save_encrypted_backup_path,
    section_heading, segmented_tabs, settings_row_for, stepper_value_badge, studio_switch, SegSize,
    SettingsSection,
};
use crate::brand::{tabular_nums, temp_accent, usage_accent};
use crate::{
    hairline_panel, meta_chip, page_header_for, page_spacing, OmniStudio, STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, TimeZone};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, Context, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{
    self, BarShows, ClockFormat, Config, ExportFormat, LimitAction, MetricChip, OperatingMode,
    OsdCorner, OsdShortcut, PaletteShortcut, PaletteSizeMode, TrayIconMode, MB,
};
use omnimeter_core::format::{self, UnitMode};
use omnimeter_core::limits;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::shm::StudioPage;
use omnimeter_storage as tsdb;

fn friendly_alert_kind(kind: &str) -> String {
    match kind.trim().to_ascii_lowercase().as_str() {
        "eye_rest" => "Eye Rest".into(),
        "focus_done" => "Focus Done".into(),
        "bedtime" => "Wind-Down".into(),
        "screen_limit" => "Daily Cap".into(),
        "app_limit" => "App Limit".into(),
        "category_limit" => "Category Budget".into(),
        "auto_backup" => "Auto Backup".into(),
        "auto_export" => "Auto Export".into(),
        "quota" => "Data Quota".into(),
        "app_hourly" => "App Spike".into(),
        "battery_high" | "battery_low" => "Battery".into(),
        "cpu" | "cpu_high" | "cpu_sustained" => "High CPU".into(),
        "cpu_temp" => "CPU Temp".into(),
        "gpu" | "gpu_temp" => "GPU Temp".into(),
        "nvme" | "nvme_temp" => "NVMe Temp".into(),
        "ping" | "latency" => "Latency".into(),
        other => other
            .split('_')
            .filter(|s| !s.is_empty())
            .map(|w| {
                let mut ch = w.chars();
                match ch.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn row_match(query: &str, title: &str, desc: &str, tags: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let hay = format!("{title} {desc} {tags}").to_ascii_lowercase();
    query.split_whitespace().all(|tok| hay.contains(tok))
}

fn push_settings_row(
    rows: &mut Vec<gpui_kit::AnyElement>,
    query: &str,
    title: &str,
    desc: &str,
    tags: &str,
    make: impl FnOnce() -> gpui_kit::AnyElement,
) {
    if row_match(query, title, desc, tags) {
        rows.push(make());
    }
}

fn clear_saved_history(titles_only: bool) -> Result<(), String> {
    match control::send_command(&ControlCommand::ClearHistory { titles_only }) {
        Ok(reply) if reply.ok => Ok(()),
        Ok(reply) => Err(reply.message),
        Err(err) if err.starts_with("agent pipe unreachable:") && err.contains("0x80070002") => {
            tsdb::clear_history_offline(&config::db_path(), titles_only).map_err(|e| e.to_string())
        }
        Err(err) => Err(err),
    }
}

fn next_monthly_reset_label(month_starts: u32) -> String {
    let today = chrono::Local::now().date_naive();
    let day = month_starts.clamp(1, 28);
    let target = if today.day() < day {
        chrono::NaiveDate::from_ymd_opt(today.year(), today.month(), day)
    } else if today.month() == 12 {
        chrono::NaiveDate::from_ymd_opt(today.year() + 1, 1, day)
    } else {
        chrono::NaiveDate::from_ymd_opt(today.year(), today.month() + 1, day)
    }
    .unwrap_or(today);
    target.format("%b %d, %Y").to_string()
}

impl OmniStudio {
    pub(crate) fn refresh_quota_usage(&mut self, cx: &mut Context<Self>) {
        self.quota_checked = Some(std::time::Instant::now());
        if !self.cfg.limits.any() {
            self.quota_usage.clear();
            return;
        }
        if self.quota_busy {
            return;
        }
        self.quota_busy = true;
        let limits_cfg = self.cfg.limits.clone();
        let active_rule = limits_cfg
            .active_network_quota(&self.snap.wifi_ssid, &self.snap.iface_name)
            .cloned();
        let net_key = if !self.snap.network_key.trim().is_empty() {
            self.snap.network_key.trim().to_owned()
        } else if !self.snap.wifi_ssid.trim().is_empty() {
            self.snap.wifi_ssid.trim().to_owned()
        } else {
            self.snap.iface_name.trim().to_owned()
        };
        let net_live = (
            self.snap.net_today_rx,
            self.snap.net_today_tx,
            self.snap.net_month_rx,
            self.snap.net_month_tx,
        );
        cx.spawn(async move |view, cx| {
            let usage = cx
                .background_spawn(async move {
                    let Ok(db) = tsdb::open_readonly(&config::db_path()) else {
                        return None;
                    };
                    let d = Local::now().date_naive();
                    let day_k = tsdb::day_key(d);
                    let today = tsdb::day_totals(&db, &day_k);
                    let week = tsdb::sum_days(&db, &tsdb::day_key(limits::week_start(d)), &day_k);
                    let month = tsdb::sum_days(
                        &db,
                        &tsdb::day_key(limits::month_start(d, limits_cfg.month_starts)),
                        &day_k,
                    );
                    if let Some(nq) = active_rule {
                        let rday = if nq.renewal_day > 0 {
                            nq.renewal_day
                        } else {
                            limits_cfg.month_starts
                        }
                        .clamp(1, 28);
                        let p_start = tsdb::day_key(limits::month_start(d, rday));
                        let (nd_rx, nd_tx) =
                            tsdb::network_totals_for_range(&db, &net_key, &day_k, &day_k);
                        let (nm_rx, nm_tx) =
                            tsdb::network_totals_for_range(&db, &net_key, &p_start, &day_k);
                        let eff_nd = (nd_rx.max(net_live.0), nd_tx.max(net_live.1));
                        let eff_nm = (nm_rx.max(net_live.2), nm_tx.max(net_live.3));
                        let mut out =
                            limits::network_rule_usages(&limits_cfg, &nq, d, eff_nd, eff_nm);
                        for gu in limits::usages(
                            &limits_cfg,
                            d,
                            today,
                            (week.0 + today.0, week.1 + today.1),
                            (month.0 + today.0, month.1 + today.1),
                        ) {
                            if !out.iter().any(|u| u.period == gu.period) {
                                out.push(gu);
                            }
                        }
                        Some(out)
                    } else {
                        Some(limits::usages(
                            &limits_cfg,
                            d,
                            today,
                            (week.0 + today.0, week.1 + today.1),
                            (month.0 + today.0, month.1 + today.1),
                        ))
                    }
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.quota_busy = false;
                if let Some(usage) = usage {
                    this.quota_usage = usage;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_settings(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let hk_status = if self.snap.is_fresh() {
            self.snap.latest().map_or(0, |s| s.hotkey_status)
        } else {
            0
        };
        let pal_hk_conflict = self.cfg.palette_shortcut != PaletteShortcut::Off
            && (hk_status & omnimeter_ipc::shm::HOTKEY_PALETTE_UNAVAILABLE) != 0;
        let osd_hk_conflict = self.cfg.osd_shortcut != OsdShortcut::Off
            && (hk_status & omnimeter_ipc::shm::HOTKEY_OSD_UNAVAILABLE) != 0;
        let search_raw = self.settings_search_input.read(cx).value().to_string();
        let search_q = search_raw.trim().to_ascii_lowercase();
        let searching = !search_q.is_empty();

        let mut general_rows: Vec<gpui_kit::AnyElement> = Vec::new();
        if searching || self.settings_section == SettingsSection::General {
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Global Privacy Pause",
                "Immediately pause window titles, website tracking, and per-app network or Screen Time attribution",
                "privacy pause incognito stealth mask",
                || {
                    settings_row_for(
                        vw,
                        "Global Privacy Pause",
                        "Immediately pause window titles, website tracking, and per-app history attribution (aggregate CPU/RAM/network totals stay live).",
                        studio_switch("set-privacy-pause", self.cfg.privacy_pause, cx)
                            .accessibility_label("Global Privacy Pause")
                            .label(if self.cfg.privacy_pause { "Paused" } else { "Off" })
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.privacy_pause = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Start with Windows",
                "Launch OmniMeter background agent automatically when signing in",
                "autostart login boot windows",
                || {
                    settings_row_for(
                        vw,
                        "Start with Windows",
                        "Launch OmniMeter background agent automatically when signing in",
                        studio_switch("set-autostart", self.cfg.start_with_windows, cx)
                            .accessibility_label("Start OmniMeter at sign-in")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.start_with_windows = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Keep Pill running on Studio close",
                "When disabled, closing Studio cleanly shuts down Agent, Pill, and HUD together",
                "background pill close exit",
                || {
                    settings_row_for(
                        vw,
                        "Keep Pill running on Studio close",
                        "When disabled, closing Studio cleanly shuts down Agent, Pill, and HUD together",
                        studio_switch("set-keep-bg", self.cfg.keep_background_on_close, cx)
                            .accessibility_label("Keep Pill running after Studio closes")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.keep_background_on_close = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Show System Tray Icon",
                "Display OmniMeter quick-menu icon inside the Windows notification area",
                "tray icon notification area",
                || {
                    settings_row_for(
                        vw,
                        "Show System Tray Icon",
                        "Display OmniMeter quick-menu icon inside the Windows notification area",
                        studio_switch("set-tray-icon", self.cfg.show_tray_icon, cx)
                            .accessibility_label("Show System Tray icon")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_tray_icon = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Tray Icon Display",
                self.cfg.tray_icon_mode.description(),
                "tray icon meter live cpu load network bandwidth bars static brand",
                || {
                    settings_row_for(
                        vw,
                        "Tray Icon Display",
                        self.cfg.tray_icon_mode.description(),
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children(TrayIconMode::ALL.into_iter().map(|mode| {
                                let active = self.cfg.tray_icon_mode == mode;
                                Button::new(format!("set-tray-mode-{mode:?}"))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(mode.label())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.tray_icon_mode = mode;
                                        if mode != TrayIconMode::Static {
                                            this.cfg.show_tray_icon = true;
                                        }
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Display Speed Units",
                "Switch between Bytes/s and Bits/s Mbps",
                "units speed mbps mb/s bits bytes",
                || {
                    settings_row_for(
                        vw,
                        "Display Speed Units",
                        &format!(
                            "Example at the current settings: {}",
                            format::speed_with_base(
                                1_234_567.0,
                                self.cfg.unit,
                                self.cfg.decimals,
                                self.cfg.limits.decimal_gb
                            )
                        ),
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Button::new("unit-bytes")
                                    .small()
                                    .when(self.cfg.unit == UnitMode::Bytes, |b| b.primary())
                                    .when(self.cfg.unit != UnitMode::Bytes, |b| b.outline())
                                    .label(if self.cfg.limits.decimal_gb {
                                        "Bytes (MB/s)"
                                    } else {
                                        "Bytes (MiB/s)"
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bytes;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("unit-bits")
                                    .small()
                                    .when(self.cfg.unit == UnitMode::Bits, |b| b.primary())
                                    .when(self.cfg.unit != UnitMode::Bits, |b| b.outline())
                                    .label("Bits (Mbps)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bits;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Data & Capacity Units",
                "Use decimal GB (1000^3) or binary GiB (1024^3)",
                "units gb gib si binary decimal capacity",
                || {
                    settings_row_for(
                        vw,
                        "Data & Capacity Units",
                        &format!(
                            "Use decimal GB (1000³) or binary GiB (1024³) everywhere · Example: {}",
                            format::bytes_with_unit(1_500_000_000, self.cfg.limits.decimal_gb)
                        ),
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Button::new("gen-unit-gb")
                                    .small()
                                    .when(self.cfg.limits.decimal_gb, |b| b.primary())
                                    .when(!self.cfg.limits.decimal_gb, |b| b.outline())
                                    .label("GB (1000³)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = true;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("gen-unit-gib")
                                    .small()
                                    .when(!self.cfg.limits.decimal_gb, |b| b.primary())
                                    .when(self.cfg.limits.decimal_gb, |b| b.outline())
                                    .label("GiB (1024³)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = false;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Speed precision",
                "Choose decimal precision for throughput speeds",
                "decimals rounding precision",
                || {
                    settings_row_for(
                        vw,
                        "Speed precision",
                        &format!(
                            "Choose how many decimal places speed readings display · Example: {}",
                            format::speed_with_base(
                                12_345_678.0,
                                self.cfg.unit,
                                self.cfg.decimals,
                                self.cfg.limits.decimal_gb
                            )
                        ),
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children(
                                [
                                    (format::Decimals::Auto, "Auto"),
                                    (format::Decimals::One, "1 decimal"),
                                    (format::Decimals::Two, "2 decimals"),
                                ]
                                .into_iter()
                                .map(|(precision, label)| {
                                    Button::new(format!("speed-precision-{precision:?}"))
                                        .small()
                                        .when(self.cfg.decimals == precision, |b| b.primary())
                                        .when(self.cfg.decimals != precision, |b| b.outline())
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.decimals = precision;
                                            this.save_and_apply(window, cx);
                                        }))
                                }),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Time format",
                "Switch 12-hour vs 24-hour clock format",
                "clock 12h 24h am pm time format",
                || {
                    settings_row_for(
                        vw,
                        "Time format",
                        &format!(
                            "Preview {} · applies across Live Monitor, History, Screen Time, Alerts, and Preview (System is {}).",
                            format::clock_hour_point(14, self.cfg.use_24h_clock()),
                            if omnimeter_core::sys::windows_uses_24h() { "24-hour" } else { "12-hour" }
                        ),
                        h_flex().gap_1p5().flex_wrap().children(ClockFormat::ALL.into_iter().map(|fmt| {
                            Button::new(format!("clock-fmt-{fmt:?}")).small()
                                .when(self.cfg.clock_format == fmt, |b| b.primary())
                                .when(self.cfg.clock_format != fmt, |b| b.outline())
                                .label(fmt.label())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.clock_format = fmt;
                                    this.save_and_apply(window, cx);
                                }))
                        })).into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Global Command Palette shortcut",
                "Configure global HUD hotkey",
                "hotkey shortcut command palette hud ctrl+k ctrl+alt+space",
                || {
                    settings_row_for(
                        vw,
                        "Global Command Palette shortcut",
                        &if pal_hk_conflict {
                            format!(
                                "Registration conflict: {} could not be registered because another app already owns it. Choose Ctrl+Alt+Space or Ctrl+Shift+Space.",
                                self.cfg.palette_shortcut.label()
                            )
                        } else if self.cfg.palette_shortcut == PaletteShortcut::AltSpace {
                            "Alt+Space may conflict with the Windows window system menu — Ctrl+Alt+Space or Ctrl+Shift+Space recommended.".to_string()
                        } else {
                            "Open the palette from any app. Ctrl+K also works inside Studio.".to_string()
                        },
                        h_flex().gap_1p5().flex_wrap().children([
                            PaletteShortcut::CtrlAltSpace, PaletteShortcut::CtrlShiftSpace,
                            PaletteShortcut::AltSpace, PaletteShortcut::Off,
                        ].into_iter().map(|shortcut| {
                            Button::new(format!("palette-shortcut-{shortcut:?}")).small()
                                .when(self.cfg.palette_shortcut == shortcut, |b| b.primary())
                                .when(self.cfg.palette_shortcut != shortcut, |b| b.outline())
                                .label(shortcut.label())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.palette_shortcut = shortcut;
                                    this.save_and_apply(window, cx);
                                }))
                        })).into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Command Palette size",
                "Switch between Compact, Classic, or Custom dimensions",
                "hud dimensions width height palette",
                || {
                    settings_row_for(
                        vw,
                        "Command Palette size",
                        "Switch between Compact (548×528), Classic (710×580), or Custom dimensions.",
                        h_flex().gap_1p5().flex_wrap().items_center().children([
                            PaletteSizeMode::Compact,
                            PaletteSizeMode::Classic,
                            PaletteSizeMode::Custom,
                        ].into_iter().map(|mode| {
                            Button::new(format!("palette-size-{mode:?}")).small()
                                .when(self.cfg.palette_size == mode, |b| b.primary())
                                .when(self.cfg.palette_size != mode, |b| b.outline())
                                .label(mode.label())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.palette_size = mode;
                                    this.save_and_apply(window, cx);
                                }))
                        }))
                        .child(
                            Button::new("palette-size-preview")
                                .ghost()
                                .small()
                                .icon(IconName::AppWindow)
                                .label("Preview")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_palette(cx);
                                })),
                        )
                        .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if self.cfg.palette_size == PaletteSizeMode::Custom || searching {
                push_settings_row(
                    &mut general_rows,
                    &search_q,
                    "Custom Palette dimensions",
                    "Adjust custom width and height",
                    "hud dimensions custom",
                    || {
                        settings_row_for(
                            vw,
                            "Custom Palette dimensions",
                            "Adjust custom width (420–1080 px) and height (360–860 px).",
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("W"),
                                        )
                                        .child(
                                            Button::new("pal-w-dec")
                                                .small()
                                                .outline()
                                                .accessibility_label("Decrease palette width")
                                                .label("−")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width = this
                                                        .cfg
                                                        .palette_custom_width
                                                        .saturating_sub(20)
                                                        .max(420);
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .child(stepper_value_badge(
                                            format!("{} px", self.cfg.palette_custom_width),
                                            cx,
                                        ))
                                        .child(
                                            Button::new("pal-w-inc")
                                                .small()
                                                .outline()
                                                .accessibility_label("Increase palette width")
                                                .label("+")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width =
                                                        (this.cfg.palette_custom_width + 20)
                                                            .min(1080);
                                                    this.save_and_apply(window, cx);
                                                })),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("H"),
                                        )
                                        .child(
                                            Button::new("pal-h-dec")
                                                .small()
                                                .outline()
                                                .accessibility_label("Decrease palette height")
                                                .label("−")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height = this
                                                        .cfg
                                                        .palette_custom_height
                                                        .saturating_sub(20)
                                                        .max(360);
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .child(stepper_value_badge(
                                            format!("{} px", self.cfg.palette_custom_height),
                                            cx,
                                        ))
                                        .child(
                                            Button::new("pal-h-inc")
                                                .small()
                                                .outline()
                                                .accessibility_label("Increase palette height")
                                                .label("+")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height =
                                                        (this.cfg.palette_custom_height + 20)
                                                            .min(860);
                                                    this.save_and_apply(window, cx);
                                                })),
                                        ),
                                )
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        )
                        .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Background texture",
                "Add a fine grain to Studio and dark floating pills",
                "dither grain texture theme",
                || {
                    settings_row_for(
                        vw,
                        "Background texture",
                        "Add a fine grain to Studio and dark floating pills.",
                        studio_switch("set-dither-fx", self.cfg.dither_fx, cx)
                            .accessibility_label("Background texture")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.dither_fx = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Animate changes",
                "Ease pill speeds and Studio transitions",
                "animations motion reduced motion",
                || {
                    settings_row_for(
                        vw,
                        "Animate changes",
                        "Ease pill network speeds and hover effects, and animate Studio panels. The pill respects Windows animation settings.",
                        studio_switch("set-anim", self.cfg.animations, cx)
                            .accessibility_label("Animate transitions")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.animations = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Workspace Density",
                "Switch between Pro and Simple workspace views",
                "density basic simple pro advanced",
                || {
                    settings_row_for(
                        vw,
                        "Workspace Density",
                        "Simple streamlines everyday monitoring and hides technical sensor tables and raw retention controls.",
                        h_flex().gap_1p5().flex_wrap().children([
                            (true, "Simple"),
                            (false, "Pro"),
                        ].into_iter().map(|(basic, lbl)| {
                            let active = self.cfg.studio_basic_mode == basic;
                            Button::new(if basic { "gen-density-basic" } else { "gen-density-adv" })
                                .small()
                                .when(active, |b| b.primary())
                                .when(!active, |b| b.outline())
                                .label(lbl)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.studio_basic_mode = basic;
                                    this.save_and_apply(window, cx);
                                }))
                        })).into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut general_rows,
                &search_q,
                "Telemetry Operating Mode",
                self.cfg.operating_mode.description(),
                "eco balanced gaming diagnostic sampling polling",
                || {
                    settings_row_for(
                        vw,
                        "Telemetry Operating Mode",
                        self.cfg.operating_mode.description(),
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children(OperatingMode::ALL.into_iter().map(|mode| {
                                let active = self.cfg.operating_mode == mode;
                                Button::new(format!("gen-opmode-{mode:?}"))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(mode.label())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.operating_mode = mode;
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .into_any_element(),
                        None,
                        cx,
                    )
                    .into_any_element()
                },
            );
        }

        // Section 1: General & Windows Integration
        let mut page = v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
                "Manage display, monitoring, data limits and history",
                IconName::Settings,
                "Preferences",
                {
                    let compact_tabs = super::eff_viewport_w(vw, cx) < 430.0;
                    segmented_tabs(
                        "preference-sections",
                        self.settings_section as usize,
                        if compact_tabs {
                            SegSize::XSmall
                        } else {
                            SegSize::Small
                        },
                        [
                            "General",
                            "Monitoring",
                            "Wellbeing",
                            if compact_tabs {
                                "Limits"
                            } else {
                                "Data limits"
                            },
                            "Maintenance",
                        ],
                        cx.listener(|this, ix: &usize, window, cx| {
                            let sections = [
                                SettingsSection::General,
                                SettingsSection::Monitoring,
                                SettingsSection::Wellbeing,
                                SettingsSection::Quotas,
                                SettingsSection::Maintenance,
                            ];
                            if let Some(&section) = sections.get(*ix) {
                                this.settings_section = section;
                                this.settings_search_input
                                    .update(cx, |s, cx| s.set_value("", window, cx));
                                this.confirm_clear_history = false;
                                this.confirm_reset_defaults = false;
                                this.confirm_clear_alerts = false;
                                this.confirm_reset_db_dir = false;
                                if section == SettingsSection::Quotas {
                                    this.refresh_quota_usage(cx);
                                }
                                if section == SettingsSection::Monitoring
                                    && !this.alert_events_loaded
                                {
                                    this.load_alert_events_async(cx);
                                }
                                if section == SettingsSection::Maintenance {
                                    this.refresh_maintenance_meta_async(cx);
                                }
                                cx.notify();
                            }
                        }),
                        cx,
                    )
                },
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div().flex_1().min_w(px(220.)).child(
                            Input::new(&self.settings_search_input)
                                .small()
                                .aria_label("Search all Preferences"),
                        ),
                    )
                    .when(self.cfg.studio_basic_mode && !searching, |row| {
                        row.child(
                            Button::new("set-toggle-adv")
                                .small()
                                .when(self.settings_show_advanced, |b| b.primary())
                                .when(!self.settings_show_advanced, |b| b.outline())
                                .label(if self.settings_show_advanced {
                                    "Hide Advanced Settings"
                                } else {
                                    "Show Advanced Settings"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings_show_advanced = !this.settings_show_advanced;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(searching, |row| {
                        row.child(meta_chip(
                            &format!("Filtering all 5 sections · \"{search_q}\""),
                            Some(cx.theme().primary),
                            cx,
                        ))
                        .child(
                            Button::new("set-search-clear")
                                .xsmall()
                                .ghost()
                                .icon(IconName::X)
                                .label("Clear")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_search_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                })),
                        )
                    }),
            );
        let mut total_search_matches = general_rows.len();
        if !general_rows.is_empty() {
            page = page.child(
                v_flex()
                    .gap_2()
                    .child(section_heading(
                        None,
                        if searching {
                            "General · Startup and appearance"
                        } else {
                            "Startup and appearance"
                        },
                        cx,
                    ))
                    .child(hairline_panel(cx).overflow_hidden().children(general_rows)),
            );
        }
        // Section 2: Sensors & Alerts
        if searching || self.settings_section == SettingsSection::Monitoring {
            let mut mon_rows: Vec<gpui_kit::AnyElement> = Vec::new();
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Desktop performance overlay",
                "Show a separate click-through Gaming OSD overlay",
                "osd gaming overlay fps",
                || {
                    settings_row_for(
                        vw,
                        "Desktop performance overlay",
                        "Show a separate click-through Gaming OSD overlay in the selected screen corner.",
                        studio_switch("toggle-osd", self.cfg.show_osd, cx)
                            .accessibility_label("Show desktop performance overlay")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_osd = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Auto-show OSD in fullscreen & games",
                "Automatically display the Gaming OSD over fullscreen apps",
                "osd auto fullscreen games",
                || {
                    settings_row_for(
                        vw,
                        "Auto-show OSD in fullscreen & games",
                        "Automatically display the Gaming OSD over fullscreen apps or active Gaming processes even when manual toggle is off.",
                        studio_switch("osd-auto-fs", self.cfg.osd_auto_fullscreen, cx)
                            .accessibility_label("Auto-show Gaming OSD in fullscreen and games")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.osd_auto_fullscreen = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if self.cfg.show_osd || self.cfg.osd_auto_fullscreen || searching {
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Overlay screen corner",
                    "Choose where the Gaming OSD anchors",
                    "osd corner position top bottom left right",
                    || {
                        div()
                            .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| {
                                el.opacity(0.55)
                            })
                            .child(settings_row_for(
                                vw,
                                "Overlay screen corner",
                                "Choose where the Gaming OSD anchors on the active monitor.",
                                h_flex()
                                    .gap_1p5()
                                    .flex_wrap()
                                    .children(
                                        [
                                            (OsdCorner::TopLeft, "Top-Left"),
                                            (OsdCorner::TopRight, "Top-Right"),
                                            (OsdCorner::BottomLeft, "Bottom-Left"),
                                            (OsdCorner::BottomRight, "Bottom-Right"),
                                        ]
                                        .into_iter()
                                        .map(
                                            |(corner, label)| {
                                                let active = self.cfg.osd_corner == corner;
                                                let osd_active = self.cfg.show_osd
                                                    || self.cfg.osd_auto_fullscreen;
                                                Button::new(format!("osd-corner-{corner:?}"))
                                                    .small()
                                                    .disabled(!osd_active)
                                                    .when(active, |b| b.primary())
                                                    .when(!active, |b| b.outline())
                                                    .label(label)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.cfg.osd_corner = corner;
                                                            this.save_and_apply(window, cx);
                                                        },
                                                    ))
                                            },
                                        ),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .into_any_element()
                    },
                );
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Overlay metrics",
                    "Select metrics shown in Gaming OSD",
                    "osd chips cpu gpu ram network ping disk battery screen time",
                    || {
                        div()
                        .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| el.opacity(0.55))
                        .child(settings_row_for(
                            vw,
                            "Overlay metrics",
                            "Select which metrics appear in the Gaming OSD (at least one required).",
                            h_flex()
                                .gap_1p5()
                                .flex_wrap()
                                .children([
                                    (MetricChip::Cpu, "CPU"),
                                    (MetricChip::Gpu, "GPU"),
                                    (MetricChip::Ram, "RAM"),
                                    (MetricChip::Net, "Network"),
                                    (MetricChip::Ping, "Ping"),
                                    (MetricChip::Disk, "Disk"),
                                    (MetricChip::Battery, "Battery"),
                                    (MetricChip::Focus, "Screen Time"),
                                ].into_iter().filter(|(chip, _)| {
                                    *chip != MetricChip::Battery
                                        || !self.is_desktop_ac_pc()
                                        || self.cfg.osd_chips.contains(&MetricChip::Battery)
                                }).map(|(chip, label)| {
                                    let selected = self.cfg.osd_chips.contains(&chip);
                                    let osd_active = self.cfg.show_osd || self.cfg.osd_auto_fullscreen;
                                    Button::new(format!("osd-chip-{}", chip.key()))
                                        .small()
                                        .disabled(!osd_active || (selected && self.cfg.osd_chips.len() <= 1))
                                        .when(selected, |b| b.primary())
                                        .when(!selected, |b| b.outline())
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(pos) = this.cfg.osd_chips.iter().position(|&c| c == chip) {
                                                if this.cfg.osd_chips.len() > 1 {
                                                    this.cfg.osd_chips.remove(pos);
                                                }
                                            } else {
                                                this.cfg.osd_chips.push(chip);
                                            }
                                            this.save_and_apply(window, cx);
                                        }))
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        ))
                        .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Overlay hotkey & present rate",
                "Toggle Gaming OSD shortcut and DXGI Present FPS",
                "osd hotkey shortcut fps present dxgi",
                || {
                    settings_row_for(
                        vw,
                        "Overlay hotkey & present rate",
                        &if osd_hk_conflict {
                            format!(
                                "Registration conflict: {} could not be registered because another app already owns it. Choose another hotkey or Off.",
                                self.cfg.osd_shortcut.label()
                            )
                        } else {
                            "Toggle the Gaming OSD globally and show foreground DXGI Present calls per second when available.".to_string()
                        },
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .children([
                                OsdShortcut::CtrlAltO,
                                OsdShortcut::CtrlShiftO,
                                OsdShortcut::Off,
                            ].into_iter().map(|sc| {
                                let active = self.cfg.osd_shortcut == sc;
                                Button::new(format!("osd-sc-{sc:?}"))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(sc.label())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.osd_shortcut = sc;
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .child(
                                div()
                                    .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| el.opacity(0.55))
                                    .child(
                                        studio_switch("osd-fps-toggle", self.cfg.osd_show_fps, cx)
                                            .disabled(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen)
                                            .label("Show present rate")
                                            .on_click(cx.listener(|this, &v, window, cx| {
                                                this.cfg.osd_show_fps = v;
                                                this.save_and_apply(window, cx);
                                            })),
                                    ),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if self.cfg.show_osd || self.cfg.osd_auto_fullscreen || searching {
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Overlay background opacity",
                    "Adjust Gaming OSD opacity 25% to 100%",
                    "osd transparency alpha background opacity",
                    || {
                        div()
                        .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| {
                            el.opacity(0.55)
                        })
                        .child(settings_row_for(
                            vw,
                            "Overlay background opacity",
                            if self.cfg.show_osd || self.cfg.osd_auto_fullscreen {
                                "Adjust Gaming OSD background opacity from 25% to 100%."
                            } else {
                                "Enable Desktop performance overlay to adjust background opacity."
                            },
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    Button::new("osd-op-dec")
                                        .small()
                                        .outline()
                                        .disabled(
                                            (!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen)
                                                || self.cfg.osd_opacity <= 25,
                                        )
                                        .accessibility_label("Decrease overlay background opacity")
                                        .label("−")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.osd_opacity =
                                                this.cfg.osd_opacity.saturating_sub(15).max(25);
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                                .child(stepper_value_badge(
                                    format!("{}%", self.cfg.osd_opacity),
                                    cx,
                                ))
                                .child(
                                    Button::new("osd-op-inc")
                                        .small()
                                        .outline()
                                        .disabled(
                                            (!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen)
                                                || self.cfg.osd_opacity >= 100,
                                        )
                                        .accessibility_label("Increase overlay background opacity")
                                        .label("+")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.osd_opacity =
                                                (this.cfg.osd_opacity + 15).min(100);
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        ))
                        .into_any_element()
                    },
                );
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Frame-time sparkline & 1% Low FPS",
                    "Show rolling ETW 1% Low FPS and frame-time curve in Gaming OSD v2",
                    "osd frametime fps 1% low sparkline stutter",
                    || {
                        div()
                        .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| el.opacity(0.55))
                        .child(settings_row_for(
                            vw,
                            "Frame-time sparkline & 1% Low FPS",
                            "Show rolling ETW 1% Low FPS alongside a compact live frame-time curve inside Gaming OSD v2.",
                            studio_switch("osd-ft-graph", self.cfg.osd_show_frametime_graph, cx)
                                .disabled(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen)
                                .accessibility_label("Show frame-time sparkline and 1% Low FPS")
                                .on_click(cx.listener(|this, &v, window, cx| {
                                    this.cfg.osd_show_frametime_graph = v;
                                    this.save_and_apply(window, cx);
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        ))
                        .into_any_element()
                    },
                );
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Bottleneck status badge",
                    "Display GPU Bound / CPU Bound / VRAM High inside Gaming OSD",
                    "osd bottleneck gpu cpu vram",
                    || {
                        div()
                        .when(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen, |el| el.opacity(0.55))
                        .child(settings_row_for(
                            vw,
                            "Bottleneck status badge",
                            "Display GPU Bound, CPU Bound, VRAM High, or Balanced load distribution inside the Gaming OSD.",
                            studio_switch("osd-bottleneck", self.cfg.osd_show_bottleneck, cx)
                                .disabled(!self.cfg.show_osd && !self.cfg.osd_auto_fullscreen)
                                .accessibility_label("Show bottleneck status badge")
                                .on_click(cx.listener(|this, &v, window, cx| {
                                    this.cfg.osd_show_bottleneck = v;
                                    this.save_and_apply(window, cx);
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        ))
                        .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Probe local gateway latency",
                "Simultaneously ping router gateway alongside WAN",
                "ping gateway router rtt latency network",
                || {
                    settings_row_for(
                        vw,
                        "Probe local gateway latency",
                        "Simultaneously ping your active router gateway alongside WAN to isolate local Wi-Fi vs ISP delays.",
                        studio_switch("set-ping-gw", self.cfg.ping_gateway, cx)
                            .accessibility_label("Probe local gateway latency")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.ping_gateway = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Speed Heat highlighting",
                "Tint pill throughput numbers across Busy / Heavy / Extreme speeds",
                "heat highlight coral pill throughput thresholds",
                || {
                    settings_row_for(
                        vw,
                        "Speed Heat highlighting",
                        "Tint pill throughput numbers from neutral to warm coral when traffic crosses Busy / Heavy / Extreme speeds.",
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(studio_switch("heat-enabled", self.cfg.heat.enabled, cx).accessibility_label("Enable Speed Heat highlighting").on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.heat.enabled = v;
                                this.save_and_apply(window, cx);
                            })))
                            .child(
                                h_flex()
                                    .when(!self.cfg.heat.enabled, |el| el.opacity(0.55))
                                    .gap_1p5()
                                    .items_center()
                                    .flex_wrap()
                                    .children([
                                        ("Busy", 0u8, self.cfg.heat.busy),
                                        ("Heavy", 1u8, self.cfg.heat.heavy),
                                        ("Extreme", 2u8, self.cfg.heat.extreme),
                                    ].into_iter().map(|(lbl, idx, val)| {
                                        let unit_mode = self.cfg.unit;
                                        let dec_gb = self.cfg.limits.decimal_gb;
                                        let disp = format_heat_value(val, unit_mode, dec_gb);
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(lbl))
                                            .child(Button::new(format!("heat-dec-{idx}")).xsmall().outline().disabled(!self.cfg.heat.enabled).accessibility_label(format!("Decrease {lbl} speed heat threshold")).label("−").on_click(cx.listener(move |this, _, window, cx| {
                                                step_heat_threshold(&mut this.cfg.heat, idx, -1.0, this.cfg.unit, this.cfg.limits.decimal_gb);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(disp, cx))
                                            .child(Button::new(format!("heat-inc-{idx}")).xsmall().outline().disabled(!self.cfg.heat.enabled).accessibility_label(format!("Increase {lbl} speed heat threshold")).label("+").on_click(cx.listener(move |this, _, window, cx| {
                                                step_heat_threshold(&mut this.cfg.heat, idx, 1.0, this.cfg.unit, this.cfg.limits.decimal_gb);
                                                this.save_and_apply(window, cx);
                                            })))
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Exclude LAN from Live Speeds",
                "Show internet-only live rates",
                "wan lan etw exclude local traffic speeds",
                || {
                    settings_row_for(
                        vw,
                        "Exclude LAN from Live Speeds",
                        "Show internet-only live rates in the pill and Studio. Requires active traffic capture.",
                        studio_switch("set-wan-live", self.cfg.exclude_lan_from_live_speeds, cx)
                            .accessibility_label("Exclude LAN from live speeds")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.exclude_lan_from_live_speeds = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Exclude LAN from App History",
                "Show internet-only traffic in the app history list",
                "wan lan etw app history traffic",
                || {
                    settings_row_for(
                        vw,
                        "Exclude LAN from App History",
                        "Show internet-only traffic in the app history list. Recorded interface totals stay the same.",
                        studio_switch("set-wan-hist", self.cfg.exclude_lan_from_app_history, cx)
                            .accessibility_label("Exclude LAN from app history")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.exclude_lan_from_app_history = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if !self.cfg.studio_basic_mode || self.settings_show_advanced || searching {
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Treat CGNAT (100.64.0.0/10) as local",
                    "Classify RFC 6598 shared/Tailscale/overlay ranges as local",
                    "cgnat tailscale vpn overlay cidr lan",
                    || {
                        settings_row_for(
                        vw,
                        "Treat CGNAT (100.64.0.0/10) as local",
                        "Classify RFC 6598 shared/Tailscale/overlay ranges as non-internet when filtering WAN traffic.",
                        studio_switch("set-cgnat-lan", self.cfg.treat_cgnat_as_lan, cx)
                            .accessibility_label("Treat CGNAT ranges as LAN")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.treat_cgnat_as_lan = v;
                                this.save_and_apply(window, cx);
                                this.apply_service_lan_policy_async(cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                    },
                );
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Custom LAN / VPN CIDRs",
                    "Comma-separated IPv4 subnets classified as local/private by ETW",
                    "cidr subnet vpn lan policy etw",
                    || {
                        settings_row_for(
                        vw,
                        "Custom LAN / VPN CIDRs",
                        "Comma-separated IPv4 subnets classified as local/private by the ETW collector (e.g. 100.64.0.0/10, 198.18.0.0/15).",
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(div().w(px(230.)).child(Input::new(&self.lan_cidr_input).small().aria_label("Custom LAN CIDRs")))
                            .child(
                                Button::new("mon-apply-lan")
                                    .small()
                                    .outline()
                                    .disabled(self.service_busy)
                                    .label("Apply LAN Policy")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.custom_lan_cidrs = this.lan_cidr_input.read(cx).value().trim().to_string();
                                        this.save_and_apply(window, cx);
                                        this.apply_service_lan_policy_async(cx);
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Telemetry Toast Alerts",
                "Show Windows toast notifications for thermals, latency, or sustained CPU",
                "notifications toast alerts etw service",
                || {
                    settings_row_for(
                        vw,
                        "Telemetry Toast Alerts",
                        "Show Windows toast notifications when thermals, latency, or sustained CPU cross thresholds",
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(studio_switch("set-alerts", self.cfg.alerts.enabled, cx).label(if self.cfg.alerts.enabled { "Enabled" } else { "Off" }).on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.alerts.enabled = v;
                                this.save_and_apply(window, cx);
                            })))
                            .child(
                                Button::new("test-alert-btn")
                                    .outline()
                                    .small()
                                    .icon(IconName::Bell)
                                    .label("Test Alert")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.status_is_err = false;
                                        this.status_toast = Some("Dispatching Windows test toast alert…".into());
                                        cx.spawn(async move |view, cx| {
                                            let res = cx
                                                .background_spawn(async {
                                                    control::send_command(&ControlCommand::TestAlert)
                                                })
                                                .await;
                                            let _ = view.update(cx, |this, cx| {
                                                match res {
                                                    Ok(reply) if reply.ok => {
                                                        this.status_is_err = false;
                                                        this.status_toast = Some("Dispatched Windows test toast alert".into());
                                                    }
                                                    Ok(reply) => {
                                                        this.status_is_err = true;
                                                        this.status_toast = Some(reply.message);
                                                    }
                                                    Err(e) => {
                                                        this.status_is_err = true;
                                                        this.status_toast = Some(e);
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                        cx.notify();
                                    })),
                            )
                            .when(!self.svc_installed || !self.svc_running, |r| {
                                let action = if !self.svc_installed { "install" } else { "start" };
                                let label = if self.service_busy {
                                    "Working..."
                                } else if !self.svc_installed {
                                    "Install ETW Service"
                                } else {
                                    "Start ETW Service"
                                };
                                r.child(
                                    Button::new("set-mon-etw-btn")
                                        .small()
                                        .primary()
                                        .icon(IconName::Shield)
                                        .disabled(self.service_busy)
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.trigger_service_action(action, cx);
                                        })),
                                )
                            })
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Alert Thresholds",
                "Trigger bounds for CPU, GPU, NVMe temp, ICMP ping, sustained CPU",
                "temperature thermal cpu gpu nvme ping latency sustained thresholds",
                || {
                    div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row_for(vw,
                        "Alert Thresholds",
                        if self.cfg.alerts.enabled {
                            "Trigger bounds for CPU °C, GPU °C, NVMe °C, ICMP ping, and sustained high CPU (5m cooldown)"
                        } else {
                            "Disabled while master Telemetry Toast Alerts are muted."
                        },
                        h_flex()
                            .gap_3()
                            .items_center()
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("CPU"))
                                    .child(Button::new("al-c-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease CPU temperature alert threshold").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c - 5.0).max(60.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.cpu_temp_c), cx).text_color(temp_accent(self.cfg.alerts.cpu_temp_c, 95.0, cx)))
                                    .child(Button::new("al-c-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase CPU temperature alert threshold").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c + 5.0).min(105.0);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("GPU"))
                                    .child(Button::new("al-g-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease GPU temperature alert threshold").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c - 5.0).max(55.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.gpu_temp_c), cx))
                                    .child(Button::new("al-g-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase GPU temperature alert threshold").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c + 5.0).min(105.0);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("NVMe"))
                                    .child(Button::new("al-n-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease NVMe temperature alert threshold").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.nvme_temp_c = (this.cfg.alerts.nvme_temp_c - 5.0).max(50.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.nvme_temp_c), cx))
                                    .child(Button::new("al-n-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase NVMe temperature alert threshold").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.nvme_temp_c = (this.cfg.alerts.nvme_temp_c + 5.0).min(95.0);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Ping"))
                                    .child(Button::new("al-p-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease ping latency alert threshold").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms - 25.0).max(25.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0}ms", self.cfg.alerts.high_ping_ms), cx))
                                    .child(Button::new("al-p-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase ping latency alert threshold").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms + 25.0).min(1000.0);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Sustained CPU"))
                                    .child(Button::new("al-cpu-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease sustained CPU percent alert threshold").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.cpu_sustained_pct = (this.cfg.alerts.cpu_sustained_pct - 5.0).max(70.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0}%", self.cfg.alerts.cpu_sustained_pct), cx))
                                    .child(Button::new("al-cpu-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase sustained CPU percent alert threshold").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.cpu_sustained_pct = (this.cfg.alerts.cpu_sustained_pct + 5.0).min(100.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("al-sec-dec").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Decrease sustained CPU duration").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.sustained_secs = this.cfg.alerts.sustained_secs.saturating_sub(10).max(10);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{}s", self.cfg.alerts.sustained_secs), cx))
                                    .child(Button::new("al-sec-inc").small().outline().disabled(!self.cfg.alerts.enabled).accessibility_label("Increase sustained CPU duration").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.alerts.sustained_secs = (this.cfg.alerts.sustained_secs + 10).min(180);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    ))
                    .into_any_element()
                },
            );
            if !self.is_desktop_ac_pc() || self.cfg.alerts.battery_charge_alerts {
                push_settings_row(
                    &mut mon_rows,
                    &search_q,
                    "Battery 80% / 20% alerts",
                    "Notify when battery reaches 80% on AC or drops to 20% on battery",
                    "battery charge ac alerts laptop",
                    || {
                        div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row_for(vw,
                            "Battery 80% / 20% alerts",
                            if self.cfg.alerts.enabled {
                                "Notify when battery reaches 80% on AC or drops to 20% on battery."
                            } else {
                                "Muted while master Telemetry Toast Alerts are off."
                            },
                            studio_switch("al-bat-charge", self.cfg.alerts.battery_charge_alerts, cx)
                                .accessibility_label("Battery 80% / 20% charge alerts")
                                .disabled(!self.cfg.alerts.enabled)
                                .on_click(cx.listener(|this, &v, window, cx| {
                                    this.cfg.alerts.battery_charge_alerts = v;
                                    this.save_and_apply(window, cx);
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        )).into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Per-app hourly alert",
                "Warn if any single application exceeds hourly transfer",
                "app hourly spike download data alert",
                || {
                    div()
                        .when(!self.cfg.alerts.enabled, |el| el.opacity(0.55))
                        .child(settings_row_for(
                            vw,
                            "Per-app hourly alert",
                            if self.cfg.alerts.enabled {
                                "Warn if any single application exceeds this hourly transfer."
                            } else {
                                "Muted while master Telemetry Toast Alerts are off."
                            },
                            h_flex()
                                .gap_1p5()
                                .flex_wrap()
                                .children([0.0_f64, 1.0, 2.0, 5.0, 10.0].into_iter().map(|gb| {
                                    let unit = format::gigabytes_unit(self.cfg.limits.decimal_gb);
                                    let lbl = if gb <= 0.0 {
                                        "Off".to_string()
                                    } else {
                                        format!("{gb:.0} {unit}")
                                    };
                                    let active =
                                        (self.cfg.alerts.app_hourly_gb_limit - gb).abs() < 0.05;
                                    Button::new(format!("al-app-{gb:.0}"))
                                        .small()
                                        .disabled(!self.cfg.alerts.enabled)
                                        .when(active, |b| b.primary())
                                        .when(!active, |b| b.outline())
                                        .label(lbl)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.alerts.app_hourly_gb_limit = gb;
                                            this.save_and_apply(window, cx);
                                        }))
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        ))
                        .into_any_element()
                },
            );
            push_settings_row(
                &mut mon_rows,
                &search_q,
                "Unattended Idle Traffic Spike Alert",
                "Warn when background apps transfer data while keyboard/mouse stay idle",
                "idle anomaly spike unattended background traffic alert",
                || {
                    div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row_for(vw,
                        "Unattended Idle Traffic Spike Alert",
                        if self.cfg.alerts.enabled {
                            "Warn when background apps transfer more than this threshold per minute while keyboard/mouse stay idle."
                        } else {
                            "Muted while master Telemetry Toast Alerts are off."
                        },
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children([0.0_f64, 25.0, 50.0, 100.0, 250.0].into_iter().map(|mb_m| {
                                let lbl = if mb_m <= 0.0 { "Off".to_string() } else { format!("{mb_m:.0} MB/m") };
                                let active = (self.cfg.alerts.idle_bg_spike_mb_per_min - mb_m).abs() < 0.5;
                                Button::new(format!("al-idlespike-{mb_m:.0}"))
                                    .small()
                                    .disabled(!self.cfg.alerts.enabled)
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.alerts.idle_bg_spike_mb_per_min = mb_m;
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .into_any_element(),
                        None,
                        cx,
                    )).into_any_element()
                },
            );
            total_search_matches += mon_rows.len();
            let show_timeline = !searching
                || row_match(
                    &search_q,
                    "Recent Alert Event Timeline",
                    "alert history events timeline",
                    "alerts",
                );
            if searching && show_timeline {
                total_search_matches += 1;
            }
            if !mon_rows.is_empty() || !searching || show_timeline {
                page = page.child(
                    v_flex()
                        .gap_2()
                        .when(!mon_rows.is_empty(), |col| {
                            col.child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(if searching { "Monitoring · Overlay, traffic scope and alerts" } else { "Overlay, traffic scope and alerts" }))
                                .child(hairline_panel(cx).overflow_hidden().children(mon_rows))
                        })
                        .when(show_timeline, |col| {
                            col.child(
                                h_flex()
                                    .pt_2()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Recent Alert Event Timeline"))
                                            .child(meta_chip(&format!("{} events", self.alert_events.len()), None, cx)),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                Button::new("alerts-refresh")
                                                    .xsmall()
                                                    .outline()
                                                    .icon(IconName::RefreshCw)
                                                    .label("Refresh")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.load_alert_events_async(cx);
                                                    })),
                                            )
                                            .when(!self.alert_events.is_empty() && !self.confirm_clear_alerts, |r| {
                                                r.child(
                                                    Button::new("alerts-clear")
                                                        .xsmall()
                                                        .outline()
                                                        .icon(IconName::Trash)
                                                        .label("Clear Timeline")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.confirm_clear_alerts = true;
                                                            cx.notify();
                                                        })),
                                                )
                                            })
                                            .when(!self.alert_events.is_empty() && self.confirm_clear_alerts, |r| {
                                                r.child(
                                                    Button::new("alerts-clear-confirm")
                                                        .xsmall()
                                                        .danger()
                                                        .icon(IconName::Trash)
                                                        .label("Confirm Clear")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.confirm_clear_alerts = false;
                                                            this.clear_alert_events_async(cx);
                                                        })),
                                                )
                                                .child(
                                                    Button::new("alerts-clear-cancel")
                                                        .xsmall()
                                                        .outline()
                                                        .label("Cancel")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.confirm_clear_alerts = false;
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                hairline_panel(cx)
                                    .overflow_hidden()
                                    .when(self.alert_events.is_empty(), |p| {
                                        p.child(
                                            div()
                                                .p_4()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("No alert events recorded yet. Thermal, sustained CPU, high latency, quota, and battery alerts will appear here."),
                                        )
                                    })
                                    .children(self.alert_events.iter().enumerate().map(|(i, ev)| {
                                        let sev_col = match ev.severity.as_str() {
                                            "critical" | "crit" | "error" => cx.theme().red,
                                            "warn" | "warning" => cx.theme().yellow,
                                            _ if matches!(ev.kind.as_str(), "eye_rest" | "focus_done" | "bedtime" | "screen_limit" | "app_limit" | "category_limit") => cx.theme().green,
                                            _ => cx.theme().primary,
                                        };
                                        let kind_lbl = friendly_alert_kind(&ev.kind);
                                        let use_24h = self.cfg.use_24h_clock();
                                        let when_str = Local
                                            .timestamp_opt(ev.ts, 0)
                                            .single()
                                            .map(|dt| format::clock_md_hms(dt, use_24h))
                                            .unwrap_or_else(|| "—".into());
                                        let app_badge = if !ev.app.is_empty() && ev.pid > 0 {
                                            Some(format!("{} (PID {})", ev.app, ev.pid))
                                        } else if !ev.app.is_empty() {
                                            Some(ev.app.clone())
                                        } else {
                                            None
                                        };
                                        h_flex()
                                            .px_4()
                                            .py_2p5()
                                            .justify_between()
                                            .items_center()
                                            .flex_wrap()
                                            .gap_2()
                                            .when(i + 1 < self.alert_events.len(), |r| r.border_b_1().border_color(hairline.opacity(0.5)))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap_0p5()
                                                    .child(
                                                        h_flex()
                                                            .gap_1p5()
                                                            .items_center()
                                                            .flex_wrap()
                                                            .child(meta_chip(&kind_lbl, Some(sev_col), cx))
                                                            .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(ev.title.clone()))
                                                            .when_some(app_badge, |r, ab| r.child(meta_chip(&ab, None, cx))),
                                                    )
                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(ev.detail.clone())),
                                            )
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).flex_shrink_0().child(when_str))
                                    })),
                            )
                        }),
                );
            }
        }
        // Section 3: Data Quotas & Retention
        if searching || self.settings_section == SettingsSection::Quotas {
            let cap_unit = if self.cfg.limits.decimal_gb {
                "GB"
            } else {
                "GiB"
            };
            let unit_desc = if self.cfg.limits.decimal_gb {
                "Units: GB (1000³)"
            } else {
                "Units: GiB (1024³)"
            };
            let mut quota_rows: Vec<gpui_kit::AnyElement> = Vec::new();
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Daily Traffic Limit",
                "Alert when daily combined or download usage exceeds cap",
                "quota data limit daily cap",
                || {
                    settings_row_for(
                        vw,
                        "Daily Traffic Limit",
                        "Alert when daily combined or download usage exceeds cap",
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                studio_switch("lim-day", self.cfg.limits.daily.on, cx)
                                    .accessibility_label("Enable daily traffic limit")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.daily.on = v;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("lim-d-dec")
                                    .small()
                                    .outline()
                                    .accessibility_label("Decrease daily traffic limit")
                                    .label("−")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb =
                                            (this.cfg.limits.daily.gb - 1.0).max(1.0);
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(stepper_value_badge(
                                format!("{:.0} {cap_unit}", self.cfg.limits.daily.gb),
                                cx,
                            ))
                            .child(
                                Button::new("lim-d-inc")
                                    .small()
                                    .outline()
                                    .disabled(self.cfg.limits.daily.gb >= 10_000.0)
                                    .accessibility_label("Increase daily traffic limit")
                                    .label("+")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb =
                                            (this.cfg.limits.daily.gb + 1.0).min(10_000.0);
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Weekly Traffic Limit",
                "Alert when weekly usage exceeds cap",
                "quota data limit weekly cap",
                || {
                    settings_row_for(
                        vw,
                        "Weekly Traffic Limit",
                        "Alert when weekly usage exceeds cap",
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                studio_switch("lim-wk", self.cfg.limits.weekly.on, cx)
                                    .accessibility_label("Enable weekly traffic limit")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.weekly.on = v;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("lim-w-dec")
                                    .small()
                                    .outline()
                                    .accessibility_label("Decrease weekly traffic limit")
                                    .label("−")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb =
                                            (this.cfg.limits.weekly.gb - 5.0).max(5.0);
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .child(stepper_value_badge(
                                format!("{:.0} {cap_unit}", self.cfg.limits.weekly.gb),
                                cx,
                            ))
                            .child(
                                Button::new("lim-w-inc")
                                    .small()
                                    .outline()
                                    .disabled(self.cfg.limits.weekly.gb >= 50_000.0)
                                    .accessibility_label("Increase weekly traffic limit")
                                    .label("+")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb =
                                            (this.cfg.limits.weekly.gb + 5.0).min(50_000.0);
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Monthly Traffic Limit & Billing Cycle",
                "Monthly quota threshold and billing cycle reset day",
                "quota data limit monthly billing reset day",
                || {
                    settings_row_for(
                        vw,
                        "Monthly Traffic Limit & Billing Cycle",
                        &format!(
                            "Monthly quota threshold and billing cycle reset day (1–28) · Next cycle resets {}",
                            next_monthly_reset_label(self.cfg.limits.month_starts)
                        ),
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(studio_switch("lim-mon", self.cfg.limits.monthly.on, cx).accessibility_label("Enable monthly traffic limit").on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.limits.monthly.on = v;
                                this.save_and_apply(window, cx);
                            })))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(Button::new("lim-m-dec").small().outline().accessibility_label("Decrease monthly traffic limit").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.monthly.gb = (this.cfg.limits.monthly.gb - 25.0).max(5.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.monthly.gb), cx))
                                    .child(Button::new("lim-m-inc").small().outline().disabled(self.cfg.limits.monthly.gb >= 100_000.0).accessibility_label("Increase monthly traffic limit").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.monthly.gb = (this.cfg.limits.monthly.gb + 25.0).min(100_000.0);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(Button::new("ms-dec").small().outline().disabled(self.cfg.limits.month_starts <= 1).accessibility_label("Move billing reset one day earlier").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.month_starts = this.cfg.limits.month_starts.saturating_sub(1).max(1);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("Day {}", self.cfg.limits.month_starts), cx))
                                    .child(Button::new("ms-inc").small().outline().disabled(self.cfg.limits.month_starts >= 28).accessibility_label("Move billing reset one day later").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.month_starts = (this.cfg.limits.month_starts + 1).min(28);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Count downloads only",
                "Exclude uploads when calculating quota usage",
                "quota upload download only",
                || {
                    settings_row_for(
                        vw,
                        "Count downloads only",
                        "Exclude uploads when calculating quota usage.",
                        studio_switch("lim-dl-only", self.cfg.limits.download_only, cx)
                            .accessibility_label("Count downloads only toward traffic quotas")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.limits.download_only = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Quota bar on pill",
                "Draw a subtle quota progress bar along the bottom edge of the taskbar pill",
                "quota pill progress bar",
                || {
                    settings_row_for(
                        vw,
                        "Quota bar on pill",
                        "Draw a subtle quota progress bar along the bottom edge of the taskbar pill.",
                        studio_switch("lim-bar", self.cfg.limits.bar, cx)
                            .accessibility_label("Show quota bar on pill")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.limits.bar = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Quota bar tracks",
                "Choose whether pill bar shows tightest active limit or specific period",
                "quota bar pill tightest daily weekly monthly",
                || {
                    div().when(!self.cfg.limits.bar, |el| el.opacity(0.55)).child(settings_row_for(vw,
                        "Quota bar tracks",
                        "Choose whether the pill bottom progress bar shows the tightest active limit or a specific period.",
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children([
                                (BarShows::Closest, "Tightest"),
                                (BarShows::Daily, "Daily"),
                                (BarShows::Weekly, "Weekly"),
                                (BarShows::Monthly, "Monthly"),
                            ].into_iter().map(|(mode, lbl)| {
                                let active = self.cfg.limits.bar_shows == mode;
                                Button::new(format!("lim-bs-{mode:?}"))
                                    .small()
                                    .disabled(!self.cfg.limits.bar)
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.limits.bar_shows = mode;
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )).into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Quota profile label",
                "Give these quota settings a reference label",
                "quota profile fiber hotspot metered 5g",
                || {
                    settings_row_for(
                        vw,
                        "Quota profile label",
                        "Give these quota settings a label, such as Home Fiber or Mobile Hotspot. The label is for reference only.",
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .children([
                                ("", "Default"),
                                ("Home Fiber", "Home Fiber"),
                                ("Mobile Hotspot", "Hotspot"),
                                ("Metered 5G", "Metered 5G"),
                            ].into_iter().map(|(val, lbl)| {
                                let active = self.cfg.limits.profile_name.eq_ignore_ascii_case(val);
                                let v_owned = val.to_string();
                                Button::new(format!("lim-prof-{lbl}"))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.limits.profile_name = v_owned.clone();
                                        this.save_and_apply(window, cx);
                                    }))
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Quota threshold alerts",
                "Show Windows toast warnings at 80% and 100%+ of an enabled data limit",
                "quota alerts toast notify warning",
                || {
                    settings_row_for(
                        vw,
                        "Quota threshold alerts",
                        "Show Windows toast warnings at 80% and 100%+ of an enabled data limit.",
                        studio_switch("lim-notify", self.cfg.limits.notify, cx)
                            .accessibility_label("Quota threshold alerts")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.limits.notify = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if !self.cfg.studio_basic_mode || self.settings_show_advanced || searching {
                push_settings_row(
                    &mut quota_rows,
                    &search_q,
                    "Detailed minute history retention",
                    "Days to keep raw 1-minute traffic & sample points before automatic pruning",
                    "retention prune minute database cleanup days",
                    || {
                        settings_row_for(
                        vw,
                        "Detailed minute history retention",
                        "Days to keep raw 1-minute traffic & sample points before automatic pruning.",
                        h_flex()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(Button::new("ret-dec").small().outline().accessibility_label("Decrease detailed history retention days").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.keep_minutes_days = this.cfg.keep_minutes_days.saturating_sub(7).max(7);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{}d", self.cfg.keep_minutes_days), cx))
                                    .child(Button::new("ret-inc").small().outline().accessibility_label("Increase detailed history retention days").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.keep_minutes_days = (this.cfg.keep_minutes_days + 7).min(3650);
                                        this.save_and_apply(window, cx);
                                    }))),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                    },
                );
                push_settings_row(
                    &mut quota_rows,
                    &search_q,
                    "Hourly app breakdown retention",
                    "Days to keep hourly per-app & screen-time rollups",
                    "retention prune hourly app history archive days",
                    || {
                        settings_row_for(
                        vw,
                        "Hourly app breakdown retention",
                        "Days to keep hourly per-app & screen-time rollups (daily archives remain preserved).",
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(Button::new("ret-hr-dec").small().outline().accessibility_label("Decrease hourly retention days").label("−").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.hourly_retention_days = this.cfg.hourly_retention_days.saturating_sub(30).max(30);
                                this.save_and_apply(window, cx);
                            })))
                            .child(stepper_value_badge(format!("{}d", self.cfg.hourly_retention_days), cx))
                            .child(Button::new("ret-hr-inc").small().outline().accessibility_label("Increase hourly retention days").label("+").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.hourly_retention_days = (this.cfg.hourly_retention_days + 30).min(3650);
                                this.save_and_apply(window, cx);
                            })))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut quota_rows,
                &search_q,
                "Per-Network SSID / Adapter Budgets",
                "Override global quotas automatically for a specific Wi-Fi SSID or adapter",
                "ssid wifi adapter metered quota budget hotspot",
                || {
                    let net_list = self.cfg.limits.per_network_quotas.iter().enumerate().map(
                        |(ni, (net_key, rule))| {
                            let k_rm = net_key.clone();
                            let k_met = net_key.clone();
                            let total_n = self.cfg.limits.per_network_quotas.len();
                            h_flex()
                                .px_4()
                                .py_2()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .when(ni + 1 < total_n, |r| {
                                    r.border_b_1().border_color(hairline.opacity(0.45))
                                })
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child(net_key.clone()),
                                        )
                                        .child(meta_chip(
                                            &format!("{:.1} {cap_unit}/day", rule.daily_gb),
                                            Some(cx.theme().primary),
                                            cx,
                                        ))
                                        .when(rule.metered, |r| {
                                            r.child(meta_chip(
                                                "Metered",
                                                Some(cx.theme().yellow),
                                                cx,
                                            ))
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Button::new(("nq-met", ni))
                                                .xsmall()
                                                .outline()
                                                .label(if rule.metered {
                                                    "Metered: On"
                                                } else {
                                                    "Metered: Off"
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        if let Some(r) = this
                                                            .cfg
                                                            .limits
                                                            .per_network_quotas
                                                            .get_mut(&k_met)
                                                        {
                                                            r.metered = !r.metered;
                                                        }
                                                        this.save_and_apply(window, cx);
                                                    },
                                                )),
                                        )
                                        .child(
                                            Button::new(("nq-rm", ni))
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Trash)
                                                .label("Remove")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.cfg
                                                            .limits
                                                            .per_network_quotas
                                                            .remove(&k_rm);
                                                        this.save_and_apply(window, cx);
                                                    },
                                                )),
                                        ),
                                )
                        },
                    );
                    v_flex()
                        .child(settings_row_for(
                            vw,
                            "Per-Network SSID / Adapter Budgets",
                            &if !self.snap.wifi_ssid.is_empty() {
                                format!("Override global quotas automatically when connected to a specific Wi-Fi SSID (current: {}) or adapter.", self.snap.wifi_ssid)
                            } else {
                                "Override global quotas automatically when connected to a specific Wi-Fi SSID or network adapter.".to_string()
                            },
                            h_flex()
                                .gap_1p5()
                                .flex_wrap()
                                .items_center()
                                .child(div().w(px(145.)).child(Input::new(&self.net_quota_ssid_input).small().aria_label("Network SSID or adapter name")))
                                .child(div().w(px(80.)).child(Input::new(&self.net_quota_gb_input).small().aria_label("Daily gigabytes budget")))
                                .when(!self.snap.wifi_ssid.is_empty() || !self.snap.iface_name.is_empty(), |r| {
                                    let cur_net = if !self.snap.wifi_ssid.is_empty() {
                                        self.snap.wifi_ssid.clone()
                                    } else {
                                        self.snap.iface_name.clone()
                                    };
                                    r.child(
                                        Button::new("net-q-use-cur")
                                            .xsmall()
                                            .ghost()
                                            .label("Current")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.net_quota_ssid_input.update(cx, |s, cx| s.set_value(cur_net.clone(), window, cx));
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("net-q-add")
                                        .small()
                                        .primary()
                                        .label("Add Budget")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_network_quota_from_inputs(window, cx);
                                        })),
                                )
                                .into_any_element(),
                            if self.cfg.limits.per_network_quotas.is_empty() { None } else { Some(hairline.opacity(0.6)) },
                            cx,
                        ))
                        .children(net_list)
                        .into_any_element()
                },
            );
            total_search_matches += quota_rows.len();
            if !quota_rows.is_empty() {
                page = page.child(
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(cx.theme().foreground)
                                        .child(if searching {
                                            "Data limits · Data Quotas & Archive Retention"
                                        } else {
                                            "Data Quotas & Archive Retention"
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(meta_chip(unit_desc, None, cx))
                                        .child(
                                            Button::new("quotas-to-general-units")
                                                .xsmall()
                                                .ghost()
                                                .label("Change in General")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings_section =
                                                        SettingsSection::General;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            hairline_panel(cx)
                                .overflow_hidden()
                                .children(quota_rows)
                                .children(self.quota_usage.iter().map(|u| {
                                    let q_pct = (u.fraction() as f32 * 100.0).clamp(0.0, 100.0);
                                    let eta = omnimeter_core::limits::quota_eta_secs(
                                        u.used,
                                        u.limit,
                                        self.live_quota_rate_bps(),
                                    )
                                    .map(omnimeter_core::limits::format_eta);
                                    v_flex()
                                        .px_4()
                                        .py_2p5()
                                        .gap_1p5()
                                        .border_t_1()
                                        .border_color(hairline.opacity(0.6))
                                        .child(
                                            h_flex()
                                                .flex_wrap()
                                                .gap_1p5()
                                                .justify_between()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .font_features(tabular_nums())
                                                        .font_medium()
                                                        .text_color(cx.theme().foreground)
                                                        .child(format!(
                                                            "{} Quota: {}",
                                                            u.period.name(),
                                                            u.summary_with_unit(
                                                                self.cfg.limits.decimal_gb
                                                            )
                                                        )),
                                                )
                                                .child(
                                                    h_flex()
                                                        .gap_1p5()
                                                        .items_center()
                                                        .when_some(eta, |row, txt| {
                                                            row.child(meta_chip(
                                                                &txt,
                                                                Some(cx.theme().chart_2),
                                                                cx,
                                                            ))
                                                        })
                                                        .child(
                                                            div()
                                                                .text_color(
                                                                    cx.theme().muted_foreground,
                                                                )
                                                                .child(u.resets_text()),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            Progress::new(format!("quota-prog-{:?}", u.period))
                                                .xsmall()
                                                .color(usage_accent(q_pct, cx))
                                                .value(q_pct),
                                        )
                                })),
                        ),
                );
            }
        }
        // Section 4: Backup, Restore & Maintenance
        if searching || self.settings_section == SettingsSection::Maintenance {
            let mut maint_rows: Vec<gpui_kit::AnyElement> = Vec::new();
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Version, Website & Updates",
                "Check latest OmniMeter version, GitHub Releases, and website",
                "version release update github website",
                || {
                    v_flex()
                        .w_full()
                        .child(settings_row_for(
                            vw,
                            "Version, Website & Updates",
                            self.update_check_status.as_deref().unwrap_or(concat!(
                                "OmniMeter v",
                                env!("CARGO_PKG_VERSION"),
                                " · Official site (omni-meter.vercel.app) & GitHub Releases"
                            )),
                            h_flex()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .when(
                                    self.update_download_url.is_some()
                                        && self.update_download_sha256.is_some(),
                                    |row| {
                                        row.child(if self.update_download_busy {
                                            Button::new("update-dl-cancel-btn")
                                                .danger()
                                                .small()
                                                .label("Cancel Download")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cancel_update_download(cx);
                                                }))
                                        } else {
                                            Button::new("update-dl-verify-btn")
                                                .primary()
                                                .small()
                                                .icon(IconName::Download)
                                                .label("Download & Verify Installer")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.download_and_verify_update_async(cx);
                                                }))
                                        })
                                    },
                                )
                                .when_some(self.update_release_url.clone(), |row, url| {
                                    row.child(
                                        Button::new("open-release-btn")
                                            .when(
                                                self.update_is_available
                                                    && self.update_download_url.is_none(),
                                                |b| b.primary(),
                                            )
                                            .when(
                                                !self.update_is_available
                                                    || self.update_download_url.is_some(),
                                                |b| b.outline(),
                                            )
                                            .small()
                                            .icon(IconName::ArrowUpRight)
                                            .label("Open Release")
                                            .on_click(cx.listener(move |_, _, _, _| {
                                                if url.starts_with("https://") {
                                                    let _ = std::process::Command::new("explorer.exe")
                                                        .arg(&url)
                                                        .spawn();
                                                }
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("open-website-btn")
                                        .outline()
                                        .small()
                                        .icon(IconName::ExternalLink)
                                        .label("Website")
                                        .on_click(cx.listener(|_, _, _, _| {
                                            let _ = std::process::Command::new("explorer.exe")
                                                .arg(omnimeter_core::updater::DEFAULT_WEBSITE_URL)
                                                .spawn();
                                        })),
                                )
                                .child(
                                    Button::new("check-updates-btn")
                                        .outline()
                                        .small()
                                        .disabled(self.update_check_busy)
                                        .icon(IconName::RefreshCw)
                                        .label(if self.update_check_busy {
                                            "Checking..."
                                        } else {
                                            "Check for updates"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.check_version_status_async(false, cx);
                                        })),
                                )
                                .into_any_element(),
                            if self.update_download_busy || self.update_downloaded_outcome.is_some() {
                                None
                            } else {
                                Some(hairline.opacity(0.6))
                            },
                            cx,
                        ))
                        .when(self.update_download_busy, |col| {
                            col.child(
                                h_flex()
                                    .px_4()
                                    .pb_3()
                                    .gap_3()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(hairline.opacity(0.6))
                                    .child(
                                        div().flex_1().child(
                                            Progress::new("update-dl-prog")
                                                .xsmall()
                                                .color(cx.theme().primary)
                                                .value(self.update_download_pct.clamp(0.0, 100.0)),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!("{:.0}%", self.update_download_pct)),
                                    ),
                            )
                        })
                        .when_some(self.update_downloaded_outcome.clone(), |col, out| {
                            let run_path = out.path.clone();
                            let trust_badge = match &out.authenticode {
                                omnimeter_ipc::trust::AuthenticodeStatus::TrustedPublisher => {
                                    ("Authenticode Trusted", cx.theme().green)
                                }
                                omnimeter_ipc::trust::AuthenticodeStatus::UnsignedOrUntrusted(_) => {
                                    ("Unsigned · SHA-256 Verified", cx.theme().yellow)
                                }
                                omnimeter_ipc::trust::AuthenticodeStatus::Unavailable(_) => {
                                    ("SHA-256 Verified", cx.theme().yellow)
                                }
                            };
                            col.child(
                                h_flex()
                                    .px_4()
                                    .pb_3()
                                    .gap_2()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(hairline.opacity(0.6))
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .flex_wrap()
                                            .items_center()
                                            .child(meta_chip(trust_badge.0, Some(trust_badge.1), cx))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_family(cx.theme().mono_font_family.clone())
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!(
                                                        "{} · SHA-256 {}…",
                                                        format::bytes_with_unit(
                                                            out.bytes,
                                                            self.cfg.limits.decimal_gb
                                                        ),
                                                        &out.sha256[..out.sha256.len().min(12)]
                                                    )),
                                            ),
                                    )
                                    .child(
                                        Button::new("update-launch-verified")
                                            .xsmall()
                                            .primary()
                                            .icon(IconName::Play)
                                            .label("Launch Verified Installer")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                match std::process::Command::new(&run_path).spawn() {
                                                    Ok(_) => {
                                                        this.status_is_err = false;
                                                        this.status_toast = Some(
                                                            "Installer launched — follow prompts to upgrade.".into(),
                                                        );
                                                    }
                                                    Err(e) => {
                                                        this.status_is_err = true;
                                                        this.status_toast = Some(format!(
                                                            "Could not launch installer: {e}"
                                                        ));
                                                    }
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                        })
                        .into_any_element()
                },
            );
            if !self.cfg.studio_basic_mode || self.settings_show_advanced || searching {
                push_settings_row(
                    &mut maint_rows,
                    &search_q,
                    "Automatic Update Checks & Repository",
                    "Check GitHub Releases automatically on launch against repository slug",
                    "auto update repo github slug",
                    || {
                        settings_row_for(
                        vw,
                        "Automatic Update Checks & Repository",
                        "Check GitHub Releases automatically on launch against this owner/repo slug.",
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(studio_switch("set-auto-update", self.cfg.auto_update, cx).accessibility_label("Check GitHub Releases automatically on launch").on_click(cx.listener(|this, v: &bool, window, cx| {
                                this.cfg.auto_update = *v;
                                this.save_and_apply(window, cx);
                            })))
                            .child(
                                div()
                                    .w(px(190.))
                                    .child(Input::new(&self.update_repo_input).xsmall().aria_label("GitHub repository slug (owner/repo)")),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                    },
                );
                push_settings_row(
                    &mut maint_rows,
                    &search_q,
                    "Telemetry diagnostics",
                    "Live collector health, provider ages, ETW events lost, IPC truncation",
                    "diagnostics sensors etw ipc shm truncated",
                    || self.telemetry_diagnostics(cx).into_any_element(),
                );
            }
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Backup & Restore History (.db / .ombak)",
                "Save plain SQLite backups, encrypted .ombak snapshots, or import missing days",
                "backup restore encrypted ombak sqlite import safety snapshot",
                || {
                    settings_row_for(
                        vw,
                        "Backup & Restore History",
                        "Save verified SQLite (.db) or encrypted (.ombak) copies. Import automatically saves a safety snapshot before adding missing days.",
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(Button::new("backup-db-btn").primary().small().disabled(self.maintenance_busy).icon(IconName::Download).label("Back up history").on_click(cx.listener(|this, _, _, cx| {
                                if let Some(path) = pick_save_backup_path() { this.run_backup(path, false, cx); }
                            })))
                            .child(Button::new("backup-enc-btn").outline().small().disabled(self.maintenance_busy).icon(IconName::Shield).label("Encrypted (.ombak)").on_click(cx.listener(|this, _, _, cx| {
                                if let Some(path) = pick_save_encrypted_backup_path() {
                                    let raw_pass = this.backup_pass_input.read(cx).value().trim().to_string();
                                    let pass = if raw_pass.is_empty() { None } else { Some(raw_pass) };
                                    this.run_encrypted_backup(path, pass, cx);
                                }
                            })))
                            .child(Button::new("restore-db-btn").outline().small().disabled(self.maintenance_busy).icon(IconName::Upload).label("Import missing days").on_click(cx.listener(|this, _, window, cx| {
                                if let Some(path) = pick_open_restore_path() { this.open_restore_modal(path, window, cx); }
                            })))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Backup Encryption Passphrase & DPAPI",
                "AES-256-GCM passphrase or Windows DPAPI encryption for backups",
                "encryption aes dpapi password passphrase ombak security",
                || {
                    settings_row_for(
                        vw,
                        "Backup Encryption Passphrase & DPAPI",
                        "Optional AES-256-GCM passphrase for manual .ombak backups & restores (leave blank for current-user Windows DPAPI).",
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(div().w(px(210.)).child(Input::new(&self.backup_pass_input).small().aria_label("Optional backup passphrase")))
                            .child(studio_switch("set-auto-bak-enc", self.cfg.maintenance.encrypt_auto_backups, cx).accessibility_label("Encrypt scheduled automatic backups").label("Encrypt Auto Backups (.ombak)").on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.maintenance.encrypt_auto_backups = v;
                                this.save_and_apply(window, cx);
                            })))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Scheduled Automatic Backups",
                "Periodic verified SQLite or encrypted backups",
                "auto backup schedule keep days interval",
                || {
                    let use_24h = self.cfg.use_24h_clock();
                    let status_desc = match &self.auto_backup_status {
                        Some((_, _, err)) if !err.is_empty() => format!("Last backup error: {err}"),
                        Some((ts_ms, _, _)) if *ts_ms > 0 => {
                            let when = Local
                                .timestamp_millis_opt(*ts_ms)
                                .single()
                                .map(|dt| format::clock_md_hms(dt, use_24h))
                                .unwrap_or_else(|| "recently".into());
                            format!("Verified SQLite copies saved every {}d (keep {}). Last run: {when}", self.cfg.maintenance.auto_backup_interval_days, self.cfg.maintenance.auto_backup_keep)
                        }
                        _ => format!(
                            "Verified SQLite copies saved to {} (keep {}). Not run yet.",
                            self.cfg.resolved_backup_dir().display(),
                            self.cfg.maintenance.auto_backup_keep
                        ),
                    };
                    let bak_dir = self.cfg.resolved_backup_dir();
                    settings_row_for(
                        vw,
                        "Scheduled Automatic Backups",
                        &status_desc,
                        v_flex()
                            .items_end()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        studio_switch(
                                            "set-auto-backup",
                                            self.cfg.maintenance.auto_backup_enabled,
                                            cx,
                                        )
                                        .accessibility_label(
                                            "Enable scheduled automatic SQLite backups",
                                        )
                                        .on_click(
                                            cx.listener(|this, v: &bool, window, cx| {
                                                this.cfg.maintenance.auto_backup_enabled = *v;
                                                this.save_and_apply(window, cx);
                                            }),
                                        ),
                                    )
                                    .children(
                                        [
                                            (1u32, "Daily"),
                                            (3, "3d"),
                                            (7, "Weekly"),
                                            (30, "Monthly"),
                                        ]
                                        .into_iter()
                                        .map(
                                            |(days, lbl)| {
                                                let active =
                                                    self.cfg.maintenance.auto_backup_interval_days
                                                        == days;
                                                let b = Button::new(("bak-int", days as usize))
                                                    .xsmall();
                                                let b =
                                                    if active { b.primary() } else { b.outline() };
                                                b.label(lbl).on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.cfg
                                                            .maintenance
                                                            .auto_backup_interval_days = days;
                                                        this.save_and_apply(window, cx);
                                                    },
                                                ))
                                            },
                                        ),
                                    )
                                    .children(
                                        [(3u32, "Keep 3"), (5, "Keep 5"), (10, "Keep 10")]
                                            .into_iter()
                                            .map(|(k, lbl)| {
                                                let active =
                                                    self.cfg.maintenance.auto_backup_keep == k;
                                                let b =
                                                    Button::new(("bak-keep", k as usize)).xsmall();
                                                let b =
                                                    if active { b.primary() } else { b.outline() };
                                                b.label(lbl).on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.cfg.maintenance.auto_backup_keep = k;
                                                        this.save_and_apply(window, cx);
                                                    },
                                                ))
                                            }),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        Button::new("bak-run-now")
                                            .xsmall()
                                            .outline()
                                            .disabled(self.maintenance_busy)
                                            .icon(IconName::Download)
                                            .label("Back up now")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_scheduled_backup_now(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("bak-open-dir")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::FolderOpen)
                                            .label("Open folder")
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                let dir = bak_dir.clone();
                                                cx.background_spawn(async move {
                                                    let _ = std::fs::create_dir_all(&dir);
                                                    let _ =
                                                        std::process::Command::new("explorer.exe")
                                                            .arg(&dir)
                                                            .spawn();
                                                })
                                                .detach();
                                            })),
                                    ),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Scheduled CSV / JSON Exports",
                "Write periodic CSV/JSON reports and cancel active exports",
                "auto export csv json cancel progress",
                || {
                    let use_24h = self.cfg.use_24h_clock();
                    let exp_desc = match &self.auto_export_status {
                        Some((_, _, err)) if !err.is_empty() => format!("Last export error: {err}"),
                        Some((ts_ms, _, _)) if *ts_ms > 0 => {
                            let when = Local
                                .timestamp_millis_opt(*ts_ms)
                                .single()
                                .map(|dt| format::clock_md_hms(dt, use_24h))
                                .unwrap_or_else(|| "recently".into());
                            format!(
                                "Periodic {} bundles written every {}d (keep {}). Last run: {when}",
                                self.cfg.maintenance.auto_export_format.label(),
                                self.cfg.maintenance.auto_export_interval_days,
                                self.cfg.maintenance.auto_export_keep
                            )
                        }
                        _ => format!(
                            "Write scheduled {} reports to {} (keep {}).",
                            self.cfg.maintenance.auto_export_format.label(),
                            self.cfg.resolved_export_dir().display(),
                            self.cfg.maintenance.auto_export_keep
                        ),
                    };
                    let exp_dir = self.cfg.resolved_export_dir();
                    settings_row_for(
                        vw,
                        "Scheduled CSV / JSON Exports",
                        &exp_desc,
                        v_flex()
                            .items_end()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        studio_switch(
                                            "set-auto-export",
                                            self.cfg.maintenance.auto_export_enabled,
                                            cx,
                                        )
                                        .accessibility_label(
                                            "Enable scheduled CSV and JSON exports",
                                        )
                                        .on_click(
                                            cx.listener(|this, v: &bool, window, cx| {
                                                this.cfg.maintenance.auto_export_enabled = *v;
                                                this.save_and_apply(window, cx);
                                            }),
                                        ),
                                    )
                                    .children(ExportFormat::ALL.into_iter().enumerate().map(
                                        |(fi, fmt)| {
                                            let active =
                                                self.cfg.maintenance.auto_export_format == fmt;
                                            let b = Button::new(("exp-fmt", fi)).xsmall();
                                            let b = if active { b.primary() } else { b.outline() };
                                            b.label(fmt.label()).on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.cfg.maintenance.auto_export_format = fmt;
                                                    this.save_and_apply(window, cx);
                                                },
                                            ))
                                        },
                                    ))
                                    .children(
                                        [(1u32, "Daily"), (7, "Weekly"), (30, "Monthly")]
                                            .into_iter()
                                            .map(|(days, lbl)| {
                                                let active =
                                                    self.cfg.maintenance.auto_export_interval_days
                                                        == days;
                                                let b = Button::new(("exp-int", days as usize))
                                                    .xsmall();
                                                let b =
                                                    if active { b.primary() } else { b.outline() };
                                                b.label(lbl).on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.cfg
                                                            .maintenance
                                                            .auto_export_interval_days = days;
                                                        this.save_and_apply(window, cx);
                                                    },
                                                ))
                                            }),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_wrap()
                                    .when_some(self.export_progress_label.clone(), |r, lbl| {
                                        r.child(meta_chip(&lbl, Some(cx.theme().primary), cx))
                                    })
                                    .when(self.export_busy, |r| {
                                        r.child(
                                            Button::new("exp-cancel-now")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::X)
                                                .label("Cancel")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cancel_active_export(cx);
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("exp-run-now")
                                            .xsmall()
                                            .outline()
                                            .disabled(self.maintenance_busy || self.export_busy)
                                            .icon(IconName::FileText)
                                            .label("Export now")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_scheduled_export_now(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("exp-open-dir")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::FolderOpen)
                                            .label("Open folder")
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                let dir = exp_dir.clone();
                                                cx.background_spawn(async move {
                                                    let _ = std::fs::create_dir_all(&dir);
                                                    let _ =
                                                        std::process::Command::new("explorer.exe")
                                                            .arg(&dir)
                                                            .spawn();
                                                })
                                                .detach();
                                            })),
                                    ),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "Database Storage Folder",
                "Move telemetry.db to a dedicated drive or folder",
                "database sqlite storage folder path location move migrate db_location",
                || {
                    let active_db = config::db_path();
                    let mode_lbl = if self.custom_db_dir.is_some() {
                        "Custom Folder"
                    } else {
                        "Default AppData"
                    };
                    settings_row_for(
                        vw,
                        "Database Storage Folder",
                        &format!(
                            "Active SQLite path: {} ({}) · {}",
                            active_db.display(),
                            mode_lbl,
                            format::bytes_with_unit(
                                self.db_stats.size_bytes,
                                self.cfg.limits.decimal_gb
                            )
                        ),
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                Button::new("db-move-btn")
                                    .small()
                                    .outline()
                                    .disabled(self.maintenance_busy)
                                    .icon(IconName::HardDrive)
                                    .label("Choose Folder…")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(dir) = pick_folder(windows::core::w!(
                                            "Choose folder for OmniMeter telemetry.db"
                                        )) {
                                            this.migrate_db_folder_async(Some(dir), cx);
                                        }
                                    })),
                            )
                            .when(
                                self.custom_db_dir.is_some() && !self.confirm_reset_db_dir,
                                |r| {
                                    r.child(
                                        Button::new("db-reset-btn")
                                            .small()
                                            .ghost()
                                            .disabled(self.maintenance_busy)
                                            .icon(IconName::RotateCcw)
                                            .label("Reset Default")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.confirm_reset_db_dir = true;
                                                cx.notify();
                                            })),
                                    )
                                },
                            )
                            .when(
                                self.custom_db_dir.is_some() && self.confirm_reset_db_dir,
                                |r| {
                                    r.child(
                                        Button::new("db-reset-confirm")
                                            .small()
                                            .danger()
                                            .disabled(self.maintenance_busy)
                                            .label("Confirm Reset Default")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.confirm_reset_db_dir = false;
                                                this.migrate_db_folder_async(None, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("db-reset-cancel")
                                            .small()
                                            .outline()
                                            .disabled(self.maintenance_busy)
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.confirm_reset_db_dir = false;
                                                cx.notify();
                                            })),
                                    )
                                },
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if !self.db_stats.table_breakdown.is_empty() {
                push_settings_row(
                    &mut maint_rows,
                    &search_q,
                    "SQLite DB Table Size Breakdown",
                    "Per-table disk footprint, WAL journal, and recoverable freelist pages",
                    "sqlite database table size wal freelist breakdown storage",
                    || {
                        let dec = self.cfg.limits.decimal_gb;
                        let total_est = self
                            .db_stats
                            .table_breakdown
                            .iter()
                            .map(|t| t.est_bytes)
                            .sum::<u64>()
                            .max(1);
                        v_flex()
                            .px_4()
                            .py_3()
                            .gap_2()
                            .border_b_1()
                            .border_color(hairline.opacity(0.6))
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_medium()
                                            .text_color(cx.theme().foreground)
                                            .child("SQLite DB Table Size Breakdown"),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .flex_wrap()
                                            .child(meta_chip(
                                                &format!(
                                                    "WAL {}",
                                                    format::bytes_with_unit(
                                                        self.db_stats.wal_bytes,
                                                        dec
                                                    )
                                                ),
                                                None,
                                                cx,
                                            ))
                                            .child(meta_chip(
                                                &format!(
                                                    "Freelist {}",
                                                    format::bytes_with_unit(
                                                        self.db_stats.freelist_bytes,
                                                        dec
                                                    )
                                                ),
                                                None,
                                                cx,
                                            )),
                                    ),
                            )
                            .children(self.db_stats.table_breakdown.iter().take(6).map(|tb| {
                                let frac =
                                    (tb.est_bytes as f32 / total_est as f32).clamp(0.02, 1.0);
                                v_flex()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .text_xs()
                                            .child(
                                                div().text_color(cx.theme().foreground).child(
                                                    format!("{} ({} rows)", tb.label, tb.rows),
                                                ),
                                            )
                                            .child(
                                                div()
                                                    .font_features(tabular_nums())
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format::bytes_with_unit(
                                                        tb.est_bytes,
                                                        dec,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(4.))
                                            .rounded_full()
                                            .bg(cx.theme().muted)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui_kit::relative(frac))
                                                    .rounded_full()
                                                    .bg(cx.theme().primary.opacity(0.85)),
                                            ),
                                    )
                            }))
                            .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut maint_rows,
                &search_q,
                "OmniMeter Self-Cost",
                "Monitor Agent, Studio, and Service memory and CPU consumption",
                "self cost memory cpu overhead performance",
                || {
                    settings_row_for(
                        vw,
                        "OmniMeter Self-Cost",
                        &format!(
                            "Agent {} ({:.1}%) · Studio {} ({:.1}%) · Service {} · UI build {:.2} ms",
                            format::bytes_with_unit(self.self_cost.agent_ram_bytes, self.cfg.limits.decimal_gb),
                            self.self_cost.agent_cpu_pct,
                            format::bytes_with_unit(self.self_cost.studio_ram_bytes, self.cfg.limits.decimal_gb),
                            self.self_cost.studio_cpu_pct,
                            format::bytes_with_unit(self.self_cost.service_ram_bytes, self.cfg.limits.decimal_gb),
                            self.last_render_ms,
                        ),
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(meta_chip(&format!("Total {}", format::bytes_with_unit(self.self_cost.total_ram_bytes(), self.cfg.limits.decimal_gb)), Some(cx.theme().primary), cx))
                            .child(Button::new("self-cost-refresh").outline().small().icon(IconName::RefreshCw).label("Measure Now").on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_self_cost(cx);
                            })))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            let show_maint_actions = !searching
                || row_match(
                    &search_q,
                    "Open Data Folder Start Install Uninstall ETW Service Export Diagnostics Reset Defaults Clear History",
                    "",
                    "service etw uninstall install reset wipe clear diagnostics folder",
                );
            total_search_matches += maint_rows.len() + usize::from(searching && show_maint_actions);
            if !maint_rows.is_empty() || show_maint_actions {
                let mut maint_panel = hairline_panel(cx).overflow_hidden().children(maint_rows);
                if show_maint_actions {
                    maint_panel = maint_panel.child(
                                h_flex()
                                    .p_4()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(Button::new("open-data-dir").outline().small().icon(IconName::HardDrive).label("Open Data Folder").on_click(cx.listener(|_, _, _, _| {
                                        let _ = std::process::Command::new("explorer.exe").arg(config::data_dir()).spawn();
                                    })))
                                    .when(self.svc_installed && !self.svc_running, |row| {
                                        row.child(
                                            Button::new("svc-start-btn")
                                                .primary()
                                                .small()
                                                .icon(IconName::Play)
                                                .label(if self.service_busy { "Working..." } else { "Start ETW Service" })
                                                .disabled(self.service_busy)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.trigger_service_action("start", cx);
                                                })),
                                        )
                                    })
                                    .child({
                                        let action = if self.svc_installed { "uninstall" } else { "install" };
                                        let label = if self.service_busy {
                                            "Working..."
                                        } else if self.svc_installed {
                                            "Uninstall Service"
                                        } else {
                                            "Install ETW Service"
                                        };
                                        Button::new("svc-toggle")
                                            .small()
                                            .when(self.svc_installed, |b| b.outline().icon(IconName::Server))
                                            .when(!self.svc_installed, |b| b.primary().icon(IconName::Shield))
                                            .label(label)
                                            .disabled(self.service_busy)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.trigger_service_action(action, cx);
                                            }))
                                    })
                                    .child(
                                        Button::new("cfg-export-diag")
                                            .outline()
                                            .small()
                                            .icon(IconName::FileText)
                                            .label("Export Support Bundle (Redacted JSON)")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.export_diagnostics_json(cx);
                                            })),
                                    )
                                    .when(!self.confirm_reset_defaults, |row| {
                                        row.child(
                                            Button::new("cfg-reset")
                                                .outline()
                                                .small()
                                                .icon(IconName::RotateCcw)
                                                .label("Reset Defaults")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.confirm_reset_defaults = true;
                                                    this.confirm_clear_history = false;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(self.confirm_reset_defaults, |row| {
                                        row.child(
                                            Button::new("cfg-reset-confirm")
                                                .danger()
                                                .small()
                                                .label("Confirm Reset Preferences (Keeps DB)")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.confirm_reset_defaults = false;
                                                    let bounds = this.cfg.studio_bounds;
                                                    let collapsed = this.cfg.studio_sidebar_collapsed;
                                                    let tour_completed = this.cfg.tour_completed;
                                                    this.cfg = Config {
                                                        studio_bounds: bounds,
                                                        studio_sidebar_collapsed: collapsed,
                                                        tour_completed,
                                                        ..Config::default()
                                                    };
                                                    this.designer_preview_dark = this.cfg.theme.is_dark_with(
                                                        omnimeter_core::sys::apps_are_dark(),
                                                        this.cfg.custom_theme.dark,
                                                    );
                                                    this.trace_input.update(cx, |s, cx| s.set_value(this.cfg.ping_target.clone(), window, cx));
                                                    this.ping_error = None;
                                                    this.save_and_apply(window, cx);
                                                    this.pending_ping_sync = true;
                                                    this.pending_repo_sync = true;
                                                    this.pending_trace_sync = true;
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Preferences reset to defaults (History database preserved)".into());
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("cfg-reset-cancel")
                                                .outline()
                                                .small()
                                                .label("Cancel")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.confirm_reset_defaults = false;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(!self.confirm_clear_history, |row| {
                                        row.child(
                                            Button::new("clear-hist-ask")
                                                .outline()
                                                .small()
                                                .disabled(self.maintenance_busy)
                                                .icon(IconName::Trash)
                                                .label("Clear History")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.confirm_clear_history = true;
                                                    this.confirm_reset_defaults = false;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(self.confirm_clear_history, |row| {
                                        row.child(
                                            Button::new("clear-hist-confirm")
                                                .danger()
                                                .small()
                                                .disabled(self.maintenance_busy)
                                                .label("Confirm Delete All History")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if this.maintenance_busy {
                                                        return;
                                                    }
                                                    this.confirm_clear_history = false;
                                                    this.maintenance_busy = true;
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Clearing traffic and Screen Time history...".into());
                                                    cx.spawn(async move |view, cx| {
                                                        let res = cx
                                                            .background_spawn(async { clear_saved_history(false) })
                                                            .await;
                                                        let _ = view.update(cx, |this, cx| {
                                                            this.maintenance_busy = false;
                                                            match res {
                                                                Ok(()) => {
                                                                    this.hist_rows.clear();
                                                                    this.hist_apps.clear();
                                                                    this.hist_hour_apps.clear();
                                                                    this.hist_pinned_hour = None;
                                                                    this.hist_selected_app = None;
                                                                    this.hist_app_series.clear();
                                                                    this.history_day_total = None;
                                                                    this.history_loaded_period = None;
                                                                    this.captured_period_bytes = 0;
                                                                    this.st_rows.clear();
                                                                    this.st_apps.clear();
                                                                    this.st_contexts.clear();
                                                                    this.st_today_apps.clear();
                                                                    this.st_today_contexts.clear();
                                                                    this.st_hour_apps.clear();
                                                                    this.st_hour_contexts.clear();
                                                                    this.st_pinned_hour = None;
                                                                    this.st_selected_app = None;
                                                                    this.st_selected_context = None;
                                                                    this.st_app_series.clear();
                                                                    this.st_day_total = tsdb::FocusDayTotals::default();
                                                                    this.screen_loaded_period = None;
                                                                    this.reload_history_async(cx);
                                                                    this.reload_screentime_async(cx);
                                                                    this.status_is_err = false;
                                                                    this.status_toast = Some(
                                                                        "Cleared all recorded traffic and Screen Time history".into(),
                                                                    );
                                                                }
                                                                Err(msg) => {
                                                                    this.status_is_err = true;
                                                                    this.status_toast = Some(msg);
                                                                }
                                                            }
                                                            cx.notify();
                                                        });
                                                    })
                                                    .detach();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("clear-hist-cancel")
                                                .outline()
                                                .small()
                                                .label("Cancel")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.confirm_clear_history = false;
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                    );
                }
                page = page.child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(cx.theme().foreground)
                                .child(if searching {
                                    "Maintenance · Backup, Restore & Maintenance"
                                } else {
                                    "Backup, Restore & Maintenance"
                                }),
                        )
                        .child(maint_panel),
                );
            }
        }
        // Section: Digital Wellbeing & Screen Time
        if searching || self.settings_section == SettingsSection::Wellbeing {
            let mut wb1_rows: Vec<gpui_kit::AnyElement> = Vec::new();
            let mut wb2_rows: Vec<gpui_kit::AnyElement> = Vec::new();
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Enable Digital Wellbeing tracking",
                "Record foreground active seconds, switches, and focus sessions into local history",
                "wellbeing screen time tracking enable",
                || {
                    settings_row_for(
                        vw,
                        "Enable Digital Wellbeing tracking",
                        "Record foreground active seconds, switches, and focus sessions into local history",
                        studio_switch("set-wb-enabled", self.cfg.wellbeing.enabled, cx)
                            .accessibility_label("Enable Screen Time tracking")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.enabled = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Pause Screen Time tracking",
                "Temporarily halt foreground logging without clearing existing history",
                "wellbeing pause screen time",
                || {
                    settings_row_for(
                        vw,
                        "Pause Screen Time tracking",
                        "Temporarily halt foreground logging without clearing existing history",
                        studio_switch("set-wb-paused", self.cfg.wellbeing.paused, cx)
                            .accessibility_label("Pause Screen Time recording")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.paused = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Track websites, workspaces & window titles",
                "Save recognized sites and shortened browser, editor, and document titles",
                "websites domains window titles browser context screen time",
                || {
                    settings_row_for(
                        vw,
                        "Track websites, workspaces & window titles",
                        if !self.cfg.wellbeing.track_window_context {
                            "New sites and titles are not recorded. Previously saved entries remain until retention removes them or you clear them below."
                        } else if !self.cfg.wellbeing.enabled || self.cfg.wellbeing.paused {
                            "Site and title recording resumes when Screen Time tracking is active."
                        } else {
                            "Save recognized sites and shortened browser, editor, and document titles on this device."
                        },
                        studio_switch("set-wb-ctx", self.cfg.wellbeing.track_window_context, cx)
                            .accessibility_label("Record websites, workspaces, and window titles")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.track_window_context = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Website and title history retention",
                "Keep site, workspace, and window-title records for calendar days",
                "retention websites titles privacy days",
                || {
                    settings_row_for(
                        vw,
                        "Website and title history retention",
                        if self.cfg.wellbeing.context_retention_days.is_none() {
                            "Using the existing history retention policy. Choose a separate duration to replace it."
                        } else {
                            "Keep site, workspace, and window-title records for this many calendar days."
                        },
                        h_flex().gap_1().flex_wrap().children([7, 30, 90, 365].into_iter().map(|days| {
                            Button::new(format!("context-retention-{days}"))
                                .xsmall()
                                .label(format!("{days}d"))
                                .when(self.cfg.wellbeing.context_retention_days == Some(days), |b| b.primary())
                                .when(self.cfg.wellbeing.context_retention_days != Some(days), |b| b.outline())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.confirm_clear_context_history = false;
                                    this.cfg.wellbeing.context_retention_days = Some(days);
                                    this.save_and_apply(window, cx);
                                }))
                        })).into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Clear website and title history",
                "Delete stored website, workspace, and window titles from this device",
                "delete clear titles privacy websites",
                || {
                    settings_row_for(
                        vw,
                        "Clear website and title history",
                        "Delete stored website, workspace, and window titles from this device. App time totals are kept.",
                        h_flex().gap_1().flex_wrap()
                            .when(!self.confirm_clear_context_history, |r| r.child(
                                Button::new("clear-contexts").small().outline().label("Clear titles")
                                    .disabled(self.maintenance_busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_clear_context_history = true;
                                        cx.notify();
                                    }))
                            ))
                            .when(self.confirm_clear_context_history, |r| r
                                .child(Button::new("clear-contexts-cancel").small().outline().label("Cancel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_clear_context_history = false;
                                        cx.notify();
                                    })))
                                .child(Button::new("clear-contexts-confirm").small().danger().label("Delete saved titles")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_clear_context_history = false;
                                        this.maintenance_busy = true;
                                        cx.spawn(async move |view, cx| {
                                            let result = cx.background_spawn(async { clear_saved_history(true) }).await;
                                            let _ = view.update(cx, |this, cx| {
                                                this.maintenance_busy = false;
                                                this.status_is_err = result.is_err();
                                                this.status_toast = Some(match result {
                                                    Ok(()) => {
                                                        this.st_contexts.clear();
                                                        this.st_hour_contexts.clear();
                                                        this.st_selected_context = None;
                                                        "Cleared saved website, workspace and window titles".into()
                                                    }
                                                    Err(err) => format!("Could not clear title history: {err}"),
                                                });
                                                cx.notify();
                                            });
                                        }).detach();
                                        cx.notify();
                                    })))
                            ).into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Count fullscreen & media playback while idle",
                "Keep counting active time when watching fullscreen video or active audio streams",
                "fullscreen media audio video playback idle",
                || {
                    settings_row_for(
                        vw,
                        "Count fullscreen & media playback while idle",
                        "Keep counting active time when watching fullscreen video or active audio streams without mouse input",
                        studio_switch("set-wb-media", self.cfg.wellbeing.count_media_while_idle, cx)
                            .accessibility_label("Count fullscreen and media playback while idle")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.count_media_while_idle = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Track background, split-screen & minimized states",
                "Detect side-by-side visible windows, background work, and minimized taskbar apps",
                "split screen minimized background windows multitasking",
                || {
                    settings_row_for(
                        vw,
                        "Track background, split-screen & minimized states",
                        "Detect side-by-side visible windows, active background audio/downloads/builds, and minimized taskbar apps",
                        studio_switch("set-wb-bg-states", self.cfg.wellbeing.track_background_states, cx)
                            .accessibility_label("Track background, split-screen, and minimized states")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.track_background_states = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Hide transient Windows shell overlays",
                "Filter SearchHost, ShellHost, LockApp, StartMenu and installer .tmp windows",
                "filter shell overlays windows searchhost",
                || {
                    settings_row_for(
                        vw,
                        "Hide transient Windows shell overlays",
                        "Filter SearchHost, ShellHost, LockApp, StartMenu and installer .tmp windows from Screen Time",
                        studio_switch("set-wb-filter-os", self.cfg.wellbeing.ignore_os_shell_overlays, cx)
                            .accessibility_label("Hide transient Windows shell overlays")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.ignore_os_shell_overlays = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Exclude OmniMeter from Screen Time",
                "Prevent time spent viewing OmniMeter Studio itself from skewing Top Apps",
                "exclude omnimeter self app screen time",
                || {
                    settings_row_for(
                        vw,
                        "Exclude OmniMeter from Screen Time",
                        "Prevent time spent viewing OmniMeter Studio itself from skewing your Top Apps and Categories",
                        studio_switch("set-wb-exclude-self", self.cfg.wellbeing.exclude_self_app, cx)
                            .accessibility_label("Exclude OmniMeter from Screen Time")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.exclude_self_app = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Smart site-aware category attribution",
                "Attribute browser time by website category",
                "categories attribution youtube github sites",
                || {
                    settings_row_for(
                        vw,
                        "Smart site-aware category attribution",
                        "Attribute browser time by website category (e.g. YouTube to Video & Streaming, GitHub to Code & Dev, Gemini to AI & Research, X to Social Media)",
                        studio_switch("set-wb-smart-cat", self.cfg.wellbeing.smart_context_categories, cx)
                            .accessibility_label("Smart site-aware category attribution")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.smart_context_categories = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Suppress Private / Incognito browser titles",
                "Do not record page titles or site contexts when InPrivate, Incognito, or Private Browsing is active",
                "incognito inprivate private browsing suppress privacy",
                || {
                    settings_row_for(
                        vw,
                        "Suppress Private / Incognito browser titles",
                        "Do not record page titles or site contexts when InPrivate, Incognito, or Private Browsing is active.",
                        studio_switch("set-wb-priv-sup", self.cfg.wellbeing.suppress_private_browsing, cx)
                            .accessibility_label("Suppress private browsing titles")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.suppress_private_browsing = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Domain-only browser context",
                "Group browser time by site/domain category only instead of retaining specific window titles",
                "domain only browser privacy strip titles",
                || {
                    settings_row_for(
                        vw,
                        "Domain-only browser context",
                        "Group browser time by site/domain category only instead of retaining specific window titles.",
                        studio_switch("set-wb-dom-only", self.cfg.wellbeing.domain_only_browser_tracking, cx)
                            .accessibility_label("Domain-only browser tracking")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.domain_only_browser_tracking = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb1_rows,
                &search_q,
                "Idle inactivity threshold",
                "Stop counting time when keyboard/mouse stays idle",
                "idle timeout threshold keyboard mouse",
                || {
                    settings_row_for(
                        vw,
                        "Idle inactivity threshold",
                        "Stop counting time when keyboard/mouse stays idle beyond this duration",
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children([60u32, 120, 300, 600].into_iter().map(|secs| {
                                let active = self.cfg.wellbeing.idle_threshold_secs == secs;
                                let b = Button::new(("set-wb-idle", secs as usize)).xsmall();
                                let b = if active { b.primary() } else { b.outline() };
                                b.label(format::duration_compact(u64::from(secs))).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.cfg.wellbeing.idle_threshold_secs = secs;
                                        this.save_and_apply(window, cx);
                                    }),
                                )
                            }))
                            .into_any_element(),
                        None,
                        cx,
                    )
                    .into_any_element()
                },
            );

            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Default Focus session length",
                "Focus session timer default duration",
                "focus session pomodoro timer duration",
                || {
                    settings_row_for(
                        vw,
                        "Default Focus session length",
                        &format!("The tray menu, Command Palette, and Live Monitor start a {}-minute session by default.", self.cfg.wellbeing.focus_minutes),
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children([15u32, 25, 45, 60].into_iter().map(|mins| {
                                let active = self.cfg.wellbeing.focus_minutes == mins;
                                let b = Button::new(("set-wb-foc", mins as usize)).xsmall();
                                let b = if active { b.primary() } else { b.outline() };
                                b.label(format!("{mins}m")).on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.wellbeing.focus_minutes = mins;
                                    this.save_and_apply(window, cx);
                                }))
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "20-20-20 Eye-Rest reminder",
                "Notify to look away briefly after continuous active screen use",
                "eye rest 20-20-20 reminder break",
                || {
                    settings_row_for(
                        vw,
                        "20-20-20 Eye-Rest reminder",
                        "Notify to look away briefly after continuous active screen use",
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children(
                                [
                                    (0u32, "Off"),
                                    (15, "15m"),
                                    (20, "20m"),
                                    (30, "30m"),
                                    (45, "45m"),
                                ]
                                .into_iter()
                                .map(|(mins, lbl)| {
                                    let active = self.cfg.wellbeing.eye_rest_interval_mins == mins;
                                    let b = Button::new(("set-wb-eye", mins as usize)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(lbl).on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.cfg.wellbeing.eye_rest_interval_mins = mins;
                                            this.save_and_apply(window, cx);
                                        },
                                    ))
                                }),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Daily total Screen Time limit",
                "Warn when cumulative active screen time reaches daily cap",
                "daily screen limit cap budget",
                || {
                    settings_row_for(
                        vw,
                        "Daily total Screen Time limit",
                        "Warn when cumulative active screen time reaches your daily cap",
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children(
                                [
                                    (0u32, "Off"),
                                    (120, "2h"),
                                    (240, "4h"),
                                    (360, "6h"),
                                    (480, "8h"),
                                    (600, "10h"),
                                ]
                                .into_iter()
                                .map(|(mins, lbl)| {
                                    let active = self.cfg.wellbeing.daily_screen_limit_mins == mins;
                                    let b = Button::new(("set-wb-cap", mins as usize)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(lbl).on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.cfg.wellbeing.daily_screen_limit_mins = mins;
                                            this.save_and_apply(window, cx);
                                        },
                                    ))
                                }),
                            )
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if self.cfg.wellbeing.daily_screen_limit_mins > 0 || searching {
                push_settings_row(
                    &mut wb2_rows,
                    &search_q,
                    "Daily cap notification mode",
                    "Choose single notification or repeating 15-minute nudge",
                    "daily cap nudge notify mode",
                    || {
                        settings_row_for(
                            vw,
                            "Daily cap notification mode",
                            "Choose between a single notification or repeating 15-minute reminders once over cap",
                            h_flex()
                                .flex_wrap()
                                .gap_1()
                                .children([LimitAction::Notify, LimitAction::Nudge].into_iter().enumerate().map(|(ix, act)| {
                                    let active = self.cfg.wellbeing.daily_limit_action == act;
                                    let b = Button::new(("set-wb-cap-act", ix)).xsmall();
                                    let b = if active { b.primary() } else { b.outline() };
                                    b.label(act.label()).on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.wellbeing.daily_limit_action = act;
                                        this.save_and_apply(window, cx);
                                    }))
                                }))
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        )
                        .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Bedtime Wind-Down reminder",
                "Notify when actively using your PC inside night wind-down window",
                "bedtime wind down night reminder sleep",
                || {
                    settings_row_for(
                        vw,
                        "Bedtime Wind-Down reminder",
                        "Notify when actively using your PC inside your configured night wind-down window",
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                studio_switch("set-wb-bed", self.cfg.wellbeing.bedtime_enabled, cx)
                                    .accessibility_label("Enable bedtime wind-down reminder")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.wellbeing.bedtime_enabled = v;
                                        this.save_and_apply(window, cx);
                                    })),
                            )
                            .when(self.cfg.wellbeing.bedtime_enabled, |row| {
                                row.child(meta_chip(
                                    &format::clock_window(
                                        u32::from(self.cfg.wellbeing.bedtime_start_hour),
                                        u32::from(self.cfg.wellbeing.bedtime_end_hour),
                                        self.cfg.use_24h_clock(),
                                    ),
                                    None,
                                    cx,
                                ))
                                .child(
                                    Button::new("set-wb-bed-start-dec")
                                        .xsmall()
                                        .outline()
                                        .accessibility_label("Move bedtime start one hour earlier")
                                        .label("Start -1h")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.wellbeing.bedtime_start_hour =
                                                (this.cfg.wellbeing.bedtime_start_hour + 23) % 24;
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("set-wb-bed-start")
                                        .xsmall()
                                        .outline()
                                        .accessibility_label("Move bedtime start one hour later")
                                        .label("Start +1h")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.wellbeing.bedtime_start_hour = (this.cfg.wellbeing.bedtime_start_hour + 1) % 24;
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("set-wb-bed-end-dec")
                                        .xsmall()
                                        .outline()
                                        .accessibility_label("Move bedtime end one hour earlier")
                                        .label("End -1h")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.wellbeing.bedtime_end_hour =
                                                (this.cfg.wellbeing.bedtime_end_hour + 23) % 24;
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("set-wb-bed-end")
                                        .xsmall()
                                        .outline()
                                        .accessibility_label("Move bedtime end one hour later")
                                        .label("End +1h")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.wellbeing.bedtime_end_hour = (this.cfg.wellbeing.bedtime_end_hour + 1) % 24;
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                            })
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Day rollover hour",
                "Choose when Screen Time day resets so late-night hours stay attributed to yesterday",
                "rollover reset midnight hour late night",
                || {
                    settings_row_for(
                        vw,
                        "Day rollover hour",
                        "Choose when your Screen Time day resets so late-night hours stay attributed to yesterday",
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children([0u8, 2, 3, 4, 5, 6].into_iter().map(|hr| {
                                let active = self.cfg.wellbeing.day_rollover_hour == hr;
                                let lbl = if hr == 0 {
                                    "Midnight".to_string()
                                } else {
                                    format::clock_hour_point(u32::from(hr), self.cfg.use_24h_clock())
                                };
                                let b = Button::new(("set-wb-rollover", usize::from(hr))).xsmall();
                                let b = if active { b.primary() } else { b.outline() };
                                b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                    this.cfg.wellbeing.day_rollover_hour = hr;
                                    this.save_and_apply(window, cx);
                                    this.reload_screentime_async(cx);
                                }))
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Separate weekend limits & bedtime schedule",
                "Use relaxed or custom daily screen cap and wind-down hours on Saturdays and Sundays",
                "weekend schedule saturday sunday cap bedtime",
                || {
                    settings_row_for(
                        vw,
                        "Separate weekend limits & bedtime schedule",
                        "Use relaxed or custom daily screen cap and wind-down hours on Saturdays and Sundays",
                        studio_switch("set-wb-wknd", self.cfg.wellbeing.weekend_schedule_enabled, cx)
                            .accessibility_label("Enable separate weekend wellbeing schedule")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.wellbeing.weekend_schedule_enabled = v;
                                this.save_and_apply(window, cx);
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            if self.cfg.wellbeing.weekend_schedule_enabled || searching {
                push_settings_row(
                    &mut wb2_rows,
                    &search_q,
                    "Weekend daily Screen Time limit",
                    "Applies on Saturday and Sunday instead of weekday cap",
                    "weekend daily limit cap",
                    || {
                        settings_row_for(
                            vw,
                            "Weekend daily Screen Time limit",
                            "Applies on Saturday and Sunday instead of your weekday cap",
                            h_flex()
                                .flex_wrap()
                                .gap_1()
                                .children(
                                    [
                                        (0u32, "Off"),
                                        (120, "2h"),
                                        (240, "4h"),
                                        (360, "6h"),
                                        (480, "8h"),
                                        (600, "10h"),
                                    ]
                                    .into_iter()
                                    .map(|(mins, lbl)| {
                                        let active =
                                            self.cfg.wellbeing.weekend_daily_screen_limit_mins
                                                == mins;
                                        let b = Button::new(("set-wb-wknd-cap", mins as usize))
                                            .xsmall();
                                        let b = if active { b.primary() } else { b.outline() };
                                        b.label(lbl).on_click(cx.listener(
                                            move |this, _, window, cx| {
                                                this.cfg
                                                    .wellbeing
                                                    .weekend_daily_screen_limit_mins = mins;
                                                this.save_and_apply(window, cx);
                                            },
                                        ))
                                    }),
                                )
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        )
                        .into_any_element()
                    },
                );
                push_settings_row(
                    &mut wb2_rows,
                    &search_q,
                    "Weekend Bedtime Wind-Down window",
                    "Night reminder schedule active on Saturday and Sunday",
                    "weekend bedtime wind down",
                    || {
                        settings_row_for(
                            vw,
                            "Weekend Bedtime Wind-Down window",
                            "Night reminder schedule active on Saturday and Sunday",
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    studio_switch(
                                        "set-wb-wknd-bed",
                                        self.cfg.wellbeing.weekend_bedtime_enabled,
                                        cx,
                                    )
                                    .accessibility_label(
                                        "Enable weekend bedtime wind-down reminder",
                                    )
                                    .on_click(cx.listener(
                                        |this, &v, window, cx| {
                                            this.cfg.wellbeing.weekend_bedtime_enabled = v;
                                            this.save_and_apply(window, cx);
                                        },
                                    )),
                                )
                                .when(self.cfg.wellbeing.weekend_bedtime_enabled, |row| {
                                    row.child(meta_chip(
                                        &format::clock_window(
                                            u32::from(
                                                self.cfg.wellbeing.weekend_bedtime_start_hour,
                                            ),
                                            u32::from(self.cfg.wellbeing.weekend_bedtime_end_hour),
                                            self.cfg.use_24h_clock(),
                                        ),
                                        None,
                                        cx,
                                    ))
                                    .child(
                                        Button::new("set-wb-wknd-bed-start-dec")
                                            .xsmall()
                                            .outline()
                                            .accessibility_label(
                                                "Move weekend bedtime start one hour earlier",
                                            )
                                            .label("Start -1h")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.wellbeing.weekend_bedtime_start_hour =
                                                    (this.cfg.wellbeing.weekend_bedtime_start_hour
                                                        + 23)
                                                        % 24;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("set-wb-wknd-bed-start")
                                            .xsmall()
                                            .outline()
                                            .accessibility_label(
                                                "Move weekend bedtime start one hour later",
                                            )
                                            .label("Start +1h")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.wellbeing.weekend_bedtime_start_hour =
                                                    (this.cfg.wellbeing.weekend_bedtime_start_hour
                                                        + 1)
                                                        % 24;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("set-wb-wknd-bed-end-dec")
                                            .xsmall()
                                            .outline()
                                            .accessibility_label(
                                                "Move weekend bedtime end one hour earlier",
                                            )
                                            .label("End -1h")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.wellbeing.weekend_bedtime_end_hour =
                                                    (this.cfg.wellbeing.weekend_bedtime_end_hour
                                                        + 23)
                                                        % 24;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("set-wb-wknd-bed-end")
                                            .xsmall()
                                            .outline()
                                            .accessibility_label(
                                                "Move weekend bedtime end one hour later",
                                            )
                                            .label("End +1h")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.wellbeing.weekend_bedtime_end_hour =
                                                    (this.cfg.wellbeing.weekend_bedtime_end_hour
                                                        + 1)
                                                        % 24;
                                                this.save_and_apply(window, cx);
                                            })),
                                    )
                                })
                                .into_any_element(),
                            Some(hairline.opacity(0.6)),
                            cx,
                        )
                        .into_any_element()
                    },
                );
            }
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "App limits, category budgets & custom rules",
                "Manage app caps, category budgets, and app/site overrides",
                "app limits category budgets custom rules screen time",
                || {
                    settings_row_for(
                        vw,
                        "App limits, category budgets & custom rules",
                        &format!(
                            "{} app limits · {} category budgets · {} custom labels · {} app/site rules configured",
                            self.cfg.wellbeing.app_limits.len(),
                            self.cfg.wellbeing.category_limits.values().filter(|r| r.daily_mins > 0).count(),
                            self.cfg.wellbeing.custom_categories.len(),
                            self.cfg.wellbeing.category_overrides.len()
                                + self.cfg.wellbeing.context_overrides.len()
                                + self.cfg.wellbeing.custom_app_categories.len()
                                + self.cfg.wellbeing.custom_context_categories.len(),
                        ),
                        Button::new("set-wb-open-st")
                            .small()
                            .outline()
                            .icon(IconName::SlidersHorizontal)
                            .label("Rules & Budgets")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.push_nav_return("Preferences", cx);
                                this.st_show_rules = true;
                                this.navigate_to_page(StudioPage::ScreenTime, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        Some(hairline.opacity(0.6)),
                        cx,
                    )
                    .into_any_element()
                },
            );
            push_settings_row(
                &mut wb2_rows,
                &search_q,
                "Privacy Exclusions & SQLite Footprint",
                "Exclude apps or domains from Screen Time, alerts, and logging",
                "privacy exclusion blacklist filter app domain sqlite footprint",
                || {
                    let has_ex = !self.cfg.wellbeing.excluded_apps.is_empty()
                        || !self.cfg.wellbeing.excluded_domains.is_empty();
                    v_flex()
                        .child(settings_row_for(
                            vw,
                            "Privacy Exclusions & SQLite Footprint",
                            &format!(
                                "{} app exclusions · {} site/domain exclusions · DB {} ({} min · {} day · {} SRUM rows)",
                                self.cfg.wellbeing.excluded_apps.len(),
                                self.cfg.wellbeing.excluded_domains.len(),
                                format::bytes_with_unit(self.db_stats.size_bytes, self.cfg.limits.decimal_gb),
                                self.db_stats.minute_rows,
                                self.db_stats.day_rows,
                                self.db_stats.srum_rows,
                            ),
                            h_flex()
                                .gap_1p5()
                                .flex_wrap()
                                .items_center()
                                .child(
                                    Button::new("priv-type-toggle")
                                        .xsmall()
                                        .outline()
                                        .label(if self.privacy_rule_is_domain { "Type: Domain" } else { "Type: App .exe" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.privacy_rule_is_domain = !this.privacy_rule_is_domain;
                                            cx.notify();
                                        })),
                                )
                                .child(div().w(px(170.)).child(Input::new(&self.privacy_rule_input).small().aria_label("App or domain to exclude")))
                                .child(
                                    Button::new("priv-add-btn")
                                        .small()
                                        .primary()
                                        .label("Exclude")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_privacy_exclusion_from_input(window, cx);
                                        })),
                                )
                                .into_any_element(),
                            if !has_ex { None } else { Some(hairline.opacity(0.6)) },
                            cx,
                        ))
                        .when(has_ex, |panel| {
                            panel.child(
                                h_flex()
                                    .px_4()
                                    .py_2p5()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .children(self.cfg.wellbeing.excluded_apps.iter().enumerate().map(|(i, app)| {
                                        let rm = app.clone();
                                        Button::new(("rm-ex-app", i))
                                            .xsmall()
                                            .outline()
                                            .label(format!("App: {app} ×"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.cfg.wellbeing.excluded_apps.retain(|x| x != &rm);
                                                this.save_and_apply(window, cx);
                                            }))
                                    }))
                                    .children(self.cfg.wellbeing.excluded_domains.iter().enumerate().map(|(i, dom)| {
                                        let rm = dom.clone();
                                        Button::new(("rm-ex-dom", i))
                                            .xsmall()
                                            .outline()
                                            .label(format!("Site: {dom} ×"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.cfg.wellbeing.excluded_domains.retain(|x| x != &rm);
                                                this.save_and_apply(window, cx);
                                            }))
                                    })),
                            )
                        })
                        .into_any_element()
                },
            );
            total_search_matches += wb1_rows.len() + wb2_rows.len();
            if !wb1_rows.is_empty() || !wb2_rows.is_empty() {
                page = page.child(
                    v_flex()
                        .gap_2()
                        .when(!wb1_rows.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(if searching {
                                        "Wellbeing · Screen Time & Activity Tracking"
                                    } else {
                                        "Screen Time & Activity Tracking"
                                    }),
                            )
                            .child(hairline_panel(cx).overflow_hidden().children(wb1_rows))
                        })
                        .when(!wb2_rows.is_empty(), |col| {
                            col.child(
                                div()
                                    .mt_2()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(if searching {
                                        "Wellbeing · Focus, Eye Rest & Daily Limits"
                                    } else {
                                        "Focus, Eye Rest & Daily Limits"
                                    }),
                            )
                            .child(hairline_panel(cx).overflow_hidden().children(wb2_rows))
                        }),
                );
            }
        }
        if searching && total_search_matches == 0 {
            page = page.child(
                hairline_panel(cx)
                    .p_6()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(format!("No settings match \"{search_q}\"")))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Try keywords like backup, privacy, 12h, CGNAT, OSD, retention, or passphrase."))
                    .child(
                        Button::new("set-search-empty-clear")
                            .small()
                            .outline()
                            .icon(IconName::X)
                            .label("Clear search")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.settings_search_input.update(cx, |s, cx| s.set_value("", window, cx));
                                cx.notify();
                            })),
                    ),
            );
        }
        page
    }
}

impl OmniStudio {
    fn telemetry_diagnostics(&self, cx: &Context<Self>) -> impl IntoElement {
        use omnimeter_ipc::shm::{
            AppsServiceState, VALID_BATTERY, VALID_CPU, VALID_DISK_IO, VALID_GPU, VALID_MEMORY,
        };

        let sample = self.snap.latest().unwrap_or_default();
        let now = chrono::Utc::now().timestamp_millis();
        let fresh = self.snap.is_fresh();
        let gpu_name = omnimeter_sensors::gpu::select_gpu(&self.snap.gpus, &self.cfg.preferred_gpu)
            .map_or("No graphics adapter detected", |(_, gpu)| gpu.name.as_str());
        let has_bat = sample.valid_mask & VALID_BATTERY != 0;
        let desktop_ac = self.is_desktop_ac_pc() && !has_bat;
        let power_diag = if desktop_ac {
            (
                "Power supply",
                "Desktop Direct AC (no battery)",
                true,
                sample.timestamp_ms,
            )
        } else {
            (
                "Battery charge",
                "Windows power status",
                has_bat,
                sample.timestamp_ms,
            )
        };
        let readings = [
            (
                "CPU utilization",
                "Windows processor counters",
                sample.valid_mask & VALID_CPU != 0,
                sample.cpu_timestamp_ms,
            ),
            (
                "CPU temperature",
                sample.cpu_temperature_diagnostic(),
                sample.cpu_temp_c > 0.0,
                sample.thermal_timestamp_ms,
            ),
            (
                "CPU package power",
                sample.cpu_power_label(),
                sample.cpu_power_w > 0.0,
                sample.thermal_timestamp_ms,
            ),
            (
                "Memory",
                "Windows physical memory counters",
                sample.valid_mask & VALID_MEMORY != 0,
                sample.memory_timestamp_ms,
            ),
            (
                "GPU utilization",
                gpu_name,
                sample.valid_mask & VALID_GPU != 0,
                sample.gpu_timestamp_ms,
            ),
            (
                "Storage throughput",
                "Windows volume counters",
                sample.valid_mask & VALID_DISK_IO != 0,
                sample.disk_timestamp_ms,
            ),
            power_diag,
            (
                "Interface traffic",
                "Windows network adapter counters",
                sample.net_speeds(false).is_some(),
                sample.timestamp_ms,
            ),
            (
                "Internet latency",
                "Windows ICMP echo",
                sample.ping_for_target(&self.cfg.ping_target).is_some(),
                sample.probe_timestamp_ms,
            ),
        ];
        let capture = match self.snap.apps_state {
            _ if !fresh => "Agent telemetry unavailable".into(),
            AppsServiceState::Counting => format!(
                "Active · {} lost · Bus.v15/Svc.v5 truncated: {} apps / {} win / {} gpus / {} disks",
                self.snap.etw_events_lost,
                self.snap.truncated_apps,
                self.snap.truncated_windows,
                self.snap.truncated_gpus,
                self.snap.truncated_disks,
            ),
            AppsServiceState::Off => "Capture off".into(),
            AppsServiceState::Error => "Capture unavailable".into(),
        };
        div()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("Telemetry diagnostics"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Per-app capture · {capture}")),
                    )
                    .children(readings.into_iter().map(
                        |(metric, provider, available, observed)| {
                            let status = if observed <= 0 || !available {
                                "Unavailable".into()
                            } else {
                                let age = now.saturating_sub(observed).max(0) as f64 / 1000.0;
                                if fresh {
                                    format!("{age:.1}s ago")
                                } else {
                                    format!("Stale · {age:.0}s ago")
                                }
                            };
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .justify_between()
                                .text_xs()
                                .child(div().child(metric))
                                .child(
                                    div()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("{provider} · {status}")),
                                )
                        },
                    )),
            )
    }
}

const MBPS_BYTES: f64 = 125_000.0;

fn heat_base_and_steps(idx: u8, unit: UnitMode, decimal_gb: bool) -> (f64, f64, f64, f64) {
    let base = if unit == UnitMode::Bits {
        MBPS_BYTES
    } else if decimal_gb {
        1_000_000.0
    } else {
        MB
    };
    match unit {
        UnitMode::Bits => {
            let step = match idx {
                0 => 4.0 * base,
                1 => 20.0 * base,
                _ => 50.0 * base,
            };
            (base, step, 1.0 * base, 4_000.0 * base)
        }
        UnitMode::Bytes => {
            let step = match idx {
                0 => 0.5 * base,
                1 => 2.0 * base,
                _ => 5.0 * base,
            };
            (base, step, 0.5 * base, 500.0 * base)
        }
    }
}

fn step_heat_threshold(
    heat: &mut config::Heat,
    idx: u8,
    dir: f64,
    unit: UnitMode,
    decimal_gb: bool,
) {
    let (base, step, min_busy, max_extreme) = heat_base_and_steps(idx, unit, decimal_gb);
    let min_gap = if unit == UnitMode::Bits {
        2.0 * base
    } else {
        0.5 * base
    };
    let delta = step * dir;
    match idx {
        0 => heat.busy = (heat.busy + delta).clamp(min_busy, (heat.heavy - min_gap).max(min_busy)),
        1 => {
            heat.heavy = (heat.heavy + delta).clamp(
                heat.busy + min_gap,
                (heat.extreme - min_gap).max(heat.busy + min_gap),
            )
        }
        _ => heat.extreme = (heat.extreme + delta).clamp(heat.heavy + min_gap, max_extreme),
    }
}

fn format_heat_value(val: f64, unit: UnitMode, decimal_gb: bool) -> String {
    let (scaled, suffix) = if unit == UnitMode::Bits {
        (val / MBPS_BYTES, "Mbps")
    } else if decimal_gb {
        (val / 1_000_000.0, "MB/s")
    } else {
        (val / MB, "MiB/s")
    };
    if (scaled - scaled.round()).abs() < 0.05 {
        format!("{:.0} {suffix}", scaled.round())
    } else {
        format!("{scaled:.1} {suffix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_heat_steps_and_formats_consistently_across_units() {
        let mut heat = config::Heat {
            enabled: true,
            busy: 8.0 * MBPS_BYTES,
            heavy: 80.0 * MBPS_BYTES,
            extreme: 320.0 * MBPS_BYTES,
        };
        assert_eq!(
            format_heat_value(heat.busy, UnitMode::Bits, false),
            "8 Mbps"
        );
        step_heat_threshold(&mut heat, 0, 1.0, UnitMode::Bits, false);
        assert_eq!(
            format_heat_value(heat.busy, UnitMode::Bits, false),
            "12 Mbps"
        );

        heat.busy = 1.0 * 1_000_000.0;
        step_heat_threshold(&mut heat, 0, -1.0, UnitMode::Bytes, true);
        assert_eq!(
            format_heat_value(heat.busy, UnitMode::Bytes, true),
            "0.5 MB/s"
        );

        heat.busy = 1.5 * MB;
        assert_eq!(
            format_heat_value(heat.busy, UnitMode::Bytes, false),
            "1.5 MiB/s"
        );
    }
}
