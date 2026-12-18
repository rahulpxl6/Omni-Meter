//! Authentic 1:1 Live Taskbar & Floating Pill Preview renderer driven directly
//! by shared `omnimeter_core::pill_layout` metrics, typography, Catmull-Rom
//! Bezier sparkline geometry, and semantic color palette.

use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, hsla, linear_color_stop, linear_gradient, point, px, rgba, AnyElement, App,
    Bounds, Div, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled,
};
use omnimeter_core::config::{
    bottleneck_badge, filter_conditional_chips, BottleneckKind, Config, MetricChip, PillGrouping,
    Placement, ThemePreset,
};
use omnimeter_core::format;
use omnimeter_core::pill_layout::{self, ChipSlot, PillLiveValues, PillMetrics, PillPalette};
use omnimeter_ipc::shm::{BusSnapshot, TelemetrySample};

use crate::brand::{brand_mark, tabular_nums};

fn rgb_hsla(rgb: [u8; 3], a: f32) -> Hsla {
    rgba(
        ((rgb[0] as u32) << 24)
            | ((rgb[1] as u32) << 16)
            | ((rgb[2] as u32) << 8)
            | ((a.clamp(0.0, 1.0) * 255.0).round() as u32),
    )
    .into()
}

fn live_values_from_sample(
    latest: &TelemetrySample,
    snap: &BusSnapshot,
    cfg: &Config,
) -> PillLiveValues {
    let ram_used_gb = if latest.memory_valid() {
        format::gigabytes_value(latest.ram_used_bytes, cfg.limits.decimal_gb) as f32
    } else {
        f32::NAN
    };
    let ram_total_gb =
        format::gigabytes_value(latest.ram_total_bytes, cfg.limits.decimal_gb) as f32;
    let screen_secs = if snap.is_fresh() {
        snap.screen.today_secs
    } else {
        3 * 3600 + 42 * 60
    };
    PillLiveValues {
        ping_ms: latest.ping_for_target(&cfg.ping_target).unwrap_or(f32::NAN),
        cpu_pct: latest.cpu_pct,
        cpu_temp_c: latest.cpu_temp_c,
        ram_used_gb,
        ram_total_gb,
        ram_used_bytes: latest.ram_used_bytes,
        ram_total_bytes: latest.ram_total_bytes,
        gpu_pct: if latest.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
            latest.gpu_pct
        } else {
            f32::NAN
        },
        gpu_temp_c: latest.gpu_temp_c,
        disk_bps: latest.disk_read_bps + latest.disk_write_bps,
        battery_pct: latest.measured_battery_pct(),
        fps: latest.fps,
        screen_secs,
        focus_active: snap.is_fresh() && snap.screen.focus_active,
        focus_remaining_secs: snap.screen.focus_remaining_secs,
        focus_total_secs: snap.screen.focus_total_secs,
        daily_screen_limit_secs: u64::from(cfg.wellbeing.daily_screen_limit_mins) * 60,
        tracking_paused: cfg.wellbeing.paused || (snap.is_fresh() && snap.screen.tracking_paused),
    }
}

fn preview_spark_samples(snap: &BusSnapshot, exclude_lan: bool) -> Vec<f32> {
    let mut vals: Vec<f32> = snap
        .samples
        .iter()
        .rev()
        .take(pill_layout::SPARK_SAMPLE_COUNT)
        .map(|s| s.display_net_speeds(exclude_lan)[0])
        .collect();
    vals.reverse();
    vals
}

fn paint_pill_spark(samples_bps: Vec<f32>, accent: Hsla, w_px: f32, h_px: f32) -> impl IntoElement {
    div().w(px(w_px)).h(px(h_px)).flex_shrink_0().child(
        canvas(
            move |_b, _w, _cx| {},
            move |bounds: Bounds<Pixels>, _s, window, _cx| {
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                if w < 6.0 || h < 4.0 {
                    return;
                }
                let curve = pill_layout::build_spark_curve(
                    &samples_bps,
                    bounds.left().as_f32(),
                    bounds.top().as_f32(),
                    w,
                    h,
                );
                if curve.idle {
                    if curve.start.x >= curve.end_x {
                        return;
                    }
                    let mut baseline = PathBuilder::stroke(px(1.2));
                    baseline.move_to(point(px(curve.start.x), px(curve.baseline_y)));
                    baseline.line_to(point(px(curve.end_x), px(curve.baseline_y)));
                    if let Ok(path) = baseline.build() {
                        window.paint_path(path, accent.opacity(0.40));
                    }
                    return;
                }

                let mut fill_builder = PathBuilder::fill();
                fill_builder.move_to(point(px(curve.start.x), px(curve.start.y)));
                for seg in &curve.segments {
                    fill_builder.cubic_bezier_to(
                        point(px(seg.to.x), px(seg.to.y)),
                        point(px(seg.cp1.x), px(seg.cp1.y)),
                        point(px(seg.cp2.x), px(seg.cp2.y)),
                    );
                }
                if let Some(last) = curve.segments.last() {
                    fill_builder.line_to(point(px(last.to.x), px(curve.baseline_y)));
                    fill_builder.line_to(point(px(curve.start.x), px(curve.baseline_y)));
                    fill_builder.close();
                    if let Ok(path) = fill_builder.build() {
                        let grad = linear_gradient(
                            0.0,
                            linear_color_stop(accent.opacity(0.02), 0.0),
                            linear_color_stop(accent.opacity(0.32), 1.0),
                        );
                        window.paint_path(path, grad);
                    }
                }

                let mut stroke_builder = PathBuilder::stroke(px(1.55));
                stroke_builder.move_to(point(px(curve.start.x), px(curve.start.y)));
                for seg in &curve.segments {
                    stroke_builder.cubic_bezier_to(
                        point(px(seg.to.x), px(seg.to.y)),
                        point(px(seg.cp1.x), px(seg.cp1.y)),
                        point(px(seg.cp2.x), px(seg.cp2.y)),
                    );
                }
                if let Ok(path) = stroke_builder.build() {
                    window.paint_path(path, accent);
                }
            },
        )
        .size_full(),
    )
}

