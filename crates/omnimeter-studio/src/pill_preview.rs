//! Authentic 1:1 Live Taskbar & Floating Pill Preview renderer driven directly
//! by shared `omnimeter_core::pill_layout` metrics, typography, Catmull-Rom
//! Bezier sparkline geometry, and semantic color palette.

use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Div, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled,
    canvas, div, hsla, linear_color_stop, linear_gradient, point, px, rgba,
};
use omnimeter_core::config::{Config, MetricChip, PillGrouping, Placement};
use omnimeter_core::format;
use omnimeter_core::pill_layout::{
    self, ChipSlot, PillLiveValues, PillMetrics, PillPalette, SPARK_IDLE_PEAK_BPS,
};
use omnimeter_ipc::shm::{BusSnapshot, TelemetrySample};

use crate::brand::{brand_mark, tabular_nums};
use crate::theme_engine;

fn rgb_hsla(rgb: [u8; 3], a: f32) -> Hsla {
    rgba(
        ((rgb[0] as u32) << 24)
            | ((rgb[1] as u32) << 16)
            | ((rgb[2] as u32) << 8)
            | ((a.clamp(0.0, 1.0) * 255.0).round() as u32),
    )
    .into()
}

fn live_values_from_snap(snap: &BusSnapshot, latest: &TelemetrySample) -> PillLiveValues {
    let ram_used_gb = latest.ram_used_bytes as f32 / (1024.0 * 1024.0 * 1024.0);
    let ram_total_gb = latest.ram_total_bytes as f32 / (1024.0 * 1024.0 * 1024.0);
    PillLiveValues {
        ping_ms: if latest.valid_mask & omnimeter_ipc::shm::VALID_PING != 0 { latest.ping_ms } else { f32::NAN },
        cpu_pct: latest.cpu_pct,
        cpu_temp_c: latest.cpu_temp_c,
        ram_used_gb,
        ram_total_gb,
        gpu_pct: latest.gpu_pct,
        gpu_temp_c: latest.gpu_temp_c,
        disk_bps: latest.disk_read_bps + latest.disk_write_bps,
        battery_pct: latest.battery_pct,
    }
    .tap_none(snap)
}

