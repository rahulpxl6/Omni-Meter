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
use omnimeter_core::config::{Config, MetricChip, PillGrouping, Placement, ThemePreset};
use omnimeter_core::format;
use omnimeter_core::pill_layout::{
    self, ChipSlot, PillLiveValues, PillMetrics, PillPalette,
};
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

fn live_values_from_sample(latest: &TelemetrySample, cfg: &Config) -> PillLiveValues {
    let ram_used_gb = if latest.memory_valid() {
        format::gigabytes_value(latest.ram_used_bytes, cfg.limits.decimal_gb) as f32
    } else {
        f32::NAN
    };
    let ram_total_gb = format::gigabytes_value(latest.ram_total_bytes, cfg.limits.decimal_gb) as f32;
    PillLiveValues {
        ping_ms: latest.ping_for_target(&cfg.ping_target).unwrap_or(f32::NAN),
        cpu_pct: latest.cpu_pct,
        cpu_temp_c: latest.cpu_temp_c,
        ram_used_gb,
        ram_total_gb,
        gpu_pct: if latest.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 { latest.gpu_pct } else { f32::NAN },
        gpu_temp_c: latest.gpu_temp_c,
        disk_bps: latest.disk_read_bps + latest.disk_write_bps,
        battery_pct: latest.measured_battery_pct(),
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
                    if curve.start.x >= curve.end_x { return; }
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
    floating: bool,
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

fn render_capsule(
    cfg: &Config,
    chips: &[MetricChip],
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    pal: &PillPalette,
    flags: CapsuleFlags,
    zoom: f32,
    limit_fraction: Option<f32>,
) -> AnyElement {
    let sim_dark = flags.dark;
    let is_floating = flags.floating;
    let z = zoom.clamp(1.0, 2.0);
    let m: PillMetrics = PillMetrics::compute(cfg, chips, is_floating, None);
    let live = live_values_from_sample(latest, cfg);
    let [dn, up] = latest.display_net_speeds(cfg.exclude_lan_from_live_speeds);
    let dn_fmt = format::speed_with_base(dn as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb);
    let up_fmt = format::speed_with_base(up as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb);
    let spark_samples = if snap.is_fresh() { preview_spark_samples(snap, cfg.exclude_lan_from_live_speeds) } else { Vec::new() };

    let appearance = cfg.pill_appearance;
    let opacity = if is_floating { f32::from(appearance.opacity) / 100.0 } else { 1.0 };
    let bg_col = rgb_hsla(pal.bg, pal.bg_alpha * opacity);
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
                        h_flex().gap(px(6.0 * z)).items_baseline().child(up_pair).child(dn_pair)
                    } else {
                        h_flex().gap(px(6.0 * z)).items_baseline().child(dn_pair).child(up_pair)
                    };

                    h_flex()
                        .min_w(px(cw))
                        .h_full()
                        .gap(px(6.0 * z))
                        .items_center()
                        .justify_between()
                        .child(speeds)
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(spark_samples.clone(), dn_col, m.spark_w * z, m.spark_h * z))
                        })
                        .into_any_element()
                }
                _ => h_flex()
                    .min_w(px(cw))
                    .h_full()
                    .gap(px(4.0 * z))
                    .items_center()
                    .when_some(disp.status_dot_rgb, |r, dot| {
                        r.child(div().w(px(5. * z)).h(px(5. * z)).rounded_full().bg(rgb_hsla(dot, 1.0)))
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
            let v_sz = px(m.val_pt * z);
            let l_sz = px(m.label_pt * z);
            let u_sz = px(m.unit_pt * z);
            match chip {
                MetricChip::Net => {
                    let row_dn = h_flex()
                        .gap(px(4.0 * z))
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().w(px(m.arrow_w * 0.7 * z)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(dn_col).child("↓"))
                        })
                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08 * z)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(dn_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(dn_fmt.unit));
                    let row_up = h_flex()
                        .gap(px(4.0 * z))
                        .items_baseline()
                        .when(cfg.show_arrows, |r| {
                            r.child(div().w(px(m.arrow_w * 0.7 * z)).text_size(l_sz).font_family(m.label_family).font_semibold().text_color(up_col).child("↑"))
                        })
                        .child(div().text_size(v_sz).line_height(px(m.val_pt * 1.08 * z)).font_family(m.value_family).font_features(tabular_nums()).font_semibold().text_color(ink_col).child(up_fmt.value.clone()))
                        .child(div().text_size(u_sz).font_family(m.label_family).text_color(muted_col).child(up_fmt.unit));

                    h_flex()
                        .w(px(cw))
                        .h_full()
                        .justify_between()
                        .items_center()
                        .child(if cfg.upload_first {
                            v_flex().gap_0().child(row_up).child(row_dn)
                        } else {
                            v_flex().gap_0().child(row_dn).child(row_up)
                        })
                        .when(cfg.show_sparkline_in_taskbar, |r| {
                            r.child(paint_pill_spark(spark_samples.clone(), dn_col, m.spark_w * z, m.spark_h * z))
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
                                    .gap(px(4.0 * z))
                                    .items_center()
                                    .when_some(disp.status_dot_rgb, |r, dot| {
                                        r.child(div().w(px(4.5 * z)).h(px(4.5 * z)).rounded_full().bg(rgb_hsla(dot, 1.0)))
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
                            .line_height(px(m.val_pt * 1.08 * z))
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
                                .h(px(2.5 * z))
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
                    .into_any_element(),
            }
        }
    };

    let sep_h = (m.capsule_h - m.sep_inset_v * 2.0).max(10.0) * z;
    let body = h_flex()
        .relative()
        .min_w(px(m.capsule_w * z))
        .h(px(m.capsule_h * z))
        .px(px(m.pad_h * z))
        .py(px((if m.inline { 4.0 } else { 5.0 }) * z))
        .items_center()
        .rounded(px(m.corner_radius * z))
        .when(!is_floating || appearance.border, |body| body.border_1().border_color(border_col))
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
        .when_some(limit_fraction, |capsule, frac| {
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
    if is_floating && spread > 0 {
        let spread = f32::from(spread) * z;
        div().p(px(spread + 1.0)).child(body.shadow(vec![
            gpui_kit::BoxShadow::new(px(0.), px(0.), hsla(0., 0., 0., opacity)).blur_radius(px(spread)),
        ])).into_any_element()
    } else {
        div().px(px(1.)).child(body).into_any_element()
    }
}

fn preview_theme(selected: ThemePreset, dark: bool) -> ThemePreset {
    if selected.is_dark(dark) == dark {
        selected
    } else if dark {
        ThemePreset::ObsidianDither
    } else {
        ThemePreset::FluentLight
    }
}

pub(crate) fn render_pill_simulation(
    cfg: &Config,
    snap: &BusSnapshot,
    latest: &TelemetrySample,
    sim_dark: bool,
    sim_hover: bool,
    backdrop_dark: bool,
    zoom: f32,
    limit_fraction: Option<f32>,
    cx: &App,
) -> Div {
    let is_floating = cfg.placement == Placement::Floating;
    let is_taskbar_left = cfg.placement == Placement::TaskbarLeft;
    let is_separate = cfg.pill_grouping == PillGrouping::Separate;
    let z = zoom.clamp(1.0, 2.0);
    let hover_f = if sim_hover { 1.0 } else { 0.0 };
    let pal = pill_layout::palette_for_theme(preview_theme(cfg.theme, sim_dark), sim_dark, hover_f, is_floating);

    let sim_ink = rgb_hsla(pal.ink, 1.0);
    let sim_muted = rgb_hsla(pal.muted, 1.0);

    let flags = CapsuleFlags {
        dark: sim_dark,
        floating: is_floating,
    };

    let pill_cluster = || -> AnyElement {
        if is_separate {
            h_flex()
                .gap(px(pill_layout::separate_pill_gap(cfg) * z))
                .items_center()
                .flex_wrap()
                .children(cfg.chips.iter().enumerate().map(|(idx, &c)| {
                    render_capsule(
                        cfg,
                        &[c],
                        snap,
                        latest,
                        &pal,
                        flags,
                        z,
                        if idx == 0 { limit_fraction } else { None },
                    )
                }))
                .into_any_element()
        } else {
            render_capsule(cfg, &cfg.chips, snap, latest, &pal, flags, z, limit_fraction)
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
        .child(brand_mark(24.0))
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
    fn preview_appearance_overrides_fixed_themes_without_changing_the_selection() {
        assert_eq!(preview_theme(ThemePreset::AuroraTeal, true), ThemePreset::AuroraTeal);
        assert_eq!(preview_theme(ThemePreset::AuroraTeal, false), ThemePreset::FluentLight);
        assert_eq!(preview_theme(ThemePreset::FluentLight, true), ThemePreset::ObsidianDither);
        assert_eq!(preview_theme(ThemePreset::System, false), ThemePreset::System);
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
        let separate = Config { pill_grouping: PillGrouping::Separate, ..cfg.clone() };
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
    }
}
