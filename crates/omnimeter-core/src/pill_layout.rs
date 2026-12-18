//! Shared Pill geometry, optical typography scale, normalized Bezier sparklines,
//! semantic chip formatting, and brand palette constants so Windows Agent Pills
//! and Studio's Pill Designer preview render 1:1 identically.

use crate::config::{
    Config, CustomTheme, MeterLayout, MetricChip, PillGrouping, PillShape, PillSpacing, ThemePreset,
};
use crate::fonts::resolve_font_families;
use crate::format;
use crate::heat;

/// Canonical OmniMeter brand mark palette (Obsidian Carbon + Coral Rose).
pub const BRAND_BG_RGB: [u8; 3] = [17, 17, 21];
pub const BRAND_BORDER_RGB: [u8; 3] = [50, 50, 62];
pub const BRAND_CORAL_RGB: [u8; 3] = [255, 99, 99];
pub const BRAND_INK_RGB: [u8; 3] = [248, 248, 252];

/// Minimum sparkline auto-scale peak (32 KB/s) so idle keepalive packets stay calm.
pub const SPARK_MIN_PEAK_BPS: f32 = 32.0 * 1024.0;
/// Maximum recent telemetry samples rendered inside the pill sparkline.
pub const SPARK_SAMPLE_COUNT: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillPalette {
    pub effective_dark: bool,
    pub bg: [u8; 3],
    pub bg_alpha: f32,
    pub border: [u8; 3],
    pub border_alpha: f32,
    pub ink: [u8; 3],
    pub muted: [u8; 3],
    pub divider: [u8; 3],
    pub divider_alpha: f32,
    pub track: [u8; 3],
    pub track_alpha: f32,
    pub down_accent: [u8; 3],
    pub up_accent: [u8; 3],
    pub cpu_accent: [u8; 3],
    pub ram_accent: [u8; 3],
    pub gpu_accent: [u8; 3],
    pub bat_accent: [u8; 3],
    pub ok_dot: [u8; 3],
    pub warn_dot: [u8; 3],
    pub crit_dot: [u8; 3],
}

fn clamp_custom_pill_accent(rgb: u32, dark: bool) -> [u8; 3] {
    let (_, _, l) = CustomTheme::rgb_to_hsl(rgb);
    let clamped = if dark && l < 0.36 {
        let (h, s, _) = CustomTheme::rgb_to_hsl(rgb);
        CustomTheme::hsl_to_rgb(h, s.clamp(0.45, 0.92), 0.56)
    } else if !dark && l > 0.62 {
        let (h, s, _) = CustomTheme::rgb_to_hsl(rgb);
        CustomTheme::hsl_to_rgb(h, s.clamp(0.45, 0.92), 0.42)
    } else {
        rgb
    };
    let (r, g, b) = CustomTheme::rgb_components(clamped);
    [r, g, b]
}

fn clamp_custom_pill_surface(rgb: u32, dark: bool) -> [u8; 3] {
    let (h, s, _) = CustomTheme::rgb_to_hsl(rgb);
    let target = CustomTheme::hsl_to_rgb(
        h,
        if dark { s.min(0.32) } else { s.min(0.22) },
        if dark { 0.075 } else { 0.96 },
    );
    let (r, g, b) = CustomTheme::rgb_components(target);
    [r, g, b]
}

fn adapt_accent_for_surface(rgb: [u8; 3], dark_surface: bool) -> [u8; 3] {
    let packed = ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32);
    let (h, s, l) = CustomTheme::rgb_to_hsl(packed);
    let target_l = if dark_surface && l < 0.50 {
        0.60
    } else if !dark_surface && l > 0.46 {
        0.38
    } else {
        return rgb;
    };
    let next_s = if s < 0.08 { s } else { s.clamp(0.45, 0.90) };
    let (r, g, b) = CustomTheme::rgb_components(CustomTheme::hsl_to_rgb(h, next_s, target_l));
    [r, g, b]
}

/// Returns harmonized surface, typography, and semantic accent colors for the Pill,
/// synced with the selected Studio/HUD `ThemePreset` and `CustomTheme`.
pub fn palette_for_config(cfg: &Config, dark: bool, hover: f32, floating: bool) -> PillPalette {
    palette_for_theme_with(cfg.theme, cfg.custom_theme, dark, hover, floating)
}

/// Returns harmonized surface, typography, and semantic accent colors for the Pill,
/// synced with the selected Studio/HUD `ThemePreset` (in Floating mode and hover chrome).
pub fn palette_for_theme(
    theme: ThemePreset,
    dark: bool,
    hover: f32,
    floating: bool,
) -> PillPalette {
    palette_for_theme_with(theme, CustomTheme::default(), dark, hover, floating)
}