#[derive(Clone, Copy)]
struct CapsuleStyle {
    floating: bool,
    zoom: f32,
    limit_fraction: Option<f32>,
}

pub(crate) struct PillPreviewOpts {
    pub(crate) sim_dark: bool,
    pub(crate) sim_hover: bool,
    pub(crate) backdrop_dark: bool,
    pub(crate) zoom: f32,
    pub(crate) limit_fraction: Option<f32>,
}

fn pill_limit_bar_rgb(frac: f32, pal: &PillPalette, dark: bool) -> [u8; 3] {
    let ramp = omnimeter_core::heat::ramp(dark);
    if frac >= 1.0 {
        ramp.extreme
    } else if frac >= 0.8 {
        ramp.heavy
    } else {
        pal.muted
    }
}

fn net_speed_color(speed: f64, cfg: &Config, pal: &PillPalette) -> Hsla {
    let rgb =
        omnimeter_core::heat::text_color(speed, &cfg.heat, pal.effective_dark).unwrap_or(pal.ink);
    rgb_hsla(rgb, 1.0)
}

fn render_capsule(
    cfg: &Config,
    chips: &[MetricChip],
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    pal: &PillPalette,
    style: CapsuleStyle,
) -> AnyElement {
    let sim_dark = pal.effective_dark;
    let is_floating = style.floating;
    let z = style.zoom.clamp(1.0, 2.0);
    let m: PillMetrics = PillMetrics::compute(cfg, chips, is_floating, None);
    let live = live_values_from_sample(latest, snap, cfg);
    let [dn, up] = latest.display_net_speeds(cfg.exclude_lan_from_live_speeds);
    let dn_fmt = format::speed_with_base(dn as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb);
    let up_fmt = format::speed_with_base(up as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb);
    let dn_text_col = net_speed_color(dn as f64, cfg, pal);
    let up_text_col = net_speed_color(up as f64, cfg, pal);
    let spark_samples = if snap.is_fresh() {
        preview_spark_samples(snap, cfg.exclude_lan_from_live_speeds)
    } else {
        Vec::new()
    };

    let appearance = cfg.pill_appearance;
    let opacity = if is_floating {
        f32::from(appearance.opacity) / 100.0
    } else {
        1.0
    };
    let bg_col = rgb_hsla(pal.bg, pal.bg_alpha * opacity);
    let border_col = rgb_hsla(pal.border, pal.border_alpha);
    let muted_col = rgb_hsla(pal.muted, 1.0);
    let div_col = rgb_hsla(pal.divider, pal.divider_alpha);
    let track_col = rgb_hsla(pal.track, pal.track_alpha);
    let dn_col = rgb_hsla(pal.down_accent, 1.0);
    let up_col = rgb_hsla(pal.up_accent, 1.0);

    let render_slot = |slot: &ChipSlot| -> AnyElement {
        let chip = slot.chip;
        let disp = pill_layout::chip_display(chip, cfg, &live, pal, sim_dark);
        let cw = slot.width * z;

        if m.inline {
            let v_sz = px(m.inline_val_pt * z);
            let l_sz = px(m.inline_label_pt * z);
            let u_sz = px(m.inline_unit_pt * z);
            match chip {
                MetricChip::Net => {
                    let dn_pair = h_flex()
                        .gap_0p5()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(
                                div()
                                    .text_size(l_sz)
                                    .font_family(m.label_family)
                                    .font_semibold()
                                    .text_color(dn_col)
                                    .child("↓"),
                            )
                        })
                        .child(
                            div()
                                .text_size(v_sz)
                                .font_family(m.value_family)
                                .font_features(tabular_nums())
                                .font_semibold()
                                .text_color(dn_text_col)
                                .child(dn_fmt.value.clone()),
                        )
                        .child(
                            div()
                                .text_size(u_sz)
                                .font_family(m.label_family)
                                .text_color(muted_col)
                                .child(dn_fmt.unit),
                        );
                    let up_pair = h_flex()
                        .gap_0p5()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(
                                div()
                                    .text_size(l_sz)
                                    .font_family(m.label_family)
                                    .font_semibold()
                                    .text_color(up_col)
                                    .child("↑"),
                            )
                        })
                        .child(
                            div()
                                .text_size(v_sz)
                                .font_family(m.value_family)
                                .font_features(tabular_nums())
                                .font_semibold()
                                .text_color(up_text_col)
                                .child(up_fmt.value.clone()),
                        )
                        .child(
                            div()
                                .text_size(u_sz)
                                .font_family(m.label_family)
                                .text_color(muted_col)
                                .child(up_fmt.unit),
                        );
                    let speeds = if cfg.upload_first {
                        h_flex()
                            .gap(px(pill_layout::INLINE_PAIR_GAP * z))
                            .items_baseline()
                            .child(up_pair)
                            .child(dn_pair)
                    } else {
                        h_flex()
                            .gap(px(pill_layout::INLINE_PAIR_GAP * z))
                            .items_baseline()
                            .child(dn_pair)
                            .child(up_pair)
                    };

                    h_flex()
                        .w(px(cw))
                        .h_full()
                        .gap(px(6.0 * z))
                        .items_center()
                        .justify_between()
                        .child(speeds)
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(
                                spark_samples.clone(),
                                dn_col,
                                m.spark_w * z,
                                m.spark_h * z,
                            ))
                        })
                        .into_any_element()
                }
                _ => h_flex()
                    .w(px(cw))
                    .h_full()
                    .gap(px(3.5 * z))
                    .items_center()
                    .when_some(disp.status_dot_rgb, |r, dot| {
                        r.child(
                            div()
                                .w(px(4.2 * z))
                                .h(px(4.2 * z))
                                .rounded_full()
                                .bg(rgb_hsla(dot, 1.0)),
                        )
                    })
                    .child(
                        div()
                            .text_size(l_sz)
                            .font_family(m.label_family)
                            .font_semibold()
                            .text_color(muted_col)
                            .child(disp.inline_label),
                    )
                    .child(
                        div()
                            .text_size(v_sz)
                            .font_family(m.value_family)
                            .font_features(tabular_nums())
                            .font_semibold()
                            .text_color(rgb_hsla(disp.value_rgb, 1.0))
                            .child(disp.value),
                    )
                    .into_any_element(),
            }
        } else {
            let v_sz = px(m.val_pt * z);
            let l_sz = px(m.label_pt * z);
            let u_sz = px(m.unit_pt * z);
            match chip {
                MetricChip::Net => {
                    let row_dn = h_flex()
                        .gap(px(4.0 * z))
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(
                                div()
                                    .w(px(m.arrow_w * 0.7 * z))
                                    .text_size(l_sz)
                                    .font_family(m.label_family)
                                    .font_semibold()
                                    .text_color(dn_col)
                                    .child("↓"),
                            )
                        })
                        .child(
                            div()
                                .text_size(v_sz)
                                .line_height(px(m.val_pt * 1.08 * z))
                                .font_family(m.value_family)
                                .font_features(tabular_nums())
                                .font_semibold()
                                .text_color(dn_text_col)
                                .child(dn_fmt.value.clone()),
                        )
                        .child(
                            div()
                                .text_size(u_sz)
                                .font_family(m.label_family)
                                .text_color(muted_col)
                                .child(dn_fmt.unit),
                        );
                    let row_up = h_flex()
                        .gap(px(4.0 * z))
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(
                                div()
                                    .w(px(m.arrow_w * 0.7 * z))
                                    .text_size(l_sz)
                                    .font_family(m.label_family)
                                    .font_semibold()
                                    .text_color(up_col)
                                    .child("↑"),
                            )
                        })
                        .child(
                            div()
                                .text_size(v_sz)
                                .line_height(px(m.val_pt * 1.08 * z))
                                .font_family(m.value_family)
                                .font_features(tabular_nums())
                                .font_semibold()
                                .text_color(up_text_col)
                                .child(up_fmt.value.clone()),
                        )
                        .child(
                            div()
                                .text_size(u_sz)
                                .font_family(m.label_family)
                                .text_color(muted_col)
                                .child(up_fmt.unit),
                        );

                    h_flex()
                        .w(px(cw))
                        .h_full()
                        .py(px(2.5 * z))
                        .justify_between()
                        .items_center()
                        .child(if cfg.upload_first {
                            v_flex().gap_0().child(row_up).child(row_dn)
                        } else {
                            v_flex().gap_0().child(row_dn).child(row_up)
                        })
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(
                                spark_samples.clone(),
                                dn_col,
                                m.spark_w * z,
                                m.spark_h * z,
                            ))
                        })
                        .into_any_element()
                }
                _ => {
                    let badge = m.stacked_badge_layout(disp.bar_fraction.is_some());
                    div()
                        .relative()
                        .w(px(cw))
                        .h(px(m.capsule_h * z))
                        .child(
                            h_flex()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(badge.lbl_y * z))
                                .h(px(badge.lbl_h * z))
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(l_sz)
                                        .font_family(m.label_family)
                                        .font_semibold()
                                        .text_color(muted_col)
                                        .child(disp.label),
                                )
                                .child(if let Some(tt) = disp.temp_text {
                                    let tcol = disp
                                        .temp_rgb
                                        .map(|c| rgb_hsla(c, 1.0))
                                        .unwrap_or(muted_col);
                                    div()
                                        .text_size(l_sz)
                                        .font_family(m.label_family)
                                        .font_features(tabular_nums())
                                        .font_medium()
                                        .text_color(tcol)
                                        .child(tt)
                                        .into_any_element()
                                } else if let Some(dot) = disp.status_dot_rgb {
                                    div()
                                        .w(px(4.4 * z))
                                        .h(px(4.4 * z))
                                        .rounded_full()
                                        .bg(rgb_hsla(dot, 0.96))
                                        .into_any_element()
                                } else {
                                    div().into_any_element()
                                }),
                        )
                        .child(
                            h_flex()
                                .absolute()
                                .left_0()
                                .top(px(badge.val_y * z))
                                .h(px(badge.val_h * z))
                                .items_center()
                                .text_size(v_sz)
                                .font_family(m.value_family)
                                .font_features(tabular_nums())
                                .font_semibold()
                                .text_color(rgb_hsla(disp.value_rgb, 1.0))
                                .child(disp.value),
                        )
                        .when_some(disp.bar_fraction, |col, frac| {
                            col.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(badge.bar_y * z))
                                    .h(px(badge.bar_h * z))
                                    .rounded_full()
                                    .bg(track_col)
                                    .child(
                                        div()
                                            .w(gpui_kit::relative(frac.clamp(0.0, 1.0)))
                                            .h_full()
                                            .rounded_full()
                                            .bg(rgb_hsla(disp.accent_rgb, 1.0)),
                                    ),
                            )
                        })
                        .into_any_element()
                }
            }
        }
    };

    let sep_h = (m.capsule_h - m.sep_inset_v * 2.0).max(10.0) * z;
    let body = h_flex()
        .relative()
        .min_w(px(m.capsule_w * z))
        .h(px(m.capsule_h * z))
        .px(px(m.pad_h * z))
        .when(m.inline, |b| b.py(px(4.0 * z)))
        .items_center()
        .rounded(px(m.corner_radius * z))
        .when(!is_floating || appearance.border, |body| {
            body.border_1().border_color(border_col)
        })
        .when(
            is_floating && pal.effective_dark && cfg.dither_fx && appearance.border,
            |body| {
                body.child(
                    div()
                        .absolute()
                        .inset(px(0.9 * z))
                        .rounded(px((m.corner_radius - 0.9).max(1.0) * z))
                        .border_1()
                        .border_color(rgb_hsla([255, 255, 255], 0.035)),
                )
            },
        )
        .bg(bg_col)
        .children(m.chips.iter().enumerate().map(|(idx, slot)| {
            h_flex()
                .h_full()
                .items_center()
                .when(idx > 0, |r| {
                    r.child(
                        div()
                            .w(px(m.sep_w * z))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(1.0)).h(px(sep_h)).bg(div_col)),
                    )
                })
                .child(render_slot(slot))
        }))
        .when_some(style.limit_fraction, |capsule, frac| {
            let bar_col = rgb_hsla(pill_limit_bar_rgb(frac, pal, sim_dark), 0.88);
            let inset_x = ((m.corner_radius * 0.85).max(m.pad_h) - 1.0).max(6.0) * z;
            capsule.child(
                div()
                    .absolute()
                    .left(px(inset_x))
                    .right(px(inset_x))
                    .bottom(px(1.6 * z))
                    .h(px(1.5 * z))
                    .rounded_full()
                    .bg(track_col)
                    .child(
                        div()
                            .w(gpui_kit::relative(frac.clamp(0.0, 1.0)))
                            .h_full()
                            .rounded_full()
                            .bg(bar_col),
                    ),
            )
        });

    let (spread, opacity) = appearance.shadow.style();
    if is_floating {
        div()
            .px(px(m.capsule_x * z))
            .py(px(m.capsule_y * z))
            .child(body.when(spread > 0, |body| {
                body.shadow(vec![gpui_kit::BoxShadow::new(
                    px(0.),
                    px(0.),
                    hsla(0., 0., 0., opacity),
                )
                .blur_radius(px(f32::from(spread) * z))])
            }))
            .into_any_element()
    } else {
        div().px(px(1.)).child(body).into_any_element()
    }
}

