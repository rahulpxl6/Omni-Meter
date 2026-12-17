//! Multi-Layer Surface Depth Theme Engine.
//!
//! Architecture:
//! * 12 curated presets: 8 Observatory Dark palettes + Nordic Daylight, Glacier Mist,
//!   Windows System Adaptive, and a live Custom Studio palette synced across Studio, Pill & OSD.
//! * Explicit elevation ladder so interactive Buttons, Cards, Wells, and Canvas sit on distinct planes.
//! * Bundled Inter + JetBrains Mono typography & smooth motion tokens.

use gpui_kit::component::{ActiveTheme, Theme, ThemeColor, ThemeMode};
use gpui_kit::{hsla, px, App, BoxShadow, Hsla, Window};
use omnimeter_core::config::{CustomTheme, ThemePreset};
use omnimeter_core::sys;
use std::time::Duration;

/// Tactile raised cap shadow for interactive controls, active toggles, and pills.
pub fn control_shadow(is_dark: bool) -> Vec<BoxShadow> {
    if is_dark {
        vec![
            BoxShadow::new(px(0.), px(2.), hsla(0., 0., 0., 0.35))
                .blur_radius(px(3.))
                .spread_radius(px(-1.)),
            BoxShadow::new(px(0.), px(1.), hsla(0., 0., 1., 0.10))
                .inset()
                .blur_radius(px(0.))
                .spread_radius(px(0.)),
        ]
    } else {
        vec![BoxShadow::new(px(0.), px(1.), hsla(0., 0., 0., 0.06))
            .blur_radius(px(2.))
            .spread_radius(px(0.))]
    }
}

/// Deep floating elevation shadow for Command Palette modals & HUD popups.
pub fn hud_shadow(is_dark: bool) -> Vec<BoxShadow> {
    if is_dark {
        vec![
            BoxShadow::new(px(0.), px(24.), hsla(0., 0., 0., 0.68))
                .blur_radius(px(28.))
                .spread_radius(px(-8.)),
            BoxShadow::new(px(0.), px(1.), hsla(0., 0., 1., 0.11))
                .inset()
                .blur_radius(px(0.))
                .spread_radius(px(0.)),
        ]
    } else {
        vec![BoxShadow::new(px(0.), px(18.), hsla(0., 0., 0., 0.16))
            .blur_radius(px(24.))
            .spread_radius(px(-6.))]
    }
}

fn apply_shared_semantic(c: &mut ThemeColor, dark: bool) {
    if dark {
        c.foreground = hsla(0., 0., 0.96, 1.0);
        c.secondary_foreground = hsla(0., 0., 0.94, 1.0);
        c.muted_foreground = hsla(240. / 360., 0.06, 0.67, 1.0);
        c.popover_foreground = hsla(0., 0., 0.97, 1.0);
        c.sidebar_foreground = hsla(240. / 360., 0.04, 0.78, 1.0);
        c.sidebar_accent_foreground = hsla(0., 0., 0.98, 1.0);
        c.button_foreground = hsla(0., 0., 0.95, 1.0);
        c.button_secondary_foreground = hsla(0., 0., 0.95, 1.0);
        c.tab_foreground = hsla(240. / 360., 0.05, 0.76, 1.0);
        c.tab_active_foreground = hsla(0., 0., 1.0, 1.0);
        c.table_head_foreground = hsla(240. / 360., 0.06, 0.66, 1.0);
        // Raycast semantic chart & telemetry spectrum (warm coral, sage mint, amber, amethyst)
        c.blue = hsla(214. / 360., 0.86, 0.66, 1.0);
        c.cyan = hsla(192. / 360., 0.72, 0.56, 1.0);
        c.green = hsla(152. / 360., 0.56, 0.48, 1.0);
        c.yellow = hsla(38. / 360., 0.88, 0.56, 1.0);
        c.red = hsla(358. / 360., 0.84, 0.65, 1.0);
        c.chart_1 = hsla(358. / 360., 0.88, 0.67, 1.0);
        // Cool sky-indigo complementary accent so dual-series & stacked bars stay crisp with Coral Rose
        c.chart_2 = hsla(214. / 360., 0.84, 0.66, 1.0);
        c.chart_3 = hsla(38. / 360., 0.86, 0.56, 1.0);
        c.chart_4 = hsla(262. / 360., 0.76, 0.70, 1.0);
        c.chart_grid = hsla(240. / 360., 0.05, 0.28, 0.24);
    } else {
        c.foreground = hsla(240. / 360., 0.08, 0.10, 1.0);
        c.secondary_foreground = hsla(240. / 360., 0.08, 0.12, 1.0);
        c.muted_foreground = hsla(240. / 360., 0.06, 0.38, 1.0);
        c.popover_foreground = hsla(240. / 360., 0.08, 0.10, 1.0);
        c.sidebar_foreground = hsla(240. / 360., 0.05, 0.28, 1.0);
        c.sidebar_accent_foreground = hsla(240. / 360., 0.08, 0.09, 1.0);
        c.button_foreground = hsla(240. / 360., 0.08, 0.10, 1.0);
        c.button_secondary_foreground = hsla(240. / 360., 0.08, 0.10, 1.0);
        c.tab_foreground = hsla(240. / 360., 0.06, 0.35, 1.0);
        c.tab_active_foreground = hsla(240. / 360., 0.10, 0.06, 1.0);
        c.table_head_foreground = hsla(240. / 360., 0.06, 0.38, 1.0);
        c.blue = hsla(212. / 360., 0.90, 0.48, 1.0);
        c.cyan = hsla(164. / 360., 0.68, 0.36, 1.0);
        c.green = hsla(152. / 360., 0.68, 0.34, 1.0);
        c.yellow = hsla(38. / 360., 0.92, 0.42, 1.0);
        c.red = hsla(356. / 360., 0.80, 0.54, 1.0);
        c.chart_1 = hsla(356. / 360., 0.82, 0.56, 1.0);
        c.chart_2 = hsla(164. / 360., 0.68, 0.36, 1.0);
        c.chart_3 = hsla(38. / 360., 0.92, 0.44, 1.0);
        c.chart_4 = hsla(262. / 360., 0.72, 0.52, 1.0);
        c.chart_grid = hsla(240. / 360., 0.04, 0.80, 0.45);
    }
}