/// Resolves a pill palette for `theme`, reading `custom` when `theme == ThemePreset::Custom`.
pub fn palette_for_theme_with(
    theme: ThemePreset,
    custom: CustomTheme,
    dark: bool,
    hover: f32,
    floating: bool,
) -> PillPalette {
    let custom = custom.sanitized();
    let resolved = match theme {
        ThemePreset::System => {
            if dark {
                ThemePreset::ObsidianDither
            } else {
                ThemePreset::FluentLight
            }
        }
        other => other,
    };
    let native_dark = theme.is_dark_with(dark, custom.dark);
    let effective_dark = if floating { native_dark } else { dark };
    let t = hover.clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);

    let (float_bg, _border_tint, down_a, up_a, cpu_a, ram_a, gpu_a) = match resolved {
        ThemePreset::ObsidianDither => (
            [17, 17, 22],
            [255, 110, 110],
            [255, 99, 99],
            [82, 198, 158],
            [255, 99, 99],
            [82, 198, 158],
            [245, 168, 54],
        ),
        ThemePreset::CyberHud => (
            [18, 16, 30],
            [162, 134, 255],
            [168, 134, 255],
            [92, 206, 248],
            [168, 134, 255],
            [92, 206, 248],
            [245, 168, 54],
        ),
        ThemePreset::AuroraTeal => (
            [12, 22, 25],
            [72, 224, 176],
            [72, 224, 176],
            [74, 212, 232],
            [72, 224, 176],
            [74, 212, 232],
            [245, 184, 72],
        ),
        ThemePreset::CobaltDusk => (
            [13, 19, 32],
            [102, 168, 255],
            [102, 168, 255],
            [78, 214, 178],
            [102, 168, 255],
            [78, 214, 178],
            [245, 168, 54],
        ),
        ThemePreset::FluentDark => (
            [17, 17, 19],
            [230, 230, 238],
            [236, 236, 244],
            [118, 184, 255],
            [236, 236, 244],
            [118, 184, 255],
            [235, 172, 72],
        ),
        ThemePreset::SolarAmber => (
            [17, 15, 12],
            [245, 166, 35],
            [245, 166, 35],
            [56, 189, 248],
            [245, 166, 35],
            [56, 189, 248],
            [251, 113, 133],
        ),
        ThemePreset::CrimsonNoir => (
            [19, 13, 16],
            [251, 55, 104],
            [251, 55, 104],
            [96, 165, 250],
            [251, 55, 104],
            [96, 165, 250],
            [245, 178, 64],
        ),
        ThemePreset::ForestMoss => (
            [12, 20, 16],
            [52, 211, 153],
            [52, 211, 153],
            [251, 191, 36],
            [52, 211, 153],
            [251, 191, 36],
            [74, 212, 232],
        ),
        ThemePreset::GlacierMist => (
            [238, 242, 248],
            [37, 99, 235],
            [37, 99, 235],
            [13, 148, 136],
            [37, 99, 235],
            [13, 148, 136],
            [194, 118, 8],
        ),
        ThemePreset::Custom => {
            let bg = clamp_custom_pill_surface(custom.surface_rgb, effective_dark);
            let a1 = clamp_custom_pill_accent(custom.accent_rgb, effective_dark);
            let a2 = clamp_custom_pill_accent(custom.secondary_rgb, effective_dark);
            let a3 = if effective_dark {
                [245, 168, 54]
            } else {
                [194, 118, 8]
            };
            (bg, a1, a1, a2, a1, a2, a3)
        }
        ThemePreset::FluentLight | ThemePreset::System => (
            [250, 250, 253],
            [20, 22, 28],
            [216, 56, 56],
            [18, 136, 98],
            [216, 56, 56],
            [18, 136, 98],
            [194, 118, 8],
        ),
    };

    let (down_a, up_a, cpu_a, ram_a, gpu_a) = if native_dark != effective_dark {
        (
            adapt_accent_for_surface(down_a, effective_dark),
            adapt_accent_for_surface(up_a, effective_dark),
            adapt_accent_for_surface(cpu_a, effective_dark),
            adapt_accent_for_surface(ram_a, effective_dark),
            adapt_accent_for_surface(gpu_a, effective_dark),
        )
    } else {
        (down_a, up_a, cpu_a, ram_a, gpu_a)
    };

    if effective_dark {
        PillPalette {
            effective_dark: true,
            bg: if floating { float_bg } else { [255, 255, 255] },
            bg_alpha: if floating { 0.95 } else { 0.085 * smooth },
            border: [255, 255, 255],
            border_alpha: if floating {
                0.085 + 0.065 * smooth
            } else {
                0.12 * smooth
            },
            ink: [246, 246, 250],
            muted: [148, 152, 166],
            divider: [255, 255, 255],
            divider_alpha: 0.11,
            track: [255, 255, 255],
            track_alpha: 0.13,
            down_accent: down_a,
            up_accent: up_a,
            cpu_accent: cpu_a,
            ram_accent: ram_a,
            gpu_accent: gpu_a,
            bat_accent: up_a,
            ok_dot: [82, 198, 158],
            warn_dot: [245, 168, 54],
            crit_dot: [255, 99, 99],
        }
    } else {
        PillPalette {
            effective_dark: false,
            bg: if floating { float_bg } else { [0, 0, 0] },
            bg_alpha: if floating { 0.96 } else { 0.06 * smooth },
            border: [0, 0, 0],
            border_alpha: if floating {
                0.075 + 0.055 * smooth
            } else {
                0.09 * smooth
            },
            ink: [20, 22, 26],
            muted: [92, 96, 110],
            divider: [0, 0, 0],
            divider_alpha: 0.11,
            track: [0, 0, 0],
            track_alpha: 0.11,
            down_accent: down_a,
            up_accent: up_a,
            cpu_accent: cpu_a,
            ram_accent: ram_a,
            gpu_accent: gpu_a,
            bat_accent: up_a,
            ok_dot: [18, 136, 98],
            warn_dot: [194, 118, 8],
            crit_dot: [216, 56, 56],
        }
    }
}

