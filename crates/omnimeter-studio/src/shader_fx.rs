//! Subtle architectural surface finish helpers: ordered Bayer micro-grain
//! anti-banding texture and crisp top ambient sheen lines.

use gpui_kit::{
    div, linear_color_stop, linear_gradient, px, Bounds, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, Styled, Window,
};
use image::{Frame, ImageBuffer, Rgba};
use smallvec::smallvec;
use std::sync::Arc;

/// Classic 8x8 ordered Bayer threshold matrix (0..63).
#[rustfmt::skip]
const BAYER_8X8: [u8; 64] = [
     0, 32,  8, 40,  2, 34, 10, 42,
    48, 16, 56, 24, 50, 18, 58, 26,
    12, 44,  4, 36, 14, 46,  6, 38,
    60, 28, 52, 20, 62, 30, 54, 22,
     3, 35, 11, 43,  1, 33,  9, 41,
    51, 19, 59, 27, 49, 17, 57, 25,
    15, 47,  7, 39, 13, 45,  5, 37,
    63, 31, 55, 23, 61, 29, 53, 21,
];

/// Builds a whisper-subtle achromatic 256x256 film grain texture to eliminate dark banding.
pub fn build_bayer_dither_texture(alpha_strength: u8) -> Arc<RenderImage> {
    let size = 256u32;
    let max_a = alpha_strength.min(8) as u16;
    let img = ImageBuffer::from_fn(size, size, |x, y| {
        let v = BAYER_8X8[((y as usize % 8) * 8) + (x as usize % 8)];
        let bright = if v >= 32 { 255u8 } else { 0u8 };
        let a = ((v as u16 * max_a) / 63) as u8;
        Rgba([bright, bright, bright, a])
    });
    let frame = Frame::new(img);
    Arc::new(RenderImage::new(smallvec![frame]))
}

/// Paints a soft top architectural ambient wash without any cheap cursor flashlight circle.
pub fn paint_ambient_sheen(bounds: Bounds<Pixels>, accent: Hsla, window: &mut Window) {
    let h = bounds.size.height.as_f32().min(220.0);
    if h < 12.0 {
        return;
    }
    let wash_bounds = Bounds::new(bounds.origin, gpui_kit::size(bounds.size.width, px(h)));
    window.paint_quad(gpui_kit::fill(
        wash_bounds,
        linear_gradient(
            180.0,
            linear_color_stop(accent.opacity(0.035), 0.0),
            linear_color_stop(accent.opacity(0.0), 1.0),
        ),
    ));
}

/// Crisp 1px top architectural sheen edge for floating command surfaces & panels.
pub fn top_sheen_line(foreground: Hsla) -> impl IntoElement {
    div().w_full().h(px(1.)).bg(linear_gradient(
        90.,
        linear_color_stop(foreground.opacity(0.01), 0.),
        linear_color_stop(foreground.opacity(0.14), 0.5),
    ))
}

/// Non-blocking top specular edge + whisper-soft vertical ambient wash for hero Bento cards.
pub fn top_accent_wash(accent: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(46.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(accent.opacity(0.065), 0.),
            linear_color_stop(accent.opacity(0.0), 1.),
        ))
        .child(top_sheen_line(accent))
}