fn apply_dark_surfaces(
    c: &mut ThemeColor,
    hue: f32,
    sat: f32,
    bg_l: f32,
    accent: Hsla,
    accent_fg: Hsla,
) {
    // Deliberately wider luminance steps so Canvas, Sidebar, Card, Well, and Button never blur together:
    let sidebar_l = bg_l + 0.015;
    let well_l = bg_l + 0.024;
    let card_l = bg_l + 0.048;
    let btn_l = bg_l + 0.100;
    let btn_hover_l = bg_l + 0.140;
    let btn_active_l = bg_l + 0.175;
    let border_l = bg_l + 0.125;

    c.background = hsla(hue, sat, bg_l, 1.0);
    c.sidebar = hsla(hue, sat, sidebar_l, 1.0);
    c.title_bar = hsla(hue, sat, bg_l + 0.008, 1.0);
    c.secondary = hsla(hue, sat, card_l, 1.0);
    c.secondary_hover = hsla(hue, sat, card_l + 0.030, 1.0);
    c.secondary_active = hsla(hue, sat, card_l + 0.050, 1.0);
    c.muted = hsla(hue, sat, well_l, 1.0);
    c.popover = hsla(hue, sat, card_l + 0.012, 0.98);
    c.group_box = hsla(hue, sat, card_l, 1.0);
    c.tab_bar = hsla(hue, sat, well_l, 1.0);
    c.tab_bar_segmented = hsla(hue, sat, (btn_l + 0.032).min(0.24), 1.0);
    c.tab_active = hsla(hue, sat, btn_l + 0.06, 1.0);
    c.border = hsla(hue, sat, border_l, 1.0);
    c.input = hsla(hue, sat, border_l + 0.04, 1.0);
    c.sidebar_border = hsla(hue, sat, border_l - 0.02, 1.0);
    c.title_bar_border = hsla(hue, sat, border_l - 0.02, 1.0);
    c.sidebar_accent = hsla(hue, sat, btn_l, 1.0);
    c.sidebar_primary = accent;
    c.sidebar_primary_foreground = accent_fg;
    c.accent = hsla(hue, sat, btn_hover_l, 1.0);
    c.accent_foreground = hsla(0., 0., 0.97, 1.0);
    c.list = c.secondary;
    c.list_head = hsla(hue, sat, well_l + 0.012, 1.0);
    c.list_even = hsla(hue, sat, card_l + 0.008, 1.0);
    c.list_hover = hsla(hue, sat, btn_l, 1.0);
    c.list_active = hsla(hue, sat, btn_hover_l, 1.0);
    c.list_active_border = accent.opacity(0.65);
    c.table = c.secondary;
    c.table_head = hsla(hue, sat, well_l + 0.010, 1.0);
    c.table_even = hsla(hue, sat, card_l + 0.006, 1.0);
    c.table_hover = hsla(hue, sat, btn_l, 1.0);
    c.table_active = hsla(hue, sat, btn_hover_l, 1.0);
    c.table_active_border = accent.opacity(0.65);
    c.table_row_border = hsla(hue, sat, border_l - 0.03, 0.75);
    c.button = hsla(hue, sat, btn_l, 1.0);
    c.button_hover = hsla(hue, sat, btn_hover_l, 1.0);
    c.button_active = hsla(hue, sat, btn_active_l, 1.0);
    c.button_secondary = hsla(hue, sat, btn_l, 1.0);
    c.button_secondary_hover = hsla(hue, sat, btn_hover_l, 1.0);
    c.button_secondary_active = hsla(hue, sat, btn_active_l, 1.0);
    c.primary = accent;
    c.primary_hover = accent.opacity(0.88);
    c.primary_active = accent.opacity(0.76);
    c.primary_foreground = accent_fg;
    c.button_primary = accent;
    c.button_primary_hover = accent.opacity(0.88);
    c.button_primary_active = accent.opacity(0.76);
    c.button_primary_foreground = accent_fg;
    c.ring = hsla(accent.h, accent.s.min(0.30), 0.88, 1.0);
    c.caret = accent;
    c.progress_bar = accent;
    c.switch = hsla(hue, sat, btn_hover_l, 1.0);
    c.switch_thumb = hsla(0., 0., 0.98, 1.0);
    c.slider_bar = accent;
    c.slider_thumb = hsla(0., 0., 0.99, 1.0);
}

