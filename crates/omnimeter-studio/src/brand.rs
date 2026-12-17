//! Unified OmniMeter brand mark, OpenType tabular-numeral helpers,
//! semantic telemetry accents, and neutral application icon fallbacks.

use std::sync::{Arc, OnceLock};

use crate::app_icons::AppIconCache;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// Shared OpenType `tnum` (tabular lining numerals) font feature set so Inter
/// KPIs, byte totals, latency readouts, and table metrics stay column-aligned
/// without monospace slashed-zero visual noise.
pub fn tabular_nums() -> FontFeatures {
    static TNUM: OnceLock<FontFeatures> = OnceLock::new();
    TNUM.get_or_init(|| FontFeatures(Arc::new(vec![("tnum".to_string(), 1)])))
        .clone()
}

/// Uses the same icon artwork as Windows, the installer, toasts, and the tray.
pub fn brand_mark(size_px: f32) -> impl IntoElement {
    static ICON: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    let icon = ICON.get_or_init(|| {
        let source = image::load_from_memory_with_format(
            include_bytes!("../../../assets/logo.png"),
            image::ImageFormat::Png,
        )
        .ok()?;
        let target = ((size_px.max(32.0) * 2.0).ceil() as u32).clamp(64, 128);
        let mut pixels = source
            .resize_exact(target, target, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        for pixel in pixels.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let premultiply = |channel| ((u16::from(channel) * u16::from(a) + 127) / 255) as u8;
            pixel.0 = [premultiply(b), premultiply(g), premultiply(r), a];
        }
        Some(Arc::new(RenderImage::new(smallvec::smallvec![
            image::Frame::new(pixels)
        ])))
    });
    div()
        .size(px(size_px))
        .flex_shrink_0()
        .when_some(icon.as_ref().cloned(), |element, icon| {
            element.child(img(icon).size_full())
        })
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
    app_icon_image(cache.icon_for(key, file), size_px, cx)
}

pub(crate) fn app_icon_image(
    image: Option<Arc<RenderImage>>,
    size_px: f32,
    cx: &App,
) -> AnyElement {
    let radius = (size_px * 0.25).clamp(4.0, 7.0);
    if let Some(ri) = image {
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
