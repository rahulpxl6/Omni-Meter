use super::{
    pick_open_restore_path, pick_save_backup_path, section_heading, segmented_tabs,
    settings_row_for, stepper_value_badge, studio_switch, SegSize, SettingsSection,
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
    self, BarShows, ClockFormat, Config, ExportFormat, LimitAction, MetricChip, OsdCorner,
    OsdShortcut, PaletteShortcut, PaletteSizeMode, MB,
};
use omnimeter_ipc::shm::StudioPage;
use omnimeter_core::format::{self, UnitMode};
use omnimeter_core::limits;
use omnimeter_ipc::control::{self, ControlCommand};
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
        if !(self.cfg.limits.daily.on || self.cfg.limits.weekly.on || self.cfg.limits.monthly.on) {
            self.quota_usage.clear();
            return;
        }
        if self.quota_busy {
            return;
        }
        self.quota_busy = true;
        let limits_cfg = self.cfg.limits.clone();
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
                    Some(limits::usages(
                        &limits_cfg,
                        d,
                        today,
                        (week.0 + today.0, week.1 + today.1),
                        (month.0 + today.0, month.1 + today.1),
                    ))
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

        v_flex()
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
                        if compact_tabs { SegSize::XSmall } else { SegSize::Small },
                        [
                            "General",
                            "Monitoring",
                            "Wellbeing",
                            if compact_tabs { "Limits" } else { "Data limits" },
                            "Maintenance",
                        ],
                        cx.listener(|this, ix: &usize, _, cx| {
                            let sections = [
                                SettingsSection::General,
                                SettingsSection::Monitoring,
                                SettingsSection::Wellbeing,
                                SettingsSection::Quotas,
                                SettingsSection::Maintenance,
                            ];
                            if let Some(&section) = sections.get(*ix) {
                                this.settings_section = section;
                                this.confirm_clear_history = false;
                                this.confirm_reset_defaults = false;
                                if section == SettingsSection::Quotas {
                                    this.refresh_quota_usage(cx);
                                }
                                if section == SettingsSection::Monitoring && !this.alert_events_loaded {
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
            // Section 1: General & Windows Integration
            .when(self.settings_section == SettingsSection::General, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(section_heading(None, "Startup and appearance", cx))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
                                "Display Speed Units",
                                &format!(
                                    "Example at the current settings: {}",
                                    format::speed_with_base(1_234_567.0, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb)
                                ),
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Button::new("unit-bytes").small().when(self.cfg.unit == UnitMode::Bytes, |b| b.primary()).when(self.cfg.unit != UnitMode::Bytes, |b| b.outline()).label(if self.cfg.limits.decimal_gb { "Bytes (MB/s)" } else { "Bytes (MiB/s)" }).on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bytes;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("unit-bits").small().when(self.cfg.unit == UnitMode::Bits, |b| b.primary()).when(self.cfg.unit != UnitMode::Bits, |b| b.outline()).label("Bits (Mbps)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.unit = UnitMode::Bits;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw,
                                "Data & Capacity Units",
                                &format!(
                                    "Use decimal GB (1000³) or binary GiB (1024³) everywhere · Example: {}",
                                    format::bytes_with_unit(1_500_000_000, self.cfg.limits.decimal_gb)
                                ),
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Button::new("gen-unit-gb").small().when(self.cfg.limits.decimal_gb, |b| b.primary()).when(!self.cfg.limits.decimal_gb, |b| b.outline()).label("GB (1000³)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = true;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("gen-unit-gib").small().when(!self.cfg.limits.decimal_gb, |b| b.primary()).when(self.cfg.limits.decimal_gb, |b| b.outline()).label("GiB (1024³)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = false;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw,
                                "Speed precision",
                                &format!(
                                    "Choose how many decimal places speed readings display · Example: {}",
                                    format::speed_with_base(12_345_678.0, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb)
                                ),
                                h_flex().gap_1p5().flex_wrap().children([
                                    (format::Decimals::Auto, "Auto"),
                                    (format::Decimals::One, "1 decimal"),
                                    (format::Decimals::Two, "2 decimals"),
                                ].into_iter().map(|(precision, label)| {
                                    Button::new(format!("speed-precision-{precision:?}")).small()
                                        .when(self.cfg.decimals == precision, |b| b.primary())
                                        .when(self.cfg.decimals != precision, |b| b.outline())
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.decimals = precision;
                                            this.save_and_apply(window, cx);
                                        }))
                                })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row_for(vw,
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
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row_for(vw,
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
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row_for(vw, 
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
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .when(self.cfg.palette_size == PaletteSizeMode::Custom, |panel| {
                                panel.child(settings_row_for(vw, 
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
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("W"))
                                                .child(Button::new("pal-w-dec").small().outline().accessibility_label("Decrease palette width").label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width = this.cfg.palette_custom_width.saturating_sub(20).max(420);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{} px", self.cfg.palette_custom_width), cx))
                                                .child(Button::new("pal-w-inc").small().outline().accessibility_label("Increase palette width").label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width = (this.cfg.palette_custom_width + 20).min(1080);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("H"))
                                                .child(Button::new("pal-h-dec").small().outline().accessibility_label("Decrease palette height").label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height = this.cfg.palette_custom_height.saturating_sub(20).max(360);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{} px", self.cfg.palette_custom_height), cx))
                                                .child(Button::new("pal-h-inc").small().outline().accessibility_label("Increase palette height").label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height = (this.cfg.palette_custom_height + 20).min(860);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                ))
                            })
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
                                "Animate changes",
                                "Ease pill network speeds and hover effects, and animate Studio panels. The pill respects Windows animation settings.",
                                studio_switch("set-anim", self.cfg.animations, cx)
                                    .accessibility_label("Animate transitions")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.animations = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                None,
                                cx,
                            )),
                    ),
            ))
            // Section 2: Sensors & Alerts
            .when(self.settings_section == SettingsSection::Monitoring, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Overlay, traffic scope and alerts"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
                                "Desktop performance overlay",
                                "Show a separate click-through Gaming OSD overlay in the selected screen corner.",
                                studio_switch("toggle-osd", self.cfg.show_osd, cx)
                                    .accessibility_label("Show desktop performance overlay")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.show_osd = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(
                                div().when(!self.cfg.show_osd, |el| el.opacity(0.55)).child(settings_row_for(vw, 
                                    "Overlay screen corner",
                                    "Choose where the Gaming OSD anchors on the active monitor.",
                                    h_flex()
                                        .gap_1p5()
                                        .flex_wrap()
                                        .children([
                                            (OsdCorner::TopLeft, "Top-Left"),
                                            (OsdCorner::TopRight, "Top-Right"),
                                            (OsdCorner::BottomLeft, "Bottom-Left"),
                                            (OsdCorner::BottomRight, "Bottom-Right"),
                                        ].into_iter().map(|(corner, label)| {
                                            let active = self.cfg.osd_corner == corner;
                                            Button::new(format!("osd-corner-{corner:?}"))
                                                .small()
                                                .disabled(!self.cfg.show_osd)
                                                .when(active, |b| b.primary())
                                                .when(!active, |b| b.outline())
                                                .label(label)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.cfg.osd_corner = corner;
                                                    this.save_and_apply(window, cx);
                                                }))
                                        }))
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                )),
                            )
                            .child(
                                div().when(!self.cfg.show_osd, |el| el.opacity(0.55)).child(settings_row_for(vw, 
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
                                            Button::new(format!("osd-chip-{}", chip.key()))
                                                .small()
                                                .disabled(!self.cfg.show_osd || (selected && self.cfg.osd_chips.len() <= 1))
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
                                )),
                            )
                                .child(settings_row_for(vw, 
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
                                                .when(!self.cfg.show_osd, |el| el.opacity(0.55))
                                                .child(
                                                    studio_switch("osd-fps-toggle", self.cfg.osd_show_fps, cx)
                                                        .disabled(!self.cfg.show_osd)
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
                                ))
                            .child(div().when(!self.cfg.show_osd, |el| el.opacity(0.55)).child(settings_row_for(vw, 
                                "Overlay background opacity",
                                if self.cfg.show_osd {
                                    "Adjust Gaming OSD background opacity from 25% to 100%."
                                } else {
                                    "Enable Desktop performance overlay to adjust background opacity."
                                },
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(Button::new("osd-op-dec").small().outline().disabled(!self.cfg.show_osd || self.cfg.osd_opacity <= 25).accessibility_label("Decrease overlay background opacity").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.osd_opacity = this.cfg.osd_opacity.saturating_sub(15).max(25);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{}%", self.cfg.osd_opacity), cx))
                                    .child(Button::new("osd-op-inc").small().outline().disabled(!self.cfg.show_osd || self.cfg.osd_opacity >= 100).accessibility_label("Increase overlay background opacity").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.osd_opacity = (this.cfg.osd_opacity + 15).min(100);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            )))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(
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
                                )),
                            )
                            .when(!self.is_desktop_ac_pc() || self.cfg.alerts.battery_charge_alerts, |col| {
                                col.child(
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
                                )),
                            )
                            })
                            .child(
                                div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row_for(vw, 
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
                                            let lbl = if gb <= 0.0 { "Off".to_string() } else { format!("{gb:.0} {unit}") };
                                            let active = (self.cfg.alerts.app_hourly_gb_limit - gb).abs() < 0.05;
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
                                    None,
                                    cx,
                                )),
                            ),
                    )
                    .child(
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
                                    .when(!self.alert_events.is_empty(), |r| {
                                        r.child(
                                            Button::new("alerts-clear")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::Trash)
                                                .label("Clear Timeline")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.clear_alert_events_async(cx);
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
                    ),
            ))
            // Section 3: Data Quotas & Retention (neatly separated aligned rows with inline steppers)
            .when(self.settings_section == SettingsSection::Quotas, |page| {
                let cap_unit = if self.cfg.limits.decimal_gb { "GB" } else { "GiB" };
                let unit_desc = if self.cfg.limits.decimal_gb { "Units: GB (1000³)" } else { "Units: GiB (1024³)" };
                page.child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Data Quotas & Archive Retention"))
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
                                                this.settings_section = SettingsSection::General;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
                                "Daily Traffic Limit",
                                "Alert when daily combined or download usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-day", self.cfg.limits.daily.on, cx).accessibility_label("Enable daily traffic limit").on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.daily.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-d-dec").small().outline().accessibility_label("Decrease daily traffic limit").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb = (this.cfg.limits.daily.gb - 1.0).max(1.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.daily.gb), cx))
                                    .child(Button::new("lim-d-inc").small().outline().accessibility_label("Increase daily traffic limit").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb += 1.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw, 
                                "Weekly Traffic Limit",
                                "Alert when weekly usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-wk", self.cfg.limits.weekly.on, cx).accessibility_label("Enable weekly traffic limit").on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.weekly.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-w-dec").small().outline().accessibility_label("Decrease weekly traffic limit").label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb = (this.cfg.limits.weekly.gb - 5.0).max(5.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.weekly.gb), cx))
                                    .child(Button::new("lim-w-inc").small().outline().accessibility_label("Increase weekly traffic limit").label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb += 5.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw,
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
                                            .child(Button::new("lim-m-inc").small().outline().accessibility_label("Increase monthly traffic limit").label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.monthly.gb += 25.0;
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
                            ))
                            .child(settings_row_for(vw, 
                                "Count downloads only",
                                "Exclude uploads when calculating quota usage.",
                                studio_switch("lim-dl-only", self.cfg.limits.download_only, cx)
                                    .accessibility_label("Count downloads only toward traffic quotas")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.download_only = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row_for(vw, 
                                "Quota bar on pill",
                                "Draw a subtle quota progress bar along the bottom edge of the taskbar pill.",
                                studio_switch("lim-bar", self.cfg.limits.bar, cx)
                                    .accessibility_label("Show quota bar on pill")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.bar = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(div().when(!self.cfg.limits.bar, |el| el.opacity(0.55)).child(settings_row_for(vw, 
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
                            )))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
                                "Quota threshold alerts",
                                "Show Windows toast warnings at 80% and 100%+ of an enabled data limit.",
                                studio_switch("lim-notify", self.cfg.limits.notify, cx)
                                    .accessibility_label("Quota threshold alerts")
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.notify = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row_for(vw, 
                                "Detailed history retention",
                                "Number of days to keep minute-by-minute traffic readings.",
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
                                None,
                                cx,
                            ))
                        )
                            .children(self.quota_usage.iter().map(|u| {
                                let q_pct = (u.fraction() as f32 * 100.0).clamp(0.0, 100.0);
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
                                            .child(div().font_features(tabular_nums()).font_medium().text_color(cx.theme().foreground).child(format!("{} Quota: {}", u.period.name(), u.summary_with_unit(self.cfg.limits.decimal_gb))))
                                            .child(div().text_color(cx.theme().muted_foreground).child(u.resets_text())),
                                    )
                                    .child(Progress::new(format!("quota-prog-{:?}", u.period)).xsmall().color(usage_accent(q_pct, cx)).value(q_pct))
                            })),
                    )
            })
            // Section 4: Backup, Restore & Maintenance
            .when(self.settings_section == SettingsSection::Maintenance, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Backup, Restore & Maintenance"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
                                "Version, Website & Updates",
                                self.update_check_status.as_deref().unwrap_or(
                                    concat!("OmniMeter v", env!("CARGO_PKG_VERSION"), " · Official site (omni-meter.vercel.app) & GitHub Releases")
                                ),
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .when_some(self.update_release_url.clone(), |row, url| {
                                        row.child(
                                            Button::new("open-release-btn")
                                                .when(self.update_is_available, |b| b.primary())
                                                .when(!self.update_is_available, |b| b.outline())
                                                .small()
                                                .icon(IconName::ArrowUpRight)
                                                .label("Open Release")
                                                .on_click(cx.listener(move |_, _, _, _| {
                                                    if url.starts_with("https://") {
                                                        let _ = std::process::Command::new("explorer.exe").arg(&url).spawn();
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
                                            .label(if self.update_check_busy { "Checking..." } else { "Check for updates" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.check_version_status_async(false, cx);
                                            })),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw,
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
                            ))
                            .child(self.telemetry_diagnostics(cx))
                            .child(settings_row_for(vw, 
                                "Backup & Restore History",
                                "Backups include traffic, Screen Time, saved website and window titles, and alert events. Import adds missing days and keeps existing records for days already present.",
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(Button::new("backup-db-btn").primary().small().disabled(self.maintenance_busy).icon(IconName::Download).label("Back up history").on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(path) = pick_save_backup_path() { this.run_backup(path, false, cx); }
                                    })))
                                    .child(Button::new("restore-db-btn").outline().small().disabled(self.maintenance_busy).icon(IconName::Upload).label("Import missing days").on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(path) = pick_open_restore_path() { this.run_backup(path, true, cx); }
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child({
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
                                    _ => format!("Verified SQLite copies saved to {} (keep {}). Not run yet.", self.cfg.resolved_backup_dir().display(), self.cfg.maintenance.auto_backup_keep),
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
                                                .child(studio_switch("set-auto-backup", self.cfg.maintenance.auto_backup_enabled, cx).accessibility_label("Enable scheduled automatic SQLite backups").on_click(cx.listener(|this, v: &bool, window, cx| {
                                                    this.cfg.maintenance.auto_backup_enabled = *v;
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .children([(1u32, "Daily"), (3, "3d"), (7, "Weekly"), (30, "Monthly")].into_iter().map(|(days, lbl)| {
                                                    let active = self.cfg.maintenance.auto_backup_interval_days == days;
                                                    let b = Button::new(("bak-int", days as usize)).xsmall();
                                                    let b = if active { b.primary() } else { b.outline() };
                                                    b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.maintenance.auto_backup_interval_days = days;
                                                        this.save_and_apply(window, cx);
                                                    }))
                                                }))
                                                .children([(3u32, "Keep 3"), (5, "Keep 5"), (10, "Keep 10")].into_iter().map(|(k, lbl)| {
                                                    let active = self.cfg.maintenance.auto_backup_keep == k;
                                                    let b = Button::new(("bak-keep", k as usize)).xsmall();
                                                    let b = if active { b.primary() } else { b.outline() };
                                                    b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.maintenance.auto_backup_keep = k;
                                                        this.save_and_apply(window, cx);
                                                    }))
                                                })),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(Button::new("bak-run-now").xsmall().outline().disabled(self.maintenance_busy).icon(IconName::Download).label("Back up now").on_click(cx.listener(|this, _, _, cx| {
                                                    this.run_scheduled_backup_now(cx);
                                                })))
                                                .child(Button::new("bak-open-dir").xsmall().ghost().icon(IconName::FolderOpen).label("Open folder").on_click(cx.listener(move |_, _, _, _| {
                                                    let _ = std::fs::create_dir_all(&bak_dir);
                                                    let _ = std::process::Command::new("explorer.exe").arg(&bak_dir).spawn();
                                                }))),
                                        )
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                )
                            })
                            .child({
                                let use_24h = self.cfg.use_24h_clock();
                                let exp_desc = match &self.auto_export_status {
                                    Some((_, _, err)) if !err.is_empty() => format!("Last export error: {err}"),
                                    Some((ts_ms, _, _)) if *ts_ms > 0 => {
                                        let when = Local
                                            .timestamp_millis_opt(*ts_ms)
                                            .single()
                                            .map(|dt| format::clock_md_hms(dt, use_24h))
                                            .unwrap_or_else(|| "recently".into());
                                        format!("Periodic {} bundles written every {}d (keep {}). Last run: {when}", self.cfg.maintenance.auto_export_format.label(), self.cfg.maintenance.auto_export_interval_days, self.cfg.maintenance.auto_export_keep)
                                    }
                                    _ => format!("Write scheduled {} reports to {} (keep {}).", self.cfg.maintenance.auto_export_format.label(), self.cfg.resolved_export_dir().display(), self.cfg.maintenance.auto_export_keep),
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
                                                .child(studio_switch("set-auto-export", self.cfg.maintenance.auto_export_enabled, cx).accessibility_label("Enable scheduled CSV and JSON exports").on_click(cx.listener(|this, v: &bool, window, cx| {
                                                    this.cfg.maintenance.auto_export_enabled = *v;
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .children(ExportFormat::ALL.into_iter().enumerate().map(|(fi, fmt)| {
                                                    let active = self.cfg.maintenance.auto_export_format == fmt;
                                                    let b = Button::new(("exp-fmt", fi)).xsmall();
                                                    let b = if active { b.primary() } else { b.outline() };
                                                    b.label(fmt.label()).on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.maintenance.auto_export_format = fmt;
                                                        this.save_and_apply(window, cx);
                                                    }))
                                                }))
                                                .children([(1u32, "Daily"), (7, "Weekly"), (30, "Monthly")].into_iter().map(|(days, lbl)| {
                                                    let active = self.cfg.maintenance.auto_export_interval_days == days;
                                                    let b = Button::new(("exp-int", days as usize)).xsmall();
                                                    let b = if active { b.primary() } else { b.outline() };
                                                    b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                                        this.cfg.maintenance.auto_export_interval_days = days;
                                                        this.save_and_apply(window, cx);
                                                    }))
                                                })),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(Button::new("exp-run-now").xsmall().outline().disabled(self.maintenance_busy).icon(IconName::FileText).label("Export now").on_click(cx.listener(|this, _, _, cx| {
                                                    this.run_scheduled_export_now(cx);
                                                })))
                                                .child(Button::new("exp-open-dir").xsmall().ghost().icon(IconName::FolderOpen).label("Open folder").on_click(cx.listener(move |_, _, _, _| {
                                                    let _ = std::fs::create_dir_all(&exp_dir);
                                                    let _ = std::process::Command::new("explorer.exe").arg(&exp_dir).spawn();
                                                }))),
                                        )
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                )
                            })
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(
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
                                            .label("Export Diagnostics")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let dec = this.cfg.limits.decimal_gb;
                                                let out = omnimeter_core::config::data_dir().join("omnimeter-diagnostics.txt");
                                                let mut report = format!(
                                                    "OmniMeter Diagnostics v{}\nService installed: {}, running: {}\nSelf-Cost: Agent {} ({:.1}% CPU), Studio {} ({:.1}% CPU, {:.2}ms render), Service {} ({:.1}% CPU)\nSystem: {} {}\nOS: {}\nCPU: {} ({}C/{}T)\nRAM: {}\nGPUs:\n",
                                                    env!("CARGO_PKG_VERSION"),
                                                    this.svc_installed,
                                                    this.svc_running,
                                                    format::bytes_with_unit(this.self_cost.agent_ram_bytes, dec),
                                                    this.self_cost.agent_cpu_pct,
                                                    format::bytes_with_unit(this.self_cost.studio_ram_bytes, dec),
                                                    this.self_cost.studio_cpu_pct,
                                                    this.last_render_ms,
                                                    format::bytes_with_unit(this.self_cost.service_ram_bytes, dec),
                                                    this.self_cost.service_cpu_pct,
                                                    this.snap.specs.system_manufacturer,
                                                    this.snap.specs.system_model,
                                                    this.snap.specs.os_version,
                                                    this.snap.specs.cpu_brand,
                                                    this.snap.specs.cpu_phys_cores,
                                                    this.snap.specs.cpu_threads,
                                                    format::ram_summary_with_unit(&this.snap.specs.ram_summary, dec),
                                                );
                                                for g in &this.snap.gpus {
                                                    report.push_str(&format!("  - {} | {:.1}C | {} MHz | {} bytes\n", g.name, g.temp_c, g.mem_mhz, g.vram_total_bytes));
                                                }
                                                report.push_str("Disks:\n");
                                                for d in &this.snap.disks {
                                                    report.push_str(&format!("  - {} ({}) | {:.1}C | {} bytes\n", d.mount, d.model, d.temp_c, d.total_bytes));
                                                }
                                                match std::fs::write(&out, report) {
                                                    Ok(()) => {
                                                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(out.to_string_lossy().to_string()));
                                                        this.status_is_err = false;
                                                        this.status_toast = Some(format!("Diagnostics saved & path copied: {}", out.display()));
                                                    }
                                                    Err(e) => {
                                                        this.status_is_err = true;
                                                        this.status_toast = Some(format!("Diagnostics export failed: {e}"));
                                                    }
                                                }
                                                cx.notify();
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
                            ),
                    ),
            ))
            // Section: Digital Wellbeing & Screen Time
            .when(self.settings_section == SettingsSection::Wellbeing, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Screen Time & Activity Tracking"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
                                "Idle inactivity threshold",
                                "Stop counting time when keyboard/mouse stays idle beyond this duration",
                                h_flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children([60u32, 120, 300, 600].into_iter().map(|secs| {
                                        let active = self.cfg.wellbeing.idle_threshold_secs == secs;
                                        let b = Button::new(("set-wb-idle", secs as usize)).xsmall();
                                        let b = if active { b.primary() } else { b.outline() };
                                        b.label(format::duration_compact(u64::from(secs))).on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.wellbeing.idle_threshold_secs = secs;
                                            this.save_and_apply(window, cx);
                                        }))
                                    }))
                                    .into_any_element(),
                                None,
                                cx,
                            )),
                    )
                    .child(div().mt_2().text_sm().font_semibold().text_color(cx.theme().foreground).child("Focus, Eye Rest & Daily Limits"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row_for(vw, 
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
                            ))
                            .child(settings_row_for(vw, 
                                "20-20-20 Eye-Rest reminder",
                                "Notify to look away briefly after continuous active screen use",
                                h_flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children([(0u32, "Off"), (15, "15m"), (20, "20m"), (30, "30m"), (45, "45m")].into_iter().map(|(mins, lbl)| {
                                        let active = self.cfg.wellbeing.eye_rest_interval_mins == mins;
                                        let b = Button::new(("set-wb-eye", mins as usize)).xsmall();
                                        let b = if active { b.primary() } else { b.outline() };
                                        b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.wellbeing.eye_rest_interval_mins = mins;
                                            this.save_and_apply(window, cx);
                                        }))
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row_for(vw, 
                                "Daily total Screen Time limit",
                                "Warn when cumulative active screen time reaches your daily cap",
                                h_flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children([(0u32, "Off"), (120, "2h"), (240, "4h"), (360, "6h"), (480, "8h"), (600, "10h")].into_iter().map(|(mins, lbl)| {
                                        let active = self.cfg.wellbeing.daily_screen_limit_mins == mins;
                                        let b = Button::new(("set-wb-cap", mins as usize)).xsmall();
                                        let b = if active { b.primary() } else { b.outline() };
                                        b.label(lbl).on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.wellbeing.daily_screen_limit_mins = mins;
                                            this.save_and_apply(window, cx);
                                        }))
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .when(self.cfg.wellbeing.daily_screen_limit_mins > 0, |panel| {
                                panel.child(settings_row_for(vw, 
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
                                ))
                            })
                            .child(settings_row_for(vw, 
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
                                            Button::new("set-wb-bed-start")
                                                .xsmall()
                                                .outline()
                                                .label("Start +1h")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.wellbeing.bedtime_start_hour = (this.cfg.wellbeing.bedtime_start_hour + 1) % 24;
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("set-wb-bed-end")
                                                .xsmall()
                                                .outline()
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
                            ))
                            .child(settings_row_for(vw, 
                                "App limits, category budgets & custom rules",
                                &format!(
                                    "{} app limits · {} category budgets · {} custom app/site category rules configured",
                                    self.cfg.wellbeing.app_limits.len(),
                                    self.cfg.wellbeing.category_limits.values().filter(|r| r.daily_mins > 0).count(),
                                    self.cfg.wellbeing.category_overrides.len()
                                        + self.cfg.wellbeing.context_overrides.len()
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
                                None,
                                cx,
                            )),
                    ),
            ))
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
            ("Power supply", "Desktop Direct AC (no battery)", true, sample.timestamp_ms)
        } else {
            ("Battery charge", "Windows power status", has_bat, sample.timestamp_ms)
        };
        let readings = [
            ("CPU utilization", "Windows processor counters", sample.valid_mask & VALID_CPU != 0, sample.cpu_timestamp_ms),
            ("CPU temperature", sample.cpu_temperature_diagnostic(), sample.cpu_temp_c > 0.0, sample.thermal_timestamp_ms),
            ("CPU package power", sample.cpu_power_label(), sample.cpu_power_w > 0.0, sample.thermal_timestamp_ms),
            ("Memory", "Windows physical memory counters", sample.valid_mask & VALID_MEMORY != 0, sample.memory_timestamp_ms),
            ("GPU utilization", gpu_name, sample.valid_mask & VALID_GPU != 0, sample.gpu_timestamp_ms),
            ("Storage throughput", "Windows volume counters", sample.valid_mask & VALID_DISK_IO != 0, sample.disk_timestamp_ms),
            power_diag,
            ("Interface traffic", "Windows network adapter counters", sample.net_speeds(false).is_some(), sample.timestamp_ms),
            ("Internet latency", "Windows ICMP echo", sample.ping_for_target(&self.cfg.ping_target).is_some(), sample.probe_timestamp_ms),
        ];
        let capture = match self.snap.apps_state {
            _ if !fresh => "Agent telemetry unavailable".into(),
            AppsServiceState::Counting => format!("Active · {} events lost this capture session", self.snap.etw_events_lost),
            AppsServiceState::Off => "Capture off".into(),
            AppsServiceState::Error => "Capture unavailable".into(),
        };
        div()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(v_flex().gap_2()
                .child(div().text_sm().font_semibold().child("Telemetry diagnostics"))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Per-app capture · {capture}")))
                .children(readings.into_iter().map(|(metric, provider, available, observed)| {
                    let status = if observed <= 0 || !available {
                        "Unavailable".into()
                    } else {
                        let age = now.saturating_sub(observed).max(0) as f64 / 1000.0;
                        if fresh { format!("{age:.1}s ago") } else { format!("Stale · {age:.0}s ago") }
                    };
                    h_flex().flex_wrap().gap_2().justify_between().text_xs()
                        .child(div().child(metric))
                        .child(div().text_color(cx.theme().muted_foreground).child(format!("{provider} · {status}")))
                })))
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

fn step_heat_threshold(heat: &mut config::Heat, idx: u8, dir: f64, unit: UnitMode, decimal_gb: bool) {
    let (base, step, min_busy, max_extreme) = heat_base_and_steps(idx, unit, decimal_gb);
    let min_gap = if unit == UnitMode::Bits { 2.0 * base } else { 0.5 * base };
    let delta = step * dir;
    match idx {
        0 => heat.busy = (heat.busy + delta).clamp(min_busy, (heat.heavy - min_gap).max(min_busy)),
        1 => heat.heavy = (heat.heavy + delta).clamp(heat.busy + min_gap, (heat.extreme - min_gap).max(heat.busy + min_gap)),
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
        assert_eq!(format_heat_value(heat.busy, UnitMode::Bits, false), "8 Mbps");
        step_heat_threshold(&mut heat, 0, 1.0, UnitMode::Bits, false);
        assert_eq!(format_heat_value(heat.busy, UnitMode::Bits, false), "12 Mbps");

        heat.busy = 1.0 * 1_000_000.0;
        step_heat_threshold(&mut heat, 0, -1.0, UnitMode::Bytes, true);
        assert_eq!(format_heat_value(heat.busy, UnitMode::Bytes, true), "0.5 MB/s");

        heat.busy = 1.5 * MB;
        assert_eq!(format_heat_value(heat.busy, UnitMode::Bytes, false), "1.5 MiB/s");
    }
}