fn hsla_from_rgb(rgb: u32) -> Hsla {
    let (h, s, l) = CustomTheme::rgb_to_hsl(rgb);
    hsla(h / 360.0, s, l, 1.0)
}

fn hsla_to_rgba(c: Hsla) -> [f32; 4] {
    let chrom = (1.0 - (2.0 * c.l - 1.0).abs()) * c.s;
    let hp = c.h.rem_euclid(1.0) * 6.0;
    let x = chrom * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (chrom, x, 0.0)
    } else if hp < 2.0 {
        (x, chrom, 0.0)
    } else if hp < 3.0 {
        (0.0, chrom, x)
    } else if hp < 4.0 {
        (0.0, x, chrom)
    } else if hp < 5.0 {
        (x, 0.0, chrom)
    } else {
        (chrom, 0.0, x)
    };
    let m = c.l - chrom * 0.5;
    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
        c.a.clamp(0.0, 1.0),
    ]
}

pub(crate) fn contrast_ratio_u32(fg_rgb: u32, bg_rgb: u32) -> f32 {
    let to_rgb = |hex: u32| {
        [
            ((hex >> 16) & 0xFF) as f32 / 255.0,
            ((hex >> 8) & 0xFF) as f32 / 255.0,
            (hex & 0xFF) as f32 / 255.0,
        ]
    };
    let l1 = rel_luminance(to_rgb(fg_rgb));
    let l2 = rel_luminance(to_rgb(bg_rgb));
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Evaluates raw Custom Studio colors against the derived card surface for WCAG AA (4.5:1)
/// and graphical indicator (3.0:1) contrast: `(accent_contrast, secondary_contrast, aa_ok)`.
pub(crate) fn custom_theme_wcag_report(custom: &CustomTheme) -> (f32, f32, bool) {
    let clean = custom.sanitized();
    let card_rgb = derived_custom_card_rgb(clean);
    let acc_cr = contrast_ratio_u32(clean.accent_rgb, card_rgb);
    let sec_cr = contrast_ratio_u32(clean.secondary_rgb, card_rgb);
    (acc_cr, sec_cr, acc_cr >= 4.5 && sec_cr >= 4.5)
}

/// Preserves chosen hues while adjusting lightness until both Custom Studio colors clear
/// WCAG AA (>= 4.6:1) against the derived card surface.
pub(crate) fn auto_fix_custom_theme(custom: CustomTheme) -> CustomTheme {
    let mut clean = custom.sanitized();
    let card_rgb = derived_custom_card_rgb(clean);
    let fix_color = |rgb: u32, dark: bool| -> u32 {
        if contrast_ratio_u32(rgb, card_rgb) >= 4.6 {
            return rgb;
        }
        let (h, s, l) = CustomTheme::rgb_to_hsl(rgb);
        let sat = s.clamp(0.45, 0.90);
        let mut adj_l = l;
        let step = if dark { 0.025 } else { -0.025 };
        for _ in 0..40 {
            let cand = CustomTheme::hsl_to_rgb(h, sat, adj_l);
            if contrast_ratio_u32(cand, card_rgb) >= 4.6 {
                return cand;
            }
            adj_l = (adj_l + step).clamp(0.10, 0.92);
        }
        CustomTheme::hsl_to_rgb(h, sat, if dark { 0.72 } else { 0.34 })
    };
    clean.accent_rgb = fix_color(clean.accent_rgb, clean.dark);
    clean.secondary_rgb = fix_color(clean.secondary_rgb, clean.dark);
    clean.sanitized()
}

fn rel_luminance(rgb: [f32; 3]) -> f32 {
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

fn contrast_foreground(bg: Hsla) -> Hsla {
    let [r, g, b, _] = hsla_to_rgba(bg);
    let lum = rel_luminance([r, g, b]);
    let dark_contrast = (lum + 0.05) / 0.05;
    let light_contrast = 1.05 / (lum + 0.05);
    hsla(
        0.,
        0.,
        if dark_contrast >= light_contrast {
            0.0
        } else {
            1.0
        },
        1.0,
    )
}

fn clamp_custom_studio_accent(rgb: u32, dark: bool) -> Hsla {
    let (h, s, l) = CustomTheme::rgb_to_hsl(rgb);
    let hue = h / 360.0;
    let sat = s.clamp(0.35, 0.92);
    // Target >= 3.2:1 graphical contrast against card surfaces (`#FFFFFF` in light, ~0.10 L in dark).
    let ref_lum = if dark { 0.012 } else { 1.0 };
    let cr_for = |cand_l: f32| {
        let [r, g, b, _] = hsla_to_rgba(hsla(hue, sat, cand_l, 1.0));
        let lum = rel_luminance([r, g, b]);
        let (hi, lo) = if lum >= ref_lum {
            (lum, ref_lum)
        } else {
            (ref_lum, lum)
        };
        (hi + 0.05) / (lo + 0.05)
    };
    let mut adj_l = l;
    if dark {
        while cr_for(adj_l) < 3.4 && adj_l < 0.88 {
            adj_l = (adj_l + 0.03).min(0.88);
        }
    } else {
        while cr_for(adj_l) < 3.4 && adj_l > 0.14 {
            adj_l = (adj_l - 0.03).max(0.14);
        }
    }
    hsla(
        hue,
        if (adj_l - l).abs() > 0.001 { sat } else { s },
        adj_l,
        1.0,
    )
}

fn apply_light_surfaces(
    c: &mut ThemeColor,
    hue: f32,
    sat: f32,
    bg_l: f32,
    accent: Hsla,
    accent_fg: Hsla,
) {
    c.background = hsla(hue, sat, bg_l, 1.0);
    c.sidebar = hsla(hue, sat * 0.90, (bg_l - 0.020).clamp(0.88, 0.97), 1.0);
    c.title_bar = c.background;
    c.secondary = hsla(0., 0., 1.0, 1.0);
    c.secondary_hover = hsla(hue, sat * 0.80, 0.96, 1.0);
    c.secondary_active = hsla(hue, sat * 0.80, 0.92, 1.0);
    c.muted = hsla(hue, sat * 0.85, 0.92, 1.0);
    c.popover = hsla(0., 0., 1.0, 0.99);
    c.group_box = c.secondary;
    c.tab_bar = hsla(hue, sat * 0.80, 0.915, 1.0);
    c.tab_bar_segmented = hsla(hue, sat, 0.845, 1.0);
    c.tab_active = hsla(0., 0., 1.0, 1.0);
    c.border = hsla(hue, sat * 0.90, 0.84, 1.0);
    c.input = hsla(hue, sat * 0.90, 0.80, 1.0);
    c.sidebar_border = hsla(hue, sat * 0.80, 0.86, 1.0);
    c.title_bar_border = c.sidebar_border;
    c.sidebar_accent = hsla(hue, sat * 0.80, 0.88, 1.0);
    c.sidebar_primary = accent;
    c.sidebar_primary_foreground = accent_fg;
    c.accent = c.secondary_hover;
    c.accent_foreground = hsla(hue, 0.08, 0.08, 1.0);
    c.list = c.secondary;
    c.list_head = hsla(hue, sat * 0.80, 0.95, 1.0);
    c.list_even = hsla(hue, sat * 0.55, 0.98, 1.0);
    c.list_hover = hsla(hue, sat * 0.80, 0.94, 1.0);
    c.list_active = hsla(hue, sat * 0.80, 0.91, 1.0);
    c.list_active_border = accent.opacity(0.65);
    c.table = c.secondary;
    c.table_head = hsla(hue, sat * 0.80, 0.955, 1.0);
    c.table_even = hsla(hue, sat * 0.55, 0.985, 1.0);
    c.table_hover = hsla(hue, sat * 0.80, 0.94, 1.0);
    c.table_active = hsla(hue, sat * 0.80, 0.91, 1.0);
    c.table_active_border = accent.opacity(0.65);
    c.table_row_border = hsla(hue, sat * 0.70, 0.89, 1.0);
    c.primary = accent;
    c.primary_hover = accent.opacity(0.90);
    c.primary_active = accent.opacity(0.78);
    c.primary_foreground = accent_fg;
    c.button = hsla(hue, sat * 0.80, 0.91, 1.0);
    c.button_hover = hsla(hue, sat * 0.80, 0.86, 1.0);
    c.button_active = hsla(hue, sat * 0.80, 0.82, 1.0);
    c.button_secondary = c.button;
    c.button_secondary_hover = c.button_hover;
    c.button_secondary_active = c.button_active;
    c.button_primary = accent;
    c.button_primary_hover = accent.opacity(0.90);
    c.button_primary_active = accent.opacity(0.78);
    c.button_primary_foreground = accent_fg;
    c.ring = hsla(accent.h, accent.s.min(0.30), 0.20, 1.0);
    c.caret = accent;
    c.progress_bar = accent;
    c.chart_grid = hsla(hue, sat * 0.80, 0.78, 0.42);
    c.switch = hsla(hue, sat * 0.80, 0.81, 1.0);
    c.switch_thumb = hsla(0., 0., 1.0, 1.0);
    c.slider_bar = accent;
    c.slider_thumb = hsla(0., 0., 1.0, 1.0);
}

/// Populates `ThemeColor` tokens for `preset` and `custom` without requiring a GPUI `App`.
pub fn populate_theme_colors(
    colors: &mut ThemeColor,
    preset: ThemePreset,
    custom: CustomTheme,
    apps_dark: bool,
) {
    let custom = custom.sanitized();
    let resolved = match preset {
        ThemePreset::System => {
            if apps_dark {
                ThemePreset::ObsidianDither
            } else {
                ThemePreset::FluentLight
            }
        }
        other => other,
    };

    match resolved {
        ThemePreset::ObsidianDither => {
            // Obsidian Ember: warm carbon charcoal + Coral Rose accent (#FF6363)
            let coral = hsla(358. / 360., 0.88, 0.67, 1.0);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                245. / 360.,
                0.055,
                0.046,
                coral,
                contrast_foreground(coral),
            );
            colors.progress_bar = coral;
            colors.chart_1 = coral;
            colors.chart_2 = hsla(214. / 360., 0.84, 0.66, 1.0);
        }
        ThemePreset::CyberHud => {
            // Midnight Amethyst: deep violet-slate + Iris accent
            let amethyst = hsla(262. / 360., 0.82, 0.70, 1.0);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                258. / 360.,
                0.075,
                0.046,
                amethyst,
                contrast_foreground(amethyst),
            );
            colors.chart_1 = amethyst;
            colors.chart_2 = hsla(196. / 360., 0.86, 0.64, 1.0);
            colors.progress_bar = amethyst;
        }
        ThemePreset::AuroraTeal => {
            // Aurora Teal: nocturnal abyssal teal + Emerald mint flux
            let mint = hsla(160. / 360., 0.66, 0.52, 1.0);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                192. / 360.,
                0.14,
                0.046,
                mint,
                contrast_foreground(mint),
            );
            colors.chart_1 = mint;
            colors.chart_2 = hsla(190. / 360., 0.82, 0.60, 1.0);
            colors.progress_bar = mint;
        }
        ThemePreset::CobaltDusk => {
            // Cobalt Dusk: deep indigo slate + Cerulean pulse & mint contrast
            let cobalt = hsla(214. / 360., 0.90, 0.65, 1.0);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                222. / 360.,
                0.16,
                0.048,
                cobalt,
                contrast_foreground(cobalt),
            );
            colors.chart_1 = cobalt;
            colors.chart_2 = hsla(164. / 360., 0.68, 0.54, 1.0);
            colors.progress_bar = cobalt;
        }
        ThemePreset::FluentDark => {
            // Carbon Monolith: pure architectural graphite + Platinum crisp CTA
            let platinum = hsla(0., 0., 0.93, 1.0);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                240. / 360.,
                0.02,
                0.045,
                platinum,
                contrast_foreground(platinum),
            );
            colors.progress_bar = hsla(214. / 360., 0.82, 0.66, 1.0);
            colors.chart_1 = hsla(0., 0., 0.88, 1.0);
            colors.chart_2 = hsla(214. / 360., 0.78, 0.62, 1.0);
        }
        ThemePreset::SolarAmber => {
            // Solar Amber: obsidian warm charcoal + Molten Gold (#F5A623) + Sky Cyan
            let amber = hsla_from_rgb(0xF5A623);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                32. / 360.,
                0.14,
                0.047,
                amber,
                contrast_foreground(amber),
            );
            colors.chart_1 = amber;
            colors.chart_2 = hsla_from_rgb(0x38BDF8);
            colors.progress_bar = amber;
        }
        ThemePreset::CrimsonNoir => {
            // Crimson Noir: espresso obsidian + Electric Ruby (#FB3768) + Ice Azure
            let ruby = hsla_from_rgb(0xFB3768);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                345. / 360.,
                0.14,
                0.047,
                ruby,
                contrast_foreground(ruby),
            );
            colors.chart_1 = ruby;
            colors.chart_2 = hsla_from_rgb(0x60A5FA);
            colors.progress_bar = ruby;
        }
        ThemePreset::ForestMoss => {
            // Forest Moss: pine slate + Emerald Glow (#34D399) + Warm Marigold
            let emerald = hsla_from_rgb(0x34D399);
            apply_shared_semantic(colors, true);
            apply_dark_surfaces(
                colors,
                152. / 360.,
                0.16,
                0.046,
                emerald,
                contrast_foreground(emerald),
            );
            colors.chart_1 = emerald;
            colors.chart_2 = hsla_from_rgb(0xFBBF24);
            colors.progress_bar = emerald;
        }
        ThemePreset::GlacierMist => {
            // Glacier Mist: frosted cool slate + Royal Azure (#2563EB) + Jade Teal
            let azure = hsla_from_rgb(0x2563EB);
            apply_shared_semantic(colors, false);
            apply_light_surfaces(
                colors,
                216. / 360.,
                0.22,
                0.945,
                azure,
                contrast_foreground(azure),
            );
            colors.chart_1 = azure;
            colors.chart_2 = hsla_from_rgb(0x0D9488);
        }
        ThemePreset::Custom => {
            let dark = custom.dark;
            let (sh, ss, _) = CustomTheme::rgb_to_hsl(custom.surface_rgb);
            let accent = clamp_custom_studio_accent(custom.accent_rgb, dark);
            let secondary = clamp_custom_studio_accent(custom.secondary_rgb, dark);
            let accent_fg = contrast_foreground(accent);
            apply_shared_semantic(colors, dark);
            if dark {
                apply_dark_surfaces(colors, sh / 360.0, ss.min(0.28), 0.049, accent, accent_fg);
            } else {
                apply_light_surfaces(colors, sh / 360.0, ss.min(0.24), 0.950, accent, accent_fg);
            }
            colors.chart_1 = accent;
            colors.chart_2 = secondary;
            colors.progress_bar = accent;
        }
        ThemePreset::FluentLight | ThemePreset::System => {
            // Nordic Daylight: architectural off-white + pure white elevated cards + Coral-Crimson
            let crimson = hsla(353. / 360., 0.71, 0.43, 1.0);
            apply_shared_semantic(colors, false);
            apply_light_surfaces(
                colors,
                240. / 360.,
                0.075,
                0.955,
                crimson,
                contrast_foreground(crimson),
            );
            colors.chart_1 = crimson;
            colors.chart_2 = hsla(216. / 360., 0.78, 0.52, 1.0);
        }
    }
}

