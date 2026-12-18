use super::{Config, ThemePreset};
use serde::{Deserialize, Serialize};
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
        Self {
            shape: PillShape::Rounded,
            radius: 9,
            spacing: PillSpacing::Balanced,
            opacity: 100,
            border: true,
            shadow: PillShadow::Subtle,
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
                c.chips = vec![
                    MetricChip::Net,
                    MetricChip::Cpu,
                    MetricChip::Ram,
                    MetricChip::Disk,
                ];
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

/// Semantic pill/chip threshold configuration (warning and hot/critical levels).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricThresholds {
    pub cpu_warn_pct: f32,
    pub cpu_hot_pct: f32,
    pub ram_warn_pct: f32,
    pub ram_hot_pct: f32,
    pub gpu_warn_pct: f32,
    pub gpu_hot_pct: f32,
    pub battery_low_pct: f32,
}

impl Default for MetricThresholds {
    fn default() -> Self {
        Self {
            cpu_warn_pct: 72.0,
            cpu_hot_pct: 88.0,
            ram_warn_pct: 82.0,
            ram_hot_pct: 92.0,
            gpu_warn_pct: 85.0,
            gpu_hot_pct: 94.0,
            battery_low_pct: 20.0,
        }
    }
}

/// Per-game Gaming OSD layout and metric visibility override.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OsdGameProfile {
    pub corner: OsdCorner,
    pub opacity: u8,
    pub show_fps: bool,
    pub show_01pct_low: bool,
    pub show_stutters: bool,
    pub show_frametime_graph: bool,
    pub show_bottleneck: bool,
    pub chips: Vec<MetricChip>,
}

impl Default for OsdGameProfile {
    fn default() -> Self {
        Self {
            corner: OsdCorner::TopLeft,
            opacity: 88,
            show_fps: true,
            show_01pct_low: true,
            show_stutters: true,
            show_frametime_graph: true,
            show_bottleneck: true,
            chips: vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram],
        }
    }
}

/// Deterministic frame/compute bottleneck detector for Gaming OSD v2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottleneckKind {
    Balanced,
    GpuBound,
    CpuBound,
    VramHigh,
}

impl BottleneckKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::GpuBound => "GPU Bound",
            Self::CpuBound => "CPU Bound",
            Self::VramHigh => "VRAM High",
        }
    }
}

/// Classifies the dominant compute/memory bottleneck from current GPU, CPU, and VRAM pressure.
pub fn bottleneck_badge(
    cpu_pct: f32,
    gpu_pct: f32,
    vram_used_bytes: u64,
    vram_total_bytes: u64,
) -> Option<BottleneckKind> {
    let cpu_ok = cpu_pct.is_finite() && cpu_pct >= 0.0;
    let gpu_ok = gpu_pct.is_finite() && gpu_pct >= 0.0;
    let vram_pct = if vram_total_bytes > 0 && vram_used_bytes != u64::MAX {
        Some((vram_used_bytes as f64 / vram_total_bytes as f64) * 100.0)
    } else {
        None
    };
    if vram_pct.is_some_and(|p| p >= 90.0) {
        return Some(BottleneckKind::VramHigh);
    }
    if !cpu_ok || !gpu_ok {
        return None;
    }
    if gpu_pct >= 92.0 && cpu_pct < 82.0 {
        Some(BottleneckKind::GpuBound)
    } else if cpu_pct >= 85.0 && gpu_pct < 85.0 {
        Some(BottleneckKind::CpuBound)
    } else {
        Some(BottleneckKind::Balanced)
    }
}

/// Hides idle/unavailable optional chips when Conditional Visibility is active while keeping at least one chip.
#[allow(clippy::too_many_arguments)]
pub fn filter_conditional_chips(
    chips: &[MetricChip],
    cpu_pct: f32,
    gpu_pct: f32,
    disk_bps: f32,
    ping_ms: Option<f32>,
    has_battery: bool,
    battery_pct: f32,
    ac_online: bool,
    focus_active: bool,
) -> Vec<MetricChip> {
    let mut out = Vec::with_capacity(chips.len());
    for &chip in chips {
        let keep = match chip {
            MetricChip::Net | MetricChip::Ram => true,
            MetricChip::Cpu => cpu_pct.is_finite() && cpu_pct >= 2.0,
            MetricChip::Gpu => gpu_pct.is_finite() && gpu_pct >= 3.0,
            MetricChip::Disk => disk_bps.is_finite() && disk_bps >= 512.0 * 1024.0,
            MetricChip::Ping => ping_ms.is_some_and(|p| p.is_finite() && p >= 0.0),
            MetricChip::Battery => {
                has_battery && battery_pct.is_finite() && (!ac_online || battery_pct < 98.0)
            }
            MetricChip::Focus => focus_active,
        };
        if keep {
            out.push(chip);
        }
    }
    if out.is_empty() && !chips.is_empty() {
        out.push(chips[0]);
    }
    out
}
