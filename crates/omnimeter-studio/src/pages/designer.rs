use super::{hex_hsla, settings_row, stepper_value_badge, studio_switch};
use crate::brand::tabular_nums;
use crate::pill_preview::{render_osd_preview, render_pill_simulation, PillPreviewOpts};
use crate::{
    hairline_panel, interactive_card, meta_chip, page_header, page_spacing,
    OmniStudio, STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderValue};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, ClipboardItem, Context, Div, IntoElement, ParentElement, Styled};
use omnimeter_core::config::{
    self, MeterLayout, MetricChip, MultiMonitorMode, PillClickAction, PillGrouping,
    PillProfilePreset, PillShadow, PillShape, PillSpacing, Placement, ThemePreset, FONT_CHOICES,
};

impl OmniStudio {
    fn pill_appearance_panel(&self, cx: &Context<Self>) -> Div {
        let appearance = self.cfg.pill_appearance;
        let floating = self.cfg.placement == Placement::Floating;
        let border = Some(cx.theme().border.opacity(0.6));
        let radius = match self.pill_radius_slider.read(cx).value() {
            SliderValue::Single(value) => value,
            _ => f32::from(appearance.radius),
        };
        hairline_panel(cx)
            .child(h_flex().flex_wrap().gap_2().justify_between().items_center().p_4()
                .child(div().text_sm().font_semibold().child("Pill appearance"))
                .child(Button::new("reset-pill-style").small().outline().label("Reset appearance")
                    .disabled(appearance == config::PillAppearance::default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.pill_appearance = config::PillAppearance::default();
                        this.save_and_apply(window, cx);
                    }))))
            .child(settings_row(
                "Shape", "Choose the outline of the pill.",
                h_flex().gap_2().flex_wrap().children([(PillShape::Rounded, "Rounded rectangle"), (PillShape::Capsule, "Capsule"), (PillShape::Custom, "Custom")]
                    .into_iter().map(|(value, label)| Button::new(format!("pill-shape-{value:?}")).small()
                        .when(appearance.shape == value, |button| button.primary())
                        .when(appearance.shape != value, |button| button.outline())
                        .label(label).on_click(cx.listener(move |this, _, window, cx| {
                            this.cfg.pill_appearance.shape = value;
                            this.save_and_apply(window, cx);
                        })))).into_any_element(), border, cx,
            ))
            .when(appearance.shape == PillShape::Custom, |panel| panel.child(settings_row(
                "Corner radius", "Pills cap the radius at half their height.",
                h_flex().gap_2().items_center().child(div().w(px(130.)).child(Slider::new(&self.pill_radius_slider)))
                    .child(stepper_value_badge(format!("{radius:.0} px"), cx)).into_any_element(), border, cx,
            )))
            .child(settings_row(
                "Spacing", "Adjust padding and the gap between metrics.",
                h_flex().gap_2().flex_wrap().children([(PillSpacing::Compact, "Compact"), (PillSpacing::Balanced, "Balanced"), (PillSpacing::Spacious, "Spacious")]
                    .into_iter().map(|(value, label)| Button::new(format!("pill-spacing-{value:?}")).small()
                        .when(appearance.spacing == value, |button| button.primary())
                        .when(appearance.spacing != value, |button| button.outline())
                        .label(label).on_click(cx.listener(move |this, _, window, cx| {
                            this.cfg.pill_appearance.spacing = value;
                            this.save_and_apply(window, cx);
                        })))).into_any_element(), border, cx,
            ))
            .when(floating, |panel| {
                panel.child(settings_row(
                    "Shadow", "Separate the pill from the desktop background.",
                    h_flex().gap_2().flex_wrap().children([(PillShadow::Off, "Off"), (PillShadow::Subtle, "Subtle"), (PillShadow::Medium, "Medium")]
                        .into_iter().map(|(value, label)| Button::new(format!("pill-shadow-{value:?}")).small()
                            .when(appearance.shadow == value, |button| button.primary())
                            .when(appearance.shadow != value, |button| button.outline())
                            .label(label).on_click(cx.listener(move |this, _, window, cx| {
                                this.cfg.pill_appearance.shadow = value;
                                this.save_and_apply(window, cx);
                            })))).into_any_element(), border, cx,
                ))
            })
            .child(
                div().when(!floating, |row| row.opacity(0.60)).child(settings_row(
                    "Background opacity",
                    if floating {
                        "Adjust the fill behind Floating pill readings."
                    } else {
                        "Floating mode only (Docked pills match the Windows taskbar backdrop)."
                    },
                    h_flex().gap_2().flex_wrap().items_center()
                        .when(!floating, |row| row.child(meta_chip("Floating only", None, cx)))
                        .child(Button::new("pill-opacity-less").small().outline().label("−").disabled(!floating || appearance.opacity <= 25)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = this.cfg.pill_appearance.opacity.saturating_sub(5).max(25);
                                this.save_and_apply(window, cx);
                            })))
                        .child(stepper_value_badge(format!("{}%", appearance.opacity), cx))
                        .child(Button::new("pill-opacity-more").small().outline().label("+").disabled(!floating || appearance.opacity >= 100)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = (this.cfg.pill_appearance.opacity + 5).min(100);
                                this.save_and_apply(window, cx);
                            }))).into_any_element(),
                    border,
                    cx,
                )),
            )
            .child(
                div().when(!floating, |row| row.opacity(0.60)).child(settings_row(
                    "Border",
                    if floating {
                        "Draw an outline around the floating pill."
                    } else {
                        "Floating mode only (Docked pills always show a subtle border on hover)."
                    },
                    h_flex().gap_2().flex_wrap().items_center()
                        .when(!floating, |row| row.child(meta_chip("Floating only", None, cx)))
                        .child(
                            studio_switch("pill-border", appearance.border, cx)
                                .disabled(!floating)
                                .on_click(cx.listener(|this, &value, window, cx| {
                                    this.cfg.pill_appearance.border = value;
                                    this.save_and_apply(window, cx);
                                })),
                        )
                        .into_any_element(),
                    None,
                    cx,
                )),
            )
    }

    pub(crate) fn render_designer(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let live_preview = self.snap.is_fresh();
        let latest = self.snap.latest().filter(|_| live_preview).unwrap_or(omnimeter_ipc::shm::TelemetrySample {
            valid_mask: omnimeter_ipc::shm::UNAVAILABLE_INTERFACE,
            cpu_pct: f32::NAN, disk_read_bps: f32::NAN, disk_write_bps: f32::NAN,
            ..Default::default()
        });
        let swatches = crate::theme_engine::preset_swatches();

        let all_chips = [
            (MetricChip::Net, "Network Throughput + Curve", IconName::ArrowDownUp),
            (MetricChip::Ping, "ICMP Latency & Jitter", IconName::Activity),
            (MetricChip::Cpu, "CPU Utilization", IconName::Cpu),
            (MetricChip::Ram, "Memory usage", IconName::MemoryStick),
            (MetricChip::Gpu, "GPU Load & Temp", IconName::Flame),
            (MetricChip::Disk, "Storage Read/Write", IconName::HardDrive),
            (MetricChip::Battery, "Battery Level", IconName::BatteryCharging),
        ];

        let sim_dark = self.designer_preview_dark;
        let is_inline = self.cfg.layout == MeterLayout::Inline;
        let is_separate = self.cfg.pill_grouping == PillGrouping::Separate;
        let is_floating = self.cfg.placement == Placement::Floating;
        let show_network_options = self.cfg.chips.contains(&MetricChip::Net);
        let show_temperature_option = self.cfg.chips.iter().any(|chip| matches!(chip, MetricChip::Cpu | MetricChip::Gpu));
        let mut preview_cfg = self.cfg.clone();
        if preview_cfg.pill_appearance.shape == PillShape::Custom {
            if let SliderValue::Single(radius) = self.pill_radius_slider.read(cx).value() {
                preview_cfg.pill_appearance.radius = radius.round() as u8;
            }
        }
        let preview_width = if is_separate {
            self.cfg.chips.iter().map(|chip| omnimeter_core::pill_layout::PillMetrics::compute(&self.cfg, &[*chip], is_floating, None).capsule_w).sum::<f32>()
                + omnimeter_core::pill_layout::separate_pill_gap(&self.cfg) * self.cfg.chips.len().saturating_sub(1) as f32
        } else {
            omnimeter_core::pill_layout::PillMetrics::compute(&self.cfg, &self.cfg.chips, is_floating, None).capsule_w
        };
        let has_custom_pos = self.cfg.floating_pos.is_some() || !self.cfg.separate_positions.is_empty();

        let chips_panel = hairline_panel(cx)
            .flex_1()
            .overflow_hidden()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .justify_between()
                    .items_center()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Metrics and display order"))
                    .child(meta_chip(
                        &format!("{} active · {}", self.cfg.chips.len(), if is_separate { "Separate" } else { "Unified" }),
                        Some(cx.theme().primary),
                        cx,
                    )),
            )
            .children(all_chips.into_iter().enumerate().map(|(i, (chip, label, icon))| {
                let chip_pos = self.cfg.chips.iter().position(|&c| c == chip);
                let on = chip_pos.is_some();
                let total_enabled = self.cfg.chips.len();
                h_flex()
                    .flex_wrap()
                    .px_4()
                    .py_2p5()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .when(i < 6, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                    .child(
                        h_flex()
                            .flex_1()
                            .gap_2p5()
                            .items_center()
                            .min_w(px(140.))
                            .child(Icon::new(icon).small().text_color(if on { cx.theme().primary } else { cx.theme().muted_foreground }))
                            .child(div().text_sm().text_color(cx.theme().foreground).truncate().child(label)),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_shrink_0()
                            .when_some(chip_pos, |row, idx| {
                                let show_arrows = total_enabled > 1;
                                row.child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_md()
                                        .bg(cx.theme().primary.opacity(0.12))
                                        .text_size(px(10.5))
                                        .font_features(tabular_nums())
                                        .font_semibold()
                                        .text_color(cx.theme().primary)
                                        .child(format!("#{}", idx + 1)),
                                )
                                .when(show_arrows, |r| {
                                    r.child(
                                        Button::new(format!("chip-up-{chip:?}"))
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::ArrowUp)
                                            .disabled(idx == 0)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if idx > 0 && idx < this.cfg.chips.len() {
                                                    this.cfg.chips.swap(idx, idx - 1);
                                                    this.save_and_apply(window, cx);
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new(format!("chip-dn-{chip:?}"))
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::ArrowDown)
                                            .disabled(idx + 1 >= total_enabled)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if idx + 1 < this.cfg.chips.len() {
                                                    this.cfg.chips.swap(idx, idx + 1);
                                                    this.save_and_apply(window, cx);
                                                }
                                            })),
                                    )
                                })
                            })
                            .child(
                                studio_switch(format!("chip-{chip:?}"), on, cx)
                                    .on_click(cx.listener(move |this, &val, window, cx| {
                                        if val {
                                            if !this.cfg.chips.contains(&chip) {
                                                this.cfg.chips.push(chip);
                                            }
                                        } else if this.cfg.chips.len() > 1 {
                                            this.cfg.chips.retain(|&c| c != chip);
                                        }
                                        this.save_and_apply(window, cx);
                                    })),
                            ),
                    )
            }));

        let fx_panel = hairline_panel(cx)
            .flex_1()
            .overflow_hidden()
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .justify_between()
                    .items_center()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(hairline)
                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Placement, Layout & Typography")),
            )
            .child(settings_row(
                "Pill Placement",
                "Dock in free taskbar space or float on the desktop. A docked pill hides when the group cannot fit.",
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .child(Button::new("des-pos-right").small().when(self.cfg.placement == Placement::TaskbarRight, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarRight, |b| b.outline()).label("Right").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::TaskbarRight;
                        this.save_and_apply(window, cx);
                    })))
                    .child(Button::new("des-pos-left").small().when(self.cfg.placement == Placement::TaskbarLeft, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarLeft, |b| b.outline()).label("Left").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::TaskbarLeft;
                        this.save_and_apply(window, cx);
                    })))
                    .child(Button::new("des-pos-float").small().when(is_floating, |b| b.primary()).when(!is_floating, |b| b.outline()).label("Floating").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.placement = Placement::Floating;
                        this.save_and_apply(window, cx);
                    })))
                    .when(is_floating || has_custom_pos, |row| {
                        row.child(Button::new("des-reset-pos").small().outline().icon(IconName::RotateCcw).label("Reset position").on_click(cx.listener(|this, _, window, cx| {
                            this.cfg.floating_pos = None;
                            this.cfg.separate_positions.clear();
                            this.status_is_err = false;
                            this.status_toast = Some("Reset floating pill positions".into());
                            this.save_and_apply(window, cx);
                        })))
                    })
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .when(is_floating, |panel| panel.child(settings_row(
                "Always on top",
                "Keep floating pills above other windows.",
                studio_switch("des-float-topmost", self.cfg.floating_always_on_top, cx)
                    .on_click(cx.listener(|this, &enabled, window, cx| {
                        this.cfg.floating_always_on_top = enabled;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row(
                "Multi-Monitor Taskbars",
                "Mirror docked pills across secondary monitor taskbars (when not Floating)",
                studio_switch("des-multimon", self.cfg.multi_monitor == MultiMonitorMode::AllTaskbars, cx)
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.multi_monitor = if v { MultiMonitorMode::AllTaskbars } else { MultiMonitorMode::PrimaryOnly };
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row(
                "Taskbar offset",
                "Fine horizontal nudge inside Windows taskbar docking slot",
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Button::new("des-off-dec").outline().small().label("−").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset - 4).max(-40);
                        this.save_and_apply(window, cx);
                    })))
                    .child(stepper_value_badge(format!("{} px", self.cfg.offset), cx))
                    .child(Button::new("des-off-inc").outline().small().label("+").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset + 4).min(160);
                        this.save_and_apply(window, cx);
                    })))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .child(settings_row(
                "Pill Grouping",
                "Combine metrics inside one unified capsule or split into discrete micro-pills",
                h_flex()
                    .gap_1p5()
                    .child(
                        Button::new("grp-unified")
                            .small()
                            .when(!is_separate, |b| b.primary())
                            .when(is_separate, |b| b.outline())
                            .label("Unified Pill")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_grouping = PillGrouping::Unified;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        Button::new("grp-separate")
                            .small()
                            .when(is_separate, |b| b.primary())
                            .when(!is_separate, |b| b.outline())
                            .label("Separate Pills")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_grouping = PillGrouping::Separate;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row(
                "Pill Click Behavior",
                "Instant single-click modes bypass Windows' double-click delay timer.",
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .children([
                        (PillClickAction::HudOnSingleStudioOnDouble, "HUD / 2× Studio"),
                        (PillClickAction::InstantHud, "Instant HUD"),
                        (PillClickAction::InstantStudio, "Instant Studio"),
                        (PillClickAction::CycleMetric, "Cycle Metric"),
                    ].into_iter().map(|(mode, label)| {
                        let active = self.cfg.pill_click_action == mode;
                        Button::new(format!("pill-click-{mode:?}"))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cfg.pill_click_action = mode;
                                this.save_and_apply(window, cx);
                            }))
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row(
                "Density Mode",
                "Compact 2-row capsule vs ultra-slim single-line strip",
                h_flex()
                    .gap_1p5()
                    .child(
                        Button::new("lay-stack")
                            .small()
                            .when(!is_inline, |b| b.primary())
                            .when(is_inline, |b| b.outline())
                            .label("Stacked")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.layout = MeterLayout::Stacked;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        Button::new("lay-inline")
                            .small()
                            .when(is_inline, |b| b.primary())
                            .when(!is_inline, |b| b.outline())
                            .label("Inline")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.layout = MeterLayout::Inline;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row(
                "Pill Font & Size",
                "Explicit taskbar font choice and optical point scale",
                v_flex()
                    .map(|col| if vw < 760.0 { col.items_start() } else { col.items_end() })
                    .gap_1p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .children(FONT_CHOICES.iter().enumerate().map(|(fi, &fname)| {
                                let active = self.cfg.font == fname;
                                Button::new(format!("pill-font-{fi}"))
                                    .xsmall()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.outline())
                                    .label(fname)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.cfg.font = fname.into();
                                        this.save_and_apply(window, cx);
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(Button::new("fs-dec").outline().small().label("−").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.font_size = (this.cfg.font_size - 0.5).max(8.5);
                                this.save_and_apply(window, cx);
                            })))
                            .child(stepper_value_badge(format!("{:.1} pt", self.cfg.font_size), cx))
                            .child(Button::new("fs-inc").outline().small().label("+").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.font_size = (this.cfg.font_size + 0.5).min(16.0);
                                this.save_and_apply(window, cx);
                            }))),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(
                v_flex()
                    .p_4()
                    .gap_2p5()
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-spark", self.cfg.show_sparkline_in_taskbar, cx)
                            .label("Show network speed graph")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_sparkline_in_taskbar = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_temperature_option && !is_inline, |panel| panel.child(
                        studio_switch("toggle-temps-pill", self.cfg.show_temps_in_pill, cx)
                            .label("Show CPU / GPU temperatures inside pill")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_temps_in_pill = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-arrows", self.cfg.show_arrows, cx)
                            .label("Direction chevrons (↑ / ↓)")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.show_arrows = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
                    .when(show_network_options, |panel| panel.child(
                        studio_switch("toggle-upfirst", self.cfg.upload_first, cx)
                            .label(if is_inline { "Show upload before download" } else { "Show upload above download" })
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.upload_first = v;
                                this.save_and_apply(window, cx);
                            })),
                    ))
,
            );

        let zoom_2x = self.pill_preview_zoom > 1.5;
        let theme_cols = if vw >= 900.0 {
            4
        } else if vw >= 620.0 {
            3
        } else if vw >= 380.0 {
            2
        } else {
            1
        };

        let presets_bar = hairline_panel(cx)
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Quick Profile Presets & JSON"))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Apply curated layouts or share pill configurations as JSON")),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .child(
                                Button::new("pill-export-json")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Copy)
                                    .label("Copy JSON")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.cfg.export_pill_json() {
                                            Ok(json) => {
                                                cx.write_to_clipboard(ClipboardItem::new_string(json));
                                                this.status_is_err = false;
                                                this.status_toast = Some("Copied Pill Studio profile JSON to clipboard".into());
                                            }
                                            Err(e) => {
                                                this.status_is_err = true;
                                                this.status_toast = Some(e);
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("pill-import-json")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Download)
                                    .label("Import Clipboard")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(txt) = cx.read_from_clipboard().and_then(|c| c.text()) else {
                                            this.status_is_err = true;
                                            this.status_toast = Some("Clipboard does not contain profile JSON text".into());
                                            cx.notify();
                                            return;
                                        };
                                        match this.cfg.import_pill_json(&txt) {
                                            Ok(()) => {
                                                this.status_is_err = false;
                                                this.status_toast = Some("Imported Pill Studio profile from clipboard".into());
                                                this.save_and_apply(window, cx);
                                            }
                                            Err(e) => {
                                                this.status_is_err = true;
                                                this.status_toast = Some(e);
                                                cx.notify();
                                            }
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .flex_wrap()
                    .children(PillProfilePreset::ALL.into_iter().enumerate().map(|(pi, preset)| {
                        interactive_card(format!("pill-preset-{pi}"), false, cx)
                            .flex_1()
                            .min_w(px(160.))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                preset.apply(&mut this.cfg);
                                this.designer_preview_dark = this.cfg.theme.is_dark(omnimeter_core::sys::apps_are_dark());
                                this.status_is_err = false;
                                this.status_toast = Some(format!("Applied {} preset", preset.label()));
                                this.save_and_apply(window, cx);
                            }))
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(preset.label()))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(preset.description())),
                            )
                    })),
            );

        let body_scroll = div()
            .id("designer-body-scroll")
            .flex_1()
            .min_h(px(180.))
            .w_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .pb_6()
                    .gap(gap)
                    .when(self.pill_studio_tab == 0, |view| view.child(presets_bar).child(self.pill_appearance_panel(cx)))
                    .when(self.pill_studio_tab == 2, |view| {
                        view.child(
                            v_flex()
                                .gap_2p5()
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .justify_between()
                                        .items_center()
                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Studio and floating pill theme"))
                                        .child(meta_chip("Syncs Studio + Floating Pill", Some(cx.theme().primary), cx)),
                                )
                                .children(swatches.chunks(theme_cols).enumerate().map(|(r_ix, chunk)| {
                                    let missing = theme_cols.saturating_sub(chunk.len());
                                    h_flex()
                                        .w_full()
                                        .items_stretch()
                                        .gap_3()
                                        .children(chunk.iter().enumerate().map(|(c_ix, &(preset, name, desc, cols))| {
                                            let i = r_ix * theme_cols + c_ix;
                                            let selected = self.cfg.theme == preset;
                                            interactive_card(format!("theme-card-{i}"), selected, cx)
                                                .flex_1()
                                                .min_w_0()
                                                .h(px(88.))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.cfg.theme = preset;
                                                    this.designer_preview_dark = preset != ThemePreset::FluentLight
                                                        && !(preset == ThemePreset::System && !omnimeter_core::sys::apps_are_dark());
                                                    this.save_and_apply(window, cx);
                                                }))
                                                .child(
                                                    v_flex()
                                                        .gap_1p5()
                                                        .size_full()
                                                        .justify_between()
                                                        .child(
                                                            h_flex()
                                                                .justify_between()
                                                                .items_center()
                                                                .child(
                                                                    h_flex()
                                                                        .gap_1p5()
                                                                        .children(cols.into_iter().map(|hex| {
                                                                            div()
                                                                                .w(px(11.))
                                                                                .h(px(11.))
                                                                                .rounded_full()
                                                                                .border_1()
                                                                                .border_color(cx.theme().border)
                                                                                .bg(hex_hsla(hex))
                                                                        })),
                                                                )
                                                                .when(selected, |d| d.child(Icon::new(IconName::Check).small().text_color(cx.theme().primary))),
                                                        )
                                                        .child(
                                                            v_flex()
                                                                .gap_0p5()
                                                                .min_w_0()
                                                                .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(name))
                                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(desc)),
                                                        ),
                                                )
                                        }))
                                        .children((0..missing).map(|_| div().flex_1().min_w_0()))
                                })),
                        )
                    })
                    .when(self.pill_studio_tab == 1, |view| {
                        view.child(if vw >= 870.0 {
                            h_flex().gap(gap).items_start().child(chips_panel).child(fx_panel).into_any_element()
                        } else {
                            v_flex().gap(gap).child(chips_panel).child(fx_panel).into_any_element()
                        })
                    }),
            );

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .h_full()
            .overflow_hidden()
            .px(pad)
            .pt(pad)
            .gap(gap)
            .child(
                div().flex_shrink_0().child(page_header(
                    "Design your floating or taskbar pill",
                    IconName::Palette,
                    "Pill Studio",
                    meta_chip(&format!("{:?} · {} · {:.1}pt", self.cfg.placement, self.cfg.font, self.cfg.font_size), None, cx)
                        .into_any_element(),
                    cx,
                )),
            )
            // Sticky Compact Preview Stage & Unified Preview Toolbar
            .child(
                hairline_panel(cx)
                    .flex_shrink_0()
                    .overflow_hidden()
                    .p_3()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(Icon::new(IconName::Monitor).small().text_color(cx.theme().primary))
                                    .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(
                                        if !live_preview { "Pill preview · Waiting for live readings" } else if is_floating { "Floating pill preview" } else { "Taskbar pill preview" }
                                    ))
                                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 0, |row| {
                                        row.child(meta_chip("Docked · Fitting on taskbar", Some(cx.theme().green), cx))
                                    })
                                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 1, |row| {
                                        row.child(meta_chip("Docked · Hidden (taskbar full)", Some(cx.theme().yellow), cx))
                                    })
                                    .child(meta_chip(&format!("{preview_width:.0} px"), None, cx)),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_wrap()
                                    .when(!is_floating, |bar| {
                                        bar.child(
                                            Button::new("sim-hover-btn")
                                                .xsmall()
                                                .when(self.designer_preview_hover, |b| b.primary())
                                                .when(!self.designer_preview_hover, |b| b.outline())
                                                .label(if self.designer_preview_hover { "State: Hovered" } else { "State: Rest" })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.designer_preview_hover = !this.designer_preview_hover;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("sim-theme-btn")
                                            .xsmall()
                                            .outline()
                                            .label(if sim_dark { "Pill: Dark" } else { "Pill: Light" })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.designer_preview_dark = !this.designer_preview_dark;
                                                cx.notify();
                                            })),
                                    )
                                    .when(is_floating, |bar| {
                                        bar.child(
                                            Button::new("pill-preview-backdrop")
                                                .xsmall()
                                                .outline()
                                                .label(if self.pill_backdrop_dark { "Stage: Dark" } else { "Stage: Light" })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.pill_backdrop_dark = !this.pill_backdrop_dark;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("pill-preview-zoom")
                                            .xsmall()
                                            .when(zoom_2x, |b| b.primary())
                                            .when(!zoom_2x, |b| b.outline())
                                            .label(if zoom_2x { "2×" } else { "1×" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pill_preview_zoom = if this.pill_preview_zoom > 1.5 { 1.0 } else { 2.0 };
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div().w_full().overflow_hidden().child({
                            let limit_fraction = omnimeter_core::limits::for_bar(&preview_cfg.limits, &self.quota_usage)
                                .map(|u| u.fraction() as f32);
                            render_pill_simulation(
                                &preview_cfg,
                                &self.snap,
                                &latest,
                                PillPreviewOpts {
                                    sim_dark,
                                    sim_hover: self.designer_preview_hover,
                                    backdrop_dark: self.pill_backdrop_dark,
                                    zoom: self.pill_preview_zoom,
                                    limit_fraction,
                                },
                                cx,
                            )
                        }),
                    )
                    .when(self.cfg.show_osd, |card| {
                        card.child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .justify_between()
                                .items_center()
                                .pt_1()
                                .child(meta_chip("Gaming OSD v2 live preview", Some(cx.theme().chart_2), cx))
                                .child(render_osd_preview(&preview_cfg, &latest, 0.95)),
                        )
                    })
                    .when(!is_floating && live_preview && latest.pill_dock_no_space == 1, |card| {
                        card.child(
                            h_flex()
                                .px_3()
                                .py_1p5()
                                .gap_2()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .rounded_lg()
                                .bg(cx.theme().yellow.opacity(0.10))
                                .border_1()
                                .border_color(cx.theme().yellow.opacity(0.40))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(160.))
                                        .gap_0p5()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Taskbar Dock Paused to Avoid Overlapping Icons"))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child("No free interval fits the pill width on the active taskbar. Switch to Floating mode or tighten spacing/metrics.")),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Button::new("dock-fix-float")
                                                .xsmall()
                                                .primary()
                                                .label("Switch to Floating")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.placement = Placement::Floating;
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .when(self.cfg.pill_appearance.spacing != PillSpacing::Compact, |row| {
                                            row.child(
                                                Button::new("dock-fix-compact")
                                                    .xsmall()
                                                    .outline()
                                                    .label("Compact Spacing")
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.cfg.pill_appearance.spacing = PillSpacing::Compact;
                                                        this.save_and_apply(window, cx);
                                                    })),
                                            )
                                        }),
                                ),
                        )
                    }),
            )
            .child(
                div().flex_shrink_0().child(
                    TabBar::new("pill-studio-sections").segmented().selected_index(self.pill_studio_tab)
                        .on_click(cx.listener(|this, tab: &usize, _, cx| {
                            this.pill_studio_tab = *tab;
                            cx.notify();
                        }))
                        .child(Tab::new().label("Appearance"))
                        .child(Tab::new().label("Metrics & layout"))
                        .child(Tab::new().label("Themes")),
                ),
            )
            .child(body_scroll)
    }
}