/// Applies the selected `ThemePreset` and `CustomTheme`, typography, and motion tokens.
pub fn apply_theme(
    preset: ThemePreset,
    custom: CustomTheme,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let custom = custom.sanitized();
    let apps_dark = sys::apps_are_dark();
    let resolved = match preset {
        ThemePreset::System => {
            if apps_dark {
                ThemePreset::ObsidianDither
            } else {
                ThemePreset::FluentLight
            }
        }
        other => other,
    };

    let mode = if resolved.is_dark_with(true, custom.dark) {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, window, cx);

    let text_scale = sys::windows_text_scale_factor();
    Theme::update(cx, |t| {
        t.radius = px(9.);
        t.radius_lg = px(14.);
        t.font_size = px((16.0 * text_scale).clamp(16.0, 36.0));
        t.font_family = "Inter".into();
        t.mono_font_family = "JetBrains Mono".into();
        t.motion.duration_fast = Duration::from_millis(130);
        t.motion.duration_normal = Duration::from_millis(260);
        t.motion.duration_slow = Duration::from_millis(360);
        populate_theme_colors(&mut t.colors, preset, custom, apps_dark);
    });
}

/// Softened checked-state track color for `Switch` controls so toggles look
/// Linear/Raycast-refined instead of hyper-saturated alarm blocks.
pub fn switch_active_color(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        cx.theme().primary.opacity(0.82)
    } else {
        cx.theme().primary.opacity(0.88)
    }
}

