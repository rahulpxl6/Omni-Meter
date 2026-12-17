use super::DECIMAL_MB;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    System,
    ObsidianDither,
    CyberHud,
    AuroraTeal,
    CobaltDusk,
    FluentDark,
    SolarAmber,
    CrimsonNoir,
    ForestMoss,
    FluentLight,
    GlacierMist,
    Custom,
}

impl ThemePreset {
    pub const ALL: [Self; 12] = [
        Self::ObsidianDither,
        Self::CyberHud,
        Self::AuroraTeal,
        Self::CobaltDusk,
        Self::FluentDark,
        Self::SolarAmber,
        Self::CrimsonNoir,
        Self::ForestMoss,
        Self::FluentLight,
        Self::GlacierMist,
        Self::System,
        Self::Custom,
    ];

    /// Resolves whether the selected theme renders on a dark surface given OS taskbar appearance.
    pub fn is_dark(self, os_dark: bool) -> bool {
        self.is_dark_with(os_dark, true)
    }

    /// Resolves dark/light polarity including user-configured `CustomTheme::dark`.
    pub fn is_dark_with(self, os_dark: bool, custom_dark: bool) -> bool {
        match self {
            Self::FluentLight | Self::GlacierMist => false,
            Self::System => os_dark,
            Self::Custom => custom_dark,
            _ => true,
        }
    }
}

/// User-defined color theme synchronized across Studio, Agent Pill, and Gaming OSD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomTheme {
    pub dark: bool,
    pub accent_rgb: u32,
    pub secondary_rgb: u32,
    pub surface_rgb: u32,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self {
            dark: true,
            accent_rgb: 0x38BDF8,
            secondary_rgb: 0xF472B6,
            surface_rgb: 0x0E1218,
        }
    }
}

impl CustomTheme {
    pub const DARK_SURFACE_DEFAULT: u32 = 0x0E1218;
    pub const LIGHT_SURFACE_DEFAULT: u32 = 0xF3F6FA;

    /// Masks all RGB fields to valid 24-bit color values.
    pub fn sanitized(mut self) -> Self {
        self.accent_rgb &= 0x00FF_FFFF;
        self.secondary_rgb &= 0x00FF_FFFF;
        self.surface_rgb &= 0x00FF_FFFF;
        self
    }

    /// Returns the default base surface tint for dark or light mode.
    pub const fn default_surface(dark: bool) -> u32 {
        if dark {
            Self::DARK_SURFACE_DEFAULT
        } else {
            Self::LIGHT_SURFACE_DEFAULT
        }
    }

    /// Unpacks a `0xRRGGBB` value into `(r, g, b)` bytes.
    pub const fn rgb_components(rgb: u32) -> (u8, u8, u8) {
        (
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        )
    }

    /// Packs `(r, g, b)` bytes into `0xRRGGBB`.
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> u32 {
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    /// Formats a 24-bit color as `#RRGGBB`.
    pub fn format_hex(rgb: u32) -> String {
        format!("#{:06X}", rgb & 0x00FF_FFFF)
    }

    /// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, or `RGB` hex strings into `0xRRGGBB`.
    pub fn parse_hex(raw: &str) -> Option<u32> {
        let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
        match hex.len() {
            6 => u32::from_str_radix(hex, 16).ok().map(|v| v & 0x00FF_FFFF),
            3 => {
                let bytes = hex.as_bytes();
                let parse_nibble = |b: u8| -> Option<u32> {
                    let v = (b as char).to_digit(16)?;
                    Some((v << 4) | v)
                };
                let r = parse_nibble(bytes[0])?;
                let g = parse_nibble(bytes[1])?;
                let b = parse_nibble(bytes[2])?;
                Some((r << 16) | (g << 8) | b)
            }
            _ => None,
        }
    }

    /// Converts `0xRRGGBB` into `(hue_deg 0..360, saturation 0..1, lightness 0..1)`.
    pub fn rgb_to_hsl(rgb: u32) -> (f32, f32, f32) {
        let (r8, g8, b8) = Self::rgb_components(rgb);
        let (r, g, b) = (r8 as f32 / 255.0, g8 as f32 / 255.0, b8 as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d <= 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if (max - r).abs() <= 1e-5 {
            ((g - b) / d + if g < b { 6.0 } else { 0.0 }) * 60.0
        } else if (max - g).abs() <= 1e-5 {
            ((b - r) / d + 2.0) * 60.0
        } else {
            ((r - g) / d + 4.0) * 60.0
        };
        (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
    }

    /// Converts `(hue_deg, saturation 0..1, lightness 0..1)` into `0xRRGGBB`.
    pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> u32 {
        let h = (h.rem_euclid(360.0)) / 360.0;
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        if s <= 1e-5 {
            let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
            return Self::from_rgb(v, v, v);
        }
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let chan = |t: f32| -> u8 {
            let t = t.rem_euclid(1.0);
            let f = if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            };
            (f * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Self::from_rgb(chan(h + 1.0 / 3.0), chan(h), chan(h - 1.0 / 3.0))
    }

    /// Generates a legible, visually distinct secondary accent for chart & upload series.
    pub fn complementary_accent(accent_rgb: u32, dark: bool) -> u32 {
        let (h, s, _) = Self::rgb_to_hsl(accent_rgb);
        let target_h = (h + 145.0).rem_euclid(360.0);
        let target_s = if s < 0.15 { 0.72 } else { s.clamp(0.65, 0.90) };
        let target_l = if dark { 0.64 } else { 0.44 };
        Self::hsl_to_rgb(target_h, target_s, target_l)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heat {
    pub enabled: bool,
    pub busy: f64,
    pub heavy: f64,
    pub extreme: f64,
}

impl Default for Heat {
    fn default() -> Self {
        Self {
            enabled: true,
            busy: 1.0 * DECIMAL_MB,
            heavy: 10.0 * DECIMAL_MB,
            extreme: 40.0 * DECIMAL_MB,
        }
    }
}