/// Returns harmonized surface, typography, and semantic accent colors for the Pill.
pub fn palette(dark: bool, hover: f32, floating: bool) -> PillPalette {
    palette_for_theme(ThemePreset::ObsidianDither, dark, hover, floating)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipSlot {
    pub chip: MetricChip,
    pub x: f32,
    pub width: f32,
    pub net_val_w: f32,
    pub net_unit_w: f32,
    pub net_spark_x: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PillMetrics {
    pub inline: bool,
    pub floating: bool,
    pub dense: bool,
    pub single_chip: bool,
    pub label_family: &'static str,
    pub value_family: &'static str,
    pub width: f32,
    pub height: f32,
    pub capsule_x: f32,
    pub capsule_y: f32,
    pub capsule_w: f32,
    pub capsule_h: f32,
    pub corner_radius: f32,
    pub pad_h: f32,
    pub sep_w: f32,
    pub sep_inset_v: f32,
    pub arrow_w: f32,
    pub spark_w: f32,
    pub spark_h: f32,
    pub val_pt: f32,
    pub unit_pt: f32,
    pub label_pt: f32,
    pub inline_val_pt: f32,
    pub inline_label_pt: f32,
    pub inline_unit_pt: f32,
    pub chips: Vec<ChipSlot>,
}

/// Vertical placement inside a stacked metric badge (`capsule_y`-relative DIPs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackedBadgeLayout {
    pub lbl_y: f32,
    pub lbl_h: f32,
    pub val_y: f32,
    pub val_h: f32,
    pub bar_y: f32,
    pub bar_h: f32,
}

impl PillMetrics {
    /// Returns balanced vertical bands for stacked stat chips (`has_bar` vs barless),
    /// shared 1:1 between Windows Agent rendering and Studio Pill Preview.
    pub fn stacked_badge_layout(&self, has_bar: bool) -> StackedBadgeLayout {
        let ch = self.capsule_h.max(16.0);
        let lbl_h = (self.label_pt * 1.24).min((ch * 0.34).max(6.5));
        let bar_h = (ch * 0.062).clamp(1.8, 2.5);
        let pad_v = (ch * 0.082).clamp(1.4, 3.8);

        if has_bar {
            let lbl_y = pad_v;
            let lbl_bottom = lbl_y + lbl_h;
            let bar_y = (ch - pad_v - bar_h - 0.5).max(lbl_bottom + 2.0);
            let avail = (bar_y - lbl_bottom).max(6.0);
            let val_h = (self.val_pt * 1.28).min((avail - 0.8).max(6.0));
            let val_y = lbl_bottom + ((avail - val_h) * 0.5).max(0.4) - 0.25;
            StackedBadgeLayout {
                lbl_y,
                lbl_h,
                val_y,
                val_h,
                bar_y,
                bar_h,
            }
        } else {
            let gap = (ch * 0.072).clamp(1.2, 3.2);
            let max_val_h = (ch - lbl_h - pad_v * 2.0 - gap).max(6.0);
            let val_h = (self.val_pt * 1.28).min(max_val_h);
            let group_h = lbl_h + gap + val_h;
            let lbl_y = ((ch - group_h) * 0.5).max(pad_v);
            let val_y = lbl_y + lbl_h + gap;
            StackedBadgeLayout {
                lbl_y,
                lbl_h,
                val_y,
                val_h,
                bar_y: ch - pad_v - bar_h,
                bar_h,
            }
        }
    }
}
pub const STACKED_VAL_UNIT_GAP: f32 = 3.0;
pub const STACKED_SPARK_GAP: f32 = 6.0;
pub const INLINE_VAL_UNIT_GAP: f32 = 2.0;
pub const INLINE_PAIR_GAP: f32 = 5.0;
pub const INLINE_SPARK_GAP: f32 = 5.0;

fn inline_net_metrics(fs: f32) -> (f32, f32) {
    let inline_val_pt = (fs * 0.94).max(8.8);
    let inline_unit_pt = (fs * 0.76).max(8.0);
    let val_w = (inline_val_pt * 2.45).max(22.0);
    let unit_w = (inline_unit_pt * 3.55).max(30.0);
    (val_w, unit_w)
}

fn stacked_net_metrics(fs: f32) -> (f32, f32) {
    let val_pt = fs;
    let unit_pt = (fs * 0.76).max(8.0);
    let val_w = (val_pt * 2.55).max(22.5);
    let unit_w = (unit_pt * 3.15).max(26.5);
    (val_w, unit_w)
}

/// Computes uniform chip width in DIPs from `Config` only (never jitters with live values).
pub fn chip_width(cfg: &Config, chip: MetricChip, dense: bool, single_chip: bool) -> f32 {
    let fs = cfg.font_size.clamp(8.5, 16.0);
    let arrow_w = if cfg.show_arrows { 10.0 } else { 0.0 };
    let spark_w = if cfg.layout == MeterLayout::Inline {
        if dense {
            24.0
        } else {
            28.0
        }
    } else if dense {
        28.0
    } else {
        34.0
    };

    if cfg.layout == MeterLayout::Inline {
        let (val_w, unit_w) = inline_net_metrics(fs);
        let pair_w = arrow_w + val_w + INLINE_VAL_UNIT_GAP + unit_w;
        return match chip {
            MetricChip::Net => {
                pair_w * 2.0
                    + INLINE_PAIR_GAP
                    + if cfg.show_sparkline_in_taskbar {
                        INLINE_SPARK_GAP + spark_w
                    } else {
                        0.0
                    }
            }
            MetricChip::Ping => (fs * 5.6).max(58.0),
            MetricChip::Cpu | MetricChip::Gpu => (fs * 4.8).max(48.0),
            MetricChip::Ram | MetricChip::Battery => (fs * 4.8).max(49.0),
            MetricChip::Disk => (fs * 6.5).max(70.0),
            MetricChip::Focus => (fs * 5.4).max(56.0),
        };
    }

    let (val_w, unit_w) = stacked_net_metrics(fs);
    match chip {
        MetricChip::Net => {
            arrow_w
                + val_w
                + STACKED_VAL_UNIT_GAP
                + unit_w
                + if cfg.show_sparkline_in_taskbar {
                    STACKED_SPARK_GAP + spark_w
                } else {
                    0.0
                }
        }
        MetricChip::Ping => {
            if single_chip {
                fs * 3.90
            } else if dense {
                fs * 3.75
            } else {
                fs * 3.95
            }
        }
        MetricChip::Cpu | MetricChip::Gpu => {
            if cfg.show_temps_in_pill {
                if single_chip {
                    fs * 4.00
                } else if dense {
                    fs * 3.80
                } else {
                    fs * 4.05
                }
            } else if single_chip {
                fs * 3.40
            } else if dense {
                fs * 3.25
            } else {
                fs * 3.50
            }
        }
        MetricChip::Ram => {
            if single_chip {
                fs * 3.45
            } else if dense {
                fs * 3.30
            } else {
                fs * 3.55
            }
        }
        MetricChip::Battery => {
            if single_chip {
                fs * 3.45
            } else if dense {
                fs * 3.25
            } else {
                fs * 3.50
            }
        }
        MetricChip::Disk => {
            if single_chip {
                fs * 5.05
            } else if dense {
                fs * 4.80
            } else {
                fs * 5.05
            }
        }
        MetricChip::Focus => {
            if single_chip {
                fs * 4.05
            } else if dense {
                fs * 3.85
            } else {
                fs * 4.05
            }
        }
    }
}

pub fn separate_pill_gap(cfg: &Config) -> f32 {
    match cfg.pill_appearance.spacing {
        PillSpacing::Compact => 4.0,
        PillSpacing::Balanced => 6.0,
        PillSpacing::Spacious => 10.0,
    }
}

impl PillMetrics {
    /// Computes complete 1:1 DIP geometry for any chip slice (`Unified` or `Separate` micro-pill).
    pub fn compute(
        cfg: &Config,
        chips: &[MetricChip],
        floating: bool,
        explicit_h_dip: Option<f32>,
    ) -> Self {
        let fs = if cfg.font_size.is_finite() {
            cfg.font_size.clamp(8.5, 16.0)
        } else {
            10.5
        };
        let inline = cfg.layout == MeterLayout::Inline;
        let effective_chips: &[MetricChip] = if chips.is_empty() {
            &[MetricChip::Net]
        } else {
            chips
        };
        let n = effective_chips.len();
        let single_chip = n == 1;
        let dense = n >= 4;
        let (label_family, value_family) = resolve_font_families(&cfg.font);

        let pad_h = if inline {
            if single_chip {
                if floating {
                    13.5
                } else {
                    11.0
                }
            } else if dense {
                12.0
            } else if floating {
                14.5
            } else {
                12.0
            }
        } else if single_chip {
            if floating {
                14.0
            } else {
                11.0
            }
        } else if dense {
            12.0
        } else if floating {
            14.5
        } else {
            12.0
        };

        let spacing = match cfg.pill_appearance.spacing {
            PillSpacing::Compact => -4.0,
            PillSpacing::Balanced => 0.0,
            PillSpacing::Spacious => 4.0,
        };
        let pad_h = pad_h + spacing;
        let sep_w = if dense { 10.0 } else { 12.0 } + spacing;
        // Reserve room for the strongest shadow so a style change only repaints the surface.
        let shadow_pad = if floating {
            f32::from(crate::config::PillShadow::Medium.style().0)
        } else {
            0.0
        };
        let arrow_w = if cfg.show_arrows { 10.0 } else { 0.0 };
        let spark_w = if inline {
            if dense {
                24.0
            } else {
                28.0
            }
        } else if dense {
            28.0
        } else {
            34.0
        };

        let base_capsule_h = if inline {
            (fs * 2.40).clamp(25.0, 34.0)
        } else {
            (fs * 3.50).clamp(36.0, 50.0)
        };
        let pad_v = if floating {
            if inline {
                2.5
            } else {
                3.0
            }
        } else {
            3.0
        };
        let default_h = base_capsule_h + if floating { pad_v * 2.0 } else { 4.0 };
        let height = explicit_h_dip.map_or(default_h + shadow_pad * 2.0, |h| h.max(22.0));
        let capsule_h = base_capsule_h
            .min((height - shadow_pad * 2.0 - if floating { pad_v * 2.0 } else { 4.0 }).max(18.0));
        let capsule_y = ((height - capsule_h) * 0.5).max(1.0);
        let radius: f32 = match (cfg.pill_grouping, inline) {
            (PillGrouping::Unified, true) => 7.0,
            (PillGrouping::Unified, false) => 9.0,
            (PillGrouping::Separate, true) => 9.0,
            (PillGrouping::Separate, false) => 11.0,
        };
        let corner_radius = match cfg.pill_appearance.shape {
            PillShape::Rounded => radius.min(capsule_h * 0.4),
            PillShape::Capsule => capsule_h * 0.5,
            PillShape::Custom => f32::from(cfg.pill_appearance.radius).min(capsule_h * 0.5),
        };

        let (net_val_w, net_unit_w) = if inline {
            inline_net_metrics(fs)
        } else {
            stacked_net_metrics(fs)
        };
        let mut slots = Vec::with_capacity(n);
        let mut x = pad_h + shadow_pad;
        for (idx, &chip) in effective_chips.iter().enumerate() {
            let cw = chip_width(cfg, chip, dense, single_chip);
            let net_spark_x = if inline {
                x + (arrow_w + net_val_w + INLINE_VAL_UNIT_GAP + net_unit_w) * 2.0
                    + INLINE_PAIR_GAP
                    + INLINE_SPARK_GAP
            } else {
                x + arrow_w + net_val_w + STACKED_VAL_UNIT_GAP + net_unit_w + STACKED_SPARK_GAP
            };
            slots.push(ChipSlot {
                chip,
                x,
                width: cw,
                net_val_w,
                net_unit_w,
                net_spark_x,
            });
            x += cw;
            if idx + 1 < n {
                x += sep_w;
            }
        }
        let width = (x + pad_h + shadow_pad).max(40.0);

        Self {
            inline,
            floating,
            dense,
            single_chip,
            label_family,
            value_family,
            width,
            height,
            capsule_x: 1.0 + shadow_pad,
            capsule_y,
            capsule_w: (width - 2.0 - 2.0 * shadow_pad).max(20.0),
            capsule_h,
            corner_radius,
            pad_h,
            sep_w,
            sep_inset_v: (capsule_h * 0.24).max(5.5),
            arrow_w,
            spark_w,
            spark_h: if inline {
                (capsule_h - 8.0).max(9.0)
            } else {
                (capsule_h - 11.0).clamp(14.0, 24.0)
            },
            val_pt: fs,
            unit_pt: (fs * 0.76).max(8.0),
            label_pt: (fs * 0.70).max(7.6),
            inline_val_pt: (fs * 0.94).max(8.8),
            inline_label_pt: (fs * 0.70).max(7.6),
            inline_unit_pt: (fs * 0.76).max(8.0),
            chips: slots,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChipDisplay {
    pub label: &'static str,
    pub inline_label: &'static str,
    pub value: String,
    pub temp_text: Option<String>,
    pub value_rgb: [u8; 3],
    pub temp_rgb: Option<[u8; 3]>,
    pub bar_fraction: Option<f32>,
    pub accent_rgb: [u8; 3],
    pub status_dot_rgb: Option<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PillLiveValues {
    pub ping_ms: f32,
    pub cpu_pct: f32,
    pub cpu_temp_c: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub gpu_pct: f32,
    pub gpu_temp_c: f32,
    pub disk_bps: f32,
    pub battery_pct: f32,
    pub fps: f32,
    pub screen_secs: u64,
    pub focus_active: bool,
    pub focus_remaining_secs: u32,
    pub focus_total_secs: u32,
    pub daily_screen_limit_secs: u64,
    pub tracking_paused: bool,
}

/// Produces identical chip text, bar progress, and semantic colors for Agent and Studio Preview.
pub fn chip_display(
    chip: MetricChip,
    cfg: &Config,
    live: &PillLiveValues,
    pal: &PillPalette,
    dark: bool,
) -> ChipDisplay {
    let ramp = heat::ramp(dark);
    match chip {
        MetricChip::Net => ChipDisplay {
            label: "NET",
            inline_label: "NET",
            value: String::new(),
            temp_text: None,
            value_rgb: pal.ink,
            temp_rgb: None,
            bar_fraction: None,
            accent_rgb: pal.down_accent,
            status_dot_rgb: None,
        },
        MetricChip::Ping => {
            let dot = if !live.ping_ms.is_finite() {
                pal.muted
            } else if live.ping_ms >= cfg.alerts.high_ping_ms.min(110.0) {
                pal.crit_dot
            } else if live.ping_ms >= 45.0 {
                pal.warn_dot
            } else {
                pal.ok_dot
            };
            let sev = heat::severity(
                live.ping_ms,
                (cfg.alerts.high_ping_ms * 0.7).max(45.0),
                cfg.alerts.high_ping_ms,
            );
            let val_col = heat::severity_color(sev, pal.ink, dark);
            let value = if live.ping_ms.is_finite() && live.ping_ms >= 0.0 {
                format!("{:.0}ms", live.ping_ms)
            } else {
                "—".into()
            };
            ChipDisplay {
                label: "PING",
                inline_label: "RTT",
                value,
                temp_text: None,
                value_rgb: val_col,
                temp_rgb: None,
                bar_fraction: None,
                accent_rgb: dot,
                status_dot_rgb: Some(dot),
            }
        }
        MetricChip::Cpu => {
            let load_sev = heat::severity(
                live.cpu_pct,
                cfg.metric_thresholds.cpu_warn_pct,
                cfg.metric_thresholds.cpu_hot_pct,
            );
            let temp_sev = heat::severity(
                live.cpu_temp_c,
                cfg.alerts.cpu_temp_c * 0.88,
                cfg.alerts.cpu_temp_c,
            );
            let sev = load_sev.max(temp_sev);
            let val_col = heat::severity_color(sev, pal.ink, dark);
            let bar_col = heat::severity_color(sev, pal.cpu_accent, dark);
            let show_temp = cfg.show_temps_in_pill && live.cpu_temp_c > 0.0;
            ChipDisplay {
                label: "CPU",
                inline_label: "CPU",
                value: if live.cpu_pct.is_finite() && live.cpu_pct >= 0.0 {
                    format!("{:.0}%", live.cpu_pct.clamp(0.0, 100.0))
                } else {
                    "—".into()
                },
                temp_text: show_temp.then(|| format!("{:.0}°", live.cpu_temp_c)),
                value_rgb: val_col,
                temp_rgb: show_temp.then(|| heat::temp_color(live.cpu_temp_c, dark)),
                bar_fraction: live
                    .cpu_pct
                    .is_finite()
                    .then_some((live.cpu_pct / 100.0).clamp(0.0, 1.0)),
                accent_rgb: bar_col,
                status_dot_rgb: None,
            }
        }
        MetricChip::Ram => {
            let used_val = if live.ram_used_bytes > 0 {
                format::gigabytes_value(live.ram_used_bytes, cfg.limits.decimal_gb) as f32
            } else {
                live.ram_used_gb
            };
            let total_val = if live.ram_total_bytes > 0 {
                format::gigabytes_value(live.ram_total_bytes, cfg.limits.decimal_gb) as f32
            } else {
                live.ram_total_gb
            };
            let valid_ram = used_val.is_finite() && total_val.is_finite() && total_val > 0.0;
            let pct = if valid_ram {
                (used_val / total_val) * 100.0
            } else {
                f32::NAN
            };
            let sev = if pct.is_finite() {
                heat::severity(
                    pct,
                    cfg.metric_thresholds.ram_warn_pct,
                    cfg.metric_thresholds.ram_hot_pct,
                )
            } else {
                heat::Severity::Normal
            };
            let val_col = heat::severity_color(sev, pal.ink, dark);
            let bar_col = heat::severity_color(sev, pal.ram_accent, dark);
            let unit_suffix = if cfg.limits.decimal_gb { "G" } else { "Gi" };
            ChipDisplay {
                label: "RAM",
                inline_label: "RAM",
                value: if valid_ram {
                    format!("{used_val:.1}{unit_suffix}")
                } else {
                    "—".into()
                },
                temp_text: None,
                value_rgb: val_col,
                temp_rgb: None,
                bar_fraction: pct.is_finite().then_some((pct / 100.0).clamp(0.0, 1.0)),
                accent_rgb: bar_col,
                status_dot_rgb: None,
            }
        }
        MetricChip::Gpu => {
            let valid_gpu = live.gpu_pct.is_finite() && live.gpu_pct >= 0.0;
            let temp_sev = heat::severity(
                live.gpu_temp_c,
                cfg.alerts.gpu_temp_c * 0.88,
                cfg.alerts.gpu_temp_c,
            );
            let load_sev = if valid_gpu {
                heat::severity(
                    live.gpu_pct,
                    cfg.metric_thresholds.gpu_warn_pct,
                    cfg.metric_thresholds.gpu_hot_pct,
                )
            } else {
                heat::Severity::Normal
            };
            let sev = temp_sev.max(load_sev);
            let val_col = heat::severity_color(sev, pal.ink, dark);
            let bar_col = heat::severity_color(sev, pal.gpu_accent, dark);
            let show_temp =
                cfg.show_temps_in_pill && live.gpu_temp_c.is_finite() && live.gpu_temp_c > 0.0;
            ChipDisplay {
                label: "GPU",
                inline_label: "GPU",
                value: if valid_gpu {
                    format!("{:.0}%", live.gpu_pct)
                } else {
                    "—".into()
                },
                temp_text: show_temp.then(|| format!("{:.0}°", live.gpu_temp_c)),
                value_rgb: val_col,
                temp_rgb: show_temp.then(|| heat::temp_color(live.gpu_temp_c, dark)),
                bar_fraction: valid_gpu.then_some((live.gpu_pct / 100.0).clamp(0.0, 1.0)),
                accent_rgb: bar_col,
                status_dot_rgb: None,
            }
        }
        MetricChip::Disk => {
            let valid_disk = live.disk_bps.is_finite() && live.disk_bps >= 0.0;
            let sp = format::speed_with_base(
                if valid_disk {
                    live.disk_bps as f64
                } else {
                    0.0
                },
                crate::format::UnitMode::Bytes,
                cfg.decimals,
                cfg.limits.decimal_gb,
            );
            let unit_base = if cfg.limits.decimal_gb {
                1000.0 * 1000.0
            } else {
                1024.0 * 1024.0
            };
            let frac = if valid_disk {
                (live.disk_bps / (100.0 * unit_base)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ChipDisplay {
                label: "DISK",
                inline_label: "DSK",
                value: if valid_disk {
                    format!("{}{}", sp.value, sp.unit)
                } else {
                    "—".into()
                },
                temp_text: None,
                value_rgb: pal.ink,
                temp_rgb: None,
                bar_fraction: (valid_disk && live.disk_bps > 1024.0).then_some(frac),
                accent_rgb: pal.ram_accent,
                status_dot_rgb: None,
            }
        }
        MetricChip::Battery => {
            let low = live.battery_pct <= cfg.metric_thresholds.battery_low_pct;
            let val_col = if low { ramp.extreme } else { pal.ink };
            let bar_col = if low { ramp.extreme } else { pal.bat_accent };
            ChipDisplay {
                label: "BAT",
                inline_label: "BAT",
                value: if live.battery_pct.is_finite() {
                    format!("{:.0}%", live.battery_pct)
                } else {
                    "—".into()
                },
                temp_text: None,
                value_rgb: val_col,
                temp_rgb: None,
                bar_fraction: live
                    .battery_pct
                    .is_finite()
                    .then_some((live.battery_pct / 100.0).clamp(0.0, 1.0)),
                accent_rgb: bar_col,
                status_dot_rgb: None,
            }
        }
        MetricChip::Focus => {
            if live.focus_active {
                let frac = (live.focus_total_secs > 0).then(|| {
                    (1.0 - live.focus_remaining_secs as f32 / live.focus_total_secs as f32)
                        .clamp(0.0, 1.0)
                });
                ChipDisplay {
                    label: "FOCUS",
                    inline_label: "FCS",
                    value: format::countdown_secs(live.focus_remaining_secs),
                    temp_text: None,
                    value_rgb: pal.ink,
                    temp_rgb: None,
                    bar_fraction: frac,
                    accent_rgb: pal.ok_dot,
                    status_dot_rgb: Some(pal.ok_dot),
                }
            } else {
                let frac = (live.daily_screen_limit_secs > 0).then(|| {
                    (live.screen_secs as f32 / live.daily_screen_limit_secs as f32).clamp(0.0, 1.0)
                });
                let sev = frac.map_or(heat::Severity::Normal, |f| {
                    if f >= 1.0 {
                        heat::Severity::Critical
                    } else if f >= 0.8 {
                        heat::Severity::Warning
                    } else {
                        heat::Severity::Normal
                    }
                });
                let dot = if live.tracking_paused {
                    Some(pal.muted)
                } else if frac.is_some_and(|f| f >= 1.0) {
                    Some(pal.crit_dot)
                } else {
                    None
                };
                ChipDisplay {
                    label: "TIME",
                    inline_label: "TM",
                    value: if live.tracking_paused {
                        "Paused".into()
                    } else {
                        format::duration_compact(live.screen_secs)
                    },
                    temp_text: None,
                    value_rgb: heat::severity_color(sev, pal.ink, dark),
                    temp_rgb: None,
                    bar_fraction: frac,
                    accent_rgb: heat::severity_color(sev, pal.up_accent, dark),
                    status_dot_rgb: dot,
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SparkPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SparkBezier {
    pub cp1: SparkPoint,
    pub cp2: SparkPoint,
    pub to: SparkPoint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SparkCurve {
    pub idle: bool,
    pub start: SparkPoint,
    pub segments: Vec<SparkBezier>,
    pub end_x: f32,
    pub baseline_y: f32,
}

/// Converts raw bytes/s telemetry samples into a smooth, bounded Catmull-Rom cubic Bezier curve.
/// Bridges isolated 1–2s sample misses while resetting cleanly across sustained outages (`>= 3` invalid ticks).
pub fn build_spark_curve(samples_bps: &[f32], sx: f32, sy: f32, sw: f32, sh: f32) -> SparkCurve {
    let baseline_y = sy + sh - 0.5;
    let take_n = samples_bps.len().min(SPARK_SAMPLE_COUNT);
    let raw_slice = &samples_bps[samples_bps.len().saturating_sub(take_n)..];
    let is_valid = |v: f32| v.is_finite() && v >= 0.0;

    // Only reset sparkline history after >= 3 consecutive missing samples (sleep/agent restart gap).
    let mut run = 0usize;
    let mut valid_start = 0usize;
    for (idx, &v) in raw_slice.iter().enumerate() {
        if !is_valid(v) {
            run += 1;
            if run >= 3 {
                valid_start = idx + 1;
            }
        } else {
            run = 0;
        }
    }
    let slice = &raw_slice[valid_start..];
    // Bridge isolated 1–2 tick NaNs using previous valid sample (or 0.0 if leading) so sparkline stays continuous.
    let mut bridged = Vec::with_capacity(slice.len());
    for (i, &v) in slice.iter().enumerate() {
        if is_valid(v) {
            bridged.push(v);
        } else {
            let prev = bridged.last().copied().filter(|x| x.is_finite());
            let next = slice[i + 1..].iter().copied().find(|&x| is_valid(x));
            let fill = match (prev, next) {
                (Some(a), Some(b)) => (a + b) * 0.5,
                (Some(a), None) => a,
                _ => 0.0,
            };
            bridged.push(fill);
        }
    }

    let step = sw / (SPARK_SAMPLE_COUNT - 1) as f32;
    let sw = step * bridged.len().saturating_sub(1) as f32;
    let sx = sx + step * (SPARK_SAMPLE_COUNT - bridged.len().max(1)) as f32;
    let peak = bridged
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .fold(0.0f32, f32::max);

    if bridged.len() < 2 || peak == 0.0 {
        return SparkCurve {
            idle: true,
            start: SparkPoint {
                x: sx,
                y: baseline_y,
            },
            segments: Vec::new(),
            end_x: sx + sw,
            baseline_y,
        };
    }

    let max_v = peak.max(SPARK_MIN_PEAK_BPS);
    let usable_h = (sh - 1.5).max(2.0);
    let pts: Vec<SparkPoint> = bridged
        .iter()
        .enumerate()
        .map(|(i, &val)| {
            let v = if val.is_finite() && val > 0.0 {
                val
            } else {
                0.0
            };
            let frac = (v / max_v).clamp(0.0, 1.0);
            SparkPoint {
                x: sx + i as f32 * step,
                y: (baseline_y - frac * usable_h).clamp(sy + 0.8, baseline_y),
            }
        })
        .collect();

    let mut segments = Vec::with_capacity(pts.len() - 1);
    for i in 0..pts.len() - 1 {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(pts.len() - 1)];
        let cp1 = SparkPoint {
            x: (p1.x + (p2.x - p0.x) / 6.0).clamp(p1.x, p2.x),
            y: (p1.y + (p2.y - p0.y) / 6.0).clamp(p1.y.min(p2.y), p1.y.max(p2.y)),
        };
        let cp2 = SparkPoint {
            x: (p2.x - (p3.x - p1.x) / 6.0).clamp(p1.x, p2.x),
            y: (p2.y - (p3.y - p1.y) / 6.0).clamp(p1.y.min(p2.y), p1.y.max(p2.y)),
        };
        segments.push(SparkBezier { cp1, cp2, to: p2 });
    }

    SparkCurve {
        idle: false,
        start: pts[0],
        segments,
        end_x: sx + sw,
        baseline_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_changes_width_but_shadow_keeps_pill_geometry_fixed() {
        let mut cfg = Config::default();
        let measure =
            |cfg: &Config, floating| PillMetrics::compute(cfg, &cfg.chips, floating, None);
        let balanced = measure(&cfg, false);
        cfg.pill_appearance.spacing = PillSpacing::Compact;
        let compact = measure(&cfg, false);
        assert!(compact.width < balanced.width);
        assert_eq!(compact.val_pt, balanced.val_pt);
        cfg.pill_appearance.shape = PillShape::Custom;
        cfg.pill_appearance.radius = 25;
        let shallow = PillMetrics::compute(&cfg, &cfg.chips, false, Some(22.0));
        assert_eq!(shallow.corner_radius, shallow.capsule_h / 2.0);
        let floating = measure(&cfg, true);
        let geometry = |m: &PillMetrics| {
            (
                m.width,
                m.height,
                m.capsule_x,
                m.capsule_y,
                m.capsule_w,
                m.capsule_h,
            )
        };
        use crate::config::PillShadow;
        for shadow in [PillShadow::Off, PillShadow::Subtle, PillShadow::Medium] {
            cfg.pill_appearance.shadow = shadow;
            assert_eq!(geometry(&floating), geometry(&measure(&cfg, true)));
            assert_eq!(geometry(&compact), geometry(&measure(&cfg, false)));
        }
    }

    #[test]
    fn equal_value_scale_and_spark_floor() {
        let cfg = Config::default();
        let m = PillMetrics::compute(&cfg, &cfg.chips, true, None);
        assert_eq!(m.val_pt, cfg.font_size);
        assert!(m.label_pt >= 7.6 && m.label_pt < m.val_pt);
        assert!(m.unit_pt >= 8.0 && m.unit_pt < m.val_pt);
        assert_eq!(m.chips.len(), 3);

        for fs in [8.5_f32, 10.5, 16.0] {
            let scaled_cfg = Config {
                font_size: fs,
                chips: vec![
                    MetricChip::Net,
                    MetricChip::Cpu,
                    MetricChip::Ram,
                    MetricChip::Focus,
                    MetricChip::Gpu,
                    MetricChip::Disk,
                    MetricChip::Battery,
                    MetricChip::Ping,
                ],
                ..Default::default()
            };
            let sm = PillMetrics::compute(&scaled_cfg, &scaled_cfg.chips, true, None);
            let with_bar = sm.stacked_badge_layout(true);
            assert!(with_bar.lbl_y > 0.0);
            assert!(with_bar.lbl_y + with_bar.lbl_h < with_bar.val_y);
            assert!(with_bar.val_y + with_bar.val_h < with_bar.bar_y);
            assert!(with_bar.bar_y + with_bar.bar_h < sm.capsule_h);

            let barless = sm.stacked_badge_layout(false);
            let top_pad = barless.lbl_y;
            let bot_pad = sm.capsule_h - (barless.val_y + barless.val_h);
            assert!(
                (top_pad - bot_pad).abs() < 0.05,
                "barless badge not centered vertically at {fs}pt: top={top_pad} bot={bot_pad}"
            );
            assert!(barless.lbl_y + barless.lbl_h < barless.val_y);

            if (fs - 10.5).abs() < 0.01 {
                // Disk slot must have room for 5-6 char values before divider in dense mode.
                assert!(
                    sm.chips[5].width >= 43.0,
                    "disk slot too narrow: {}",
                    sm.chips[5].width
                );
            }
        }
        let shallow = PillMetrics::compute(&cfg, &cfg.chips, false, Some(22.0));
        let shallow_bar = shallow.stacked_badge_layout(true);
        assert!(shallow_bar.bar_y + shallow_bar.bar_h <= shallow.capsule_h + 0.01);

        // Docked pills always match the Windows taskbar polarity transparently without an opposing box.
        let docked_obsidian_on_light =
            palette_for_theme(ThemePreset::ObsidianDither, false, 0.0, false);
        assert_eq!(docked_obsidian_on_light.bg_alpha, 0.0);
        assert!(!docked_obsidian_on_light.effective_dark);
        let docked_light_on_dark = palette_for_theme(ThemePreset::FluentLight, true, 0.0, false);
        assert_eq!(docked_light_on_dark.bg_alpha, 0.0);
        assert!(docked_light_on_dark.effective_dark);
        // Floating pills always preserve the app theme's own polarity and translucent card surface.
        let floating_obsidian_on_light =
            palette_for_theme(ThemePreset::ObsidianDither, false, 0.0, true);
        assert!(floating_obsidian_on_light.bg_alpha >= 0.90);
        assert!(floating_obsidian_on_light.effective_dark);
        let floating_light_on_dark = palette_for_theme(ThemePreset::FluentLight, true, 0.0, true);
        assert!(floating_light_on_dark.bg_alpha >= 0.90);
        assert!(!floating_light_on_dark.effective_dark);
        let docked_sys_on_light = palette_for_theme(ThemePreset::System, false, 0.0, false);
        assert_eq!(docked_sys_on_light.bg_alpha, 0.0);
        let docked_sys_on_dark = palette_for_theme(ThemePreset::System, true, 0.0, false);
        assert_eq!(docked_sys_on_dark.bg_alpha, 0.0);

        let idle = build_spark_curve(&[120.0, 240.0, 180.0], 0.0, 0.0, 34.0, 18.0);
        assert!(!idle.idle);
        // Sustained outage (>=3 NaNs) resets curve history cleanly.
        let outage = build_spark_curve(
            &[1024.0, f32::NAN, f32::NAN, f32::NAN, 0.0, 1024.0],
            0.0,
            0.0,
            34.0,
            18.0,
        );
        assert_eq!(outage.segments.len(), 1);
        assert_eq!((outage.start.x, outage.end_x), (32.0, 34.0));
        // Isolated 1-tick NaN preserves earlier sparkline samples instead of blanking 22s of history.
        let hiccup = build_spark_curve(&[1024.0, 2048.0, f32::NAN, 512.0], 0.0, 0.0, 34.0, 18.0);
        assert_eq!(hiccup.segments.len(), 3);

        // Disk chip always renders in bytes/sec even when network units are Mbps bits.
        let bits_cfg = Config {
            unit: crate::format::UnitMode::Bits,
            ..Default::default()
        };
        let disk_disp = chip_display(
            MetricChip::Disk,
            &bits_cfg,
            &PillLiveValues {
                disk_bps: 2_000_000.0,
                ..Default::default()
            },
            &palette_for_theme(ThemePreset::ObsidianDither, true, 0.0, false),
            true,
        );
        assert!(
            disk_disp.value.contains("B/s"),
            "expected Disk byte units, got {}",
            disk_disp.value
        );
        assert!(
            !disk_disp.value.contains("bps"),
            "disk must not use bits/sec: {}",
            disk_disp.value
        );

        let low_keepalive = build_spark_curve(&[0.0, 1024.0, 512.0, 1024.0], 0.0, 0.0, 34.0, 18.0);
        assert!(!low_keepalive.idle);
        // 1 KB/s against 32 KB/s floor stays calm near bottom (< 15% height) rather than spiking 100%
        let min_y = low_keepalive
            .segments
            .iter()
            .map(|s| s.to.y)
            .fold(f32::MAX, f32::min);
        assert!(
            min_y > 14.0,
            "expected calm ripple near baseline, got min_y={min_y}"
        );
    }

    #[test]
    fn inline_bits_small_font_no_overlap() {
        for fs in [8.5_f32, 10.5, 16.0] {
            let cfg = Config {
                font_size: fs,
                layout: MeterLayout::Inline,
                unit: crate::format::UnitMode::Bits,
                show_arrows: true,
                show_sparkline_in_taskbar: true,
                chips: vec![
                    MetricChip::Net,
                    MetricChip::Ping,
                    MetricChip::Cpu,
                    MetricChip::Ram,
                    MetricChip::Gpu,
                    MetricChip::Disk,
                    MetricChip::Battery,
                    MetricChip::Focus,
                ],
                ..Default::default()
            };
            let m = PillMetrics::compute(&cfg, &cfg.chips, true, None);
            let net = &m.chips[0];
            let text_end = net.x
                + (m.arrow_w + net.net_val_w + INLINE_VAL_UNIT_GAP + net.net_unit_w) * 2.0
                + INLINE_PAIR_GAP;
            assert!(
                net.net_spark_x >= text_end + INLINE_SPARK_GAP - 0.01,
                "sparkline overlaps inline Net text at {fs}pt: spark_x={} text_end={text_end}",
                net.net_spark_x
            );
            assert!(
                net.net_spark_x + m.spark_w <= net.x + net.width + 0.01,
                "sparkline overflows Net chip slot at {fs}pt"
            );
            assert!(
                net.net_unit_w >= 22.0,
                "unit_w too narrow for Mbps/Kbps: {}",
                net.net_unit_w
            );
            assert!(m.chips[1].width >= 54.0);
            assert!(m.chips[2].width >= 48.0);
            assert!(m.chips[3].width >= 49.0);
            assert!(m.chips[5].width >= 60.0);
        }
    }
}
