use super::{
    pick_open_restore_path, pick_save_backup_path, settings_row, stepper_value_badge, studio_switch,
    SettingsSection,
};
use crate::brand::{tabular_nums, temp_accent, usage_accent};
use crate::{
    hairline_panel, meta_chip, page_header, page_spacing, OmniStudio, STUDIO_CONTENT_MAX,
};
use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, Context, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{self, Config, MetricChip, OsdCorner, PaletteShortcut, PaletteSizeMode};
use omnimeter_core::format::{self, UnitMode};
use omnimeter_core::limits;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_storage as tsdb;

impl OmniStudio {
    pub(crate) fn refresh_quota_usage(&mut self) {
        self.quota_checked = Some(std::time::Instant::now());
        self.quota_usage.clear();
        let limits = &self.cfg.limits;
        if !(limits.daily.on || limits.weekly.on || limits.monthly.on) { return; }
        if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
            let d = Local::now().date_naive();
            let day_k = tsdb::day_key(d);
            let today = tsdb::day_totals(&db, &day_k);
            let week = tsdb::sum_days(&db, &tsdb::day_key(limits::week_start(d)), &day_k);
            let month = tsdb::sum_days(&db, &tsdb::day_key(limits::month_start(d, self.cfg.limits.month_starts)), &day_k);
            self.quota_usage = limits::usages(&self.cfg.limits, d, today, (week.0 + today.0, week.1 + today.1), (month.0 + today.0, month.1 + today.1));
        }
    }

    pub(crate) fn render_settings(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Manage display, monitoring, data limits and history",
                IconName::Settings,
                "Preferences",
                TabBar::new("preference-sections")
                    .segmented()
                    .map(|t| if vw < 430.0 { t.xsmall() } else { t.small() })
                    .selected_index(self.settings_section as usize)
                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                        let sections = [SettingsSection::General, SettingsSection::Monitoring, SettingsSection::Quotas, SettingsSection::Maintenance];
                        if let Some(&section) = sections.get(*ix) {
                            this.settings_section = section;
                            this.confirm_clear_history = false;
                            this.confirm_reset_defaults = false;
                            if section == SettingsSection::Quotas { this.refresh_quota_usage(); }
                            cx.notify();
                        }
                    }))
                    .child(Tab::new().label("General"))
                    .child(Tab::new().label("Monitoring"))
                    .child(Tab::new().label(if vw < 430.0 { "Limits" } else { "Data limits" }))
                    .child(Tab::new().label("Maintenance"))
                    .into_any_element(),
                cx,
            ))
            // Section 1: General & Windows Integration
            .when(self.settings_section == SettingsSection::General, |page| page.child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Startup and appearance"))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(settings_row(
                                "Start with Windows",
                                "Launch OmniMeter background agent automatically when signing in",
                                studio_switch("set-autostart", self.cfg.start_with_windows, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.start_with_windows = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Keep Pill running on Studio close",
                                "When disabled, closing Studio cleanly shuts down Agent, Pill, and HUD together",
                                studio_switch("set-keep-bg", self.cfg.keep_background_on_close, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.keep_background_on_close = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Show System Tray Icon",
                                "Display OmniMeter quick-menu icon inside the Windows notification area",
                                studio_switch("set-tray-icon", self.cfg.show_tray_icon, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.show_tray_icon = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Display Speed Units",
                                "Format bandwidth as Bytes/sec (KB/s, MB/s or KiB/s, MiB/s) or Bits/sec (Mbps)",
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
                            .child(settings_row(
                                "Data & Capacity Units",
                                "Use decimal GB / MB / KB (1000-based) or binary GiB / MiB / KiB (1024-based) across App, Pill & HUD",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Button::new("gen-unit-gib").small().when(!self.cfg.limits.decimal_gb, |b| b.primary()).when(self.cfg.limits.decimal_gb, |b| b.outline()).label("GiB (1024³)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = false;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("gen-unit-gb").small().when(self.cfg.limits.decimal_gb, |b| b.primary()).when(!self.cfg.limits.decimal_gb, |b| b.outline()).label("GB (1000³)").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.decimal_gb = true;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Speed precision",
                                "Choose how many decimal places speed readings display.",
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
                            .child(settings_row(
                                "Global Command Palette shortcut",
                                "Open the palette from any app. Ctrl+K also works inside Studio.",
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
                            .child(settings_row(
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
                                        .icon(IconName::Command)
                                        .label("Preview")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_palette(cx);
                                        })),
                                )
                                .into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .when(self.cfg.palette_size == PaletteSizeMode::Custom, |panel| {
                                panel.child(settings_row(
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
                                                .child(Button::new("pal-w-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width = this.cfg.palette_custom_width.saturating_sub(20).max(420);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{} px", self.cfg.palette_custom_width), cx))
                                                .child(Button::new("pal-w-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_width = (this.cfg.palette_custom_width + 20).min(1080);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("H"))
                                                .child(Button::new("pal-h-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height = this.cfg.palette_custom_height.saturating_sub(20).max(360);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{} px", self.cfg.palette_custom_height), cx))
                                                .child(Button::new("pal-h-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.palette_custom_height = (this.cfg.palette_custom_height + 20).min(860);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                ))
                            })
                            .child(settings_row(
                                "Background texture",
                                "Add a fine grain to Studio and dark floating pills.",
                                studio_switch("set-dither-fx", self.cfg.dither_fx, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.dither_fx = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Tray & alert language",
                                "Applies to the Windows tray menu, pill tooltips, and toast alerts. Studio remains in English.",
                                h_flex().gap_1p5().flex_wrap().children({
                                    let active_lang = self.cfg.language.clone();
                                    omnimeter_core::i18n::choices().into_iter().map(move |(code, label)| {
                                        let active = active_lang.eq_ignore_ascii_case(&code)
                                            || (active_lang.is_empty() && code == "en-US");
                                        let next_code = code.clone();
                                        Button::new(format!("lang-{code}")).small()
                                            .when(active, |b| b.primary())
                                            .when(!active, |b| b.outline())
                                            .label(label)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.cfg.language = next_code.clone();
                                                this.save_and_apply(window, cx);
                                            }))
                                    })
                                }).into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Animate changes",
                                "Ease pill network speeds and hover effects, and animate Studio panels. The pill respects Windows animation settings.",
                                studio_switch("set-anim", self.cfg.animations, cx)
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
                            .child(settings_row(
                                "Desktop performance overlay",
                                "Show a separate click-through Gaming OSD overlay in the selected screen corner.",
                                studio_switch("toggle-osd", self.cfg.show_osd, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.show_osd = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(
                                div().when(!self.cfg.show_osd, |el| el.opacity(0.55)).child(settings_row(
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
                                div().when(!self.cfg.show_osd, |el| el.opacity(0.55)).child(settings_row(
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
                                        ].into_iter().map(|(chip, label)| {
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
                            .child(settings_row(
                                "Exclude LAN from Live Speeds",
                                "Show internet-only live rates in the pill and Studio. Requires active traffic capture.",
                                studio_switch("set-wan-live", self.cfg.exclude_lan_from_live_speeds, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.exclude_lan_from_live_speeds = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Exclude LAN from App History",
                                "Show internet-only traffic in the app history list. Recorded interface totals stay the same.",
                                studio_switch("set-wan-hist", self.cfg.exclude_lan_from_app_history, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.exclude_lan_from_app_history = v;
                                        this.save_and_apply(window, cx);
                                    }))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Telemetry Toast Alerts",
                                "Show Windows toast notifications when thermals, latency, or sustained CPU cross thresholds",
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .when(!self.cfg.alerts.enabled, |r| {
                                        r.child(meta_chip("Toast alerts muted", Some(cx.theme().yellow), cx))
                                    })
                                    .child(studio_switch("set-alerts", self.cfg.alerts.enabled, cx).label(if self.cfg.alerts.enabled { "Enabled" } else { "Muted" }).on_click(cx.listener(|this, &v, window, cx| {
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
                                                this.status_toast = Some(match control::send_command(&ControlCommand::TestAlert) {
                                                    Ok(_) => "Dispatched Windows test toast alert".into(),
                                                    Err(e) => e,
                                                });
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(
                                div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row(
                                    "Alert Thresholds",
                                    "Trigger bounds for CPU package °C, GPU core °C, and ICMP ping latency (5m cooldown)",
                                    h_flex()
                                        .gap_3()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("CPU"))
                                                .child(Button::new("al-c-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c - 5.0).max(60.0);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.cpu_temp_c), cx).text_color(temp_accent(self.cfg.alerts.cpu_temp_c, 95.0, cx)))
                                                .child(Button::new("al-c-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.cpu_temp_c = (this.cfg.alerts.cpu_temp_c + 5.0).min(105.0);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("GPU"))
                                                .child(Button::new("al-g-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c - 5.0).max(55.0);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{:.0}°C", self.cfg.alerts.gpu_temp_c), cx))
                                                .child(Button::new("al-g-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.gpu_temp_c = (this.cfg.alerts.gpu_temp_c + 5.0).min(105.0);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Ping"))
                                                .child(Button::new("al-p-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms - 25.0).max(25.0);
                                                    this.save_and_apply(window, cx);
                                                })))
                                                .child(stepper_value_badge(format!("{:.0}ms", self.cfg.alerts.high_ping_ms), cx))
                                                .child(Button::new("al-p-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.alerts.high_ping_ms = (this.cfg.alerts.high_ping_ms + 25.0).min(1000.0);
                                                    this.save_and_apply(window, cx);
                                                }))),
                                        )
                                        .into_any_element(),
                                    Some(hairline.opacity(0.6)),
                                    cx,
                                )),
                            )
                            .child(
                                div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row(
                                    "Battery 80% / 20% alerts",
                                    if self.cfg.alerts.enabled {
                                        "Notify when battery reaches 80% on AC or drops to 20% on battery."
                                    } else {
                                        "Muted while master Telemetry Toast Alerts are off."
                                    },
                                    studio_switch("al-bat-charge", self.cfg.alerts.battery_charge_alerts, cx)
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
                            .child(
                                div().when(!self.cfg.alerts.enabled, |el| el.opacity(0.55)).child(settings_row(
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
                            .child(settings_row(
                                "Daily Traffic Limit",
                                "Alert when daily combined or download usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-day", self.cfg.limits.daily.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.daily.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-d-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb = (this.cfg.limits.daily.gb - 1.0).max(1.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.daily.gb), cx))
                                    .child(Button::new("lim-d-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.daily.gb += 1.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Weekly Traffic Limit",
                                "Alert when weekly usage exceeds cap",
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(studio_switch("lim-wk", self.cfg.limits.weekly.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.weekly.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(Button::new("lim-w-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb = (this.cfg.limits.weekly.gb - 5.0).max(5.0);
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.weekly.gb), cx))
                                    .child(Button::new("lim-w-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.limits.weekly.gb += 5.0;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Monthly Traffic Limit & Billing Cycle",
                                "Configure monthly quota threshold and billing cycle reset day (1–28)",
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(studio_switch("lim-mon", self.cfg.limits.monthly.on, cx).on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.monthly.on = v;
                                        this.save_and_apply(window, cx);
                                    })))
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("lim-m-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.monthly.gb = (this.cfg.limits.monthly.gb - 25.0).max(5.0);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{:.0} {cap_unit}", self.cfg.limits.monthly.gb), cx))
                                            .child(Button::new("lim-m-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.monthly.gb += 25.0;
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("ms-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.month_starts = this.cfg.limits.month_starts.saturating_sub(1).max(1);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("Day {}", self.cfg.limits.month_starts), cx))
                                            .child(Button::new("ms-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.limits.month_starts = (this.cfg.limits.month_starts + 1).min(28);
                                                this.save_and_apply(window, cx);
                                            }))),
                                    )
                                    .into_any_element(),
                                Some(hairline.opacity(0.6)),
                                cx,
                            ))
                            .child(settings_row(
                                "Count downloads only",
                                "Exclude uploads when calculating quota usage.",
                                studio_switch("lim-dl-only", self.cfg.limits.download_only, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.download_only = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Quota bar on pill",
                                "Draw a subtle quota progress bar along the bottom edge of the taskbar pill.",
                                studio_switch("lim-bar", self.cfg.limits.bar, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.bar = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Quota threshold alerts",
                                "Show Windows toast warnings at 80% and 100%+ of an enabled data limit.",
                                studio_switch("lim-notify", self.cfg.limits.notify, cx)
                                    .on_click(cx.listener(|this, &v, window, cx| {
                                        this.cfg.limits.notify = v;
                                        this.save_and_apply(window, cx);
                                    })).into_any_element(),
                                Some(hairline.opacity(0.6)), cx,
                            ))
                            .child(settings_row(
                                "Detailed history retention",
                                "Number of days to keep minute-by-minute traffic readings.",
                                h_flex()
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Button::new("ret-dec").small().outline().label("−").on_click(cx.listener(|this, _, window, cx| {
                                                this.cfg.keep_minutes_days = this.cfg.keep_minutes_days.saturating_sub(7).max(7);
                                                this.save_and_apply(window, cx);
                                            })))
                                            .child(stepper_value_badge(format!("{}d", self.cfg.keep_minutes_days), cx))
                                            .child(Button::new("ret-inc").small().outline().label("+").on_click(cx.listener(|this, _, window, cx| {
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
                            .child(settings_row(
                                "Backup & Restore Traffic Archive",
                                "Export a SQLite snapshot or import missing days from an OmniMeter or SpeedMeter backup. Existing days are kept.",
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
                            .child(settings_row(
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
                                    .when(config::legacy_speedmeter_db().is_some(), |row| {
                                        row.child(Button::new("import-legacy-db").outline().small().icon(IconName::Database).label("Auto-Import SpeedMeter").on_click(cx.listener(|this, _, _, cx| {
                                            match tsdb::open_writer(&config::db_path()) {
                                                Ok(mut db) => match tsdb::import_legacy_speedmeter_if_needed(&mut db) {
                                                    Ok(true) => {
                                                        this.reload_history();
                                                        let _ = control::send_command(&ControlCommand::HistoryImported);
                                                        this.status_toast = Some("Imported legacy SpeedMeter history into telemetry.db".into());
                                                    }
                                                    Ok(false) => {
                                                        this.status_toast = Some("Already imported or SpeedMeter history.db not found".into());
                                                    }
                                                    Err(e) => {
                                                        this.status_toast = Some(format!("Import error: {e}"));
                                                    }
                                                },
                                                Err(e) => this.status_toast = Some(format!("DB open error: {e}")),
                                            }
                                            cx.notify();
                                        })))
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
                                                .label("Confirm Reset Defaults")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.confirm_reset_defaults = false;
                                                    let bounds = this.cfg.studio_bounds;
                                                    let collapsed = this.cfg.studio_sidebar_collapsed;
                                                    this.cfg = Config {
                                                        studio_bounds: bounds,
                                                        studio_sidebar_collapsed: collapsed,
                                                        ..Config::default()
                                                    };
                                                    this.save_and_apply(window, cx);
                                                    this.pending_ping_sync = true;
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Preferences reset to defaults".into());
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
                                                .label("Confirm Delete All History")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.confirm_clear_history = false;
                                                    match tsdb::open_writer(&config::db_path()) {
                                                        Ok(db) => match tsdb::clear_history(&db) {
                                                            Ok(()) => {
                                                                this.reload_history();
                                                                let _ = control::send_command(&ControlCommand::ReloadConfig { history_changed: true });
                                                                this.status_toast = Some("Cleared all recorded traffic history".into());
                                                            }
                                                            Err(e) => this.status_toast = Some(format!("Clear failed: {e}")),
                                                        },
                                                        Err(e) => this.status_toast = Some(format!("DB open error: {e}")),
                                                    }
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
    }
}
