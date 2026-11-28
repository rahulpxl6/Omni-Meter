//! Unified OmniMeter brand mark, OpenType tabular-numeral helpers,
//! semantic telemetry accents, and neutral application icon fallbacks.

use std::sync::{Arc, OnceLock};

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::*;
use omnimeter_core::pill_layout::{BRAND_BG_RGB, BRAND_BORDER_RGB};

use crate::app_icons::AppIconCache;

fn rgb_hsla(rgb: [u8; 3], a: f32) -> Hsla {
    gpui_kit::rgba(
        ((rgb[0] as u32) << 24)
            | ((rgb[1] as u32) << 16)
            | ((rgb[2] as u32) << 8)
            | ((a.clamp(0.0, 1.0) * 255.0).round() as u32),
    )
    .into()
}

/// Shared OpenType `tnum` (tabular lining numerals) font feature set so Inter
/// KPIs, byte totals, latency readouts, and table metrics stay column-aligned
/// without monospace slashed-zero visual noise.
pub fn tabular_nums() -> FontFeatures {
    static TNUM: OnceLock<FontFeatures> = OnceLock::new();
    TNUM.get_or_init(|| FontFeatures(Arc::new(vec![("tnum".to_string(), 1)])))
        .clone()
}

/// Custom vector-grade Obsidian + Coral Rose OmniMeter squircle badge rendered
/// consistently across the TitleBar, Sidebar Header, Command HUD, and app icon.
pub fn brand_mark(size_px: f32, accent: Hsla) -> impl IntoElement {
    let radius = (size_px * 0.24).max(4.0);
    let track = rgb_hsla(BRAND_BORDER_RGB, 1.0);
    let base_bg = rgb_hsla(BRAND_BG_RGB, 1.0);
    let rim = hsla(0., 0., 1., 0.14);

    div()
        .relative()
        .flex_shrink_0()
        .size(px(size_px))
        .rounded(px(radius))
        .bg(base_bg)
        .border_1()
        .border_color(rim)
        .overflow_hidden()
        .child(
            canvas(
                move |_b, _w, _cx| {},
                move |bounds, _s, window, _cx| {
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    if w < 8.0 || h < 8.0 {
                        return;
                    }
                    let cx = bounds.left().as_f32() + w * 0.5;
                    let cy = bounds.top().as_f32() + h * 0.54;
                    let r = w * 0.30;
                    let sw = (w * 0.115).max(1.5);

                    // Top inner specular highlight
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.left() + px(w * 0.18), bounds.top() + px(0.5)),
                            size(px(w * 0.64), px(1.0)),
                        ),
                        hsla(0., 0., 1., 0.16),
                    ));

                    // Subtle accent glow in upper-right quadrant
                    let glow_sz = w * 0.55;
                    window.paint_quad(quad(
                        Bounds::new(
                            point(bounds.left() + px(w * 0.42), bounds.top() - px(w * 0.10)),
                            size(px(glow_sz), px(glow_sz)),
                        ),
                        px(glow_sz * 0.5),
                        accent.opacity(0.16),
                        px(0.0),
                        transparent_black(),
                        BorderStyle::default(),
                    ));

                    // Gauge track arc: 140deg to 400deg (clockwise from bottom-left to bottom-right)
                    let start_deg = 140.0_f32;
                    let end_deg = 400.0_f32;
                    let steps = 20usize;
                    let mut track_builder = PathBuilder::stroke(px(sw));
                    for i in 0..=steps {
                        let a = (start_deg + (end_deg - start_deg) * (i as f32 / steps as f32))
                            .to_radians();
                        let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                        if i == 0 {
                            track_builder.move_to(pt);
                        } else {
                            track_builder.line_to(pt);
                        }
                    }
                    if let Ok(path) = track_builder.build() {
                        window.paint_path(path, track);
                    }

                    // Active telemetry sweep arc (~68% fill)
                    let active_end_deg = start_deg + (end_deg - start_deg) * 0.68;
                    let active_steps = 16usize;
                    let mut active_builder = PathBuilder::stroke(px(sw));
                    for i in 0..=active_steps {
                        let a = (start_deg
                            + (active_end_deg - start_deg) * (i as f32 / active_steps as f32))
                            .to_radians();
                        let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                        if i == 0 {
                            active_builder.move_to(pt);
                        } else {
                            active_builder.line_to(pt);
                        }
                    }
                    if let Ok(path) = active_builder.build() {
                        window.paint_path(path, accent);
                    }

                    // Crisp angled telemetry needle from center hub toward active tip
                    let tip_ang = (active_end_deg - 4.0).to_radians();
                    let tip = point(
                        px(cx + r * 0.68 * tip_ang.cos()),
                        px(cy + r * 0.68 * tip_ang.sin()),
                    );
                    let mut needle = PathBuilder::stroke(px((sw * 0.85).max(1.3)));
                    needle.move_to(point(px(cx), px(cy)));
                    needle.line_to(tip);
                    if let Ok(path) = needle.build() {
                        window.paint_path(path, hsla(0., 0., 0.96, 0.95));
                    }

                    // Center pivot dot
                    let dot_r = (sw * 0.82).max(1.4);
                    window.paint_quad(quad(
                        Bounds::new(
                            point(px(cx - dot_r), px(cy - dot_r)),
                            size(px(dot_r * 2.0), px(dot_r * 2.0)),
                        ),
                        px(dot_r),
                        accent,
                        px(0.0),
                        transparent_black(),
                        BorderStyle::default(),
                    ));
                },
            )
            .size_full(),
        )
}

