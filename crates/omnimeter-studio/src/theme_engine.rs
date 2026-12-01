//! Multi-Layer Surface Depth Theme Engine.
//!
//! Architecture:
//! * Expressive curated dark & daylight palettes (Obsidian Ember, Midnight Amethyst,
//!   Aurora Teal, Cobalt Dusk, Carbon Monolith, and Nordic Daylight).
//! * Explicit elevation ladder so interactive Buttons (`L = 0.148`), Cards (`L = 0.098`),
//!   Wells (`L = 0.072`), and Canvas (`L = 0.048`) sit on clearly distinct planes.
//! * Bundled Inter + JetBrains Mono typography & smooth motion tokens.

use gpui_kit::component::{ActiveTheme, Theme, ThemeColor, ThemeMode};
use gpui_kit::{hsla, px, App, BoxShadow, Hsla, Window};
use omnimeter_core::config::ThemePreset;
use omnimeter_core::sys;
use std::time::Duration;

/// Multi-layer card depth shadow with crisp top light edge.
pub fn card_shadow(is_dark: bool) -> Vec<BoxShadow> {
    if is_dark {
        vec![
            BoxShadow::new(px(0.), px(8.), hsla(0., 0., 0., 0.48))
                .blur_radius(px(14.))
                .spread_radius(px(-5.)),
            BoxShadow::new(px(0.), px(1.), hsla(0., 0., 1., 0.09))
                .inset()
                .blur_radius(px(0.))
                .spread_radius(px(0.)),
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
        c.tab_foreground = hsla(240. / 360., 0.04, 0.62, 1.0);
        c.tab_active_foreground = hsla(0., 0., 0.99, 1.0);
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
        c.tab_foreground = hsla(240. / 360., 0.06, 0.38, 1.0);
        c.tab_active_foreground = hsla(240. / 360., 0.08, 0.09, 1.0);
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
    c.tab_bar_segmented = hsla(hue, sat, well_l, 1.0);
    c.tab_active = hsla(hue, sat, btn_l + 0.015, 1.0);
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

/// Applies the selected `ThemePreset`, crisp Windows desktop typography, and smooth motion tokens.
pub fn apply_preset(preset: ThemePreset, window: Option<&mut Window>, cx: &mut App) {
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

    let mode = match resolved {
        ThemePreset::FluentLight => ThemeMode::Light,
        _ => ThemeMode::Dark,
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
                apply_dark_surfaces(&mut t.colors, 245. / 360., 0.055, 0.046, coral, hsla(0., 0., 0.06, 1.0));
                t.colors.progress_bar = coral;
                t.colors.chart_1 = coral;
                t.colors.chart_2 = hsla(214. / 360., 0.84, 0.66, 1.0);
            }
            ThemePreset::CyberHud => {
                // Midnight Amethyst: deep violet-slate + Iris accent
                let amethyst = hsla(262. / 360., 0.82, 0.70, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 258. / 360., 0.075, 0.046, amethyst, hsla(0., 0., 0.06, 1.0));
                t.colors.chart_1 = amethyst;
                t.colors.chart_2 = hsla(196. / 360., 0.86, 0.64, 1.0);
                t.colors.progress_bar = amethyst;
            }
            ThemePreset::AuroraTeal => {
                // Aurora Teal: nocturnal abyssal teal + Emerald mint flux
                let mint = hsla(160. / 360., 0.66, 0.52, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 192. / 360., 0.14, 0.046, mint, hsla(0., 0., 0.05, 1.0));
                t.colors.chart_1 = mint;
                t.colors.chart_2 = hsla(190. / 360., 0.82, 0.60, 1.0);
                t.colors.progress_bar = mint;
            }
            ThemePreset::CobaltDusk => {
                // Cobalt Dusk: deep indigo slate + Cerulean pulse & warm amber contrast
                let cobalt = hsla(214. / 360., 0.90, 0.65, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 222. / 360., 0.16, 0.048, cobalt, hsla(0., 0., 0.06, 1.0));
                t.colors.chart_1 = cobalt;
                t.colors.chart_2 = hsla(164. / 360., 0.68, 0.54, 1.0);
                t.colors.progress_bar = cobalt;
            }
            ThemePreset::FluentDark => {
                // Carbon Monolith: pure architectural graphite + Platinum crisp CTA
                let platinum = hsla(0., 0., 0.93, 1.0);
                apply_shared_semantic(&mut t.colors, true);
                apply_dark_surfaces(&mut t.colors, 240. / 360., 0.02, 0.045, platinum, hsla(0., 0., 0.07, 1.0));
                t.colors.progress_bar = hsla(214. / 360., 0.82, 0.66, 1.0);
                t.colors.chart_1 = hsla(0., 0., 0.88, 1.0);
                t.colors.chart_2 = hsla(214. / 360., 0.78, 0.62, 1.0);
            }
            ThemePreset::FluentLight | ThemePreset::System => {
                // Nordic Daylight: architectural off-white + pure white elevated cards + Coral-Crimson
                let crimson = hsla(353. / 360., 0.71, 0.43, 1.0);
                apply_shared_semantic(&mut t.colors, false);
                let c = &mut t.colors;
                c.background = hsla(240. / 360., 0.08, 0.955, 1.0);
                c.sidebar = hsla(240. / 360., 0.07, 0.935, 1.0);
                c.title_bar = hsla(240. / 360., 0.08, 0.955, 1.0);
                c.secondary = hsla(0., 0., 1.0, 1.0);
                c.secondary_hover = hsla(240. / 360., 0.06, 0.96, 1.0);
                c.secondary_active = hsla(240. / 360., 0.06, 0.92, 1.0);
                c.muted = hsla(240. / 360., 0.07, 0.92, 1.0);
                c.popover = hsla(0., 0., 1.0, 0.99);
                c.tab_bar = hsla(240. / 360., 0.06, 0.915, 1.0);
                c.tab_bar_segmented = hsla(240. / 360., 0.06, 0.905, 1.0);
                c.tab_active = hsla(0., 0., 1.0, 1.0);
                c.border = hsla(240. / 360., 0.07, 0.84, 1.0);
                c.input = hsla(240. / 360., 0.07, 0.80, 1.0);
                c.sidebar_border = hsla(240. / 360., 0.06, 0.86, 1.0);
                c.title_bar_border = hsla(240. / 360., 0.06, 0.86, 1.0);
                c.sidebar_accent = hsla(240. / 360., 0.06, 0.88, 1.0);
                c.list = c.secondary;
                c.list_head = hsla(240. / 360., 0.06, 0.95, 1.0);
                c.list_even = hsla(240. / 360., 0.04, 0.98, 1.0);
                c.list_hover = hsla(240. / 360., 0.06, 0.94, 1.0);
                c.table = c.secondary;
                c.table_head = hsla(240. / 360., 0.06, 0.955, 1.0);
                c.table_even = hsla(240. / 360., 0.04, 0.985, 1.0);
                c.table_hover = hsla(240. / 360., 0.06, 0.94, 1.0);
                c.table_row_border = hsla(240. / 360., 0.05, 0.89, 1.0);
                c.primary = crimson;
                c.primary_hover = crimson.opacity(0.90);
                c.primary_foreground = hsla(0., 0., 1.0, 1.0);
                c.button = hsla(240. / 360., 0.06, 0.91, 1.0);
                c.button_hover = hsla(240. / 360., 0.06, 0.86, 1.0);
                c.button_active = hsla(240. / 360., 0.06, 0.82, 1.0);
                c.button_secondary = hsla(240. / 360., 0.06, 0.91, 1.0);
                c.button_secondary_hover = hsla(240. / 360., 0.06, 0.86, 1.0);
                c.button_primary = crimson;
                c.button_primary_hover = crimson.opacity(0.90);
                c.button_primary_foreground = hsla(0., 0., 1.0, 1.0);
                c.ring = crimson.opacity(0.45);
                c.progress_bar = crimson;
                c.chart_1 = crimson;
                c.chart_2 = hsla(216. / 360., 0.78, 0.52, 1.0);
                c.chart_grid = hsla(240. / 360., 0.06, 0.78, 0.42);
                c.switch = hsla(240. / 360., 0.06, 0.81, 1.0);
                c.switch_thumb = hsla(0., 0., 1.0, 1.0);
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

pub fn preset_swatches() -> [(ThemePreset, &'static str, &'static str, [u32; 3]); 7] {
    [
        (ThemePreset::ObsidianDither, "Obsidian Ember", "Warm carbon · Coral rose", [0x0D0D10, 0x18181D, 0xFF6363]),
        (ThemePreset::CyberHud, "Midnight Amethyst", "Deep violet · Electric iris", [0x0D0C12, 0x171522, 0x9E77F5]),
        (ThemePreset::AuroraTeal, "Aurora Teal", "Abyssal teal · Mint flux", [0x0A1214, 0x122024, 0x38D39F]),
        (ThemePreset::CobaltDusk, "Cobalt Dusk", "Midnight indigo · Cerulean", [0x0B101A, 0x141C2B, 0x5CA4FF]),
        (ThemePreset::FluentDark, "Carbon Monolith", "Matte graphite · Platinum", [0x0B0B0D, 0x141417, 0xEAEAEC]),
        (ThemePreset::FluentLight, "Nordic Daylight", "Porcelain paper · Crimson", [0xF5F5F7, 0xFFFFFF, 0xE5484D]),
        (ThemePreset::System, "System Adaptive", "Follows Windows appearance", [0x111114, 0xFFFFFF, 0xFF6363]),
    ]
}