fn preview_theme(selected: ThemePreset, _dark: bool) -> ThemePreset {
    selected
}

pub(crate) fn render_osd_preview(
    cfg: &Config,
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    zoom: f32,
) -> AnyElement {
    let z = zoom.clamp(0.85, 1.4);
    let alpha = (f32::from(cfg.osd_opacity.clamp(25, 100)) / 100.0 * 0.92).clamp(0.23, 0.96);
    let has_live_fps = latest.fps.is_finite() && latest.fps > 0.0;
    let fps_val = if has_live_fps { latest.fps } else { 118.0 };
    let ft_val = if latest.frametime_ms.is_finite() && latest.frametime_ms > 0.0 {
        latest.frametime_ms
    } else if has_live_fps {
        1000.0 / fps_val
    } else {
        8.5
    };
    let low_val = if latest.fps_1pct_low.is_finite() && latest.fps_1pct_low > 0.0 {
        Some(latest.fps_1pct_low)
    } else if !has_live_fps {
        Some((fps_val * 0.82).max(1.0))
    } else {
        None
    };
    let low01_val = if latest.fps_01pct_low.is_finite() && latest.fps_01pct_low > 0.0 {
        Some(latest.fps_01pct_low)
    } else if !has_live_fps && cfg.osd_show_01pct_low {
        Some((fps_val * 0.72).max(1.0))
    } else {
        None
    };
    let stutter_count = if has_live_fps || snap.is_fresh() {
        latest.fps_stutters
    } else {
        0
    };
    let mut items: Vec<(&'static str, String, Hsla)> = Vec::new();
    if cfg.osd_show_fps {
        let mut val = format!("{fps_val:.0}");
        if let Some(low) = low_val {
            val.push_str(&format!(" · 1% {low:.0}"));
        }
        if cfg.osd_show_01pct_low {
            if let Some(low01) = low01_val {
                val.push_str(&format!(" · .1% {low01:.0}"));
            }
        }
        val.push_str(&format!(" · {ft_val:.1}ms"));
        items.push(("Present/s", val, rgb_hsla([96, 224, 148], 1.0)));
    }
    if cfg.osd_show_stutters {
        items.push((
            "Stutters",
            format!("{stutter_count}"),
            if stutter_count > 0 {
                rgb_hsla([255, 196, 108], 1.0)
            } else {
                rgb_hsla([152, 224, 184], 1.0)
            },
        ));
    }
    let ft_series: Vec<f32> = if cfg.osd_show_frametime_graph && cfg.osd_show_fps {
        let live: Vec<f32> = snap
            .samples
            .iter()
            .rev()
            .take(12)
            .filter_map(|s| {
                (s.fps.is_finite()
                    && s.fps > 0.1
                    && s.frametime_ms.is_finite()
                    && s.frametime_ms > 0.0)
                    .then_some(s.frametime_ms)
            })
            .collect();
        if live.is_empty() {
            if has_live_fps {
                Vec::new()
            } else {
                vec![8.2, 8.5, 9.1, 8.3, 12.4, 8.4, 8.6, 8.2, 8.9, 8.3]
            }
        } else {
            live.into_iter().rev().collect()
        }
    } else {
        Vec::new()
    };
    for &c in &cfg.osd_chips {
        match c {
            MetricChip::Cpu => items.push((
                "CPU",
                if latest.cpu_temp_c > 0.0 {
                    format!("{:.0}% {:.0}°", latest.cpu_pct.max(0.0), latest.cpu_temp_c)
                } else {
                    format!("{:.0}%", latest.cpu_pct.max(0.0))
                },
                rgb_hsla([238, 240, 246], 1.0),
            )),
            MetricChip::Gpu => items.push((
                "GPU",
                if latest.gpu_temp_c > 0.0 {
                    format!("{:.0}% {:.0}°", latest.gpu_pct.max(0.0), latest.gpu_temp_c)
                } else {
                    format!("{:.0}%", latest.gpu_pct.max(0.0))
                },
                rgb_hsla([202, 166, 255], 1.0),
            )),
            MetricChip::Ram => {
                let g = if cfg.limits.decimal_gb {
                    1_000_000_000.0
                } else {
                    1_073_741_824.0
                };
                let u = latest.ram_used_bytes as f64 / g;
                items.push((
                    "RAM",
                    format!("{u:.1}{}", if cfg.limits.decimal_gb { "G" } else { "Gi" }),
                    rgb_hsla([122, 188, 255], 1.0),
                ));
            }
            MetricChip::Net => {
                let sp = format::speed_with_base(
                    latest.display_net_speeds(cfg.exclude_lan_from_live_speeds)[0] as f64,
                    cfg.unit,
                    format::Decimals::One,
                    cfg.limits.decimal_gb,
                );
                items.push((
                    "NET",
                    format!("{}{}", sp.value, sp.unit),
                    rgb_hsla([118, 224, 174], 1.0),
                ));
            }
            MetricChip::Ping => items.push((
                "PING",
                if latest.ping_ms.is_finite() {
                    format!("{:.0}ms", latest.ping_ms)
                } else {
                    "—".into()
                },
                rgb_hsla([245, 194, 102], 1.0),
            )),
            MetricChip::Disk => {
                let sp = format::speed_with_base(
                    (latest.disk_read_bps + latest.disk_write_bps) as f64,
                    format::UnitMode::Bytes,
                    format::Decimals::One,
                    cfg.limits.decimal_gb,
                );
                items.push((
                    "DSK",
                    format!("{}{}", sp.value, sp.unit),
                    rgb_hsla([122, 188, 255], 1.0),
                ));
            }
            MetricChip::Battery => items.push((
                if latest.measured_battery_pct().is_finite() {
                    "BAT"
                } else {
                    "PWR"
                },
                if latest.measured_battery_pct().is_finite() {
                    format!("{:.0}%", latest.measured_battery_pct())
                } else if snap.is_desktop_ac_pc() {
                    "AC".into()
                } else {
                    "—".into()
                },
                rgb_hsla([118, 224, 174], 1.0),
            )),
            MetricChip::Focus => {
                let (tag, val) = if snap.is_fresh() && snap.screen.focus_active {
                    (
                        "FOC",
                        format::countdown_secs(snap.screen.focus_remaining_secs),
                    )
                } else if snap.is_fresh() {
                    ("TIME", format::duration_compact(snap.screen.today_secs))
                } else {
                    ("TIME", "—".into())
                };
                items.push((tag, val, rgb_hsla([238, 240, 246], 1.0)));
            }
        }
    }
    if cfg.osd_show_bottleneck {
        let kind = bottleneck_badge(
            latest.cpu_pct,
            latest.gpu_pct,
            latest.vram_used_bytes,
            latest.vram_total_bytes,
        )
        .unwrap_or(BottleneckKind::Balanced);
        let col = match kind {
            BottleneckKind::Balanced => rgb_hsla([118, 224, 174], 1.0),
            BottleneckKind::GpuBound => rgb_hsla([202, 166, 255], 1.0),
            BottleneckKind::CpuBound => rgb_hsla([122, 188, 255], 1.0),
            BottleneckKind::VramHigh => rgb_hsla([255, 118, 118], 1.0),
        };
        items.push(("LIMIT", kind.label().to_string(), col));
    }

    let max_ft = ft_series.iter().copied().fold(20.0f32, f32::max).max(16.7);
    let mut cells: Vec<AnyElement> =
        Vec::with_capacity(items.len() + usize::from(!ft_series.is_empty()));
    for (idx, (tag, val, col)) in items.into_iter().enumerate() {
        cells.push(
            h_flex()
                .gap(px(4.0 * z))
                .items_baseline()
                .child(
                    div()
                        .text_size(px(9.0 * z))
                        .font_semibold()
                        .text_color(rgb_hsla([168, 176, 196], 0.9))
                        .child(tag),
                )
                .child(
                    div()
                        .text_size(px(10.5 * z))
                        .font_features(tabular_nums())
                        .font_semibold()
                        .text_color(col)
                        .child(val),
                )
                .into_any_element(),
        );
        if idx == 0 && !ft_series.is_empty() {
            cells.push(
                h_flex()
                    .h(px(14.0 * z))
                    .px(px(3.0 * z))
                    .py(px(1.5 * z))
                    .gap(px(1.5 * z))
                    .items_end()
                    .rounded(px(3.0 * z))
                    .bg(rgb_hsla([255, 255, 255], 0.06))
                    .children(ft_series.iter().map(|&ms| {
                        let frac = ((ms - 2.0) / (max_ft - 2.0)).clamp(0.15, 1.0);
                        let bcol = if ms <= 16.7 {
                            rgb_hsla([96, 224, 148], 0.92)
                        } else if ms <= 33.4 {
                            rgb_hsla([245, 184, 72], 0.92)
                        } else {
                            rgb_hsla([255, 108, 108], 0.92)
                        };
                        div()
                            .w(px(2.5 * z))
                            .h(px((10.0 * frac * z).max(2.0)))
                            .rounded(px(1.0 * z))
                            .bg(bcol)
                    }))
                    .into_any_element(),
            );
        }
    }

    h_flex()
        .px(px(10.0 * z))
        .py(px(5.0 * z))
        .gap(px(12.0 * z))
        .items_center()
        .rounded(px(8.0 * z))
        .bg(rgb_hsla([14, 16, 22], alpha))
        .border_1()
        .border_color(rgb_hsla([255, 255, 255], 0.14))
        .children(cells)
        .into_any_element()
}

pub(crate) fn render_pill_simulation(
    cfg: &Config,
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    opts: PillPreviewOpts,
    cx: &App,
) -> Div {
    let is_floating = cfg.placement == Placement::Floating;
    let is_taskbar_left = cfg.placement == Placement::TaskbarLeft;
    let is_separate = cfg.pill_grouping == PillGrouping::Separate;
    let sim_dark = opts.sim_dark;
    let backdrop_dark = opts.backdrop_dark;
    let z = opts.zoom.clamp(1.0, 2.0);
    let hover_f = if opts.sim_hover { 1.0 } else { 0.0 };
    let pal = pill_layout::palette_for_config(
        &Config {
            theme: preview_theme(cfg.theme, sim_dark),
            ..cfg.clone()
        },
        sim_dark,
        hover_f,
        is_floating,
    );
    let shell_pal = pill_layout::palette_for_theme(ThemePreset::System, sim_dark, 0.0, false);

    let sim_ink = rgb_hsla(shell_pal.ink, 1.0);
    let sim_muted = rgb_hsla(shell_pal.muted, 1.0);

    let preview_chips = if cfg.conditional_pill_chips && snap.is_fresh() {
        let disk_bps = if latest.valid_mask & omnimeter_ipc::shm::VALID_DISK_IO != 0 {
            latest.disk_read_bps + latest.disk_write_bps
        } else {
            0.0
        };
        let gpu_pct = if latest.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
            latest.gpu_pct
        } else {
            0.0
        };
        filter_conditional_chips(
            &cfg.chips,
            latest.cpu_pct,
            gpu_pct,
            disk_bps,
            latest.ping_for_target(&cfg.ping_target),
            snap.has_battery(),
            latest.measured_battery_pct(),
            latest.battery_ac_online != 0,
            snap.screen.focus_active,
        )
    } else {
        cfg.chips.clone()
    };

    let pill_cluster = || -> AnyElement {
        if is_separate {
            h_flex()
                .gap(px(pill_layout::separate_pill_gap(cfg) * z))
                .items_center()
                .flex_wrap()
                .children(preview_chips.iter().map(|&c| {
                    render_capsule(
                        cfg,
                        &[c],
                        snap,
                        latest,
                        &pal,
                        CapsuleStyle {
                            floating: is_floating,
                            zoom: z,
                            limit_fraction: if c == MetricChip::Net {
                                opts.limit_fraction
                            } else {
                                None
                            },
                        },
                    )
                }))
                .into_any_element()
        } else {
            render_capsule(
                cfg,
                &preview_chips,
                snap,
                latest,
                &pal,
                CapsuleStyle {
                    floating: is_floating,
                    zoom: z,
                    limit_fraction: opts.limit_fraction,
                },
            )
        }
    };

    let stage_bg = if is_floating {
        if backdrop_dark {
            hsla(246. / 360., 0.16, 0.06, 1.0)
        } else {
            hsla(220. / 360., 0.18, 0.90, 1.0)
        }
    } else if sim_dark {
        hsla(250. / 360., 0.08, 0.072, 0.98)
    } else {
        hsla(240. / 360., 0.08, 0.92, 0.98)
    };

    if is_floating {
        return div()
            .w_full()
            .min_h(px(64. * z))
            .overflow_hidden()
            .px_4()
            .py(px(if z > 1.2 { 14. } else { 10. }))
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(stage_bg)
            .flex()
            .items_center()
            .justify_center()
            .child(pill_cluster());
    }

    let dock_apps = h_flex()
        .min_w(px(0.))
        .overflow_hidden()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(px(26.))
                .h(px(26.))
                .rounded_md()
                .bg(sim_ink.opacity(0.08))
                .border_1()
                .border_color(sim_ink.opacity(0.09))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::LayoutGrid)
                        .xsmall()
                        .text_color(sim_ink.opacity(0.85)),
                ),
        )
        .child(
            div()
                .w(px(74.))
                .h(px(24.))
                .px_2()
                .rounded_full()
                .bg(sim_ink.opacity(0.07))
                .border_1()
                .border_color(sim_ink.opacity(0.08))
                .flex()
                .items_center()
                .gap_1p5()
                .child(Icon::new(IconName::Search).xsmall().text_color(sim_muted))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(sim_muted)
                        .child("Search"),
                ),
        )
        .child(brand_mark(24.0))
        .child(
            div()
                .w(px(24.))
                .h(px(24.))
                .rounded_md()
                .bg(sim_ink.opacity(0.07)),
        );

    let system_tray = h_flex()
        .gap_2p5()
        .items_center()
        .child(Icon::new(IconName::Wifi).xsmall().text_color(sim_muted))
        .child(
            v_flex()
                .items_end()
                .text_size(px(10.5))
                .line_height(px(12.5))
                .font_features(tabular_nums())
                .text_color(sim_muted)
                .child(omnimeter_core::format::clock_hm(
                    Local::now(),
                    cfg.use_24h_clock(),
                ))
                .child(Local::now().format("%Y-%m-%d").to_string()),
        );

    h_flex()
        .w_full()
        .min_h(px(64. * z))
        .overflow_hidden()
        .px_4()
        .py_2()
        .justify_between()
        .items_center()
        .gap_3()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(stage_bg)
        .child(if is_taskbar_left {
            h_flex()
                .min_w_0()
                .gap_3()
                .items_center()
                .child(div().flex_shrink_0().child(pill_cluster()))
                .child(dock_apps)
                .into_any_element()
        } else {
            dock_apps.into_any_element()
        })
        .child(if is_taskbar_left {
            div().flex_shrink_0().child(system_tray).into_any_element()
        } else {
            h_flex()
                .min_w_0()
                .gap_3()
                .items_center()
                .child(div().flex_shrink_0().child(pill_cluster()))
                .child(div().flex_shrink_0().child(system_tray))
                .into_any_element()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_fixed_themes_stay_faithful_to_agent() {
        assert_eq!(
            preview_theme(ThemePreset::AuroraTeal, true),
            ThemePreset::AuroraTeal
        );
        assert_eq!(
            preview_theme(ThemePreset::AuroraTeal, false),
            ThemePreset::AuroraTeal
        );
        assert_eq!(
            preview_theme(ThemePreset::FluentLight, true),
            ThemePreset::FluentLight
        );
        assert_eq!(
            preview_theme(ThemePreset::System, false),
            ThemePreset::System
        );
    }

    #[test]
    fn preview_spark_stays_idle_without_recorded_samples() {
        let snap = BusSnapshot::default();
        let samples = preview_spark_samples(&snap, false);
        assert!(samples.is_empty());
        let curve = pill_layout::build_spark_curve(&samples, 0.0, 0.0, 34.0, 20.0);
        assert!(curve.idle);
        assert!(curve.segments.is_empty());
    }

    #[test]
    fn preview_metrics_match_core_equal_value_sizes() {
        let cfg = Config::default();
        let unified = PillMetrics::compute(&cfg, &cfg.chips, false, None);
        let separate = Config {
            pill_grouping: PillGrouping::Separate,
            ..cfg.clone()
        };
        let sep_cpu = PillMetrics::compute(&separate, &[MetricChip::Cpu], true, None);
        assert_eq!(unified.val_pt, cfg.font_size);
        assert_eq!(sep_cpu.val_pt, cfg.font_size);
        assert_eq!(unified.corner_radius, 9.0);
        assert_eq!(sep_cpu.corner_radius, 11.0);
    }

    #[test]
    fn preview_quota_bar_uses_agent_severity_colors() {
        let pal = pill_layout::palette_for_theme(ThemePreset::ObsidianDither, true, 0.0, false);
        let ramp = omnimeter_core::heat::ramp(true);
        assert_eq!(pill_limit_bar_rgb(0.40, &pal, true), pal.muted);
        assert_eq!(pill_limit_bar_rgb(0.85, &pal, true), ramp.heavy);
        assert_eq!(pill_limit_bar_rgb(1.05, &pal, true), ramp.extreme);

        let custom_cfg = Config {
            theme: ThemePreset::Custom,
            custom_theme: omnimeter_core::config::CustomTheme {
                dark: false,
                accent_rgb: 0x2563EB,
                secondary_rgb: 0x059669,
                surface_rgb: 0xEEF2F7,
            },
            ..Config::default()
        };
        let custom_pal = pill_layout::palette_for_config(&custom_cfg, true, 0.0, true);
        assert!(!custom_pal.effective_dark);
        assert_eq!(custom_pal.down_accent, [37, 99, 235]);
        assert_eq!(custom_pal.up_accent, [5, 150, 105]);
    }

    #[test]
    fn osd_bottleneck_and_conditional_chips_align() {
        let cfg = Config {
            conditional_pill_chips: true,
            chips: vec![MetricChip::Net, MetricChip::Gpu, MetricChip::Battery],
            ..Config::default()
        };
        let kept = filter_conditional_chips(
            &cfg.chips,
            10.0,
            1.0,
            0.0,
            None,
            false,
            f32::NAN,
            true,
            false,
        );
        assert_eq!(kept, vec![MetricChip::Net]);
        assert_eq!(
            bottleneck_badge(40.0, 96.0, 2_000, 8_000),
            Some(BottleneckKind::GpuBound)
        );
    }
}
