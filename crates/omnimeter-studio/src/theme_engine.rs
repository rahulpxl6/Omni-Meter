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

/// Multi-layer card depth shadow with crisp top light edge.
pub fn card_shadow(is_dark: bool) -> Vec<BoxShadow> {
    if is_dark {
        vec![
            BoxShadow::new(px(0.), px(8.), hsla(0., 0., 0., 0.48))
                .blur_radius(px(14.))
                .spread_radius(px(-5.)),
        ]
    } else {
        vec![
            BoxShadow::new(px(0.), px(4.), hsla(0., 0., 0., 0.07))
                .blur_radius(px(8.))
                .spread_radius(px(-2.)),
            BoxShadow::new(px(0.), px(1.), hsla(0., 0., 0., 0.04))
                .blur_radius(px(2.))
                .spread_radius(px(0.)),
        ]
    }
}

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
        vec![
            BoxShadow::new(px(0.), px(1.), hsla(0., 0., 0., 0.06))
                .blur_radius(px(2.))
                .spread_radius(px(0.)),
        ]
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
        vec![
            BoxShadow::new(px(0.), px(18.), hsla(0., 0., 0., 0.16))
                .blur_radius(px(24.))
                .spread_radius(px(-6.)),
        ]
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
        c.tab_foreground = hsla(240. / 360., 0.05, 0.56, 1.0);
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
        c.tab_foreground = hsla(240. / 360., 0.06, 0.42, 1.0);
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
    c.ring = accent.opacity(0.60);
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

