//! User configuration stored atomically in `%LOCALAPPDATA%\OmniMeter\config.json`.

use crate::format::{Decimals, UnitMode};
use omnimeter_ipc::instance_suffix;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub const DECIMAL_MB: f64 = 1_000_000.0;
pub const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Connection {
    /// Follow the active internet interface (IPv4 + IPv6 route probe, including VPN tunnels).
    Auto,
    /// Sum of all connected physical/tunnel interfaces (excluding loopback).
    All,
    /// Specific adapter identified by GUID.
    Adapter { id: String, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    TaskbarRight,
    TaskbarLeft,
    Floating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiMonitorMode {
    PrimaryOnly,
    AllTaskbars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterLayout {
    Stacked,
    Inline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillGrouping {
    #[default]
    Unified,
    Separate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillShape {
    #[default]
    Rounded,
    Capsule,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillSpacing {
    #[default]
    Compact,
    Balanced,
    Spacious,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillShadow {
    Off,
    #[default]
    Subtle,
    Medium,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdCorner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillClickAction {
    #[default]
    HudOnSingleStudioOnDouble,
    InstantHud,
    InstantStudio,
    CycleMetric,
}

impl PillShadow {
    pub fn style(self) -> (u8, f32) {
        match self {
            Self::Off => (0, 0.0),
            Self::Subtle => (4, 0.22),
            Self::Medium => (7, 0.36),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PillAppearance {
    pub shape: PillShape,
    pub radius: u8,
    pub spacing: PillSpacing,
    pub opacity: u8,
    pub border: bool,
    pub shadow: PillShadow,
}

impl Default for PillAppearance {
    fn default() -> Self {
        Self { shape: PillShape::Rounded, radius: 9, spacing: PillSpacing::Balanced,
            opacity: 100, border: true, shadow: PillShadow::Subtle }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteShortcut {
    #[default]
    CtrlAltSpace,
    CtrlShiftSpace,
    AltSpace,
    Off,
}

impl PaletteShortcut {
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAltSpace => "Ctrl+Alt+Space",
            Self::CtrlShiftSpace => "Ctrl+Shift+Space",
            Self::AltSpace => "Alt+Space",
            Self::Off => "Off",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteSizeMode {
    #[default]
    Compact,
    Classic,
    Custom,
}
impl PaletteSizeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Classic => "Classic",
            Self::Custom => "Custom",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Compact => Self::Classic,
            Self::Classic => Self::Custom,
            Self::Custom => Self::Compact,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdShortcut {
    #[default]
    CtrlAltO,
    CtrlShiftO,
    Off,
}

impl OsdShortcut {
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAltO => "Ctrl+Alt+O",
            Self::CtrlShiftO => "Ctrl+Shift+O",
            Self::Off => "Off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillProfilePreset {
    MinimalNet,
    DevWorkstation,
    GamerHud,
    BatterySaver,
}

impl PillProfilePreset {
    pub const ALL: [Self; 4] = [
        Self::MinimalNet,
        Self::DevWorkstation,
        Self::GamerHud,
        Self::BatterySaver,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MinimalNet => "Minimal Net",
            Self::DevWorkstation => "Dev Workstation",
            Self::GamerHud => "Gamer HUD",
            Self::BatterySaver => "Battery Saver",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::MinimalNet => "Throughput + ping inline pill with compact chrome.",
            Self::DevWorkstation => "Network, CPU, RAM & Disk with Obsidian styling.",
            Self::GamerHud => "High-contrast CyberHud pill with Gaming OSD active.",
            Self::BatterySaver => "Network, Battery & CPU with reduced animations.",
        }
    }

    pub fn apply(self, c: &mut Config) {
        match self {
            Self::MinimalNet => {
                c.chips = vec![MetricChip::Net, MetricChip::Ping];
                c.layout = MeterLayout::Inline;
                c.pill_grouping = PillGrouping::Unified;
                c.show_sparkline_in_taskbar = true;
                c.show_temps_in_pill = false;
                c.show_osd = false;
            }
            Self::DevWorkstation => {
                c.chips = vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Ram, MetricChip::Disk];
                c.layout = MeterLayout::Stacked;
                c.pill_grouping = PillGrouping::Unified;
                c.theme = ThemePreset::ObsidianDither;
                c.show_sparkline_in_taskbar = true;
                c.show_temps_in_pill = true;
            }
            Self::GamerHud => {
                c.chips = vec![MetricChip::Net, MetricChip::Ping, MetricChip::Gpu];
                c.layout = MeterLayout::Stacked;
                c.theme = ThemePreset::CyberHud;
                c.show_osd = true;
                c.osd_show_fps = true;
                c.osd_chips = vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram];
            }
            Self::BatterySaver => {
                c.chips = vec![MetricChip::Net, MetricChip::Battery, MetricChip::Cpu];
                c.layout = MeterLayout::Inline;
                c.animations = false;
                c.show_sparkline_in_taskbar = false;
                c.show_temps_in_pill = false;
                c.show_osd = false;
            }
        }
    }
}

/// Metric chips displayed inside the taskbar pill / desktop gadget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricChip {
    Net,
    Ping,
    Cpu,
    Ram,
    Gpu,
    Disk,
    Battery,
    Focus,
}

impl MetricChip {
    pub fn key(self) -> &'static str {
        match self {
            Self::Net => "net",
            Self::Ping => "ping",
            Self::Cpu => "cpu",
            Self::Ram => "ram",
            Self::Gpu => "gpu",
            Self::Disk => "disk",
            Self::Battery => "battery",
            Self::Focus => "focus",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Net => "Network",
            Self::Ping => "Latency",
            Self::Cpu => "CPU",
            Self::Ram => "Memory",
            Self::Gpu => "GPU",
            Self::Disk => "Disk I/O",
            Self::Battery => "Battery",
            Self::Focus => "Screen Time",
        }
    }
}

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
        (((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8)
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
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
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
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub on: bool,
    pub gb: f64,
}

impl Default for Limit {
    fn default() -> Self {
        Self {
            on: false,
            gb: 100.0,
        }
    }
}

impl Limit {
    pub fn bytes(&self) -> Option<u64> {
        self.bytes_with_unit(true)
    }

    pub fn bytes_with_unit(&self, decimal_gb: bool) -> Option<u64> {
        let scale = if decimal_gb {
            1_000_000_000.0
        } else {
            1024.0 * 1024.0 * 1024.0
        };
        (self.on && self.gb > 0.0).then_some((self.gb * scale) as u64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarShows {
    Closest,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub daily: Limit,
    pub weekly: Limit,
    pub monthly: Limit,
    pub month_starts: u32,
    pub download_only: bool,
    pub decimal_gb: bool,
    pub bar: bool,
    pub bar_shows: BarShows,
    pub notify: bool,
    /// Optional Wi-Fi SSID / connection profile quota overrides.
    pub profile_name: String,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            daily: Limit { on: false, gb: 5.0 },
            weekly: Limit {
                on: false,
                gb: 25.0,
            },
            monthly: Limit {
                on: false,
                gb: 100.0,
            },
            month_starts: 1,
            download_only: false,
            decimal_gb: true,
            bar: true,
            bar_shows: BarShows::Closest,
            notify: true,
            profile_name: String::new(),
        }
    }
}

impl Limits {
    pub fn any(&self) -> bool {
        self.daily.bytes_with_unit(self.decimal_gb).is_some()
            || self.weekly.bytes_with_unit(self.decimal_gb).is_some()
            || self.monthly.bytes_with_unit(self.decimal_gb).is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertRules {
    pub enabled: bool,
    pub cpu_temp_c: f32,
    pub gpu_temp_c: f32,
    pub nvme_temp_c: f32,
    pub high_ping_ms: f32,
    pub cpu_sustained_pct: f32,
    pub sustained_secs: u32,
    pub battery_charge_alerts: bool,
    pub app_hourly_gb_limit: f64,
}

impl Default for AlertRules {
    fn default() -> Self {
        Self {
            enabled: true,
            cpu_temp_c: 90.0,
            gpu_temp_c: 85.0,
            nvme_temp_c: 70.0,
            high_ping_ms: 150.0,
            cpu_sustained_pct: 95.0,
            sustained_secs: 30,
            battery_charge_alerts: true,
            app_hourly_gb_limit: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProductivityTier {
    FocusWork,
    Collaborative,
    #[default]
    Neutral,
    Leisure,
}

impl ProductivityTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::FocusWork => "Deep Focus",
            Self::Collaborative => "Collaborative",
            Self::Neutral => "Neutral / System",
            Self::Leisure => "Personal & Leisure",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    #[serde(alias = "work_dev")]
    CodeDev,
    AiResearch,
    Creative,
    Office,
    Communication,
    Social,
    #[serde(alias = "media")]
    Entertainment,
    Audio,
    Gaming,
    Browsers,
    Utilities,
    #[default]
    Other,
}

impl AppCategory {
    pub const ALL: [Self; 12] = [
        Self::CodeDev,
        Self::AiResearch,
        Self::Creative,
        Self::Office,
        Self::Communication,
        Self::Social,
        Self::Entertainment,
        Self::Audio,
        Self::Gaming,
        Self::Browsers,
        Self::Utilities,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CodeDev => "Code & Dev",
            Self::AiResearch => "AI & Research",
            Self::Creative => "Design & Creative",
            Self::Office => "Docs & Office",
            Self::Communication => "Communication",
            Self::Social => "Social Media",
            Self::Entertainment => "Video & Streaming",
            Self::Audio => "Music & Audio",
            Self::Gaming => "Gaming",
            Self::Browsers => "Web Browsing",
            Self::Utilities => "System & Utilities",
            Self::Other => "Uncategorized",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CodeDev => "code_dev",
            Self::AiResearch => "ai_research",
            Self::Creative => "creative",
            Self::Office => "office",
            Self::Communication => "communication",
            Self::Social => "social",
            Self::Entertainment => "entertainment",
            Self::Audio => "audio",
            Self::Gaming => "gaming",
            Self::Browsers => "browsers",
            Self::Utilities => "utilities",
            Self::Other => "other",
        }
    }

    pub fn productivity_tier(self) -> ProductivityTier {
        match self {
            Self::CodeDev | Self::AiResearch | Self::Creative | Self::Office => ProductivityTier::FocusWork,
            Self::Communication | Self::Browsers => ProductivityTier::Collaborative,
            Self::Utilities | Self::Audio | Self::Other => ProductivityTier::Neutral,
            Self::Social | Self::Entertainment | Self::Gaming => ProductivityTier::Leisure,
        }
    }

    /// Hue in `[0.0, 1.0)` matching OmniMeter's palette accents.
    pub fn hue(self) -> f32 {
        match self {
            Self::CodeDev => 214.0 / 360.0,
            Self::AiResearch => 252.0 / 360.0,
            Self::Creative => 294.0 / 360.0,
            Self::Office => 198.0 / 360.0,
            Self::Communication => 158.0 / 360.0,
            Self::Social => 348.0 / 360.0,
            Self::Entertainment => 326.0 / 360.0,
            Self::Audio => 138.0 / 360.0,
            Self::Gaming => 272.0 / 360.0,
            Self::Browsers => 184.0 / 360.0,
            Self::Utilities => 36.0 / 360.0,
            Self::Other => 220.0 / 360.0,
        }
    }

    pub fn classify(app_key: &str, name: &str) -> Self {
        let exe = app_key.rsplit(['\\', '/']).next().unwrap_or(app_key).to_ascii_lowercase();
        let low_name = name.to_ascii_lowercase();
        let path_low = app_key.to_ascii_lowercase();

        if matches!(
            exe.as_str(),
            "chrome.exe" | "msedge.exe" | "brave.exe" | "firefox.exe" | "opera.exe"
                | "opera_gx.exe" | "vivaldi.exe" | "arc.exe" | "tor.exe" | "zen.exe"
                | "waterfox.exe" | "librewolf.exe"
        ) {
            return Self::Browsers;
        }
        if matches!(
            exe.as_str(),
            "code.exe" | "cursor.exe" | "windsurf.exe" | "antigravity.exe" | "zed.exe"
                | "devenv.exe" | "rider64.exe" | "idea64.exe" | "clion64.exe"
                | "pycharm64.exe" | "rustrover64.exe" | "webstorm64.exe" | "goland64.exe"
                | "datagrip64.exe" | "studio64.exe" | "sublime_text.exe" | "notepad++.exe"
                | "nvim.exe" | "vim.exe" | "windowsterminal.exe" | "powershell.exe"
                | "pwsh.exe" | "cmd.exe" | "wezterm-gui.exe" | "alacritty.exe" | "wt.exe"
                | "kitty.exe" | "dbeaver.exe" | "postman.exe" | "insomnia.exe" | "bruno.exe"
                | "docker desktop.exe" | "githubdesktop.exe" | "fork.exe" | "sourcetree.exe"
                | "pgadmin4.exe" | "cargo.exe" | "rustc.exe" | "node.exe" | "python.exe"
                | "python3.exe" | "go.exe" | "git.exe" | "gh.exe" | "wsl.exe" | "ubuntu.exe"
        ) || exe.starts_with("language_server")
            || path_low.contains("jetbrains")
            || path_low.contains("microsoft vs code")
            || low_name.contains("visual studio")
            || low_name.contains("android studio")
            || low_name.contains("docker")
        {
            return Self::CodeDev;
        }
        if matches!(
            exe.as_str(),
            "obsidian.exe" | "notion.exe" | "anki.exe" | "zotero.exe" | "logseq.exe"
                | "ollama.exe" | "ollama app.exe" | "lmstudio.exe" | "lm studio.exe"
                | "claude.exe" | "chatgpt.exe" | "codex.exe" | "perplexity.exe"
        ) || low_name.contains("obsidian")
            || low_name.contains("notion")
            || low_name.contains("ollama")
            || low_name.contains("lm studio")
            || path_low.contains("openai.codex")
        {
            return Self::AiResearch;
        }
        if matches!(
            exe.as_str(),
            "figma.exe" | "canva.exe" | "blender.exe" | "unity.exe" | "godot.exe"
                | "unrealeditor.exe" | "photoshop.exe" | "illustrator.exe" | "premiere.exe"
                | "adobe premiere pro.exe" | "afterfx.exe" | "lightroom.exe" | "resolve.exe"
                | "krita.exe" | "gimp-2.10.exe" | "inkscape.exe" | "obs64.exe" | "obs32.exe"
                | "streamlabs obs.exe" | "audacity.exe" | "fl64.exe" | "capcut.exe"
        ) || path_low.contains(r"\adobe\")
            || low_name.contains("figma")
            || low_name.contains("blender")
            || low_name.contains("obs studio")
            || low_name.contains("davinci resolve")
            || low_name.contains("photoshop")
        {
            return Self::Creative;
        }
        if matches!(
            exe.as_str(),
            "winword.exe" | "excel.exe" | "powerpnt.exe" | "onenote.exe" | "msaccess.exe"
                | "mspub.exe" | "visio.exe" | "soffice.exe" | "swriter.exe" | "scalc.exe"
                | "acrobat.exe" | "acrord32.exe" | "sumatrapdf.exe" | "foxitpdfreader.exe"
                | "todoist.exe" | "linear.exe"
                | "sdxhelper.exe" | "officeclicktorun.exe" | "officec2rclient.exe" | "actionsserver.exe"
        ) || low_name.contains("libreoffice")
            || low_name.contains("acrobat")
            || path_low.contains(r"\microsoft office\")
        {
            return Self::Office;
        }
        if matches!(
            exe.as_str(),
            "discord.exe" | "slack.exe" | "ms-teams.exe" | "teams.exe" | "telegram.exe"
                | "whatsapp.root.exe" | "whatsapp.exe" | "signal.exe" | "zoom.exe"
                | "webex.exe" | "olk.exe" | "outlook.exe" | "thunderbird.exe" | "skype.exe"
                | "hxmail.exe" | "hxcalendarappimm.exe"
        ) || low_name.contains("whatsapp")
            || low_name.contains("discord")
            || low_name.contains("slack")
            || low_name.contains("telegram")
            || low_name.contains("microsoft teams")
            || low_name.contains("outlook")
        {
            return Self::Communication;
        }
        if matches!(
            exe.as_str(),
            "spotify.exe" | "music.ui.exe" | "applemusic.exe" | "itunes.exe" | "musicbee.exe"
                | "foobar2000.exe" | "aimp.exe" | "fxsound.exe" | "tidal.exe"
                | "voicemeeter.exe" | "voicemeeter8.exe"
        ) || low_name.contains("spotify")
            || low_name.contains("apple music")
            || low_name.contains("soundcloud")
        {
            return Self::Audio;
        }
        if matches!(
            exe.as_str(),
            "vlc.exe" | "mpv.exe" | "mpc-hc64.exe" | "mpc-be64.exe" | "potplayermini64.exe"
                | "video.ui.exe" | "stremio.exe" | "plex.exe" | "netflix.exe" | "kodi.exe"
        ) || low_name.contains("media player")
            || low_name.contains("vlc")
        {
            return Self::Entertainment;
        }
        if matches!(
            exe.as_str(),
            "steam.exe" | "steamwebhelper.exe" | "epicgameslauncher.exe" | "riotclientservices.exe"
                | "valorant.exe" | "valorant-win64-shipping.exe" | "leagueclient.exe"
                | "minecraft.exe" | "xboxpcapp.exe" | "battle.net.exe" | "eaapp.exe"
                | "eadesktop.exe" | "upc.exe" | "galaxyclient.exe" | "robloxplayerbeta.exe"
                | "genshinimpact.exe" | "cs2.exe" | "gamingservices.exe" | "gamebar.exe"
                | "gameinputrawinputproxy.exe"
        ) || path_low.contains(r"\steamapps\")
            || path_low.contains(r"\epic games\")
            || path_low.contains(r"\riot games\")
            || path_low.contains(r"\xboxgames\")
            || path_low.contains(r"\battle.net\")
        {
            return Self::Gaming;
        }
        if matches!(
            exe.as_str(),
            "explorer.exe" | "taskmgr.exe" | "systemsettings.exe" | "control.exe"
                | "regedit.exe" | "omnimeter-studio.exe" | "omnimeter.exe" | "notepad.exe"
                | "calc.exe" | "calculatorapp.exe" | "snippingtool.exe" | "screenclippinghost.exe"
                | "powertoys.exe" | "everything.exe" | "7zfm.exe" | "winrar.exe"
                | "peazip.exe" | "qbittorrent.exe" | "utorrent.exe" | "idman.exe"
                | "searchhost.exe" | "shellexperiencehost.exe" | "mmc.exe"
                | "textinputhost.exe" | "sechealthui.exe" | "shellhost.exe"
                | "startmenuexperiencehost.exe" | "lockapp.exe" | "hwinfo64.exe"
                | "msi afterburner.exe" | "nvidia app.exe" | "lenovovantage.exe"
                | "armourycrate.exe" | "logioptionsplus.exe" | "lghub.exe"
                | "svchost.exe" | "msedgewebview2.exe" | "speedtest.exe"
                | "omnimeter-service.exe" | "system" | "speedmeter.exe"
                | "braveupdate.exe" | "updater.exe" | "googleupdate.exe"
                | "taskhostw.exe" | "backgroundtaskhost.exe" | "wermgr.exe" | "rundll32.exe"
                | "sihclient.exe" | "mousocoreworker.exe" | "usoclient.exe" | "wuauclt.exe"
                | "tiworker.exe" | "apphostregistrationverifier.exe"
                | "windowspackagemanagerserver.exe" | "softlandingtask.exe"
                | "microsoftstartfeedprovider.exe" | "mpdefendercoreservice.exe"
                | "msmpeng.exe" | "mpcmdrun.exe" | "mspcmanagerservice.exe"
                | "mspcmanagercore.exe" | "asusverifyjwt.exe" | "asussoftwaremanager.exe"
        ) || low_name.contains("windows security")
            || low_name.contains("task manager")
            || low_name.contains("powertoys")
            || low_name.contains("nvidia")
            || path_low.starts_with(r"c:\windows\")
            || path_low.starts_with("pid:")
        {
            return Self::Utilities;
        }
        Self::Other
    }

    pub fn classify_context(context: &str) -> Self {
        Self::classify_context_for_app(context, "browser.exe", "Browser")
    }

    pub fn classify_context_for_app(context: &str, app_key: &str, app_name: &str) -> Self {
        let host = Self::classify(app_key, app_name);
        // Dedicated desktop apps (IDE, DAW, Media Player, Game) own their workspace/document titles
        // unless this is a general Browser or Communication/Office host.
        if !matches!(host, Self::Browsers | Self::Other) {
            return host;
        }

        let low = context.to_ascii_lowercase();
        let trim_low = low.trim();
        if trim_low == "new tab" || trim_low == "browser settings" || trim_low.is_empty() {
            return Self::Browsers;
        }

        // Order matters: check specific compound brands ("youtube music") before "youtube".
        if low.contains("youtube music")
            || low.contains("music.youtube")
            || low.contains("spotify")
            || low.contains("apple music")
            || low.contains("soundcloud")
            || low.contains("tidal")
            || low.contains("deezer")
            || low.contains("bandcamp")
            || low.contains("audible")
        {
            return Self::Audio;
        }
        if low.contains("youtube")
            || low.contains("netflix")
            || low.contains("prime video")
            || low.contains("primevideo")
            || low.contains("disney+")
            || low.contains("twitch")
            || low.contains("crunchyroll")
            || low.contains("hianime")
            || low.contains("ani.pm")
            || low.contains("aniwave")
            || low.contains("aniwatch")
            || low.contains("animepahe")
            || low.contains("miruro")
            || low.contains("kotoplay")
            || low.contains("re:anime")
            || low.contains("anikai")
            || low.contains("9anime")
            || low.contains("gogoanime")
            || low.contains("sub & dub")
            || low.contains("hotstar")
            || low.contains("jiocinema")
            || low.contains("sonyliv")
            || low.contains("hulu")
            || low.contains("bilibili")
            || low.contains("kick.com")
            || low.contains("vimeo")
            || low.contains("plex")
            || low.contains("stremio")
        {
            return Self::Entertainment;
        }
        if low.contains("github")
            || low.contains("gitlab")
            || low.contains("bitbucket")
            || low.contains("stackoverflow")
            || low.contains("stack overflow")
            || low.contains("localhost")
            || low.contains("127.0.0.1")
            || low.contains("crates.io")
            || low.contains("npmjs")
            || low.contains("pypi.org")
            || low.contains("vercel")
            || low.contains("supabase")
            || low.contains("cloudflare")
            || low.contains("aws")
            || low.contains("azure")
            || low.contains("google cloud")
            || low.contains("firebase")
            || low.contains("netlify")
            || low.contains("railway")
            || low.contains("leetcode")
            || low.contains("codeforces")
            || low.contains("codepen")
            || low.contains("replit")
            || low.contains("codesandbox")
            || low.contains("docker")
        {
            return Self::CodeDev;
        }
        if low.contains("chatgpt")
            || low.contains("openai")
            || low.contains("claude")
            || low.contains("gemini")
            || low.contains("perplexity")
            || low.contains("deepseek")
            || low.contains("grok")
            || low.contains("copilot")
            || low.contains("v0.app")
            || low.contains("v0 by vercel")
            || low.contains("build full-stack web apps")
            || low.contains("lovable")
            || low.contains("bolt.new")
            || low.contains("huggingface")
            || low.contains("hugging face")
            || low.contains("notebooklm")
            || low.contains("poe.com")
            || low.contains("docs.rs")
            || low.contains("mdn")
            || low.contains("arxiv")
            || low.contains("wikipedia")
            || low.contains("readthedocs")
            || low.contains("devdocs")
            || low.contains("w3schools")
            || low.contains("geeksforgeeks")
            || low.contains("hacker news")
            || low.contains("notion")
            || low.contains("obsidian")
        {
            return Self::AiResearch;
        }
        if low.contains("figma")
            || low.contains("canva")
            || low.contains("dribbble")
            || low.contains("behance")
            || low.contains("excalidraw")
            || low.contains("miro")
            || low.contains("photopea")
            || low.contains("framer")
        {
            return Self::Creative;
        }
        if low.contains("google docs")
            || low.contains("google sheets")
            || low.contains("google slides")
            || low.contains("google drive")
            || low.contains("google calendar")
            || low.contains("linear")
            || low.contains("jira")
            || low.contains("atlassian")
            || low.contains("asana")
            || low.contains("trello")
            || low.contains("clickup")
            || low.contains("todoist")
            || low.contains("airtable")
        {
            return Self::Office;
        }
        if low.contains("whatsapp")
            || low.contains("discord")
            || low.contains("slack")
            || low.contains("teams")
            || low.contains("telegram")
            || low.contains("gmail")
            || low.contains("mail.google")
            || low.contains("outlook")
            || low.contains("proton")
            || low.contains("zoom")
            || low.contains("google meet")
            || low.contains("linkedin")
        {
            return Self::Communication;
        }
        if low.contains("x / twitter")
            || trim_low == "x"
            || low.contains("twitter.com")
            || low.contains("x.com")
            || low.contains("reddit")
            || low.contains("instagram")
            || low.contains("facebook")
            || low.contains("threads")
            || low.contains("bluesky")
            || low.contains("tiktok")
            || low.contains("pinterest")
        {
            return Self::Social;
        }
        if low.contains("chess.com")
            || low.contains("lichess")
            || low.contains("itch.io")
            || low.contains("roblox")
            || low.contains("steampowered")
            || low.contains("epic games")
            || low.contains("nexus mods")
            || low.contains("curseforge")
        {
            return Self::Gaming;
        }

        // Tier 3 Semantic Keyword Heuristics for unknown sites/domains
        if low.contains("anime")
            || low.contains("episode")
            || low.contains("stream")
            || low.contains("watch ")
            || low.contains("movies")
            || low.contains("tv series")
        {
            return Self::Entertainment;
        }
        if low.contains("music") || low.contains("podcast") || low.contains("radio") || low.contains("lyrics") {
            return Self::Audio;
        }
        if low.contains("docs")
            || low.contains("documentation")
            || low.contains("reference")
            || low.contains("tutorial")
            || low.contains("wiki")
            || low.contains("research")
        {
            return Self::AiResearch;
        }
        if low.contains("api") || low.contains("console") || low.contains("sdk") || low.contains("deploy") {
            return Self::CodeDev;
        }
        if low.contains("inbox") || low.contains("chat") || low.contains("messages") || low.contains("mail") {
            return Self::Communication;
        }

        if host == Self::Other { Self::Browsers } else { host }
    }
}

/// Returns true for OmniMeter's own executables so Screen Time reports can exclude self-observation.
pub fn is_self_app_exe(app_key: &str) -> bool {
    let base = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .trim()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "omnimeter-studio.exe" | "omnimeter.exe" | "omnimeter-service.exe"
    )
}

/// Normalizes legacy and noisy browser context labels into canonical site/app names.
pub fn canonical_context_name(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    let low = t.to_ascii_lowercase();
    if low == "x" || low == "home / x" || low == "explore / x" || low == "notifications / x" {
        return "X / Twitter".into();
    }
    if low == "stream sub & dub in hd" || low.contains("kotoplay") {
        return "KotoPlay".into();
    }
    if low.contains("re:anime") {
        return "Re:ANIME".into();
    }
    if low.contains("miruro") {
        return "Miruro".into();
    }
    if low.contains("v0.app") || low.contains("build full-stack web apps") || low.contains("v0 by vercel") {
        return "v0.app".into();
    }
    if matches!(
        low.as_str(),
        "new tab" | "new incognito tab" | "new inprivate tab" | "new private tab" | "start page"
    ) {
        return "New Tab".into();
    }
    if matches!(low.as_str(), "untitled" | "about:blank" | "everything.more") {
        return "Web Page".into();
    }
    t.to_string()
}

/// Returns true for transient Windows shell flyouts / overlays that clutter Screen Time metrics.
pub fn is_system_overlay_exe(app_key: &str) -> bool {
    let base = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .trim()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "searchhost.exe"
            | "searchui.exe"
            | "shellhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "textinputhost.exe"
            | "lockapp.exe"
            | "credentialuibroker.exe"
            | "credui.exe"
            | "applicationframehost.exe"
            | "sihost.exe"
            | "dwm.exe"
            | "ctfmon.exe"
            | "taskhostw.exe"
            | "dllhost.exe"
            | "conhost.exe"
    ) || base.ends_with(".tmp")
}

/// Maps raw executable paths, PE version metadata, UWP packages, and legacy DB names to clean display names.
pub fn app_history_identity(key: &str, file: &str, name: &str) -> (String, String) {
    let source = if !key.is_empty() {
        key
    } else if !file.is_empty() {
        file
    } else {
        name
    };
    let exe = source
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(source)
        .to_ascii_lowercase();
    (friendly_app_name(key, name).to_ascii_lowercase(), exe)
}

pub fn friendly_app_name(app_key: &str, fallback_name: &str) -> String {
    let base = app_key
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_key)
        .trim();
    let base_low = base.to_ascii_lowercase();
    let mapped = match base_low.as_str() {
        "brave.exe" => Some("Brave Browser"),
        "chrome.exe" => Some("Google Chrome"),
        "msedge.exe" => Some("Microsoft Edge"),
        "firefox.exe" => Some("Firefox"),
        "opera.exe" => Some("Opera"),
        "opera_gx.exe" => Some("Opera GX"),
        "vivaldi.exe" => Some("Vivaldi"),
        "arc.exe" => Some("Arc"),
        "zen.exe" => Some("Zen Browser"),
        "code.exe" => Some("VS Code"),
        "cursor.exe" => Some("Cursor"),
        "antigravity.exe" => Some("Antigravity"),
        "windsurf.exe" => Some("Windsurf"),
        "zed.exe" => Some("Zed"),
        "devenv.exe" => Some("Visual Studio"),
        "studio64.exe" => Some("Android Studio"),
        "windowsterminal.exe" | "wt.exe" => Some("Windows Terminal"),
        "powershell.exe" | "pwsh.exe" => Some("PowerShell"),
        "cargo.exe" => Some("Cargo"),
        "rustc.exe" => Some("Rust Compiler"),
        "python.exe" | "python3.exe" => Some("Python"),
        "node.exe" => Some("Node.js"),
        "docker desktop.exe" => Some("Docker Desktop"),
        "postman.exe" => Some("Postman"),
        "dbeaver.exe" => Some("DBeaver"),
        "figma.exe" => Some("Figma"),
        "canva.exe" => Some("Canva"),
        "blender.exe" => Some("Blender"),
        "obs64.exe" | "obs32.exe" => Some("OBS Studio"),
        "obsidian.exe" => Some("Obsidian"),
        "notion.exe" => Some("Notion"),
        "ollama.exe" | "ollama app.exe" => Some("Ollama"),
        "lmstudio.exe" | "lm studio.exe" => Some("LM Studio"),
        "claude.exe" => Some("Claude"),
        "chatgpt.exe" => Some("ChatGPT"),
        "codex.exe" => Some("OpenAI Codex"),
        "explorer.exe" => Some("File Explorer"),
        "taskmgr.exe" => Some("Task Manager"),
        "systemsettings.exe" => Some("Windows Settings"),
        "searchhost.exe" => Some("Windows Search"),
        "shellhost.exe" | "shellexperiencehost.exe" => Some("Windows Shell"),
        "startmenuexperiencehost.exe" => Some("Start Menu"),
        "sechealthui.exe" => Some("Windows Security"),
        "snippingtool.exe" => Some("Snipping Tool"),
        "powertoys.exe" => Some("PowerToys"),
        "everything.exe" => Some("Everything"),
        "7zfm.exe" => Some("7-Zip"),
        "winrar.exe" => Some("WinRAR"),
        "qbittorrent.exe" => Some("qBittorrent"),
        "notepad.exe" => Some("Notepad"),
        "notepad++.exe" => Some("Notepad++"),
        "calc.exe" | "calculatorapp.exe" => Some("Calculator"),
        "fxsound.exe" => Some("FxSound"),
        "mmc.exe" => Some("Management Console"),
        "whatsapp.root.exe" | "whatsapp.exe" => Some("WhatsApp"),
        "discord.exe" => Some("Discord"),
        "telegram.exe" => Some("Telegram"),
        "slack.exe" => Some("Slack"),
        "ms-teams.exe" | "teams.exe" => Some("Microsoft Teams"),
        "zoom.exe" => Some("Zoom"),
        "olk.exe" | "outlook.exe" => Some("Outlook"),
        "thunderbird.exe" => Some("Thunderbird"),
        "spotify.exe" => Some("Spotify"),
        "applemusic.exe" | "music.ui.exe" => Some("Apple Music"),
        "vlc.exe" => Some("VLC Media Player"),
        "mpv.exe" => Some("mpv"),
        "mpc-hc64.exe" => Some("MPC-HC"),
        "omnimeter-studio.exe" => Some("OmniMeter Studio"),
        "omnimeter.exe" => Some("OmniMeter Agent"),
        "omnimeter-service.exe" => Some("OmniMeter Telemetry Service"),
        "svchost.exe" => Some("Windows Service Host"),
        "system" => Some("Windows Kernel & System"),
        "msedgewebview2.exe" => Some("Edge WebView2"),
        "speedtest.exe" => Some("Speedtest CLI"),
        "language_server.exe" | "language_server_windows_x64.exe" => Some("Language Server"),
        "winword.exe" => Some("Microsoft Word"),
        "excel.exe" => Some("Microsoft Excel"),
        "powerpnt.exe" => Some("PowerPoint"),
        "onenote.exe" => Some("OneNote"),
        "acrobat.exe" | "acrord32.exe" => Some("Adobe Acrobat"),
        "steam.exe" | "steamwebhelper.exe" => Some("Steam"),
        "epicgameslauncher.exe" => Some("Epic Games"),
        "riotclientservices.exe" => Some("Riot Client"),
        "gamingservices.exe" => Some("Microsoft Gaming Services"),
        "gamebar.exe" => Some("Xbox Game Bar"),
        "gameinputrawinputproxy.exe" => Some("GameInput Service"),
        "braveupdate.exe" => Some("Brave Updater"),
        "updater.exe" | "googleupdate.exe" => Some("Google Updater"),
        "taskhostw.exe" => Some("Windows Task Host"),
        "backgroundtaskhost.exe" => Some("Windows Background Task"),
        "wermgr.exe" => Some("Windows Error Reporting"),
        "rundll32.exe" => Some("Windows Host Process"),
        "sihclient.exe" | "mousocoreworker.exe" | "usoclient.exe" | "wuauclt.exe" | "tiworker.exe" => Some("Windows Update"),
        "microsoftstartfeedprovider.exe" => Some("Windows News & Feeds"),
        "windowspackagemanagerserver.exe" => Some("Windows Package Manager"),
        "apphostregistrationverifier.exe" => Some("App Registration Verifier"),
        "softlandingtask.exe" => Some("Windows Experience Helper"),
        "msmpeng.exe" => Some("Microsoft Defender"),
        "mpdefendercoreservice.exe" => Some("Microsoft Defender Core"),
        "mpcmdrun.exe" => Some("Microsoft Defender CLI"),
        "mspcmanagerservice.exe" | "mspcmanagercore.exe" => Some("Microsoft PC Manager"),
        "sdxhelper.exe" | "officeclicktorun.exe" | "officec2rclient.exe" | "actionsserver.exe" => Some("Microsoft Office"),
        "asusverifyjwt.exe" | "asussoftwaremanager.exe" => Some("ASUS System Service"),
        "speedmeter.exe" => Some("SpeedMeter"),
        _ if base_low.starts_with("pid:") => Some("Transient System Process"),
        _ => None,
    };
    if let Some(name) = mapped {
        return name.to_string();
    }
    if let Some(pe_name) = crate::sys::pe_friendly_app_name(app_key) {
        return pe_name;
    }
    let fb = fallback_name.trim();
    if !fb.is_empty()
        && !fb.to_ascii_lowercase().ends_with(".exe")
        && !fb.eq_ignore_ascii_case(&base_low)
        && !fb.eq_ignore_ascii_case(base_low.strip_suffix(".exe").unwrap_or(&base_low))
    {
        return fb.to_string();
    }
    let candidate = if !base.is_empty() { base } else { fb };
    crate::sys::humanize_exe_stem(candidate)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitAction {
    #[default]
    Notify,
    Nudge,
    Minimize,
}

impl LimitAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Notify => "Notify once",
            Self::Nudge => "Repeat nudge (15m)",
            Self::Minimize => "Auto-minimize",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppLimitRule {
    pub daily_mins: u32,
    pub action: LimitAction,
}

impl Default for AppLimitRule {
    fn default() -> Self {
        Self {
            daily_mins: 60,
            action: LimitAction::Notify,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WellbeingConfig {
    pub enabled: bool,
    pub paused: bool,
    pub track_window_context: bool,
    #[serde(default)]
    pub context_retention_days: Option<u32>,
    pub track_background_states: bool,
    pub ignore_os_shell_overlays: bool,
    pub exclude_self_app: bool,
    pub smart_context_categories: bool,
    pub idle_threshold_secs: u32,
    pub count_media_while_idle: bool,
    pub focus_minutes: u32,
    pub eye_rest_interval_mins: u32,
    pub bedtime_enabled: bool,
    pub bedtime_start_hour: u8,
    pub bedtime_end_hour: u8,
    pub daily_screen_limit_mins: u32,
    pub daily_limit_action: LimitAction,
    pub app_limits: BTreeMap<String, AppLimitRule>,
    pub category_overrides: BTreeMap<String, AppCategory>,
    pub context_overrides: BTreeMap<String, AppCategory>,
}

impl Default for WellbeingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            paused: false,
            track_window_context: false,
            context_retention_days: Some(30),
            track_background_states: true,
            ignore_os_shell_overlays: true,
            exclude_self_app: true,
            smart_context_categories: true,
            idle_threshold_secs: 120,
            count_media_while_idle: true,
            focus_minutes: 25,
            eye_rest_interval_mins: 20,
            bedtime_enabled: false,
            bedtime_start_hour: 23,
            bedtime_end_hour: 7,
            daily_screen_limit_mins: 0,
            daily_limit_action: LimitAction::Notify,
            app_limits: BTreeMap::new(),
            category_overrides: BTreeMap::new(),
            context_overrides: BTreeMap::new(),
        }
    }
}

impl WellbeingConfig {
    pub fn category_for(&self, app_key: &str, name: &str) -> AppCategory {
        self.category_overrides
            .get(&app_key.to_ascii_lowercase())
            .copied()
            .unwrap_or_else(|| AppCategory::classify(app_key, name))
    }

    pub fn category_for_context(&self, context: &str, app_key: &str, app_name: &str) -> AppCategory {
        let k = context.trim().to_ascii_lowercase();
        if !k.is_empty() {
            if let Some(&override_cat) = self.context_overrides.get(&k) {
                return override_cat;
            }
        }
        AppCategory::classify_context_for_app(context, app_key, app_name)
    }

    pub fn app_limit_for(&self, app_key: &str) -> Option<&AppLimitRule> {
        self.app_limits
            .get(&app_key.to_ascii_lowercase())
            .filter(|r| r.daily_mins > 0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockFormat {
    #[default]
    System,
    #[serde(alias = "12h")]
    Hour12,
    #[serde(alias = "24h")]
    Hour24,
}

impl ClockFormat {
    pub const ALL: [Self; 3] = [Self::System, Self::Hour12, Self::Hour24];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Hour12 => "12-hour",
            Self::Hour24 => "24-hour",
        }
    }

    pub fn use_24h(self) -> bool {
        match self {
            Self::System => crate::sys::windows_uses_24h(),
            Self::Hour12 => false,
            Self::Hour24 => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub connection: Connection,
    pub exclude_lan_from_live_speeds: bool,
    pub exclude_lan_from_app_history: bool,
    pub lan_private_ranges: bool,
    pub placement: Placement,
    pub multi_monitor: MultiMonitorMode,
    pub offset: i32,
    pub floating_pos: Option<(i32, i32)>,
    pub floating_always_on_top: bool,
    pub pill_click_action: PillClickAction,
    pub layout: MeterLayout,
    pub pill_grouping: PillGrouping,
    pub pill_appearance: PillAppearance,
    pub separate_positions: BTreeMap<String, (i32, i32)>,
    pub chips: Vec<MetricChip>,
    pub show_sparkline_in_taskbar: bool,
    pub show_temps_in_pill: bool,
    pub upload_first: bool,
    pub font: String,
    pub font_size: f32,
    pub show_arrows: bool,
    pub animations: bool,
    pub dither_fx: bool,
    pub unit: UnitMode,
    pub decimals: Decimals,
    pub heat: Heat,
    pub start_with_windows: bool,
    pub show_tray_icon: bool,
    pub keep_background_on_close: bool,
    pub show_osd: bool,
    pub osd_corner: OsdCorner,
    pub osd_chips: Vec<MetricChip>,
    pub osd_opacity: u8,
    pub osd_show_fps: bool,
    pub osd_shortcut: OsdShortcut,
    pub palette_shortcut: PaletteShortcut,
    pub palette_size: PaletteSizeMode,
    pub palette_custom_width: u32,
    pub palette_custom_height: u32,
    pub ping_target: String,
    pub ping_gateway: bool,
    pub preferred_gpu: String,
    pub theme: ThemePreset,
    pub custom_theme: CustomTheme,
    #[serde(default, skip_serializing)]
    pub language: String,
    pub clock_format: ClockFormat,
    pub keep_minutes_days: u32,
    pub auto_update: bool,
    pub studio_bounds: Option<(i32, i32, i32, i32)>,
    pub studio_sidebar_collapsed: bool,
    pub limits: Limits,
    pub alerts: AlertRules,
    pub wellbeing: WellbeingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            connection: Connection::Auto,
            exclude_lan_from_live_speeds: false,
            exclude_lan_from_app_history: false,
            lan_private_ranges: true,
            placement: Placement::Floating,
            multi_monitor: MultiMonitorMode::AllTaskbars,
            offset: 0,
            floating_pos: None,
            floating_always_on_top: true,
            pill_click_action: PillClickAction::default(),
            layout: MeterLayout::Stacked,
            pill_grouping: PillGrouping::Unified,
            pill_appearance: PillAppearance::default(),
            separate_positions: BTreeMap::new(),
            chips: vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Ram],
            show_sparkline_in_taskbar: true,
            show_temps_in_pill: true,
            upload_first: true,
            font: "Inter".into(),
            font_size: 10.5,
            show_arrows: true,
            animations: false,
            dither_fx: true,
            unit: UnitMode::Bytes,
            decimals: Decimals::Auto,
            heat: Heat::default(),
            start_with_windows: true,
            show_tray_icon: true,
            keep_background_on_close: true,
            show_osd: false,
            osd_corner: OsdCorner::default(),
            osd_chips: vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram],
            osd_opacity: 88,
            osd_show_fps: true,
            osd_shortcut: OsdShortcut::default(),
            palette_shortcut: PaletteShortcut::default(),
            palette_size: PaletteSizeMode::default(),
            palette_custom_width: 620,
            palette_custom_height: 550,
            ping_target: "1.1.1.1".into(),
            ping_gateway: true,
            preferred_gpu: String::new(),
            theme: ThemePreset::System,
            custom_theme: CustomTheme::default(),
            language: String::new(),
            clock_format: ClockFormat::System,
            keep_minutes_days: 90,
            auto_update: true,
            studio_bounds: None,
            studio_sidebar_collapsed: false,
            limits: Limits::default(),
            alerts: AlertRules::default(),
            wellbeing: WellbeingConfig::default(),
        }
    }
}

impl Config {
    pub fn use_24h_clock(&self) -> bool {
        self.clock_format.use_24h()
    }

    pub fn palette_dimensions(&self, in_studio_modal: bool) -> (f32, f32) {
        match self.palette_size {
            PaletteSizeMode::Compact => {
                if in_studio_modal {
                    (560.0, 540.0)
                } else {
                    (548.0, 528.0)
                }
            }
            PaletteSizeMode::Classic => {
                if in_studio_modal {
                    (760.0, 620.0)
                } else {
                    (710.0, 580.0)
                }
            }
            PaletteSizeMode::Custom => (
                self.palette_custom_width.clamp(420, 1080) as f32,
                self.palette_custom_height.clamp(360, 860) as f32,
            ),
        }
    }

    pub fn export_pill_json(&self) -> Result<String, String> {
        let p = PillProfileExport {
            placement: self.placement,
            layout: self.layout,
            pill_grouping: self.pill_grouping,
            pill_appearance: self.pill_appearance,
            chips: self.chips.clone(),
            show_sparkline_in_taskbar: self.show_sparkline_in_taskbar,
            show_temps_in_pill: self.show_temps_in_pill,
            upload_first: self.upload_first,
            font: self.font.clone(),
            font_size: self.font_size,
            show_arrows: self.show_arrows,
            theme: self.theme,
            custom_theme: self.custom_theme,
            show_osd: self.show_osd,
            osd_corner: self.osd_corner,
            osd_chips: self.osd_chips.clone(),
            osd_opacity: self.osd_opacity,
            osd_show_fps: self.osd_show_fps,
        };
        serde_json::to_string_pretty(&p).map_err(|e| e.to_string())
    }

    pub fn import_pill_json(&mut self, json: &str) -> Result<(), String> {
        let p: PillProfileExport = serde_json::from_str(json.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Invalid pill profile JSON: {e}"))?;
        self.placement = p.placement;
        self.layout = p.layout;
        self.pill_grouping = p.pill_grouping;
        self.pill_appearance = p.pill_appearance;
        self.chips = p.chips;
        self.show_sparkline_in_taskbar = p.show_sparkline_in_taskbar;
        self.show_temps_in_pill = p.show_temps_in_pill;
        self.upload_first = p.upload_first;
        self.font = p.font;
        self.font_size = p.font_size;
        self.show_arrows = p.show_arrows;
        self.theme = p.theme;
        self.custom_theme = p.custom_theme;
        self.show_osd = p.show_osd;
        self.osd_corner = p.osd_corner;
        self.osd_chips = p.osd_chips;
        self.osd_opacity = p.osd_opacity;
        self.osd_show_fps = p.osd_show_fps;
        *self = sanitize(self.clone());
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PillProfileExport {
    pub placement: Placement,
    pub layout: MeterLayout,
    pub pill_grouping: PillGrouping,
    pub pill_appearance: PillAppearance,
    pub chips: Vec<MetricChip>,
    pub show_sparkline_in_taskbar: bool,
    pub show_temps_in_pill: bool,
    pub upload_first: bool,
    pub font: String,
    pub font_size: f32,
    pub show_arrows: bool,
    pub theme: ThemePreset,
    pub custom_theme: CustomTheme,
    pub show_osd: bool,
    pub osd_corner: OsdCorner,
    pub osd_chips: Vec<MetricChip>,
    pub osd_opacity: u8,
    pub osd_show_fps: bool,
}

impl Default for PillProfileExport {
    fn default() -> Self {
        let d = Config::default();
        Self {
            placement: d.placement,
            layout: d.layout,
            pill_grouping: d.pill_grouping,
            pill_appearance: d.pill_appearance,
            chips: d.chips,
            show_sparkline_in_taskbar: d.show_sparkline_in_taskbar,
            show_temps_in_pill: d.show_temps_in_pill,
            upload_first: d.upload_first,
            font: d.font,
            font_size: d.font_size,
            show_arrows: d.show_arrows,
            theme: d.theme,
            custom_theme: d.custom_theme,
            show_osd: d.show_osd,
            osd_corner: d.osd_corner,
            osd_chips: d.osd_chips,
            osd_opacity: d.osd_opacity,
            osd_show_fps: d.osd_show_fps,
        }
    }
}

pub const FONT_CHOICES: [&str; 5] = [
    "Inter",
    "Inter + Mono",
    "JetBrains Mono",
    "Segoe UI",
    "Cascadia Mono",
];

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OMNIMETER_DATA_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("OmniMeter");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn db_path() -> PathBuf {
    data_dir().join("telemetry.db")
}

pub fn log_path() -> PathBuf {
    data_dir().join("omnimeter.log")
}

pub fn exists() -> bool {
    config_path().exists()
}

pub fn is_isolated_instance() -> bool {
    !instance_suffix().is_empty()
}

pub fn load() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .map(sanitize)
        .unwrap_or_default()
}

fn dedup_chips(chips: &mut Vec<MetricChip>, fallback: &[MetricChip]) {
    let mut seen = Vec::with_capacity(chips.len());
    chips.retain(|chip| {
        if seen.contains(chip) {
            false
        } else {
            seen.push(*chip);
            true
        }
    });
    if chips.is_empty() {
        chips.extend_from_slice(fallback);
    }
}

fn sanitize(mut c: Config) -> Config {
    c.custom_theme = c.custom_theme.sanitized();
    c.pill_appearance.radius = c.pill_appearance.radius.min(25);
    c.pill_appearance.opacity = c.pill_appearance.opacity.clamp(25, 100);
    c.font_size = c.font_size.clamp(8.5, 16.0);
    c.offset = c.offset.clamp(-2000, 2000);
    c.keep_minutes_days = c.keep_minutes_days.clamp(1, 3650);
    c.wellbeing.context_retention_days = c
        .wellbeing
        .context_retention_days
        .map(|days| days.clamp(1, 3650));
    c.limits.month_starts = c.limits.month_starts.clamp(1, 28);
    for l in [
        &mut c.limits.daily,
        &mut c.limits.weekly,
        &mut c.limits.monthly,
    ] {
        l.gb = if l.gb.is_finite() {
            l.gb.clamp(0.1, 1_000_000.0)
        } else {
            100.0
        };
    }
    c.font = match c.font.trim() {
        "" | "Bahnschrift" | "Segoe UI Variable Text" => "Inter".into(),
        "Consolas" => "Inter + Mono".into(),
        other => other.to_string(),
    };
    dedup_chips(&mut c.chips, &[MetricChip::Net]);
    dedup_chips(&mut c.osd_chips, &[MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram]);
    if let Some((x, y, w, h)) = c.studio_bounds {
        c.studio_bounds = Some((x, y, w.clamp(640, 7680), h.clamp(520, 4320)));
    }
    c.palette_custom_width = c.palette_custom_width.clamp(420, 1080);
    c.palette_custom_height = c.palette_custom_height.clamp(360, 860);
    c.osd_opacity = c.osd_opacity.clamp(30, 100);
    c.ping_target = c.ping_target.trim().to_string();
    if c.ping_target.is_empty() {
        c.ping_target = "1.1.1.1".into();
    }
    let h = &mut c.heat;
    h.busy = h.busy.max(1024.0);
    h.heavy = h.heavy.max(h.busy * 1.01);
    h.extreme = h.extreme.max(h.heavy * 1.01);
    c.wellbeing.idle_threshold_secs = c.wellbeing.idle_threshold_secs.clamp(30, 1800);
    c.wellbeing.focus_minutes = c.wellbeing.focus_minutes.clamp(1, 180);
    c.wellbeing.eye_rest_interval_mins = c.wellbeing.eye_rest_interval_mins.min(240);
    c.wellbeing.bedtime_start_hour = c.wellbeing.bedtime_start_hour.min(23);
    c.wellbeing.bedtime_end_hour = c.wellbeing.bedtime_end_hour.min(23);
    c.wellbeing.daily_screen_limit_mins = c.wellbeing.daily_screen_limit_mins.min(1440);
    c.wellbeing.app_limits = c
        .wellbeing
        .app_limits
        .into_iter()
        .filter(|(_, v)| v.daily_mins > 0)
        .map(|(k, mut v)| {
            v.daily_mins = v.daily_mins.clamp(1, 1440);
            (k.to_ascii_lowercase(), v)
        })
        .collect();
    c.wellbeing.category_overrides = c
        .wellbeing
        .category_overrides
        .into_iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();
    c.wellbeing.context_overrides = c
        .wellbeing
        .context_overrides
        .into_iter()
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    c
}

/// Atomic file write with brief retry on Windows AV/reader sharing locks.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), id));
    std::fs::write(&tmp, text)?;
    for attempt in 0..5 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 4 => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
    Ok(())
}

fn configuration_lock(
    path: &std::path::Path,
) -> std::io::Result<omnimeter_ipc::locking::SharedLock> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut h);
    omnimeter_ipc::locking::SharedLock::new(&format!("Local\\OmniMeter.Config.{:016x}", h.finish()))
        .ok_or_else(|| std::io::Error::other("Cannot open configuration lock"))
}

fn merge_changes(
    base: &serde_json::Value,
    edited: &serde_json::Value,
    current: &mut serde_json::Value,
) {
    if base == edited {
        return;
    }
    if let (Some(before), Some(after), Some(target)) = (
        base.as_object(),
        edited.as_object(),
        current.as_object_mut(),
    ) {
        for key in before.keys().filter(|key| !after.contains_key(*key)) {
            target.remove(key);
        }
        for (key, value) in after {
            match before.get(key) {
                Some(original) if original == value => {}
                Some(original) => merge_changes(
                    original,
                    value,
                    target.entry(key.clone()).or_insert(serde_json::Value::Null),
                ),
                None => {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
    } else {
        *current = edited.clone();
    }
}

fn save_changes_at(
    path: &std::path::Path,
    base: &Config,
    edited: &Config,
) -> std::io::Result<Config> {
    let lock = configuration_lock(path)?;
    let _guard = lock
        .acquire()
        .ok_or_else(|| std::io::Error::other("Configuration is busy; try again"))?;
    let mut current = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(std::io::Error::other)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            serde_json::to_value(base).map_err(std::io::Error::other)?
        }
        Err(e) => return Err(e),
    };
    merge_changes(
        &serde_json::to_value(base).map_err(std::io::Error::other)?,
        &serde_json::to_value(edited).map_err(std::io::Error::other)?,
        &mut current,
    );
    let merged = sanitize(serde_json::from_value(current).map_err(std::io::Error::other)?);
    write_atomic(
        path,
        &serde_json::to_string_pretty(&merged).map_err(std::io::Error::other)?,
    )?;
    Ok(merged)
}

/// Merge only the fields edited by this surface with the latest on-disk settings.
pub fn save_changes(base: &Config, edited: &Config) -> std::io::Result<Config> {
    save_changes_at(&config_path(), base, edited)
}

pub fn save(c: &Config) -> std::io::Result<()> {
    let path = config_path();
    let lock = configuration_lock(&path)?;
    let _guard = lock
        .acquire()
        .ok_or_else(|| std::io::Error::other("Configuration is busy; try again"))?;
    let text = serde_json::to_string_pretty(&sanitize(c.clone())).map_err(std::io::Error::other)?;
    write_atomic(&path, &text)
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(config_path())
        .and_then(|m| m.modified())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_capture_is_opt_in_and_existing_retention_remains_in_effect() {
        let fresh = Config::default();
        assert!(!fresh.wellbeing.track_window_context);
        assert_eq!(fresh.wellbeing.context_retention_days, Some(30));

        let existing: Config = serde_json::from_value(serde_json::json!({
            "wellbeing": { "track_window_context": true }
        }))
        .unwrap();
        assert!(existing.wellbeing.track_window_context);
        assert_eq!(existing.wellbeing.context_retention_days, None);
    }

    #[test]
    fn defaults_and_sanitize() {
        let c = Config {
            font_size: 99.0,
            font: "Consolas".into(),
            chips: vec![MetricChip::Net, MetricChip::Cpu, MetricChip::Net],
            ..Default::default()
        };
        let s = sanitize(c);
        assert_eq!(s.font_size, 16.0);
        assert_eq!(s.font, "Inter + Mono");
        assert_eq!(s.chips, vec![MetricChip::Net, MetricChip::Cpu]);
        assert_eq!(s.theme, ThemePreset::System);
        assert!(!s.animations);
        assert_eq!(s.placement, Placement::Floating);
        assert!(s.show_temps_in_pill);
        assert_eq!(s.unit, UnitMode::Bytes);
        assert!(s.limits.decimal_gb);
        assert_eq!(s.heat.busy, 1.0 * DECIMAL_MB);
        assert_eq!(s.heat.heavy, 10.0 * DECIMAL_MB);
        assert_eq!(s.heat.extreme, 40.0 * DECIMAL_MB);

        let empty = Config {
            chips: Vec::new(),
            font: "Bahnschrift".into(),
            ..Default::default()
        };
        let s2 = sanitize(empty);
        assert_eq!(s2.chips, vec![MetricChip::Net]);
        assert_eq!(s2.osd_chips, vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram]);
        assert_eq!(s2.font, "Inter");

        let legacy: Config = serde_json::from_str(r#"{"ping_target":"8.8.8.8"}"#).unwrap();
        assert!(legacy.lan_private_ranges);
        assert_eq!(legacy.osd_corner, OsdCorner::TopLeft);
        assert_eq!(legacy.pill_click_action, PillClickAction::HudOnSingleStudioOnDouble);
        assert_eq!(legacy.palette_size, PaletteSizeMode::Compact);
        assert_eq!(legacy.palette_dimensions(false), (548.0, 528.0));
        assert_eq!(legacy.palette_dimensions(true), (560.0, 540.0));

        let mut custom = legacy;
        custom.palette_size = PaletteSizeMode::Classic;
        assert_eq!(custom.palette_dimensions(false), (710.0, 580.0));
        assert_eq!(custom.palette_dimensions(true), (760.0, 620.0));

        custom.palette_size = PaletteSizeMode::Custom;
        custom.palette_custom_width = 9999;
        custom.palette_custom_height = 120;
        custom.osd_opacity = 5;
        custom.ping_target = "  9.9.9.9  ".into();
        let sanitized = sanitize(custom);
        assert_eq!(sanitized.palette_custom_width, 1080);
        assert_eq!(sanitized.palette_custom_height, 360);
        assert_eq!(sanitized.osd_opacity, 30);
        assert_eq!(sanitized.ping_target, "9.9.9.9");
        assert_eq!(sanitized.palette_dimensions(false), (1080.0, 360.0));
        assert_eq!(sanitized.palette_dimensions(true), (1080.0, 360.0));

        let mut preset_cfg = sanitized;
        PillProfilePreset::GamerHud.apply(&mut preset_cfg);
        assert!(preset_cfg.show_osd);
        assert_eq!(preset_cfg.theme, ThemePreset::CyberHud);
        let json = preset_cfg.export_pill_json().unwrap();
        let mut imported = Config::default();
        imported.import_pill_json(&json).unwrap();
        assert_eq!(imported.theme, ThemePreset::CyberHud);
        assert_eq!(imported.chips, preset_cfg.chips);
        assert!(imported.show_osd);
    }
    #[test]
    fn stale_surfaces_merge_settings_and_nested_edits() {
        let directory = std::env::temp_dir().join(format!(
            "omnimeter-config-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("config.json");
        let original = Config::default();
        let mut studio = original.clone();
        studio.unit = UnitMode::Bits;
        studio.limits.daily.gb = 42.0;
        save_changes_at(&path, &original, &studio).unwrap();
        let mut pill = original.clone();
        pill.floating_pos = Some((123, 456));
        pill.floating_always_on_top = false;
        pill.limits.weekly.gb = 123.0;
        let merged = save_changes_at(&path, &original, &pill).unwrap();
        assert_eq!(merged.unit, UnitMode::Bits);
        assert_eq!(merged.floating_pos, Some((123, 456)));
        assert!(!merged.floating_always_on_top);
        assert_eq!(merged.limits.daily.gb, 42.0);
        assert_eq!(merged.limits.weekly.gb, 123.0);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn configuration_patch_preserves_defaults_for_missing_fields() {
        let base = Config::default();
        let mut edited = base.clone();
        edited.theme = ThemePreset::FluentLight;
        edited.pill_appearance.border = false;
        let mut current = serde_json::json!({ "start_with_windows": false });
        merge_changes(&serde_json::to_value(&base).unwrap(), &serde_json::to_value(&edited).unwrap(), &mut current);
        let merged: Config = serde_json::from_value(current).unwrap();
        assert_eq!(merged.connection, base.connection);
        assert!(merged.floating_always_on_top);
        assert_eq!(merged.theme, ThemePreset::FluentLight);
        assert!(!merged.pill_appearance.border);
        assert!(!merged.start_with_windows);
    }

    #[test]
    fn configuration_patch_removes_positions_without_overwriting_other_changes() {
        let before = serde_json::json!({"positions":{"cpu":[1,2],"ram":[3,4]},"unit":"bytes"});
        let edited = serde_json::json!({"positions":{"ram":[3,4]},"unit":"bytes"});
        let mut current =
            serde_json::json!({"positions":{"cpu":[1,2],"ram":[30,40]},"unit":"bits"});
        merge_changes(&before, &edited, &mut current);
        assert_eq!(
            current,
            serde_json::json!({"positions":{"ram":[30,40]},"unit":"bits"})
        );
    }

    #[test]
    fn custom_theme_colors_presets_and_pill_json_round_trip() {
        assert_eq!(ThemePreset::ALL.len(), 12);
        assert!(ThemePreset::SolarAmber.is_dark(false));
        assert!(ThemePreset::CrimsonNoir.is_dark(false));
        assert!(ThemePreset::ForestMoss.is_dark(false));
        assert!(!ThemePreset::GlacierMist.is_dark(true));
        assert!(!ThemePreset::Custom.is_dark_with(true, false));
        assert!(ThemePreset::Custom.is_dark_with(false, true));

        assert_eq!(CustomTheme::parse_hex("#38bdf8"), Some(0x38BDF8));
        assert_eq!(CustomTheme::parse_hex("f90"), Some(0xFF9900));
        assert_eq!(CustomTheme::parse_hex("invalid"), None);
        assert_eq!(CustomTheme::format_hex(0xFF00_AB12), "#00AB12");

        let comp = CustomTheme::complementary_accent(0x38BDF8, true);
        assert_ne!(comp, 0x38BDF8);

        let mut cfg = Config {
            theme: ThemePreset::Custom,
            custom_theme: CustomTheme {
                dark: false,
                accent_rgb: 0x2563EB,
                secondary_rgb: 0x059669,
                surface_rgb: 0xEEF2F7,
            },
            ..Config::default()
        };
        let json = cfg.export_pill_json().unwrap();
        let mut imported = Config::default();
        imported.import_pill_json(&json).unwrap();
        assert_eq!(imported.theme, ThemePreset::Custom);
        assert_eq!(imported.custom_theme, cfg.custom_theme);

        // Masking out-of-range bits in sanitize
        cfg.custom_theme.accent_rgb = 0xAA11_2233;
        let sanitized = sanitize(cfg);
        assert_eq!(sanitized.custom_theme.accent_rgb, 0x112233);
    }

    #[test]
    fn wellbeing_defaults_classify_and_sanitize() {
        assert_eq!(AppCategory::classify(r"C:\Program Files\Brave\brave.exe", "Brave"), AppCategory::Browsers);
        assert_eq!(AppCategory::classify(r"C:\Apps\VSCode\Code.exe", "Code"), AppCategory::CodeDev);
        assert_eq!(AppCategory::classify(r"C:\Apps\Figma\Figma.exe", "Figma"), AppCategory::Creative);
        assert_eq!(AppCategory::classify(r"D:\Steam\steamapps\common\Game\g.exe", "Game"), AppCategory::Gaming);
        assert_eq!(AppCategory::classify_context("YouTube"), AppCategory::Entertainment);
        assert_eq!(AppCategory::classify_context("YouTube Music"), AppCategory::Audio);
        assert_eq!(AppCategory::classify_context("ani.pm"), AppCategory::Entertainment);
        assert_eq!(AppCategory::classify_context("GitHub"), AppCategory::CodeDev);
        assert_eq!(AppCategory::classify_context("Gemini"), AppCategory::AiResearch);
        assert_eq!(AppCategory::classify_context("X / Twitter"), AppCategory::Social);
        assert_eq!(AppCategory::classify_context("WhatsApp Web"), AppCategory::Communication);
        assert_eq!(friendly_app_name(r"C:\Tools\qbittorrent.exe", "qbittorrent"), "qBittorrent");
        assert_eq!(friendly_app_name(r"C:\Tools\mpc-hc64.exe", ""), "MPC-HC");

        // Backward-compatibility alias test for legacy category names in saved config.json
        let legacy: AppCategory = serde_json::from_str(r#""work_dev""#).unwrap();
        assert_eq!(legacy, AppCategory::CodeDev);
        let legacy_media: AppCategory = serde_json::from_str(r#""media""#).unwrap();
        assert_eq!(legacy_media, AppCategory::Entertainment);

        let mut cfg = Config::default();
        assert!(cfg.wellbeing.enabled);
        assert!(!cfg.wellbeing.track_window_context);
        assert_eq!(cfg.wellbeing.idle_threshold_secs, 120);
        cfg.wellbeing.idle_threshold_secs = 5;
        cfg.wellbeing.focus_minutes = 999;
        cfg.wellbeing.app_limits.insert("C:\\Apps\\Brave.EXE".into(), AppLimitRule { daily_mins: 60, action: LimitAction::Nudge });
        cfg.wellbeing.app_limits.insert("zero.exe".into(), AppLimitRule { daily_mins: 0, action: LimitAction::Notify });
        cfg.wellbeing.context_overrides.insert(" YouTube ".into(), AppCategory::AiResearch);
        let s = sanitize(cfg);
        assert_eq!(s.wellbeing.idle_threshold_secs, 30);
        assert_eq!(s.wellbeing.focus_minutes, 180);
        assert!(s.wellbeing.app_limits.contains_key(r"c:\apps\brave.exe"));
        assert!(!s.wellbeing.app_limits.contains_key("zero.exe"));
        assert_eq!(s.wellbeing.category_for_context("YouTube", "chrome.exe", "Chrome"), AppCategory::AiResearch);
    }
}