/// Renders an executable's cached shell icon or a clean, neutral app-window badge
/// (replacing the generic `IconName::Layers` placeholder).
pub fn studio_app_icon(
    cache: &mut AppIconCache,
    key: &str,
    file: &str,
    size_px: f32,
    cx: &App,
) -> AnyElement {
    let radius = (size_px * 0.25).clamp(4.0, 7.0);
    if let Some(ri) = cache.icon_for(key, file) {
        img(ri)
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(radius))
            .flex_shrink_0()
            .into_any_element()
    } else {
        let icon_sz = (size_px * 0.62).max(10.0);
        div()
            .size(px(size_px))
            .rounded(px(radius))
            .bg(cx.theme().secondary)
            .border_1()
            .border_color(cx.theme().border.opacity(0.65))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(
                Icon::new(IconName::AppWindow)
                    .size(px(icon_sz))
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }
}

/// Semantic accent color for percentage utilization (CPU cores, storage, memory):
/// idle/healthy stays cool neutral/teal-blue; warm amber at >=65%; alert red only >=88%.
pub fn usage_accent(pct: f32, cx: &App) -> Hsla {
    if pct >= 88.0 {
        cx.theme().red
    } else if pct >= 65.0 {
        cx.theme().yellow
    } else if pct >= 35.0 {
        cx.theme().chart_2
    } else {
        cx.theme().muted_foreground.opacity(0.82)
    }
}

/// Semantic accent color for temperatures vs user alert threshold.
pub fn temp_accent(temp_c: f32, alert_c: f32, cx: &App) -> Hsla {
    if temp_c >= alert_c {
        cx.theme().red
    } else if temp_c >= (alert_c - 10.0).max(55.0) {
        cx.theme().yellow
    } else if temp_c > 0.0 {
        cx.theme().green
    } else {
        cx.theme().muted_foreground
    }
}

/// Semantic accent color for Wi-Fi RSSI signal quality (-30..=-95 dBm).
pub fn rssi_accent(dbm: i32, cx: &App) -> Hsla {
    if dbm >= -62 {
        cx.theme().green
    } else if dbm >= -75 {
        cx.theme().yellow
    } else {
        cx.theme().red
    }
}