/// Rich theme descriptor rendered as a mini UI specimen card in Pill Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeSwatch {
    pub preset: ThemePreset,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub bg_rgb: u32,
    pub card_rgb: u32,
    pub accent_rgb: u32,
    pub secondary_rgb: u32,
}

fn derived_custom_card_rgb(custom: CustomTheme) -> u32 {
    let (h, s, _) = CustomTheme::rgb_to_hsl(custom.surface_rgb);
    if custom.dark {
        CustomTheme::hsl_to_rgb(h, s.min(0.28), 0.115)
    } else {
        0xFFFFFF
    }
}

/// Eight curated dark observatory presets (always renders full 4x2 or 2x4 rows).
pub fn dark_theme_swatches() -> [ThemeSwatch; 8] {
    [
        ThemeSwatch {
            preset: ThemePreset::ObsidianDither,
            name: "Obsidian Ember",
            subtitle: "Warm carbon · Coral rose",
            bg_rgb: 0x0D0D10,
            card_rgb: 0x18181D,
            accent_rgb: 0xFF6363,
            secondary_rgb: 0x52C69E,
        },
        ThemeSwatch {
            preset: ThemePreset::CyberHud,
            name: "Midnight Amethyst",
            subtitle: "Deep violet · Electric iris",
            bg_rgb: 0x0D0C12,
            card_rgb: 0x171522,
            accent_rgb: 0x9E77F5,
            secondary_rgb: 0x5CCEF8,
        },
        ThemeSwatch {
            preset: ThemePreset::AuroraTeal,
            name: "Aurora Teal",
            subtitle: "Abyssal teal · Mint flux",
            bg_rgb: 0x0A1214,
            card_rgb: 0x122024,
            accent_rgb: 0x38D39F,
            secondary_rgb: 0x4AD4E8,
        },
        ThemeSwatch {
            preset: ThemePreset::CobaltDusk,
            name: "Cobalt Dusk",
            subtitle: "Midnight indigo · Cerulean",
            bg_rgb: 0x0B101A,
            card_rgb: 0x141C2B,
            accent_rgb: 0x5CA4FF,
            secondary_rgb: 0x4ED6B2,
        },
        ThemeSwatch {
            preset: ThemePreset::FluentDark,
            name: "Carbon Monolith",
            subtitle: "Matte graphite · Platinum",
            bg_rgb: 0x0B0B0D,
            card_rgb: 0x141417,
            accent_rgb: 0xEAEAEC,
            secondary_rgb: 0x76B8FF,
        },
        ThemeSwatch {
            preset: ThemePreset::SolarAmber,
            name: "Solar Amber",
            subtitle: "Obsidian gold · Sky cyan",
            bg_rgb: 0x100E0B,
            card_rgb: 0x1B1712,
            accent_rgb: 0xF5A623,
            secondary_rgb: 0x38BDF8,
        },
        ThemeSwatch {
            preset: ThemePreset::CrimsonNoir,
            name: "Crimson Noir",
            subtitle: "Espresso noir · Electric ruby",
            bg_rgb: 0x120B0E,
            card_rgb: 0x1E1318,
            accent_rgb: 0xFB3768,
            secondary_rgb: 0x60A5FA,
        },
        ThemeSwatch {
            preset: ThemePreset::ForestMoss,
            name: "Forest Moss",
            subtitle: "Pine slate · Emerald gold",
            bg_rgb: 0x0B120E,
            card_rgb: 0x132019,
            accent_rgb: 0x34D399,
            secondary_rgb: 0xFBBF24,
        },
    ]
}