fn contrast_foreground(bg: Hsla) -> Hsla {
    let c = (1.0 - (2.0 * bg.l - 1.0).abs()) * bg.s;
    let h_prime = bg.h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h_prime.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if h_prime < 1.0 {
        (c, x, 0.0)
    } else if h_prime < 2.0 {
        (x, c, 0.0)
    } else if h_prime < 3.0 {
        (0.0, c, x)
    } else if h_prime < 4.0 {
        (0.0, x, c)
    } else if h_prime < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = bg.l - c * 0.5;
    let to_lin = |v: f32| {
        let v = (v + m).clamp(0.0, 1.0);
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * to_lin(r1) + 0.7152 * to_lin(g1) + 0.0722 * to_lin(b1);
    if lum > 0.34 {
        hsla(0., 0., 0.06, 1.0)
    } else {
        hsla(0., 0., 0.98, 1.0)
    }
}

fn clamp_custom_studio_accent(rgb: u32, dark: bool) -> Hsla {
    let (h, s, l) = CustomTheme::rgb_to_hsl(rgb);
    if dark && l < 0.34 {
        hsla(h / 360.0, s.clamp(0.45, 0.92), 0.56, 1.0)
    } else if !dark && l > 0.64 {
        hsla(h / 360.0, s.clamp(0.45, 0.92), 0.42, 1.0)
    } else {
        hsla(h / 360.0, s, l, 1.0)
    }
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
    c.ring = accent.opacity(0.45);
    c.caret = accent;
    c.progress_bar = accent;
    c.chart_grid = hsla(hue, sat * 0.80, 0.78, 0.42);
    c.switch = hsla(hue, sat * 0.80, 0.81, 1.0);
    c.switch_thumb = hsla(0., 0., 1.0, 1.0);
    c.slider_bar = accent;
    c.slider_thumb = hsla(0., 0., 1.0, 1.0);
}

/// Applies the selected `ThemePreset` and `CustomTheme`, typography, and motion tokens.
pub fn apply_theme(
    preset: ThemePreset,
    custom: CustomTheme,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let custom = custom.sanitized();
    let resolved = match preset {
        ThemePreset::System => {
            if sys::apps_are_dark() {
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

    Theme::update(cx, |t| {
        t.radius = px(9.);
        t.radius_lg = px(14.);
        t.font_family = "Inter".into();
        t.mono_font_family = "JetBrains Mono".into();
        t.motion.duration_fast = Duration::from_millis(130);
        t.motion.duration_normal = Duration::from_millis(260);
        t.motion.duration_slow = Duration::from_millis(360);

        match resolved {
            ThemePreset::ObsidianDither => {
                // Obsidian Ember: warm carbon charcoal + Coral Rose accent (#FF6363)
                let coral = hsla(358. / 360., 0.88, 0.67, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 245. / 360., 0.055, 0.046, coral, contrast_foreground(coral));
                t.colors.progress_bar = coral;
                t.colors.chart_1 = coral;
                t.colors.chart_2 = hsla(214. / 360., 0.84, 0.66, 1.0);
            }
            ThemePreset::CyberHud => {
                // Midnight Amethyst: deep violet-slate + Iris accent
                let amethyst = hsla(262. / 360., 0.82, 0.70, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 258. / 360., 0.075, 0.046, amethyst, contrast_foreground(amethyst));
                t.colors.chart_1 = amethyst;
                t.colors.chart_2 = hsla(196. / 360., 0.86, 0.64, 1.0);
                t.colors.progress_bar = amethyst;
            }
            ThemePreset::AuroraTeal => {
                // Aurora Teal: nocturnal abyssal teal + Emerald mint flux
                let mint = hsla(160. / 360., 0.66, 0.52, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 192. / 360., 0.14, 0.046, mint, contrast_foreground(mint));
                t.colors.chart_1 = mint;
                t.colors.chart_2 = hsla(190. / 360., 0.82, 0.60, 1.0);
                t.colors.progress_bar = mint;
            }
            ThemePreset::CobaltDusk => {
                // Cobalt Dusk: deep indigo slate + Cerulean pulse & mint contrast
                let cobalt = hsla(214. / 360., 0.90, 0.65, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 222. / 360., 0.16, 0.048, cobalt, contrast_foreground(cobalt));
                t.colors.chart_1 = cobalt;
                t.colors.chart_2 = hsla(164. / 360., 0.68, 0.54, 1.0);
                t.colors.progress_bar = cobalt;
            }
            ThemePreset::FluentDark => {
                // Carbon Monolith: pure architectural graphite + Platinum crisp CTA
                let platinum = hsla(0., 0., 0.93, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 240. / 360., 0.02, 0.045, platinum, contrast_foreground(platinum));
                t.colors.progress_bar = hsla(214. / 360., 0.82, 0.66, 1.0);
                t.colors.chart_1 = hsla(0., 0., 0.88, 1.0);
                t.colors.chart_2 = hsla(214. / 360., 0.78, 0.62, 1.0);
            }
            ThemePreset::SolarAmber => {
                // Solar Amber: obsidian warm charcoal + Molten Gold (#F5A623) + Sky Cyan
                let amber = hsla_from_rgb(0xF5A623);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 32. / 360., 0.14, 0.047, amber, contrast_foreground(amber));
                t.colors.chart_1 = amber;
                t.colors.chart_2 = hsla_from_rgb(0x38BDF8);
                t.colors.progress_bar = amber;
            }
            ThemePreset::CrimsonNoir => {
                // Crimson Noir: espresso obsidian + Electric Ruby (#FB3768) + Ice Azure
                let ruby = hsla_from_rgb(0xFB3768);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 345. / 360., 0.14, 0.047, ruby, contrast_foreground(ruby));
                t.colors.chart_1 = ruby;
                t.colors.chart_2 = hsla_from_rgb(0x60A5FA);
                t.colors.progress_bar = ruby;
            }
            ThemePreset::ForestMoss => {
                // Forest Moss: pine slate + Emerald Glow (#34D399) + Warm Marigold
                let emerald = hsla_from_rgb(0x34D399);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 152. / 360., 0.16, 0.046, emerald, contrast_foreground(emerald));
                t.colors.chart_1 = emerald;
                t.colors.chart_2 = hsla_from_rgb(0xFBBF24);
                t.colors.progress_bar = emerald;
            }
            ThemePreset::GlacierMist => {
                // Glacier Mist: frosted cool slate + Royal Azure (#2563EB) + Jade Teal
                let azure = hsla_from_rgb(0x2563EB);
                apply_shared_semantic(&mut t.colors, false);
                apply_light_surfaces(&mut t.colors, 216. / 360., 0.22, 0.945, azure, contrast_foreground(azure));
                t.colors.chart_1 = azure;
                t.colors.chart_2 = hsla_from_rgb(0x0D9488);
            }
            ThemePreset::Custom => {
                let dark = custom.dark;
                let (sh, ss, _) = CustomTheme::rgb_to_hsl(custom.surface_rgb);
                let accent = clamp_custom_studio_accent(custom.accent_rgb, dark);
                let secondary = clamp_custom_studio_accent(custom.secondary_rgb, dark);
                let accent_fg = contrast_foreground(accent);
                apply_shared_semantic(&mut t.colors, dark);
                if dark {
                    apply_dark_surfaces(&mut t.colors, sh / 360.0, ss.min(0.28), 0.049, accent, accent_fg);
                } else {
                    apply_light_surfaces(&mut t.colors, sh / 360.0, ss.min(0.24), 0.950, accent, accent_fg);
                }
                t.colors.chart_1 = accent;
                t.colors.chart_2 = secondary;
                t.colors.progress_bar = accent;
            }
            ThemePreset::FluentLight | ThemePreset::System => {
                // Nordic Daylight: architectural off-white + pure white elevated cards + Coral-Crimson
                let crimson = hsla(353. / 360., 0.71, 0.43, 1.0);
                apply_shared_semantic(&mut t.colors, false);
                apply_light_surfaces(&mut t.colors, 240. / 360., 0.075, 0.955, crimson, contrast_foreground(crimson));
                t.colors.chart_1 = crimson;
                t.colors.chart_2 = hsla(216. / 360., 0.78, 0.52, 1.0);
            }
        }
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
            if custom.dark { s.min(0.28) } else { s.min(0.24) },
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