trait TapNone {
    fn tap_none(self, _snap: &BusSnapshot) -> Self;
}
impl TapNone for PillLiveValues {
    fn tap_none(self, _snap: &BusSnapshot) -> Self {
        self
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
    let peak = vals.iter().copied().fold(0.0_f32, f32::max);
    if vals.len() < 2 || peak < SPARK_IDLE_PEAK_BPS {
        // Gentle representative transfer wave in standby so Designer shows the real bezier silhouette
        let kb = 1024.0_f32;
        return vec![
            18.0 * kb, 26.0 * kb, 21.0 * kb, 38.0 * kb, 46.0 * kb, 34.0 * kb, 58.0 * kb,
            49.0 * kb, 41.0 * kb, 64.0 * kb, 54.0 * kb, 46.0 * kb, 72.0 * kb, 61.0 * kb,
            52.0 * kb, 66.0 * kb, 57.0 * kb, 48.0 * kb,
        ];
    }
    vals
}

fn paint_pill_spark(
    samples_bps: Vec<f32>,
    accent: Hsla,
    w_px: f32,
    h_px: f32,
) -> impl IntoElement {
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
struct CapsuleFlags {
    dark: bool,
    hover: bool,
    floating: bool,
}

fn render_capsule(
    cfg: &Config,
    chips: &[MetricChip],
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    pal: &PillPalette,
    flags: CapsuleFlags,
) -> AnyElement {
    let sim_dark = flags.dark;
    let sim_hover = flags.hover;
    let is_floating = flags.floating;
    let m: PillMetrics = PillMetrics::compute(cfg, chips, is_floating, None);
    let live = live_values_from_snap(snap, latest);
    let [dn, up] = latest.display_net_speeds(cfg.exclude_lan_from_live_speeds);
    let dn_fmt = format::speed(dn as f64, cfg.unit, cfg.decimals);
    let up_fmt = format::speed(up as f64, cfg.unit, cfg.decimals);
    let spark_samples = preview_spark_samples(snap, cfg.exclude_lan_from_live_speeds);

    let bg_col = rgb_hsla(pal.bg, pal.bg_alpha);
    let border_col = rgb_hsla(pal.border, pal.border_alpha);
    let ink_col = rgb_hsla(pal.ink, 1.0);
    let muted_col = rgb_hsla(pal.muted, 1.0);
    let div_col = rgb_hsla(pal.divider, pal.divider_alpha);
    let track_col = rgb_hsla(pal.track, pal.track_alpha);
    let dn_col = rgb_hsla(pal.down_accent, 1.0);
    let up_col = rgb_hsla(pal.up_accent, 1.0);

    let render_slot = |slot: &ChipSlot| -> AnyElement {
        let chip = slot.chip;
        let disp = pill_layout::chip_display(chip, cfg, &live, pal, sim_dark);
        let cw = slot.width;

        if m.inline {
            let v_sz = px(m.inline_val_pt);
            let l_sz = px(m.inline_label_pt);
            let u_sz = px(m.inline_unit_pt);
            match chip {
                MetricChip::Net => {
                    let dn_pair = h_flex()
                        .gap_0p5()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().text_size(l_sz).font_family(m.label_family).font_semibold().text_color(dn_col).child("↓"))
                        })
                        .child(div().text_size(v_sz).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(dn_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(dn_fmt.unit.trim_end_matches("/s").to_string()));
                    let up_pair = h_flex()
                        .gap_0p5()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().text_size(l_sz).font_family(m.label_family).font_semibold().text_color(up_col).child("↑"))
                        })
                        .child(div().text_size(v_sz).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(up_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(up_fmt.unit.trim_end_matches("/s").to_string()));
                    let speeds = if cfg.upload_first {
                        h_flex().gap_1p5().items_baseline().child(up_pair).child(dn_pair)
                    } else {
                        h_flex().gap_1p5().items_baseline().child(dn_pair).child(up_pair)
                    };

                    h_flex()
                        .min_w(px(cw))
                        .h_full()
                        .gap_1p5()
                        .items_center()
                        .justify_between()
                        .child(speeds)
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(spark_samples.clone(), dn_col, m.spark_w, m.spark_h))
                        })
                        .into_any_element()
                }
                _ => h_flex()
                    .min_w(px(cw))
                    .h_full()
                    .gap_1()
                    .items_center()
                    .when_some(disp.status_dot_rgb, |r, dot| {
                        r.child(div().w(px(5.)).h(px(5.)).rounded_full().bg(rgb_hsla(dot, 1.0)))
                    })
                    .child(div().text_size(l_sz).font_family(m.label_family).font_semibold().text_color(muted_col).child(disp.inline_label))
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
            let v_sz = px(m.val_pt);
            let l_sz = px(m.label_pt);
            let u_sz = px(m.unit_pt);
            match chip {
                MetricChip::Net => {
                    let row_dn = h_flex()
                        .gap_1()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().w(px(m.arrow_w * 0.7)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(dn_col).child("↓"))
                        })
                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(dn_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(dn_fmt.unit));
                    let row_up = h_flex()
                        .gap_1()
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().w(px(m.arrow_w * 0.7)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(up_col).child("↑"))
                        })
                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(up_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(up_fmt.unit));

                    h_flex()
                        .w(px(cw))
                        .h_full()
                        .justify_between()
                        .items_center()
                        .child(
                            v_flex()
                                .gap_0()
                                .when(cfg.upload_first, |col| col.child(row_up).child(row_dn))
                                .when(!cfg.upload_first, |col| {
                                    let r_dn = h_flex()
                                        .gap_1()
                                        .items_baseline()
                                        .when(cfg.show_arrows, |r| {
                                            r.child(div().w(px(m.arrow_w * 0.7)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(dn_col).child("↓"))
                                        })
                                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(dn_fmt.value.clone()))
                                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(dn_fmt.unit));
                                    let r_up = h_flex()
                                        .gap_1()
                                        .items_baseline()
                                        .when(cfg.show_arrows, |r| {
                                            r.child(div().w(px(m.arrow_w * 0.7)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(up_col).child("↑"))
                                        })
                                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(up_fmt.value.clone()))
                                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(up_fmt.unit));
                                    col.child(r_dn).child(r_up)
                                }),
                        )
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(spark_samples.clone(), dn_col, m.spark_w, m.spark_h))
                        })
                        .into_any_element()
                }
                _ => v_flex()
                    .w(px(cw))
                    .h_full()
                    .justify_between()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .when_some(disp.status_dot_rgb, |r, dot| {
                                        r.child(div().w(px(4.5)).h(px(4.5)).rounded_full().bg(rgb_hsla(dot, 1.0)))
                                    })
                                    .child(div().text_size(l_sz).font_family(m.label_family).font_semibold().text_color(muted_col).child(disp.label)),
                            )
                            .when_some(disp.temp_text, |r, tt| {
                                let tcol = disp.temp_rgb.map(|c| rgb_hsla(c, 1.0)).unwrap_or(muted_col);
                                r.child(div().text_size(l_sz).font_family(m.label_family).font_features(tabular_nums()).font_medium().text_color(tcol).child(tt))
                            }),
                    )
                    .child(
                        div()
                            .text_size(v_sz)
                            .line_height(px(m.val_pt * 1.08))
                            .font_family(m.value_family)
                            .font_features(tabular_nums())
                            .font_semibold()
                            .text_color(rgb_hsla(disp.value_rgb, 1.0))
                            .child(disp.value),
                    )
                    .when_some(disp.bar_fraction, |col, frac| {
                        col.child(
                            div()
                                .w_full()
                                .h(px(2.5))
                                .rounded_full()
                                .bg(track_col)
                                .child(
                                    div()
                                        .w(gpui_kit::relative(frac.clamp(0.03, 1.0)))
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb_hsla(disp.accent_rgb, 1.0)),
                                ),
                        )
                    })
                    .into_any_element(),
            }
        }
    };

    let sep_h = (m.capsule_h - m.sep_inset_v * 2.0).max(10.0);
    let body = h_flex()
        .min_w(px(m.capsule_w))
        .h(px(m.capsule_h))
        .px(px(m.pad_h))
        .py(px(if m.inline { 4.0 } else { 5.0 }))
        .items_center()
        .rounded(px(m.corner_radius))
        .border_1()
        .border_color(border_col)
        .bg(bg_col)
        .children(m.chips.iter().enumerate().map(|(idx, slot)| {
            h_flex()
                .h_full()
                .items_center()
                .when(idx > 0, |r| {
                    r.child(
                        div()
                            .w(px(m.sep_w))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(1.0)).h(px(sep_h)).bg(div_col)),
                    )
                })
                .child(render_slot(slot))
        }));

    if is_floating || sim_hover {
        body.shadow(theme_engine::hud_shadow(sim_dark)).into_any_element()
    } else {
        body.into_any_element()
    }
}