/// Four daylight, adaptive, and user-custom presets (always renders full 4x1 or 2x2 rows).
pub fn light_and_custom_swatches(custom: CustomTheme) -> [ThemeSwatch; 4] {
    let custom = custom.sanitized();
    let custom_bg = {
        let (h, s, _) = CustomTheme::rgb_to_hsl(custom.surface_rgb);
        CustomTheme::hsl_to_rgb(
            h,
            if custom.dark {
                s.min(0.28)
            } else {
                s.min(0.24)
            },
            if custom.dark { 0.065 } else { 0.945 },
        )
    };
    [
        ThemeSwatch {
            preset: ThemePreset::FluentLight,
            name: "Nordic Daylight",
            subtitle: "Porcelain paper · Crimson",
            bg_rgb: 0xF5F5F7,
            card_rgb: 0xFFFFFF,
            accent_rgb: 0xE5484D,
            secondary_rgb: 0x2563EB,
        },
        ThemeSwatch {
            preset: ThemePreset::GlacierMist,
            name: "Glacier Mist",
            subtitle: "Frosted slate · Royal azure",
            bg_rgb: 0xECF1F8,
            card_rgb: 0xFFFFFF,
            accent_rgb: 0x2563EB,
            secondary_rgb: 0x0D9488,
        },
        ThemeSwatch {
            preset: ThemePreset::System,
            name: "System Adaptive",
            subtitle: "Matches Windows light/dark",
            bg_rgb: 0x111114,
            card_rgb: 0xF5F5F7,
            accent_rgb: 0xFF6363,
            secondary_rgb: 0x5CA4FF,
        },
        ThemeSwatch {
            preset: ThemePreset::Custom,
            name: "Custom Studio",
            subtitle: "Your live custom palette",
            bg_rgb: custom_bg,
            card_rgb: derived_custom_card_rgb(custom),
            accent_rgb: custom.accent_rgb,
            secondary_rgb: custom.secondary_rgb,
        },
    ]
}

