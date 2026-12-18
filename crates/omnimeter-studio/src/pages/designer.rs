use super::{
    hex_hsla, section_heading, segmented_tabs, settings_row_for, stepper_value_badge,
    studio_switch, SegSize,
};
use crate::brand::tabular_nums;
use crate::pill_preview::{render_osd_preview, render_pill_simulation, PillPreviewOpts};
use crate::theme_engine::{
    auto_fix_custom_theme, custom_theme_wcag_report, dark_theme_swatches,
    light_and_custom_swatches, ThemeSwatch,
};
use crate::{
    hairline_panel, inset_well, interactive_card, meta_chip, page_header_for, page_spacing,
    OmniStudio, STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::{Slider, SliderValue};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, ClipboardItem, Context, Div, IntoElement, KeyDownEvent, ParentElement, Role, Styled,
    Window,
};
use omnimeter_core::config::{
    self, CustomTheme, MeterLayout, MetricChip, MetricThresholds, MultiMonitorMode,
    PillClickAction, PillGrouping, PillProfilePreset, PillShadow, PillShape, PillSpacing,
    Placement, ThemePreset, FONT_CHOICES,
};

impl OmniStudio {
    pub(crate) fn add_pill_app_rule_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .pill_rule_app_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if raw.is_empty() {
            return;
        }
        let preset = self.pill_rule_preset;
        self.cfg.app_profile_rules.insert(raw.clone(), preset);
        self.pill_rule_app_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.status_is_err = false;
        self.status_toast = Some(format!("Bound {raw} → {}", preset.label()));
        self.save_and_apply(window, cx);
    }

    fn pill_adaptive_panel(&self, vw: f32, cx: &Context<Self>) -> Div {
        let hairline = cx.theme().border.opacity(0.70);
        let auto_on = self.cfg.auto_profile_switch;
        let active_fg_exe = self
            .snap
            .is_fresh()
            .then(|| self.snap.screen.fg_app_key.clone())
            .filter(|s| !s.is_empty())
            .map(|k| {
                std::path::Path::new(&k)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|s| !s.is_empty());

        hairline_panel(cx)
            .overflow_hidden()
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child("Adaptive Pill Behaviors & Per-App Auto-Profiles"),
                    )
                    .child(meta_chip(
                        &format!("{} rules", self.cfg.app_profile_rules.len()),
                        Some(if auto_on { cx.theme().primary } else { cx.theme().muted_foreground }),
                        cx,
                    )),
            )
            .child(settings_row_for(
                vw,
                "Crowded-taskbar auto-compact",
                "Compact docked spacing and hide the taskbar sparkline when taskbar width gets tight before dropping trailing metrics.",
                studio_switch("des-auto-compact", self.cfg.taskbar_auto_compact, cx)
                    .accessibility_label("Crowded-taskbar auto-compact")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.taskbar_auto_compact = v;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row_for(
                vw,
                "Conditional metric visibility",
                "Hide idle secondary chips (AC-full Battery, < 3% GPU, < 512 KB/s Disk, offline Ping) while keeping primary throughput visible.",
                studio_switch("des-cond-chips", self.cfg.conditional_pill_chips, cx)
                    .accessibility_label("Conditional metric visibility")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.conditional_pill_chips = v;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row_for(
                vw,
                "Hover-to-expand diagnostics flyout",
                "Open a crisp click-through Direct2D card above the pill on hover showing active context, top app, thermals, link RTT, and power.",
                studio_switch("des-hover-flyout", self.cfg.pill_hover_expand, cx)
                    .accessibility_label("Hover-to-expand diagnostics flyout")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.pill_hover_expand = v;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row_for(
                vw,
                "Auto-switch profile by active app",
                "Temporarily overlay a Pill Preset whenever a matching foreground app is focused without modifying saved defaults.",
                studio_switch("des-auto-profile", self.cfg.auto_profile_switch, cx)
                    .accessibility_label("Auto-switch profile by active app")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.auto_profile_switch = v;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(
                v_flex()
                    .p_4()
                    .gap_2p5()
                    .when(!auto_on, |el| el.opacity(0.65))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(230.)).child(Input::new(&self.pill_rule_app_input).small().aria_label("Foreground executable rule")))
                            .children(PillProfilePreset::ALL.into_iter().map(|preset| {
                                let sel = self.pill_rule_preset == preset;
                                Button::new(format!("pill-rule-preset-{preset:?}"))
                                    .xsmall()
                                    .when(sel, |b| b.primary())
                                    .when(!sel, |b| b.outline())
                                    .label(preset.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pill_rule_preset = preset;
                                        cx.notify();
                                    }))
                            }))
                            .child(
                                Button::new("pill-rule-add")
                                    .small()
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label("Bind rule")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_pill_app_rule_from_input(window, cx);
                                    })),
                            )
                            .when_some(active_fg_exe, |row, fg| {
                                let label = format!("Use {fg}");
                                row.child(
                                    Button::new("pill-rule-use-fg")
                                        .xsmall()
                                        .outline()
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.pill_rule_app_input.update(cx, |st, cx| st.set_value(fg.clone(), window, cx));
                                            this.add_pill_app_rule_from_input(window, cx);
                                        })),
                                )
                            }),
                    )
                    .when(self.cfg.app_profile_rules.is_empty(), |panel| {
                        panel.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No per-app rules configured yet. Example: bind cs2.exe to Gamer HUD or Code.exe to Dev Workstation."),
                        )
                    })
                    .when(!self.cfg.app_profile_rules.is_empty(), |panel| {
                        panel.child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(self.cfg.app_profile_rules.iter().enumerate().map(|(ix, (app_k, &preset))| {
                                    let del_key = app_k.clone();
                                    h_flex()
                                        .px_2p5()
                                        .py_1()
                                        .gap_2()
                                        .items_center()
                                        .rounded_lg()
                                        .bg(cx.theme().muted.opacity(0.6))
                                        .border_1()
                                        .border_color(hairline)
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(app_k.clone()))
                                        .child(meta_chip(preset.label(), Some(cx.theme().primary), cx))
                                        .child(
                                            Button::new(format!("pill-rule-del-{ix}"))
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Close)
                                                .accessibility_label(format!("Remove rule for {app_k}"))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.cfg.app_profile_rules.remove(&del_key);
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                })),
                        )
                    }),
            )
    }

    fn pill_metric_thresholds_panel(&self, vw: f32, cx: &Context<Self>) -> Div {
        let hairline = cx.theme().border.opacity(0.70);
        let th = self.cfg.metric_thresholds;
        let is_default = th == MetricThresholds::default();
        hairline_panel(cx)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .p_4()
                    .border_b_1()
                    .border_color(hairline.opacity(0.6))
                    .child(section_heading(
                        Some(IconName::SlidersHorizontal),
                        "Metric Color Thresholds (Warn / Hot)",
                        cx,
                    ))
                    .child(
                        Button::new("reset-pill-metric_thresholds")
                            .xsmall()
                            .outline()
                            .disabled(is_default)
                            .label("Reset Thresholds")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds = MetricThresholds::default();
                                this.save_and_apply(window, cx);
                            })),
                    ),
            )
            .child(settings_row_for(
                vw,
                "CPU usage bands",
                "Highlight pill CPU chip amber at Warn % and red at Hot %.",
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Warn"),
                    )
                    .child(
                        Button::new("th-cpu-w-dec")
                            .xsmall()
                            .outline()
                            .label("−")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.cpu_warn_pct =
                                    (this.cfg.metric_thresholds.cpu_warn_pct - 5.0).max(40.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(stepper_value_badge(format!("{:.0}%", th.cpu_warn_pct), cx))
                    .child(
                        Button::new("th-cpu-w-inc")
                            .xsmall()
                            .outline()
                            .label("+")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let hi = (this.cfg.metric_thresholds.cpu_hot_pct - 4.0).max(45.0);
                                this.cfg.metric_thresholds.cpu_warn_pct =
                                    (this.cfg.metric_thresholds.cpu_warn_pct + 5.0).min(hi);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Hot"),
                    )
                    .child(
                        Button::new("th-cpu-h-dec")
                            .xsmall()
                            .outline()
                            .label("−")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let lo = this.cfg.metric_thresholds.cpu_warn_pct + 4.0;
                                this.cfg.metric_thresholds.cpu_hot_pct =
                                    (this.cfg.metric_thresholds.cpu_hot_pct - 4.0).max(lo);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(stepper_value_badge(format!("{:.0}%", th.cpu_hot_pct), cx))
                    .child(
                        Button::new("th-cpu-h-inc")
                            .xsmall()
                            .outline()
                            .label("+")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.cpu_hot_pct =
                                    (this.cfg.metric_thresholds.cpu_hot_pct + 4.0).min(99.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(settings_row_for(
                vw,
                "RAM & GPU bands",
                "Adjust Warn / Hot percentages for Memory and GPU load chips.",
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("RAM Warn/Hot"),
                    )
                    .child(
                        Button::new("th-ram-w-dec")
                            .xsmall()
                            .outline()
                            .label("−")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.ram_warn_pct =
                                    (this.cfg.metric_thresholds.ram_warn_pct - 5.0).max(50.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(stepper_value_badge(
                        format!("{:.0}/{:.0}%", th.ram_warn_pct, th.ram_hot_pct),
                        cx,
                    ))
                    .child(
                        Button::new("th-ram-w-inc")
                            .xsmall()
                            .outline()
                            .label("+")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.ram_warn_pct =
                                    (this.cfg.metric_thresholds.ram_warn_pct + 5.0)
                                        .min(this.cfg.metric_thresholds.ram_hot_pct - 4.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("GPU Warn"),
                    )
                    .child(
                        Button::new("th-gpu-w-dec")
                            .xsmall()
                            .outline()
                            .label("−")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.gpu_warn_pct =
                                    (this.cfg.metric_thresholds.gpu_warn_pct - 5.0).max(50.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(stepper_value_badge(format!("{:.0}%", th.gpu_warn_pct), cx))
                    .child(
                        Button::new("th-gpu-w-inc")
                            .xsmall()
                            .outline()
                            .label("+")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.metric_thresholds.gpu_warn_pct =
                                    (this.cfg.metric_thresholds.gpu_warn_pct + 5.0)
                                        .min(this.cfg.metric_thresholds.gpu_hot_pct - 4.0);
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                (!self.is_desktop_ac_pc()).then_some(hairline.opacity(0.6)),
                cx,
            ))
            .when(!self.is_desktop_ac_pc(), |panel| {
                panel.child(settings_row_for(
                    vw,
                    "Battery low threshold",
                    "Turn pill Battery chip amber/red below this remaining percentage.",
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            Button::new("th-bat-dec")
                                .xsmall()
                                .outline()
                                .label("−")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cfg.metric_thresholds.battery_low_pct =
                                        (this.cfg.metric_thresholds.battery_low_pct - 5.0)
                                            .max(10.0);
                                    this.save_and_apply(window, cx);
                                })),
                        )
                        .child(stepper_value_badge(
                            format!("{:.0}%", th.battery_low_pct),
                            cx,
                        ))
                        .child(
                            Button::new("th-bat-inc")
                                .xsmall()
                                .outline()
                                .label("+")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cfg.metric_thresholds.battery_low_pct =
                                        (this.cfg.metric_thresholds.battery_low_pct + 5.0)
                                            .min(45.0);
                                    this.save_and_apply(window, cx);
                                })),
                        )
                        .into_any_element(),
                    None,
                    cx,
                ))
            })
    }

    fn pill_osd_studio_panel(&self, vw: f32, cx: &Context<Self>) -> Div {
        let hairline = cx.theme().border.opacity(0.70);
        let active_fg_exe = self
            .snap
            .is_fresh()
            .then(|| self.snap.screen.fg_app_key.clone())
            .filter(|s| !s.is_empty())
            .map(|k| {
                std::path::Path::new(&k)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|s| !s.eq_ignore_ascii_case("omnimeter-studio.exe"));
        let bench_elapsed = self
            .osd_bench_started
            .filter(|_| self.osd_bench_active)
            .map(|s| s.elapsed().as_secs())
            .unwrap_or(0);
        hairline_panel(cx)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .p_4()
                    .border_b_1()
                    .border_color(hairline.opacity(0.6))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(section_heading(
                                Some(IconName::Crosshair),
                                "Gaming OSD v2 · Frame Pacing & Per-Game Rules",
                                cx,
                            ))
                            .when(self.osd_bench_active, |row| {
                                row.child(meta_chip(
                                    &format!(
                                        "REC {bench_elapsed}s · {} samples",
                                        self.osd_bench_samples.len()
                                    ),
                                    Some(cx.theme().red),
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .child(
                                Button::new("osd-bench-btn")
                                    .small()
                                    .when(self.osd_bench_active, |b| {
                                        b.danger().label("Stop Benchmark")
                                    })
                                    .when(!self.osd_bench_active, |b| {
                                        b.primary().label("Record Benchmark (1 Hz)")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_osd_benchmark(cx);
                                    })),
                            )
                            .when(self.osd_bench_last.is_some(), |row| {
                                row.child(
                                    Button::new("osd-bench-csv")
                                        .xsmall()
                                        .outline()
                                        .label("Export CSV")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_osd_benchmark(true, cx);
                                        })),
                                )
                                .child(
                                    Button::new("osd-bench-json")
                                        .xsmall()
                                        .outline()
                                        .label("Export JSON")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_osd_benchmark(false, cx);
                                        })),
                                )
                            }),
                    ),
            )
            .when_some(self.osd_bench_last.clone(), |panel, summary| {
                let peak_ft = summary.peak_frametime_ms;
                let ft_note = if peak_ft > 0.0 {
                    format!(" · Peak {peak_ft:.1} ms")
                } else {
                    String::new()
                };
                panel.child(
                    inset_well(cx)
                        .mx_4()
                        .mt_3()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .flex_wrap()
                                        .items_center()
                                        .child(meta_chip(
                                            &format!("Avg {:.1} FPS", summary.avg_fps),
                                            Some(cx.theme().green),
                                            cx,
                                        ))
                                        .child(meta_chip(
                                            &format!("1% Low {:.1}", summary.p1_low_fps),
                                            Some(cx.theme().chart_2),
                                            cx,
                                        ))
                                        .child(meta_chip(
                                            &format!("0.1% Low {:.1}", summary.p01_low_fps),
                                            Some(cx.theme().primary),
                                            cx,
                                        ))
                                        .child(meta_chip(
                                            &format!("{} stutters", summary.total_stutters),
                                            Some(if summary.total_stutters > 0 {
                                                cx.theme().yellow
                                            } else {
                                                cx.theme().green
                                            }),
                                            cx,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_features(tabular_nums())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "{} · {:.1}s ({} samples){ft_note}",
                                            summary.started_at,
                                            summary.duration_secs,
                                            summary.sample_count
                                        )),
                                ),
                        ),
                )
            })
            .child(settings_row_for(
                vw,
                "0.1% Low FPS & stutter counter",
                "Track extreme p99.9 frame-time spikes and 2x-median stutters in Gaming OSD v2.",
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        studio_switch("des-osd-p01", self.cfg.osd_show_01pct_low, cx)
                            .label("0.1% Low")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.osd_show_01pct_low = v;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        studio_switch("des-osd-stut", self.cfg.osd_show_stutters, cx)
                            .label("Stutters")
                            .on_click(cx.listener(|this, &v, window, cx| {
                                this.cfg.osd_show_stutters = v;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            ))
            .child(
                v_flex()
                    .p_4()
                    .gap_2p5()
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(cx.theme().foreground)
                            .child("Per-Game Overlay Profiles"),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .child(
                                div().w(px(210.)).child(
                                    Input::new(&self.osd_rule_app_input)
                                        .small()
                                        .aria_label("Game executable name"),
                                ),
                            )
                            .child(
                                studio_switch("osd-rule-fps", self.osd_rule_fps, cx)
                                    .label("FPS")
                                    .on_click(cx.listener(|this, &v, _, cx| {
                                        this.osd_rule_fps = v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                studio_switch("osd-rule-p01", self.osd_rule_p01, cx)
                                    .label("0.1% Low")
                                    .on_click(cx.listener(|this, &v, _, cx| {
                                        this.osd_rule_p01 = v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                studio_switch("osd-rule-stut", self.osd_rule_stutters, cx)
                                    .label("Stutters")
                                    .on_click(cx.listener(|this, &v, _, cx| {
                                        this.osd_rule_stutters = v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                studio_switch("osd-rule-ft", self.osd_rule_ft_graph, cx)
                                    .label("Curve")
                                    .on_click(cx.listener(|this, &v, _, cx| {
                                        this.osd_rule_ft_graph = v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                studio_switch("osd-rule-bn", self.osd_rule_bottleneck, cx)
                                    .label("Bottleneck")
                                    .on_click(cx.listener(|this, &v, _, cx| {
                                        this.osd_rule_bottleneck = v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("osd-rule-add")
                                    .small()
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label("Bind Game Rule")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_osd_game_profile_from_input(window, cx);
                                    })),
                            )
                            .when_some(active_fg_exe, |row, fg| {
                                let label = format!("Use {fg}");
                                row.child(
                                    Button::new("osd-rule-use-fg")
                                        .xsmall()
                                        .outline()
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.osd_rule_app_input
                                                .update(cx, |st, cx| st.set_value(fg.clone(), window, cx));
                                            this.add_osd_game_profile_from_input(window, cx);
                                        })),
                                )
                            }),
                    )
                    .when(self.cfg.osd_game_profiles.is_empty(), |panel| {
                        panel.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No per-game OSD overrides saved yet. Example: bind cyberpunk2077.exe or valorant.exe for game-specific telemetry layout."),
                        )
                    })
                    .when(!self.cfg.osd_game_profiles.is_empty(), |panel| {
                        panel.child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(self.cfg.osd_game_profiles.iter().enumerate().map(
                                    |(ix, (game_k, prof))| {
                                        let del_key = game_k.clone();
                                        let mut tags: Vec<&'static str> = Vec::new();
                                        if prof.show_fps {
                                            tags.push("FPS");
                                        }
                                        if prof.show_01pct_low {
                                            tags.push("0.1%");
                                        }
                                        if prof.show_stutters {
                                            tags.push("Stut");
                                        }
                                        if prof.show_frametime_graph {
                                            tags.push("Graph");
                                        }
                                        if prof.show_bottleneck {
                                            tags.push("Limit");
                                        }
                                        h_flex()
                                            .px_2p5()
                                            .py_1()
                                            .gap_2()
                                            .items_center()
                                            .rounded_lg()
                                            .bg(cx.theme().muted.opacity(0.6))
                                            .border_1()
                                            .border_color(hairline)
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .child(game_k.clone()),
                                            )
                                            .child(meta_chip(
                                                &if tags.is_empty() {
                                                    "Minimal".into()
                                                } else {
                                                    tags.join(" · ")
                                                },
                                                Some(cx.theme().chart_2),
                                                cx,
                                            ))
                                            .child(
                                                Button::new(format!("osd-rule-del-{ix}"))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Close)
                                                    .accessibility_label(format!(
                                                        "Remove OSD profile for {game_k}"
                                                    ))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.cfg
                                                                .osd_game_profiles
                                                                .remove(&del_key);
                                                            this.save_and_apply(window, cx);
                                                        },
                                                    )),
                                            )
                                    },
                                )),
                        )
                    }),
            )
    }

    fn pill_appearance_panel(&self, vw: f32, cx: &Context<Self>) -> Div {
        let appearance = self.cfg.pill_appearance;
        let floating = self.cfg.placement == Placement::Floating;
        let border = Some(cx.theme().border.opacity(0.6));
        let radius = match self.pill_radius_slider.read(cx).value() {
            SliderValue::Single(value) => value,
            _ => f32::from(appearance.radius),
        };
        hairline_panel(cx)
            .child(h_flex().flex_wrap().gap_2().justify_between().items_center().p_4()
                .child(section_heading(None, "Pill appearance", cx))
                .child(Button::new("reset-pill-style").small().outline().label("Reset appearance")
                    .disabled(appearance == config::PillAppearance::default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.pill_appearance = config::PillAppearance::default();
                        this.save_and_apply(window, cx);
                    }))))
            .child(settings_row_for(
                vw,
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
            .when(appearance.shape == PillShape::Custom, |panel| panel.child(settings_row_for(
                vw,
                "Corner radius", "Pills cap the radius at half their height.",
                h_flex().gap_2().items_center().child(div().w(px(130.)).child(Slider::new(&self.pill_radius_slider)))
                    .child(stepper_value_badge(format!("{radius:.0} px"), cx)).into_any_element(), border, cx,
            )))
            .child(settings_row_for(
                vw,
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
            .child(div().when(!floating, |row| row.opacity(0.60)).child(settings_row_for(vw,
                "Shadow",
                if floating {
                    "Separate the pill from the desktop background."
                } else {
                    "Floating mode only (Docked pills sit inside the Windows taskbar)."
                },
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .when(!floating, |row| row.child(meta_chip("Floating only", None, cx)))
                    .children([(PillShadow::Off, "Off"), (PillShadow::Subtle, "Subtle"), (PillShadow::Medium, "Medium")]
                        .into_iter().map(|(value, label)| Button::new(format!("pill-shadow-{value:?}")).small()
                            .disabled(!floating)
                            .when(appearance.shadow == value, |button| button.primary())
                            .when(appearance.shadow != value, |button| button.outline())
                            .label(label).on_click(cx.listener(move |this, _, window, cx| {
                                this.cfg.pill_appearance.shadow = value;
                                this.save_and_apply(window, cx);
                            })))).into_any_element(), border, cx,
            )))
            .child(
                div().when(!floating, |row| row.opacity(0.60)).child(settings_row_for(
                    vw,
                    "Background opacity",
                    if floating {
                        "Adjust the fill behind Floating pill readings."
                    } else {
                        "Floating mode only (Docked pills match the Windows taskbar backdrop)."
                    },
                    h_flex().gap_2().flex_wrap().items_center()
                        .when(!floating, |row| row.child(meta_chip("Floating only", None, cx)))
                        .child(Button::new("pill-opacity-less").small().outline().accessibility_label("Decrease floating background opacity").label("−").disabled(!floating || appearance.opacity <= 25)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = this.cfg.pill_appearance.opacity.saturating_sub(5).max(25);
                                this.save_and_apply(window, cx);
                            })))
                        .child(stepper_value_badge(format!("{}%", appearance.opacity), cx))
                        .child(Button::new("pill-opacity-more").small().outline().accessibility_label("Increase floating background opacity").label("+").disabled(!floating || appearance.opacity >= 100)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.pill_appearance.opacity = (this.cfg.pill_appearance.opacity + 5).min(100);
                                this.save_and_apply(window, cx);
                            }))).into_any_element(),
                    border,
                    cx,
                )),
            )
            .child(
                div().when(!floating, |row| row.opacity(0.60)).child(settings_row_for(
                    vw,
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
                                .accessibility_label("Floating pill border")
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

    fn render_theme_section(
        &self,
        section_id: &str,
        title: &'static str,
        badge: &'static str,
        swatches: &[ThemeSwatch],
        cols: usize,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .w_full()
            .gap_2p5()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(title),
                    )
                    .child(meta_chip(badge, None, cx)),
            )
            .children(swatches.chunks(cols).enumerate().map(|(r_ix, chunk)| {
                let missing = cols.saturating_sub(chunk.len());
                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_3()
                    .children(chunk.iter().enumerate().map(|(c_ix, swatch)| {
                        let preset = swatch.preset;
                        let selected = self.cfg.theme == preset;
                        let is_system = preset == ThemePreset::System;
                        let spec_border =
                            cx.theme()
                                .foreground
                                .opacity(if selected { 0.24 } else { 0.12 });
                        let specimen = if is_system {
                            h_flex()
                                .w_full()
                                .h(px(34.))
                                .rounded_lg()
                                .overflow_hidden()
                                .border_1()
                                .border_color(spec_border)
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .h_full()
                                        .px_2()
                                        .items_center()
                                        .gap_1()
                                        .bg(hex_hsla(swatch.bg_rgb))
                                        .child(
                                            div()
                                                .w(px(16.))
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(hex_hsla(swatch.accent_rgb)),
                                        )
                                        .child(
                                            div()
                                                .w(px(8.))
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(hex_hsla(swatch.secondary_rgb)),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .h_full()
                                        .px_2()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .bg(hex_hsla(swatch.card_rgb))
                                        .child(
                                            div()
                                                .w(px(12.))
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(hex_hsla(swatch.secondary_rgb)),
                                        )
                                        .when(selected, |d| {
                                            d.child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(cx.theme().primary.opacity(0.20))
                                                    .child(
                                                        Icon::new(IconName::Check)
                                                            .xsmall()
                                                            .text_color(cx.theme().primary),
                                                    ),
                                            )
                                        }),
                                )
                                .into_any_element()
                        } else {
                            h_flex()
                                .w_full()
                                .h(px(34.))
                                .px_1p5()
                                .items_center()
                                .justify_between()
                                .rounded_lg()
                                .border_1()
                                .border_color(spec_border)
                                .bg(hex_hsla(swatch.bg_rgb))
                                .child(
                                    h_flex()
                                        .h(px(20.))
                                        .px_2()
                                        .items_center()
                                        .gap_1p5()
                                        .rounded_md()
                                        .bg(hex_hsla(swatch.card_rgb))
                                        .child(
                                            div()
                                                .w(px(20.))
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(hex_hsla(swatch.accent_rgb)),
                                        )
                                        .child(
                                            div()
                                                .w(px(12.))
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(hex_hsla(swatch.secondary_rgb)),
                                        ),
                                )
                                .when(selected, |d| {
                                    d.child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(cx.theme().primary.opacity(0.20))
                                            .child(
                                                Icon::new(IconName::Check)
                                                    .xsmall()
                                                    .text_color(cx.theme().primary),
                                            ),
                                    )
                                })
                                .into_any_element()
                        };
                        interactive_card(format!("{section_id}-theme-{r_ix}-{c_ix}"), selected, cx)
                            .flex_1()
                            .min_w_0()
                            .aria_label(format!("Theme: {} ({})", swatch.name, swatch.subtitle))
                            .aria_selected(selected)
                            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                                if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                    this.cfg.theme = preset;
                                    this.designer_preview_dark = preset.is_dark_with(
                                        omnimeter_core::sys::apps_are_dark(),
                                        this.cfg.custom_theme.dark,
                                    );
                                    this.save_and_apply(window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cfg.theme = preset;
                                this.designer_preview_dark = preset.is_dark_with(
                                    omnimeter_core::sys::apps_are_dark(),
                                    this.cfg.custom_theme.dark,
                                );
                                this.save_and_apply(window, cx);
                            }))
                            .child(
                                v_flex().w_full().gap_2p5().child(specimen).child(
                                    v_flex()
                                        .gap_0p5()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .truncate()
                                                .child(swatch.name),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(swatch.subtitle),
                                        ),
                                ),
                            )
                    }))
                    .children((0..missing).map(|_| div().flex_1().min_w_0()))
            }))
    }

    fn custom_theme_studio_panel(&self, vw: f32, cx: &Context<Self>) -> Div {
        let custom = self.cfg.custom_theme.sanitized();
        let active = self.cfg.theme == ThemePreset::Custom;
        let compact = vw < 680.0;
        let accent_swatches: [u32; 10] = [
            0xFF6363, 0x38BDF8, 0x9E77F5, 0x34D399, 0xF5A623, 0xFB3768, 0x5CA4FF, 0xFB923C,
            0x22C55E, 0xF472B6,
        ];
        let surface_swatches: [u32; 6] = if custom.dark {
            [0x0E1218, 0x111114, 0x0C101E, 0x0A1416, 0x150D11, 0x0B150F]
        } else {
            [0xF5F5F7, 0xECF1F8, 0xFAF7F2, 0xEEF6F2, 0xF3F0FA, 0xF8F2F4]
        };

        #[derive(Clone, Copy)]
        enum CustomSlot {
            Accent,
            Secondary,
            Surface,
        }
        let chip_btn = |id: String, rgb: u32, is_selected: bool, slot: CustomSlot| {
            let ring_col = if is_selected {
                cx.theme().foreground
            } else {
                cx.theme().border.opacity(0.85)
            };
            let ring = cx.theme().ring;
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(format!("Color #{rgb:06X}"))
                .aria_selected(is_selected)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.border_2().border_color(ring))
                .cursor_pointer()
                .w(px(22.))
                .h(px(22.))
                .rounded_md()
                .border_1()
                .border_color(ring_col)
                .bg(hex_hsla(rgb))
                .when(is_selected, |d| d.border_2())
                .hover(|s| s.opacity(0.88))
                .tooltip(move |w, cx| Tooltip::new(format!("#{rgb:06X}")).build(w, cx))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                        let mut next = this.cfg.custom_theme.sanitized();
                        match slot {
                            CustomSlot::Accent => next.accent_rgb = rgb,
                            CustomSlot::Secondary => next.secondary_rgb = rgb,
                            CustomSlot::Surface => next.surface_rgb = rgb,
                        }
                        this.preview_custom_theme_live(next, true, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut next = this.cfg.custom_theme.sanitized();
                    match slot {
                        CustomSlot::Accent => next.accent_rgb = rgb,
                        CustomSlot::Secondary => next.secondary_rgb = rgb,
                        CustomSlot::Surface => next.surface_rgb = rgb,
                    }
                    this.preview_custom_theme_live(next, true, window, cx);
                }))
        };

        let acc_hue = match self.custom_accent_hue_slider.read(cx).value() {
            SliderValue::Single(v) => v,
            _ => CustomTheme::rgb_to_hsl(custom.accent_rgb).0,
        };
        let sec_hue = match self.custom_secondary_hue_slider.read(cx).value() {
            SliderValue::Single(v) => v,
            _ => CustomTheme::rgb_to_hsl(custom.secondary_rgb).0,
        };

        hairline_panel(cx)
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
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(section_heading(None, "Custom Theme Studio", cx))
                                    .child({
                                        let (acc_cr, sec_cr, aa_ok) =
                                            custom_theme_wcag_report(&custom);
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_wrap()
                                            .child(meta_chip(
                                                &format!(
                                                    "WCAG {}: Acc {acc_cr:.1}:1 · Sec {sec_cr:.1}:1",
                                                    if aa_ok { "AA" } else { "Low" }
                                                ),
                                                Some(if aa_ok {
                                                    cx.theme().green
                                                } else {
                                                    cx.theme().yellow
                                                }),
                                                cx,
                                            ))
                                            .when(!aa_ok, |r| {
                                                r.child(
                                                    Button::new("custom-theme-autofix")
                                                        .xsmall()
                                                        .primary()
                                                        .label("Auto-Fix Contrast")
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                let fixed = auto_fix_custom_theme(
                                                                    this.cfg.custom_theme,
                                                                );
                                                                this.preview_custom_theme_live(
                                                                    fixed, true, window, cx,
                                                                );
                                                            },
                                                        )),
                                                )
                                            })
                                    })
                                    .child(meta_chip(
                                        if active { "Active" } else { "Pick any control to activate" },
                                        if active { Some(cx.theme().primary) } else { None },
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Applies to Studio, the floating pill, and the gaming overlay. The taskbar pill still follows the Windows taskbar background."),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .child(
                                Button::new("custom-mode-dark")
                                    .xsmall()
                                    .when(custom.dark, |b| b.primary())
                                    .when(!custom.dark, |b| b.outline())
                                    .label("Dark")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let mut next = this.cfg.custom_theme.sanitized();
                                        next.dark = true;
                                        if CustomTheme::rgb_to_hsl(next.surface_rgb).2 >= 0.5 {
                                            next.surface_rgb = CustomTheme::default_surface(true);
                                        }
                                        this.preview_custom_theme_live(next, true, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("custom-mode-light")
                                    .xsmall()
                                    .when(!custom.dark, |b| b.primary())
                                    .when(custom.dark, |b| b.outline())
                                    .label("Light")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let mut next = this.cfg.custom_theme.sanitized();
                                        next.dark = false;
                                        if CustomTheme::rgb_to_hsl(next.surface_rgb).2 < 0.5 {
                                            next.surface_rgb = CustomTheme::default_surface(false);
                                        }
                                        this.preview_custom_theme_live(next, true, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("custom-theme-randomize")
                                    .xsmall()
                                    .outline()
                                    .label("Randomize")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let nanos = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.subsec_nanos())
                                            .unwrap_or(137);
                                        let mut next = this.cfg.custom_theme.sanitized();
                                        let hue = ((nanos as f32) * 0.618034).rem_euclid(360.0);
                                        next.accent_rgb = CustomTheme::hsl_to_rgb(
                                            hue,
                                            0.84,
                                            if next.dark { 0.62 } else { 0.44 },
                                        );
                                        next.secondary_rgb =
                                            CustomTheme::complementary_accent(next.accent_rgb, next.dark);
                                        next.surface_rgb = CustomTheme::hsl_to_rgb(
                                            hue,
                                            if next.dark { 0.16 } else { 0.18 },
                                            if next.dark { 0.06 } else { 0.95 },
                                        );
                                        this.preview_custom_theme_live(next, true, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("custom-theme-reset")
                                    .xsmall()
                                    .outline()
                                    .label("Reset Custom Palette")
                                    .tooltip("Reset custom accent/surface palette colors only (preserves theme choice until edited)")
                                    .disabled(custom == CustomTheme::default() && active)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.preview_custom_theme_live(CustomTheme::default(), true, window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                inset_well(cx)
                    .gap_2p5()
                    .child(
                        if compact {
                            v_flex().w_full().gap_2()
                        } else {
                            h_flex().w_full().gap_3().justify_between().items_center()
                        }
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Primary Accent (Buttons · Download · CPU)"))
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_1p5()
                                        .children(accent_swatches.into_iter().enumerate().map(|(si, rgb)| {
                                            chip_btn(
                                                format!("c-acc-swatch-{si}"),
                                                rgb,
                                                custom.accent_rgb == rgb,
                                                CustomSlot::Accent,
                                            )
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(20.)).h(px(20.)).rounded_md().border_1().border_color(cx.theme().border).bg(hex_hsla(custom.accent_rgb)))
                                .child(div().w(px(126.)).child(Slider::new(&self.custom_accent_hue_slider)))
                                .child(stepper_value_badge(format!("{acc_hue:.0}°"), cx))
                                .child(div().w(px(90.)).child(Input::new(&self.custom_accent_hex).small().aria_label("Primary accent hex color"))),
                        ),
                    )
                    .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.45)))
                    .child(
                        if compact {
                            v_flex().w_full().gap_2()
                        } else {
                            h_flex().w_full().gap_3().justify_between().items_center()
                        }
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Secondary Accent (Charts · Upload · RAM)"))
                                        .child(
                                            Button::new("custom-auto-complement")
                                                .xsmall()
                                                .outline()
                                                .label("Auto Complement")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let mut next = this.cfg.custom_theme.sanitized();
                                                    next.secondary_rgb = CustomTheme::complementary_accent(next.accent_rgb, next.dark);
                                                    this.preview_custom_theme_live(next, true, window, cx);
                                                })),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_1p5()
                                        .children(accent_swatches.into_iter().enumerate().map(|(si, rgb)| {
                                            chip_btn(
                                                format!("c-sec-swatch-{si}"),
                                                rgb,
                                                custom.secondary_rgb == rgb,
                                                CustomSlot::Secondary,
                                            )
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(20.)).h(px(20.)).rounded_md().border_1().border_color(cx.theme().border).bg(hex_hsla(custom.secondary_rgb)))
                                .child(div().w(px(126.)).child(Slider::new(&self.custom_secondary_hue_slider)))
                                .child(stepper_value_badge(format!("{sec_hue:.0}°"), cx))
                                .child(div().w(px(90.)).child(Input::new(&self.custom_secondary_hex).small().aria_label("Secondary accent hex color"))),
                        ),
                    )
                    .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.45)))
                    .child(
                        if compact {
                            v_flex().w_full().gap_2()
                        } else {
                            h_flex().w_full().gap_3().justify_between().items_center()
                        }
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Surface & Card Base Tint"))
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_1p5()
                                        .children(surface_swatches.into_iter().enumerate().map(|(si, rgb)| {
                                            chip_btn(
                                                format!("c-surf-swatch-{si}"),
                                                rgb,
                                                custom.surface_rgb == rgb,
                                                CustomSlot::Surface,
                                            )
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(20.)).h(px(20.)).rounded_md().border_1().border_color(cx.theme().border).bg(hex_hsla(custom.surface_rgb)))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Surface hex"))
                                .child(div().w(px(90.)).child(Input::new(&self.custom_surface_hex).small().aria_label("Surface tint hex color"))),
                        ),
                    ),
            )
    }

    pub(crate) fn render_designer(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let live_preview = self.snap.is_fresh();
        let latest = self.snap.latest().filter(|_| live_preview).unwrap_or(
            omnimeter_ipc::shm::TelemetrySample {
                valid_mask: omnimeter_ipc::shm::UNAVAILABLE_INTERFACE,
                cpu_pct: f32::NAN,
                disk_read_bps: f32::NAN,
                disk_write_bps: f32::NAN,
                ..Default::default()
            },
        );
        let custom_theme = self.cfg.custom_theme.sanitized();
        let dark_swatches = dark_theme_swatches();
        let light_swatches = light_and_custom_swatches(custom_theme);

        let desktop_ac = self.is_desktop_ac_pc();
        let mut all_chips = vec![
            (
                MetricChip::Net,
                "Network Throughput + Curve",
                IconName::ArrowDownUp,
            ),
            (
                MetricChip::Ping,
                "ICMP Latency & Jitter",
                IconName::Activity,
            ),
            (MetricChip::Cpu, "CPU Utilization", IconName::Cpu),
            (MetricChip::Ram, "Memory usage", IconName::MemoryStick),
            (MetricChip::Gpu, "GPU Load & Temp", IconName::Flame),
            (MetricChip::Disk, "Storage Read/Write", IconName::HardDrive),
            (MetricChip::Focus, "Screen Time & Focus", IconName::Monitor),
        ];
        if !desktop_ac || self.cfg.chips.contains(&MetricChip::Battery) {
            let bat_lbl = if desktop_ac {
                "Battery Level (AC Desktop)"
            } else {
                "Battery Level"
            };
            all_chips.insert(6, (MetricChip::Battery, bat_lbl, IconName::BatteryCharging));
        }
        all_chips.sort_by_key(|(chip, _, _)| {
            self.cfg
                .chips
                .iter()
                .position(|active| active == chip)
                .unwrap_or(usize::MAX)
        });
        let last_chip = all_chips.len().saturating_sub(1);

        let sim_dark = self.designer_preview_dark;
        let is_inline = self.cfg.layout == MeterLayout::Inline;
        let is_separate = self.cfg.pill_grouping == PillGrouping::Separate;
        let is_floating = self.cfg.placement == Placement::Floating;
        let show_network_options = self.cfg.chips.contains(&MetricChip::Net);
        let show_temperature_option = self
            .cfg
            .chips
            .iter()
            .any(|chip| matches!(chip, MetricChip::Cpu | MetricChip::Gpu));
        let mut preview_cfg = self.cfg.clone();
        if preview_cfg.pill_appearance.shape == PillShape::Custom {
            if let SliderValue::Single(radius) = self.pill_radius_slider.read(cx).value() {
                preview_cfg.pill_appearance.radius = radius.round() as u8;
            }
        }
        let preview_width = if is_separate {
            self.cfg
                .chips
                .iter()
                .map(|chip| {
                    omnimeter_core::pill_layout::PillMetrics::compute(
                        &self.cfg,
                        &[*chip],
                        is_floating,
                        None,
                    )
                    .capsule_w
                })
                .sum::<f32>()
                + omnimeter_core::pill_layout::separate_pill_gap(&self.cfg)
                    * self.cfg.chips.len().saturating_sub(1) as f32
        } else {
            omnimeter_core::pill_layout::PillMetrics::compute(
                &self.cfg,
                &self.cfg.chips,
                is_floating,
                None,
            )
            .capsule_w
        };
        let has_custom_pos =
            self.cfg.floating_pos.is_some() || !self.cfg.separate_positions.is_empty();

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
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child("Metrics and display order"),
                    )
                    .child(meta_chip(
                        &format!(
                            "{} active · {}",
                            self.cfg.chips.len(),
                            if is_separate { "Separate" } else { "Unified" }
                        ),
                        Some(cx.theme().primary),
                        cx,
                    )),
            )
            .children(
                all_chips
                    .into_iter()
                    .enumerate()
                    .map(|(i, (chip, label, icon))| {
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
                            .when(i < last_chip, |r| {
                                r.border_b_1().border_color(hairline.opacity(0.6))
                            })
                            .child(
                                h_flex()
                                    .flex_1()
                                    .gap_2p5()
                                    .items_center()
                                    .min_w(px(140.))
                                    .child(Icon::new(icon).small().text_color(if on {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    }))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().foreground)
                                            .truncate()
                                            .child(label),
                                    ),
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
                                        .when(
                                            show_arrows,
                                            |r| {
                                                let pair = self.chip_move_handles.get(&chip);
                                                r.child({
                                                    let mut b = Button::new(format!("chip-up-{chip:?}"))
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::ArrowUp)
                                                        .accessibility_label(format!("Move {label} earlier"))
                                                        .disabled(idx == 0)
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            if idx > 0 && idx < this.cfg.chips.len() {
                                                                this.cfg.chips.swap(idx, idx - 1);
                                                                if idx == 1 {
                                                                    if let Some((_, dn_h)) = this.chip_move_handles.get(&chip) {
                                                                        window.focus(dn_h, cx);
                                                                    }
                                                                }
                                                                this.save_and_apply(window, cx);
                                                            }
                                                        }));
                                                    if let Some((up_h, _)) = pair {
                                                        b = b.track_focus(up_h);
                                                    }
                                                    b
                                                })
                                                .child({
                                                    let mut b = Button::new(format!("chip-dn-{chip:?}"))
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::ArrowDown)
                                                        .accessibility_label(format!("Move {label} later"))
                                                        .disabled(idx + 1 >= total_enabled)
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            if idx + 1 < this.cfg.chips.len() {
                                                                this.cfg.chips.swap(idx, idx + 1);
                                                                if idx + 2 >= this.cfg.chips.len() {
                                                                    if let Some((up_h, _)) = this.chip_move_handles.get(&chip) {
                                                                        window.focus(up_h, cx);
                                                                    }
                                                                }
                                                                this.save_and_apply(window, cx);
                                                            }
                                                        }));
                                                    if let Some((_, dn_h)) = pair {
                                                        b = b.track_focus(dn_h);
                                                    }
                                                    b
                                                })
                                            },
                                        )
                                    })
                                    .child(
                                        studio_switch(format!("chip-{chip:?}"), on, cx)
                                            .accessibility_label(if on && total_enabled == 1 {
                                                format!("Show {label}. Enable another metric before turning this one off.")
                                            } else {
                                                format!("Show {label}")
                                            })
                                            .disabled(on && total_enabled == 1)
                                            .on_click(
                                            cx.listener(move |this, &val, window, cx| {
                                                if val {
                                                    if !this.cfg.chips.contains(&chip) {
                                                        this.cfg.chips.push(chip);
                                                    }
                                                } else if this.cfg.chips.len() > 1 {
                                                    this.cfg.chips.retain(|&c| c != chip);
                                                }
                                                this.save_and_apply(window, cx);
                                            }),
                                        ),
                                    ),
                            )
                    }),
            );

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
            .child(settings_row_for(
                vw,
                "Pill Placement",
                "Dock in free taskbar space or float on the desktop. A docked pill hides when the group cannot fit.",
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .child(Button::new("des-pos-right").small().when(self.cfg.placement == Placement::TaskbarRight, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarRight, |b| b.outline()).label("Right").on_click(cx.listener(|this, _, window, cx| {
                        if this.cfg.placement != Placement::TaskbarRight {
                            this.cfg.offset = 0;
                        }
                        this.cfg.placement = Placement::TaskbarRight;
                        this.save_and_apply(window, cx);
                    })))
                    .child(Button::new("des-pos-left").small().when(self.cfg.placement == Placement::TaskbarLeft, |b| b.primary()).when(self.cfg.placement != Placement::TaskbarLeft, |b| b.outline()).label("Left").on_click(cx.listener(|this, _, window, cx| {
                        if this.cfg.placement != Placement::TaskbarLeft {
                            this.cfg.offset = 0;
                        }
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
            .child(div().when(!is_floating, |row| row.opacity(0.60)).child(settings_row_for(vw,
                "Always on top",
                if is_floating {
                    "Keep floating pills above other windows."
                } else {
                    "Floating mode only (Taskbar pills dock directly into the Windows taskbar)."
                },
                h_flex()
                    .gap_2()
                    .items_center()
                    .when(!is_floating, |row| row.child(meta_chip("Floating only", None, cx)))
                    .child(
                        studio_switch("des-float-topmost", self.cfg.floating_always_on_top, cx)
                            .accessibility_label("Keep floating pill always on top")
                            .disabled(!is_floating)
                            .on_click(cx.listener(|this, &enabled, window, cx| {
                                this.cfg.floating_always_on_top = enabled;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row_for(
                vw,
                "Multi-Monitor Taskbars",
                "Mirror docked pills across secondary monitor taskbars (when not Floating)",
                studio_switch("des-multimon", self.cfg.multi_monitor == MultiMonitorMode::AllTaskbars, cx)
                    .accessibility_label("Show docked pills on secondary monitor taskbars")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.multi_monitor = if v { MultiMonitorMode::AllTaskbars } else { MultiMonitorMode::PrimaryOnly };
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row_for(
                vw,
                "Taskbar offset",
                "Tap, hold, and drag your docked pill left/right in empty taskbar space, or fine-tune edge offset here",
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Button::new("des-off-dec").outline().small().accessibility_label("Move taskbar pill offset left").label("−").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset - 8).max(-400);
                        this.save_and_apply(window, cx);
                    })))
                    .child(stepper_value_badge(format!("{} px", self.cfg.offset), cx))
                    .child(Button::new("des-off-inc").outline().small().accessibility_label("Move taskbar pill offset right").label("+").on_click(cx.listener(|this, _, window, cx| {
                        this.cfg.offset = (this.cfg.offset + 8).min(2400);
                        this.save_and_apply(window, cx);
                    })))
                    .when(self.cfg.offset != 0, |row| {
                        row.child(Button::new("des-off-reset").outline().small().label("Reset").on_click(cx.listener(|this, _, window, cx| {
                            this.cfg.offset = 0;
                            this.save_and_apply(window, cx);
                        })))
                    })
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .when(!is_floating, |panel| panel.child(settings_row_for(
                vw,
                "Lock taskbar pill position",
                "Prevent accidental press-and-hold left/right dragging in empty taskbar space",
                studio_switch("des-dock-lock", self.cfg.taskbar_lock_position, cx)
                    .accessibility_label("Lock taskbar pill position")
                    .on_click(cx.listener(|this, &v, window, cx| {
                        this.cfg.taskbar_lock_position = v;
                        this.save_and_apply(window, cx);
                    }))
                    .into_any_element(),
                Some(hairline.opacity(0.6)),
                cx,
            )))
            .child(settings_row_for(
                vw,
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
            .child(settings_row_for(
                vw,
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
            .child(settings_row_for(
                vw,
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
            .child(settings_row_for(
                vw,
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
                            .child(Button::new("fs-dec").outline().small().accessibility_label("Decrease pill font size").label("−").on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.font_size = (this.cfg.font_size - 0.5).max(8.5);
                                this.save_and_apply(window, cx);
                            })))
                            .child(stepper_value_badge(format!("{:.1} pt", self.cfg.font_size), cx))
                            .child(Button::new("fs-inc").outline().small().accessibility_label("Increase pill font size").label("+").on_click(cx.listener(|this, _, window, cx| {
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
        let grid_cols = if vw >= 840.0 {
            4
        } else if vw >= 460.0 {
            2
        } else {
            1
        };
        let preset_badge = |p: PillProfilePreset| -> &'static str {
            match p {
                PillProfilePreset::MinimalNet => "Inline",
                PillProfilePreset::DevWorkstation => "Stacked",
                PillProfilePreset::GamerHud => "OSD",
                PillProfilePreset::BatterySaver => "Eco",
            }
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
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child("Quick Profile Presets & JSON"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                    "Apply curated layouts or share pill configurations as JSON",
                                ),
                            ),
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
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    json,
                                                ));
                                                this.status_is_err = false;
                                                this.status_toast = Some(
                                                    "Copied Pill Studio profile JSON to clipboard"
                                                        .into(),
                                                );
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
                                    .label("Paste Profile JSON")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(txt) =
                                            cx.read_from_clipboard().and_then(|c| c.text())
                                        else {
                                            this.status_is_err = true;
                                            this.status_toast = Some(
                                                "Clipboard does not contain profile JSON text"
                                                    .into(),
                                            );
                                            cx.notify();
                                            return;
                                        };
                                        match this.cfg.import_pill_json(&txt) {
                                            Ok(()) => {
                                                this.status_is_err = false;
                                                this.status_toast = Some(
                                                    "Imported Pill Studio profile from clipboard"
                                                        .into(),
                                                );
                                                this.save_and_apply(window, cx);
                                            }
                                            Err(e) => {
                                                this.status_is_err = true;
                                                this.status_toast = Some(format!(
                                                    "Could not paste profile JSON: {e}"
                                                ));
                                                cx.notify();
                                            }
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex().w_full().gap_3().children(
                    PillProfilePreset::ALL
                        .chunks(grid_cols)
                        .enumerate()
                        .map(|(r_ix, chunk)| {
                            let missing = grid_cols.saturating_sub(chunk.len());
                            h_flex()
                                .w_full()
                                .items_stretch()
                                .gap_3()
                                .children(chunk.iter().enumerate().map(|(c_ix, &preset)| {
                                    let pi = r_ix * grid_cols + c_ix;
                                    interactive_card(format!("pill-preset-{pi}"), false, cx)
                                        .flex_1()
                                        .min_w_0()
                                        .aria_label(format!(
                                            "Apply {} pill preset: {}",
                                            preset.label(),
                                            preset.description()
                                        ))
                                        .on_key_down(cx.listener(
                                            move |this, ev: &KeyDownEvent, window, cx| {
                                                if matches!(
                                                    ev.keystroke.key.as_str(),
                                                    "enter" | "space"
                                                ) {
                                                    preset.apply(&mut this.cfg);
                                                    this.designer_preview_dark =
                                                        this.cfg.theme.is_dark_with(
                                                            omnimeter_core::sys::apps_are_dark(),
                                                            this.cfg.custom_theme.dark,
                                                        );
                                                    this.status_is_err = false;
                                                    this.status_toast = Some(format!(
                                                        "Applied {} preset",
                                                        preset.label()
                                                    ));
                                                    this.save_and_apply(window, cx);
                                                    cx.stop_propagation();
                                                }
                                            },
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            preset.apply(&mut this.cfg);
                                            this.designer_preview_dark =
                                                this.cfg.theme.is_dark_with(
                                                    omnimeter_core::sys::apps_are_dark(),
                                                    this.cfg.custom_theme.dark,
                                                );
                                            this.status_is_err = false;
                                            this.status_toast =
                                                Some(format!("Applied {} preset", preset.label()));
                                            this.save_and_apply(window, cx);
                                        }))
                                        .child(
                                            v_flex()
                                                .w_full()
                                                .gap_2()
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .gap_2()
                                                        .justify_between()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_xs()
                                                                .font_semibold()
                                                                .text_color(cx.theme().foreground)
                                                                .truncate()
                                                                .child(preset.label()),
                                                        )
                                                        .child(div().flex_shrink_0().child(
                                                            meta_chip(
                                                                preset_badge(preset),
                                                                None,
                                                                cx,
                                                            ),
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(preset.description()),
                                                ),
                                        )
                                }))
                                .children((0..missing).map(|_| div().flex_1().min_w_0()))
                        }),
                ),
            );

        let body = v_flex()
            .w_full()
            .gap(gap)
            .pb_6()
            .when(self.pill_studio_tab == 0, |view| {
                view.child(presets_bar)
                    .child(self.pill_appearance_panel(vw, cx))
            })
            .when(self.pill_studio_tab == 2, |view| {
                view.child(
                    v_flex()
                        .w_full()
                        .gap_4()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(cx.theme().foreground)
                                        .child("Studio, Floating Pill & Gaming OSD Theme"),
                                )
                                .child(meta_chip(
                                    "Syncs Studio + Floating Pill + OSD",
                                    Some(cx.theme().primary),
                                    cx,
                                )),
                        )
                        .child(self.render_theme_section(
                            "dark-obs",
                            "Dark Observatory",
                            "8 dark palettes",
                            &dark_swatches,
                            grid_cols,
                            cx,
                        ))
                        .child(self.render_theme_section(
                            "light-adapt",
                            "Daylight, Adaptive & Custom",
                            "4 palettes",
                            &light_swatches,
                            grid_cols,
                            cx,
                        ))
                        .child(self.custom_theme_studio_panel(vw, cx)),
                )
            })
            .when(self.pill_studio_tab == 1, |view| {
                view.child(if vw >= 870.0 {
                    h_flex()
                        .gap(gap)
                        .items_stretch()
                        .child(chips_panel)
                        .child(fx_panel)
                        .into_any_element()
                } else {
                    v_flex()
                        .gap(gap)
                        .child(chips_panel)
                        .child(fx_panel)
                        .into_any_element()
                })
                .child(self.pill_adaptive_panel(vw, cx))
                .child(self.pill_metric_thresholds_panel(vw, cx))
                .child(self.pill_osd_studio_panel(vw, cx))
            });

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .px(pad)
            .pt(pad)
            .gap(gap)
            .child(
                div().flex_shrink_0().child(page_header_for(
                    vw,
                    "Design your floating or taskbar pill",
                    IconName::Palette,
                    "Pill Studio",
                    meta_chip(&format!("{} · {} · {:.1} pt", match self.cfg.placement { Placement::Floating => "Floating", Placement::TaskbarLeft => "Taskbar left", Placement::TaskbarRight => "Taskbar right" }, self.cfg.font, self.cfg.font_size), None, cx)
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
                                    .when(!is_floating || self.cfg.theme == ThemePreset::System, |bar| {
                                        let sim_label = if !is_floating {
                                            if sim_dark { "Taskbar: Dark" } else { "Taskbar: Light" }
                                        } else if sim_dark {
                                            "System: Dark"
                                        } else {
                                            "System: Light"
                                        };
                                        bar.child(
                                            Button::new("sim-theme-btn")
                                                .xsmall()
                                                .outline()
                                                .label(sim_label)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.designer_preview_dark = !this.designer_preview_dark;
                                                    cx.notify();
                                                })),
                                        )
                                    })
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
                    .when(self.cfg.show_osd || self.cfg.osd_auto_fullscreen, |card| {
                        card.child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .justify_between()
                                .items_center()
                                .pt_1()
                                .child(meta_chip(
                                    if latest.fps.is_finite() && latest.fps > 0.0 {
                                        "Gaming OSD v2 live preview"
                                    } else {
                                        "Gaming OSD v2 sample preview"
                                    },
                                    Some(cx.theme().chart_2),
                                    cx,
                                ))
                                .child(render_osd_preview(&preview_cfg, &self.snap, &latest, 0.95)),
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
                div().flex_shrink_0().child(segmented_tabs(
                    "pill-studio-sections",
                    self.pill_studio_tab,
                    SegSize::Medium,
                    ["Appearance", "Metrics & layout", "Themes"],
                    cx.listener(|this, tab: &usize, _, cx| {
                        if this.pill_studio_tab != *tab {
                            this.pill_studio_tab = *tab;
                            this.scroll.reset();
                            cx.notify();
                        }
                    }),
                    cx,
                )),
            )
            .child(body)
    }
}