pub(crate) fn render_pill_simulation(
    cfg: &Config,
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    sim_dark: bool,
    sim_hover: bool,
    cx: &App,
) -> Div {
    let is_floating = cfg.placement == Placement::Floating;
    let is_taskbar_left = cfg.placement == Placement::TaskbarLeft;
    let is_separate = cfg.pill_grouping == PillGrouping::Separate;
    let hover_f = if sim_hover { 1.0 } else { 0.0 };
    let pal = pill_layout::palette_for_theme(cfg.theme, sim_dark, hover_f, is_floating);

    let sim_ink = rgb_hsla(pal.ink, 1.0);
    let sim_muted = rgb_hsla(pal.muted, 1.0);

    let flags = CapsuleFlags {
        dark: sim_dark,
        hover: sim_hover,
        floating: is_floating,
    };

    let pill_cluster = || -> AnyElement {
        if is_separate {
            h_flex()
                .gap_2()
                .items_center()
                .flex_wrap()
                .children(cfg.chips.iter().map(|&c| {
                    render_capsule(cfg, &[c], snap, latest, &pal, flags)
                }))
                .into_any_element()
        } else {
            render_capsule(cfg, &cfg.chips, snap, latest, &pal, flags)
        }
    };

    let stage_bg = if is_floating {
        if sim_dark {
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
            .min_h(px(92.))
            .px_5()
            .py_4()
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
                .child(Icon::new(IconName::LayoutGrid).xsmall().text_color(sim_ink.opacity(0.85))),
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
                .child(div().text_size(px(10.0)).text_color(sim_muted).child("Search")),
        )
        .child(brand_mark(24.0, cx.theme().primary))
        .child(div().w(px(24.)).h(px(24.)).rounded_md().bg(sim_ink.opacity(0.07)));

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
                .child(Local::now().format("%H:%M").to_string())
                .child(Local::now().format("%Y-%m-%d").to_string()),
        );

    h_flex()
        .w_full()
        .min_h(px(68.))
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
                .gap_3()
                .items_center()
                .child(pill_cluster())
                .child(dock_apps)
                .into_any_element()
        } else {
            dock_apps.into_any_element()
        })
        .child(if is_taskbar_left {
            system_tray.into_any_element()
        } else {
            h_flex()
                .gap_3()
                .items_center()
                .child(pill_cluster())
                .child(system_tray)
                .into_any_element()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_spark_falls_back_to_smooth_wave_when_idle() {
        let snap = BusSnapshot::default();
        let samples = preview_spark_samples(&snap, false);
        assert_eq!(samples.len(), pill_layout::SPARK_SAMPLE_COUNT);
        let curve = pill_layout::build_spark_curve(&samples, 0.0, 0.0, 34.0, 20.0);
        assert!(!curve.idle);
        assert!(!curve.segments.is_empty());
    }

    #[test]
    fn preview_metrics_match_core_equal_value_sizes() {
        let cfg = Config::default();
        let unified = PillMetrics::compute(&cfg, &cfg.chips, false, None);
        let sep_cpu = PillMetrics::compute(&cfg, &[MetricChip::Cpu], true, None);
        assert_eq!(unified.val_pt, cfg.font_size);
        assert_eq!(sep_cpu.val_pt, cfg.font_size);
        assert!(unified.corner_radius >= 9.0);
        assert!(sep_cpu.corner_radius >= 11.0);
    }
}