/// Finds the active swatch descriptor for a given `ThemePreset` and `CustomTheme`.
pub fn theme_swatch_for(preset: ThemePreset, custom: CustomTheme) -> ThemeSwatch {
    dark_theme_swatches()
        .into_iter()
        .chain(light_and_custom_swatches(custom))
        .find(|s| s.preset == preset)
        .unwrap_or_else(|| dark_theme_swatches()[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composite_over(fg: Hsla, bg_rgb: [f32; 3]) -> [f32; 3] {
        let [r, g, b, a] = hsla_to_rgba(fg);
        [
            r * a + bg_rgb[0] * (1.0 - a),
            g * a + bg_rgb[1] * (1.0 - a),
            b * a + bg_rgb[2] * (1.0 - a),
        ]
    }

    fn contrast(fg: Hsla, bg: Hsla, base_rgb: [f32; 3]) -> f32 {
        let bg_rgb = composite_over(bg, base_rgb);
        let fg_rgb = composite_over(fg, bg_rgb);
        let l1 = rel_luminance(fg_rgb);
        let l2 = rel_luminance(bg_rgb);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn resolved_colors(preset: ThemePreset, custom: CustomTheme, dark_sys: bool) -> ThemeColor {
        let mut c = ThemeColor::default();
        populate_theme_colors(&mut c, preset, custom, dark_sys);
        c
    }

    #[test]
    fn all_themes_and_custom_palettes_meet_wcag_contrast() {
        let presets = [
            (ThemePreset::ObsidianDither, true, CustomTheme::default()),
            (ThemePreset::CyberHud, true, CustomTheme::default()),
            (ThemePreset::AuroraTeal, true, CustomTheme::default()),
            (ThemePreset::CobaltDusk, true, CustomTheme::default()),
            (ThemePreset::FluentDark, true, CustomTheme::default()),
            (ThemePreset::SolarAmber, true, CustomTheme::default()),
            (ThemePreset::CrimsonNoir, true, CustomTheme::default()),
            (ThemePreset::ForestMoss, true, CustomTheme::default()),
            (ThemePreset::FluentLight, false, CustomTheme::default()),
            (ThemePreset::GlacierMist, false, CustomTheme::default()),
            (ThemePreset::System, true, CustomTheme::default()),
            (ThemePreset::System, false, CustomTheme::default()),
            (
                ThemePreset::Custom,
                true,
                CustomTheme {
                    dark: true,
                    accent_rgb: 0x101820,
                    secondary_rgb: 0x052E16,
                    surface_rgb: 0x1E3A8A,
                },
            ),
            (
                ThemePreset::Custom,
                false,
                CustomTheme {
                    dark: false,
                    accent_rgb: 0xFACC15,
                    secondary_rgb: 0x99F6E4,
                    surface_rgb: 0xFDF2F8,
                },
            ),
        ];

        for (preset, dark_sys, custom) in presets {
            let c = resolved_colors(preset, custom, dark_sys);
            let canvas = composite_over(c.background, [0.0, 0.0, 0.0]);
            for (name, bg) in [
                ("background", c.background),
                ("secondary", c.secondary),
                ("muted", c.muted),
                ("popover", c.popover),
                ("sidebar", c.sidebar),
            ] {
                let fg_cr = contrast(c.foreground, bg, canvas);
                assert!(
                    fg_cr >= 4.5,
                    "{preset:?} {name} foreground contrast {fg_cr:.2}"
                );
                let mut_cr = contrast(c.muted_foreground, bg, canvas);
                assert!(
                    mut_cr >= 4.5,
                    "{preset:?} {name} muted_foreground contrast {mut_cr:.2}"
                );
                let ring_cr = contrast(c.ring, bg, canvas);
                assert!(
                    ring_cr >= 3.0,
                    "{preset:?} {name} ring contrast {ring_cr:.2}"
                );
            }
            let tab_cr = contrast(c.tab_foreground, c.tab_bar_segmented, canvas);
            assert!(
                tab_cr >= 4.5,
                "{preset:?} segmented tab contrast {tab_cr:.2}"
            );
            let tab_act_cr = contrast(c.tab_active_foreground, c.tab_active, canvas);
            assert!(
                tab_act_cr >= 4.5,
                "{preset:?} active tab contrast {tab_act_cr:.2}"
            );
            let btn_cr = contrast(c.button_primary_foreground, c.button_primary, canvas);
            assert!(
                btn_cr >= 4.5,
                "{preset:?} primary button contrast {btn_cr:.2}"
            );
            for (role, color) in [
                ("chart_1", c.chart_1),
                ("chart_2", c.chart_2),
                ("green", c.green),
                ("yellow", c.yellow),
                ("red", c.red),
            ] {
                let cr = contrast(color, c.secondary, canvas);
                assert!(cr >= 3.0, "{preset:?} {role} on secondary contrast {cr:.2}");
            }
        }
    }

    #[test]
    fn custom_theme_wcag_auto_fix_reaches_aa_target() {
        for (dark, acc, sec, surf) in [
            (true, 0x101820, 0x052E16, 0x1E3A8A),
            (false, 0xFACC15, 0x99F6E4, 0xFDF2F8),
        ] {
            let bad = CustomTheme {
                dark,
                accent_rgb: acc,
                secondary_rgb: sec,
                surface_rgb: surf,
            };
            let (_, _, ok_before) = custom_theme_wcag_report(&bad);
            assert!(!ok_before);
            let fixed = auto_fix_custom_theme(bad);
            let (acc_cr, sec_cr, ok_after) = custom_theme_wcag_report(&fixed);
            assert!(ok_after, "acc={acc_cr:.2}, sec={sec_cr:.2}");
        }
    }
}
