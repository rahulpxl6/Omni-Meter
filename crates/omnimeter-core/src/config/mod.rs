//! User configuration stored atomically in %LOCALAPPDATA%\OmniMeter\config.json.

mod limits;
mod pill;
mod theme;
mod wellbeing;

pub use limits::{
    AlertRules, AppLimitRule, BarShows, Limit, LimitAction, Limits, NetworkQuotaRule,
};
pub use pill::{
    bottleneck_badge, filter_conditional_chips, BottleneckKind, Connection, MeterLayout,
    MetricChip, MetricThresholds, MultiMonitorMode, OsdCorner, OsdGameProfile, OsdShortcut,
    PaletteShortcut, PaletteSizeMode, PillAppearance, PillClickAction, PillGrouping,
    PillProfilePreset, PillShadow, PillShape, PillSpacing, Placement,
};
pub use theme::{CustomTheme, Heat, ThemePreset};
pub use wellbeing::{
    app_history_identity, app_history_identity_nonblocking, canonical_context_name,
    friendly_app_name, friendly_app_name_nonblocking, is_self_app_exe, is_system_overlay_exe,
    AppCategory, FocusSessionKind, ProductivityTier, WellbeingConfig,
};

use crate::format::{Decimals, UnitMode};
use omnimeter_ipc::instance_suffix;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
pub const DECIMAL_MB: f64 = 1_000_000.0;
pub const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperatingMode {
    Eco,
    #[default]
    Balanced,
    Performance,
    Diagnostic,
}

impl OperatingMode {
    pub const ALL: [Self; 4] = [
        Self::Eco,
        Self::Balanced,
        Self::Performance,
        Self::Diagnostic,
    ];

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Balanced => 0,
            Self::Eco => 1,
            Self::Performance => 2,
            Self::Diagnostic => 3,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Eco,
            2 => Self::Performance,
            3 => Self::Diagnostic,
            _ => Self::Balanced,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
            Self::Diagnostic => "Diagnostic",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Eco => {
                "Minimal battery & idle wakes; stretches GPU/thermal/ping intervals on DC."
            }
            Self::Balanced => {
                "Adapts secondary polling on battery or idle while keeping 1 Hz core metrics."
            }
            Self::Performance => "Continuous responsive 1 Hz telemetry across AC and battery.",
            Self::Diagnostic => {
                "Maximum sensor freshness and full hardware probing for troubleshooting."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayIconMode {
    #[default]
    Static,
    CpuLoad,
    NetBandwidth,
}

impl TrayIconMode {
    pub const ALL: [Self; 3] = [Self::Static, Self::CpuLoad, Self::NetBandwidth];

    pub fn label(self) -> &'static str {
        match self {
            Self::Static => "Static Brand",
            Self::CpuLoad => "CPU Load Meter",
            Self::NetBandwidth => "Network Bars",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Static => "Classic static OmniMeter notification-area emblem.",
            Self::CpuLoad => {
                "Draws a live miniature CPU percentage meter right inside the tray icon."
            }
            Self::NetBandwidth => {
                "Draws dual live download and upload activity bars inside the tray icon."
            }
        }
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Csv,
    Json,
    #[default]
    Both,
}

impl ExportFormat {
    pub const ALL: [Self; 3] = [Self::Csv, Self::Json, Self::Both];

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Json => "JSON",
            Self::Both => "CSV + JSON",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWidget {
    NetworkChart,
    ComputeKpis,
    WellbeingStrip,
    ComputeChart,
    HealthStrip,
    CoresAndStorage,
}

impl OverviewWidget {
    pub const DEFAULT_ORDER: [Self; 6] = [
        Self::NetworkChart,
        Self::ComputeKpis,
        Self::WellbeingStrip,
        Self::ComputeChart,
        Self::HealthStrip,
        Self::CoresAndStorage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NetworkChart => "Interface throughput chart",
            Self::ComputeKpis => "CPU / Memory / GPU cards",
            Self::WellbeingStrip => "Digital Wellbeing strip",
            Self::ComputeChart => "Compute telemetry chart",
            Self::HealthStrip => "System Health diagnosis",
            Self::CoresAndStorage => "CPU cores & physical drives",
        }
    }
}

pub const MAX_PILL_PROFILE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaintenanceConfig {
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_days: u32,
    pub auto_backup_keep: u32,
    pub auto_backup_dir: String,
    pub encrypt_auto_backups: bool,
    pub auto_export_enabled: bool,
    pub auto_export_interval_days: u32,
    pub auto_export_format: ExportFormat,
    pub auto_export_keep: u32,
    pub auto_export_dir: String,
    pub update_repo: String,
}

impl Default for MaintenanceConfig {
    fn default() -> Self {
        Self {
            auto_backup_enabled: true,
            auto_backup_interval_days: 7,
            auto_backup_keep: 5,
            auto_backup_dir: String::new(),
            encrypt_auto_backups: false,
            auto_export_enabled: false,
            auto_export_interval_days: 7,
            auto_export_format: ExportFormat::Both,
            auto_export_keep: 5,
            auto_export_dir: String::new(),
            update_repo: crate::updater::DEFAULT_GITHUB_REPO.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub connection: Connection,
    pub operating_mode: OperatingMode,
    pub exclude_lan_from_live_speeds: bool,
    pub exclude_lan_from_app_history: bool,
    pub lan_private_ranges: bool,
    /// When false (default), CGNAT `100.64.0.0/10` counts as WAN so mobile hotspot/Starlink ISPs aren't zeroed.
    pub treat_cgnat_as_lan: bool,
    /// Optional comma-separated custom LAN CIDR overrides (e.g. `100.64.0.0/10, 198.18.0.0/15`).
    pub custom_lan_cidrs: String,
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
    pub taskbar_auto_compact: bool,
    pub taskbar_lock_position: bool,
    pub conditional_pill_chips: bool,
    pub pill_hover_expand: bool,
    pub auto_profile_switch: bool,
    pub app_profile_rules: BTreeMap<String, PillProfilePreset>,
    pub metric_thresholds: MetricThresholds,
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
    pub tray_icon_mode: TrayIconMode,
    pub keep_background_on_close: bool,
    pub show_osd: bool,
    pub osd_corner: OsdCorner,
    pub osd_chips: Vec<MetricChip>,
    pub osd_opacity: u8,
    pub osd_show_fps: bool,
    pub osd_show_01pct_low: bool,
    pub osd_show_stutters: bool,
    pub osd_auto_fullscreen: bool,
    pub osd_show_frametime_graph: bool,
    pub osd_show_bottleneck: bool,
    pub osd_game_profiles: BTreeMap<String, OsdGameProfile>,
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
    pub hourly_retention_days: u32,
    pub studio_basic_mode: bool,
    pub privacy_pause: bool,
    pub overview_widget_order: Vec<OverviewWidget>,
    pub overview_hidden_widgets: Vec<OverviewWidget>,
    pub srum_last_imported_ms: Option<i64>,
    pub auto_update: bool,
    pub studio_bounds: Option<(i32, i32, i32, i32)>,
    pub studio_sidebar_collapsed: bool,
    pub studio_activity_col_mask: u16,
    pub studio_activity_col_widths: BTreeMap<String, f32>,
    pub tour_completed: bool,
    pub limits: Limits,
    pub alerts: AlertRules,
    pub wellbeing: WellbeingConfig,
    pub maintenance: MaintenanceConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            connection: Connection::Auto,
            operating_mode: OperatingMode::Balanced,
            exclude_lan_from_live_speeds: false,
            exclude_lan_from_app_history: false,
            lan_private_ranges: true,
            treat_cgnat_as_lan: false,
            custom_lan_cidrs: String::new(),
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
            taskbar_auto_compact: true,
            taskbar_lock_position: false,
            conditional_pill_chips: false,
            pill_hover_expand: true,
            auto_profile_switch: false,
            app_profile_rules: BTreeMap::new(),
            metric_thresholds: MetricThresholds::default(),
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
            tray_icon_mode: TrayIconMode::Static,
            keep_background_on_close: true,
            show_osd: false,
            osd_corner: OsdCorner::default(),
            osd_chips: vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram],
            osd_opacity: 88,
            osd_show_fps: true,
            osd_show_01pct_low: true,
            osd_show_stutters: true,
            osd_auto_fullscreen: false,
            osd_show_frametime_graph: true,
            osd_show_bottleneck: true,
            osd_game_profiles: BTreeMap::new(),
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
            hourly_retention_days: 365,
            studio_basic_mode: true,
            privacy_pause: false,
            overview_widget_order: OverviewWidget::DEFAULT_ORDER.to_vec(),
            overview_hidden_widgets: Vec::new(),
            srum_last_imported_ms: None,
            auto_update: true,
            studio_bounds: None,
            studio_sidebar_collapsed: false,
            studio_activity_col_mask: 0x00FF,
            studio_activity_col_widths: BTreeMap::new(),
            tour_completed: false,
            limits: Limits::default(),
            alerts: AlertRules::default(),
            wellbeing: WellbeingConfig::default(),
            maintenance: MaintenanceConfig::default(),
        }
    }
}

impl Config {
    /// Returns a matching `PillProfilePreset` override for the foreground app when auto-switching is enabled.
    pub fn visible_overview_widgets(&self) -> Vec<OverviewWidget> {
        let mut out = Vec::with_capacity(OverviewWidget::DEFAULT_ORDER.len());
        for &w in &self.overview_widget_order {
            if !self.overview_hidden_widgets.contains(&w) && !out.contains(&w) {
                out.push(w);
            }
        }
        for &w in &OverviewWidget::DEFAULT_ORDER {
            if !self.overview_hidden_widgets.contains(&w)
                && !self.overview_widget_order.contains(&w)
                && !out.contains(&w)
            {
                out.push(w);
            }
        }
        out
    }

    pub fn effective_profile_for_app(&self, app_key: &str) -> Option<PillProfilePreset> {
        if !self.auto_profile_switch || self.app_profile_rules.is_empty() {
            return None;
        }
        let key = app_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(&preset) = self.app_profile_rules.get(&key) {
            return Some(preset);
        }
        let base = key.rsplit(['\\', '/']).next().unwrap_or(&key);
        if let Some(&preset) = self.app_profile_rules.get(base) {
            return Some(preset);
        }
        let stem = base.strip_suffix(".exe").unwrap_or(base);
        self.app_profile_rules.iter().find_map(|(rule_k, &preset)| {
            let rk = rule_k.rsplit(['\\', '/']).next().unwrap_or(rule_k);
            let r_stem = rk.strip_suffix(".exe").unwrap_or(rk);
            (r_stem == stem).then_some(preset)
        })
    }

    pub fn effective_animations(&self) -> bool {
        self.animations && crate::sys::windows_animations_enabled()
    }

    pub fn effective_osd_for_app(&self, app_key: &str) -> OsdGameProfile {
        let base = OsdGameProfile {
            corner: self.osd_corner,
            opacity: self.osd_opacity,
            show_fps: self.osd_show_fps,
            show_01pct_low: self.osd_show_01pct_low,
            show_stutters: self.osd_show_stutters,
            show_frametime_graph: self.osd_show_frametime_graph,
            show_bottleneck: self.osd_show_bottleneck,
            chips: self.osd_chips.clone(),
        };
        if self.osd_game_profiles.is_empty() {
            return base;
        }
        let key = app_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return base;
        }
        if let Some(p) = self.osd_game_profiles.get(&key) {
            return p.clone();
        }
        let exe_base = key.rsplit(['\\', '/']).next().unwrap_or(&key);
        if let Some(p) = self.osd_game_profiles.get(exe_base) {
            return p.clone();
        }
        let stem = exe_base.strip_suffix(".exe").unwrap_or(exe_base);
        self.osd_game_profiles
            .iter()
            .find_map(|(rule_k, prof)| {
                let rk = rule_k.rsplit(['\\', '/']).next().unwrap_or(rule_k);
                let r_stem = rk.strip_suffix(".exe").unwrap_or(rk);
                (r_stem == stem).then(|| prof.clone())
            })
            .unwrap_or(base)
    }

    pub fn use_24h_clock(&self) -> bool {
        self.clock_format.use_24h()
    }

    pub fn resolved_backup_dir(&self) -> PathBuf {
        let custom = self.maintenance.auto_backup_dir.trim();
        if !custom.is_empty() {
            PathBuf::from(custom)
        } else {
            data_dir().join("backups")
        }
    }

    pub fn resolved_export_dir(&self) -> PathBuf {
        let custom = self.maintenance.auto_export_dir.trim();
        if !custom.is_empty() {
            PathBuf::from(custom)
        } else {
            data_dir().join("exports")
        }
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
            osd_show_01pct_low: self.osd_show_01pct_low,
            osd_show_stutters: self.osd_show_stutters,
            osd_auto_fullscreen: self.osd_auto_fullscreen,
            osd_show_frametime_graph: self.osd_show_frametime_graph,
            osd_show_bottleneck: self.osd_show_bottleneck,
            osd_game_profiles: self.osd_game_profiles.clone(),
            taskbar_auto_compact: self.taskbar_auto_compact,
            taskbar_lock_position: self.taskbar_lock_position,
            conditional_pill_chips: self.conditional_pill_chips,
            pill_hover_expand: self.pill_hover_expand,
            auto_profile_switch: self.auto_profile_switch,
            app_profile_rules: self.app_profile_rules.clone(),
            metric_thresholds: self.metric_thresholds,
        };
        serde_json::to_string_pretty(&p).map_err(|e| e.to_string())
    }

    pub fn import_pill_json(&mut self, json: &str) -> Result<(), String> {
        let trimmed = json.trim_start_matches('\u{feff}');
        if trimmed.len() > MAX_PILL_PROFILE_BYTES {
            return Err(format!(
                "Pill profile JSON exceeds the {MAX_PILL_PROFILE_BYTES}-byte safety limit"
            ));
        }
        let p: PillProfileExport =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid pill profile JSON: {e}"))?;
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
        self.osd_show_01pct_low = p.osd_show_01pct_low;
        self.osd_show_stutters = p.osd_show_stutters;
        self.osd_auto_fullscreen = p.osd_auto_fullscreen;
        self.osd_show_frametime_graph = p.osd_show_frametime_graph;
        self.osd_show_bottleneck = p.osd_show_bottleneck;
        self.osd_game_profiles = p.osd_game_profiles;
        self.taskbar_auto_compact = p.taskbar_auto_compact;
        self.taskbar_lock_position = p.taskbar_lock_position;
        self.conditional_pill_chips = p.conditional_pill_chips;
        self.pill_hover_expand = p.pill_hover_expand;
        self.auto_profile_switch = p.auto_profile_switch;
        self.app_profile_rules = p.app_profile_rules;
        self.metric_thresholds = p.metric_thresholds;
        *self = sanitize(self.clone());
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
    pub osd_show_01pct_low: bool,
    pub osd_show_stutters: bool,
    pub osd_auto_fullscreen: bool,
    pub osd_show_frametime_graph: bool,
    pub osd_show_bottleneck: bool,
    pub osd_game_profiles: BTreeMap<String, OsdGameProfile>,
    pub taskbar_auto_compact: bool,
    #[serde(default)]
    pub taskbar_lock_position: bool,
    pub conditional_pill_chips: bool,
    pub pill_hover_expand: bool,
    pub auto_profile_switch: bool,
    pub app_profile_rules: BTreeMap<String, PillProfilePreset>,
    pub metric_thresholds: MetricThresholds,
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
            osd_show_01pct_low: d.osd_show_01pct_low,
            osd_show_stutters: d.osd_show_stutters,
            osd_auto_fullscreen: d.osd_auto_fullscreen,
            osd_show_frametime_graph: d.osd_show_frametime_graph,
            osd_show_bottleneck: d.osd_show_bottleneck,
            osd_game_profiles: d.osd_game_profiles,
            taskbar_auto_compact: d.taskbar_auto_compact,
            taskbar_lock_position: d.taskbar_lock_position,
            conditional_pill_chips: d.conditional_pill_chips,
            pill_hover_expand: d.pill_hover_expand,
            auto_profile_switch: d.auto_profile_switch,
            app_profile_rules: d.app_profile_rules,
            metric_thresholds: d.metric_thresholds,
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

fn is_cargo_test_path(path: &std::path::Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let in_deps_dir = parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("deps"));
    let in_build_out_dir = parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("out"))
        && path
            .components()
            .any(|component| component.as_os_str().eq_ignore_ascii_case("build"));
    let has_cargo_hash_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|stem| stem.rsplit_once('-'))
        .is_some_and(|(_, hash)| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
    (in_deps_dir || in_build_out_dir) && has_cargo_hash_stem
}

fn resolve_data_dir_from(
    env_data_dir: Option<std::ffi::OsString>,
    portable_env: Option<std::ffi::OsString>,
    current_exe: Option<&std::path::Path>,
    local_app_data: Option<std::ffi::OsString>,
    is_test_build: bool,
) -> PathBuf {
    if let Some(dir) = env_data_dir {
        return PathBuf::from(dir);
    }
    // Keep unit/integration test binaries isolated from the user's live %LOCALAPPDATA%\OmniMeter folder,
    // even when downstream crates compile omnimeter-core without #[cfg(test)].
    if is_test_build || current_exe.is_some_and(is_cargo_test_path) {
        return std::env::temp_dir().join(format!("omnimeter-test-{}", std::process::id()));
    }
    let want_portable_env = portable_env
        .as_deref()
        .and_then(|s| s.to_str())
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"));
    if let Some(exe_dir) = current_exe.and_then(|p| p.parent()) {
        if want_portable_env || exe_dir.join("portable.mode").is_file() {
            return exe_dir.join("OmniMeterData");
        }
    }
    local_app_data
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OmniMeter")
}

pub fn data_dir() -> PathBuf {
    let cur_exe = std::env::current_exe().ok();
    let dir = resolve_data_dir_from(
        std::env::var_os("OMNIMETER_DATA_DIR"),
        std::env::var_os("OMNIMETER_PORTABLE"),
        cur_exe.as_deref(),
        std::env::var_os("LOCALAPPDATA"),
        cfg!(test),
    );
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn db_location_pointer_path() -> PathBuf {
    data_dir().join("db_location.txt")
}

pub fn custom_db_dir_override() -> Option<PathBuf> {
    let raw = std::fs::read_to_string(db_location_pointer_path()).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dir = PathBuf::from(trimmed);
    dir.is_absolute().then_some(dir)
}

pub fn set_custom_db_dir_override(dir: Option<&std::path::Path>) -> std::io::Result<()> {
    let ptr = db_location_pointer_path();
    match dir {
        Some(path) => {
            let trimmed = path.to_string_lossy().trim().to_string();
            if trimmed.is_empty() {
                if ptr.exists() {
                    let _ = std::fs::remove_file(&ptr);
                }
                return Ok(());
            }
            if !path.is_absolute() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Choose an absolute folder path for telemetry.db",
                ));
            }
            std::fs::create_dir_all(path)?;
            write_atomic(&ptr, &trimmed)
        }
        None => {
            if ptr.exists() {
                std::fs::remove_file(&ptr)?;
            }
            Ok(())
        }
    }
}

pub fn db_path() -> PathBuf {
    custom_db_dir_override()
        .unwrap_or_else(data_dir)
        .join("telemetry.db")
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
    let path = config_path();
    let lock = configuration_lock(&path).ok();
    let _guard = lock.as_ref().and_then(|lock| lock.acquire());
    for attempt in 0..4 {
        match std::fs::read_to_string(&path) {
            Ok(s) => {
                return serde_json::from_str(s.trim_start_matches('\u{feff}'))
                    .map(sanitize)
                    .unwrap_or_default();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
            Err(_) if attempt < 3 => std::thread::sleep(Duration::from_millis(12)),
            Err(_) => return Config::default(),
        }
    }
    Config::default()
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
    c.font_size = if c.font_size.is_finite() {
        c.font_size.clamp(8.5, 16.0)
    } else {
        10.5
    };
    c.offset = c.offset.clamp(-4000, 4000);
    c.keep_minutes_days = c.keep_minutes_days.clamp(1, 3650);
    c.hourly_retention_days = c.hourly_retention_days.clamp(7, 3650);
    c.custom_lan_cidrs = c.custom_lan_cidrs.trim().to_string();
    c.alerts.idle_bg_spike_mb_per_min = if c.alerts.idle_bg_spike_mb_per_min.is_finite() {
        c.alerts.idle_bg_spike_mb_per_min.clamp(0.0, 100_000.0)
    } else {
        50.0
    };
    c.wellbeing.excluded_apps = c
        .wellbeing
        .excluded_apps
        .into_iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    c.wellbeing.excluded_apps.sort();
    c.wellbeing.excluded_apps.dedup();
    c.wellbeing.excluded_domains = c
        .wellbeing
        .excluded_domains
        .into_iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    c.wellbeing.excluded_domains.sort();
    c.wellbeing.excluded_domains.dedup();
    c.limits.per_network_quotas.retain(|k, rule| {
        !k.trim().is_empty() && {
            rule.renewal_day = rule.renewal_day.min(28);
            if !rule.daily_gb.is_finite() || rule.daily_gb < 0.0 {
                rule.daily_gb = 0.0;
            }
            if !rule.monthly_gb.is_finite() || rule.monthly_gb < 0.0 {
                rule.monthly_gb = 0.0;
            }
            true
        }
    });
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
    dedup_chips(
        &mut c.osd_chips,
        &[MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram],
    );
    if let Some((x, y, w, h)) = c.studio_bounds {
        c.studio_bounds = Some((x, y, w.clamp(640, 7680), h.clamp(520, 4320)));
    }
    let masked = c.studio_activity_col_mask & 0x00FF;
    c.studio_activity_col_mask = if masked == 0 { 0x00FF } else { masked };
    c.studio_activity_col_widths = std::mem::take(&mut c.studio_activity_col_widths)
        .into_iter()
        .filter_map(|(k, w)| {
            let key = k.trim().to_string();
            (!key.is_empty() && w.is_finite()).then(|| (key, w.clamp(40.0, 1200.0)))
        })
        .collect();
    c.palette_custom_width = c.palette_custom_width.clamp(420, 1080);
    c.palette_custom_height = c.palette_custom_height.clamp(360, 860);
    c.osd_opacity = c.osd_opacity.clamp(30, 100);
    c.ping_target = c.ping_target.trim().to_string();
    if c.ping_target.is_empty() {
        c.ping_target = "1.1.1.1".into();
    }
    let h = &mut c.heat;
    let sanitize_rate = |v: f64, fallback: f64| {
        if v.is_finite() {
            v.clamp(1024.0, 1_000_000_000_000.0)
        } else {
            fallback
        }
    };
    h.busy = sanitize_rate(h.busy, DECIMAL_MB);
    h.heavy = sanitize_rate(h.heavy, 10.0 * DECIMAL_MB).max(h.busy * 1.01);
    h.extreme = sanitize_rate(h.extreme, 40.0 * DECIMAL_MB).max(h.heavy * 1.01);
    let sanitize_f32 = |v: &mut f32, lo: f32, hi: f32, fallback: f32| {
        *v = if v.is_finite() {
            v.clamp(lo, hi)
        } else {
            fallback
        };
    };
    sanitize_f32(&mut c.alerts.cpu_temp_c, 40.0, 125.0, 90.0);
    sanitize_f32(&mut c.alerts.gpu_temp_c, 40.0, 125.0, 85.0);
    sanitize_f32(&mut c.alerts.nvme_temp_c, 30.0, 110.0, 70.0);
    sanitize_f32(&mut c.alerts.high_ping_ms, 10.0, 5000.0, 150.0);
    sanitize_f32(&mut c.alerts.cpu_sustained_pct, 10.0, 100.0, 95.0);
    c.alerts.sustained_secs = c.alerts.sustained_secs.clamp(5, 3600);
    c.alerts.app_hourly_gb_limit = if c.alerts.app_hourly_gb_limit.is_finite() {
        c.alerts.app_hourly_gb_limit.clamp(0.0, 10_000.0)
    } else {
        0.0
    };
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
    c.wellbeing.category_limits = c
        .wellbeing
        .category_limits
        .into_iter()
        .filter(|(_, v)| v.daily_mins > 0)
        .map(|(cat, mut v)| {
            v.daily_mins = v.daily_mins.clamp(1, 1440);
            (cat, v)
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
    c.wellbeing.day_rollover_hour = c.wellbeing.day_rollover_hour.min(12);
    c.wellbeing.weekend_daily_screen_limit_mins =
        c.wellbeing.weekend_daily_screen_limit_mins.min(1440);
    c.wellbeing.weekend_bedtime_start_hour = c.wellbeing.weekend_bedtime_start_hour.min(23);
    c.wellbeing.weekend_bedtime_end_hour = c.wellbeing.weekend_bedtime_end_hour.min(23);
    let mut normalized_custom: Vec<String> = Vec::new();
    for raw in std::mem::take(&mut c.wellbeing.custom_categories) {
        if let Some(label) = WellbeingConfig::normalize_custom_label(&raw) {
            if !normalized_custom
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&label))
            {
                normalized_custom.push(label);
            }
        }
    }
    c.wellbeing.custom_app_categories = std::mem::take(&mut c.wellbeing.custom_app_categories)
        .into_iter()
        .filter_map(|(k, v)| {
            let key = k.trim().to_ascii_lowercase();
            let label = WellbeingConfig::normalize_custom_label(&v)?;
            if key.is_empty() {
                return None;
            }
            if !normalized_custom
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&label))
            {
                normalized_custom.push(label.clone());
            }
            Some((key, label))
        })
        .collect();
    c.wellbeing.custom_context_categories =
        std::mem::take(&mut c.wellbeing.custom_context_categories)
            .into_iter()
            .filter_map(|(k, v)| {
                let key = k.trim().to_ascii_lowercase();
                let label = WellbeingConfig::normalize_custom_label(&v)?;
                if key.is_empty() {
                    return None;
                }
                if !normalized_custom
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&label))
                {
                    normalized_custom.push(label.clone());
                }
                Some((key, label))
            })
            .collect();
    c.wellbeing.custom_categories = normalized_custom;
    c.maintenance.auto_backup_interval_days = c.maintenance.auto_backup_interval_days.clamp(1, 90);
    c.maintenance.auto_backup_keep = c.maintenance.auto_backup_keep.clamp(1, 30);
    c.maintenance.auto_backup_dir = c.maintenance.auto_backup_dir.trim().to_string();
    c.maintenance.auto_export_interval_days = c.maintenance.auto_export_interval_days.clamp(1, 90);
    c.maintenance.auto_export_keep = c.maintenance.auto_export_keep.clamp(1, 30);
    c.maintenance.auto_export_dir = c.maintenance.auto_export_dir.trim().to_string();
    c.maintenance.update_repo = crate::updater::normalize_github_repo(&c.maintenance.update_repo)
        .unwrap_or_else(|_| crate::updater::DEFAULT_GITHUB_REPO.to_string());
    c.overview_widget_order = {
        let mut order = Vec::with_capacity(OverviewWidget::DEFAULT_ORDER.len());
        for w in c.overview_widget_order {
            if !order.contains(&w) {
                order.push(w);
            }
        }
        for w in OverviewWidget::DEFAULT_ORDER {
            if !order.contains(&w) {
                order.push(w);
            }
        }
        order
    };
    c.overview_hidden_widgets = {
        let mut hidden = Vec::new();
        for w in c.overview_hidden_widgets {
            if !hidden.contains(&w) {
                hidden.push(w);
            }
        }
        hidden
    };
    c.app_profile_rules = std::mem::take(&mut c.app_profile_rules)
        .into_iter()
        .filter_map(|(k, preset)| {
            let clean = k.trim().to_ascii_lowercase();
            (!clean.is_empty()).then_some((clean, preset))
        })
        .collect();
    sanitize_f32(&mut c.metric_thresholds.cpu_warn_pct, 20.0, 98.0, 72.0);
    sanitize_f32(
        &mut c.metric_thresholds.cpu_hot_pct,
        (c.metric_thresholds.cpu_warn_pct + 2.0).min(99.0),
        100.0,
        88.0,
    );
    sanitize_f32(&mut c.metric_thresholds.ram_warn_pct, 20.0, 98.0, 82.0);
    sanitize_f32(
        &mut c.metric_thresholds.ram_hot_pct,
        (c.metric_thresholds.ram_warn_pct + 2.0).min(99.0),
        100.0,
        92.0,
    );
    sanitize_f32(&mut c.metric_thresholds.gpu_warn_pct, 20.0, 98.0, 85.0);
    sanitize_f32(
        &mut c.metric_thresholds.gpu_hot_pct,
        (c.metric_thresholds.gpu_warn_pct + 2.0).min(99.0),
        100.0,
        94.0,
    );
    sanitize_f32(&mut c.metric_thresholds.battery_low_pct, 5.0, 50.0, 20.0);
    c.osd_game_profiles = std::mem::take(&mut c.osd_game_profiles)
        .into_iter()
        .filter_map(|(k, mut prof)| {
            let clean = k.trim().to_ascii_lowercase();
            if clean.is_empty() {
                return None;
            }
            prof.opacity = prof.opacity.clamp(30, 100);
            dedup_chips(
                &mut prof.chips,
                &[MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram],
            );
            Some((clean, prof))
        })
        .collect();
    c
}

/// Atomic file write with brief retry on Windows AV/reader sharing locks.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), id));
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        let _ = f.sync_all();
    }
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
        .acquire_for(800)
        .ok_or_else(|| std::io::Error::other("Configuration is busy; try again"))?;
    let mut current = match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(v) => v,
            Err(e) => {
                crate::sys::log(&format!(
                    "Recovering malformed config {}: {e}",
                    path.display()
                ));
                serde_json::to_value(base).map_err(std::io::Error::other)?
            }
        },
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
        .acquire_for(800)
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
        assert_eq!(
            s2.osd_chips,
            vec![MetricChip::Cpu, MetricChip::Gpu, MetricChip::Ram]
        );
        assert_eq!(s2.font, "Inter");

        let legacy: Config = serde_json::from_str(r#"{"ping_target":"8.8.8.8"}"#).unwrap();
        assert!(legacy.lan_private_ranges);
        assert_eq!(legacy.osd_corner, OsdCorner::TopLeft);
        assert_eq!(
            legacy.pill_click_action,
            PillClickAction::HudOnSingleStudioOnDouble
        );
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
        merge_changes(
            &serde_json::to_value(&base).unwrap(),
            &serde_json::to_value(&edited).unwrap(),
            &mut current,
        );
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
        assert_eq!(
            AppCategory::classify(r"C:\Program Files\Brave\brave.exe", "Brave"),
            AppCategory::Browsers
        );
        assert_eq!(
            AppCategory::classify(r"C:\Apps\VSCode\Code.exe", "Code"),
            AppCategory::CodeDev
        );
        assert_eq!(
            AppCategory::classify(r"C:\Apps\Figma\Figma.exe", "Figma"),
            AppCategory::Creative
        );
        assert_eq!(
            AppCategory::classify(r"D:\Steam\steamapps\common\Game\g.exe", "Game"),
            AppCategory::Gaming
        );
        assert_eq!(
            AppCategory::classify_context("YouTube"),
            AppCategory::Entertainment
        );
        assert_eq!(
            AppCategory::classify_context("YouTube Music"),
            AppCategory::Audio
        );
        assert_eq!(
            AppCategory::classify_context("ani.pm"),
            AppCategory::Entertainment
        );
        assert_eq!(
            AppCategory::classify_context("GitHub"),
            AppCategory::CodeDev
        );
        assert_eq!(
            AppCategory::classify_context("Gemini"),
            AppCategory::AiResearch
        );
        assert_eq!(
            AppCategory::classify_context("X / Twitter"),
            AppCategory::Social
        );
        assert_eq!(
            AppCategory::classify_context("WhatsApp Web"),
            AppCategory::Communication
        );
        assert_eq!(
            friendly_app_name(r"C:\Tools\qbittorrent.exe", "qbittorrent"),
            "qBittorrent"
        );
        assert_eq!(friendly_app_name(r"C:\Tools\mpc-hc64.exe", ""), "MPC-HC");

        // Backward-compatibility alias test for legacy category names in saved config.json
        let legacy: AppCategory = serde_json::from_str(r#""work_dev""#).unwrap();
        assert_eq!(legacy, AppCategory::CodeDev);
        let legacy_media: AppCategory = serde_json::from_str(r#""media""#).unwrap();
        assert_eq!(legacy_media, AppCategory::Entertainment);

        let mut cfg = Config::default();
        assert!(cfg.wellbeing.enabled);
        assert!(!cfg.wellbeing.track_window_context);
        assert!(!cfg.alerts.enabled);
        assert!(!cfg.alerts.battery_charge_alerts);
        assert!(!cfg.limits.notify);
        assert_eq!(cfg.wellbeing.eye_rest_interval_mins, 0);
        assert!(!cfg.wellbeing.bedtime_enabled);
        assert_eq!(cfg.wellbeing.daily_screen_limit_mins, 0);
        assert_eq!(cfg.wellbeing.idle_threshold_secs, 120);
        cfg.wellbeing.idle_threshold_secs = 5;
        cfg.wellbeing.focus_minutes = 999;
        cfg.wellbeing.app_limits.insert(
            "C:\\Apps\\Brave.EXE".into(),
            AppLimitRule {
                daily_mins: 60,
                action: LimitAction::Nudge,
            },
        );
        cfg.wellbeing.app_limits.insert(
            "zero.exe".into(),
            AppLimitRule {
                daily_mins: 0,
                action: LimitAction::Notify,
            },
        );
        cfg.wellbeing
            .context_overrides
            .insert(" YouTube ".into(), AppCategory::AiResearch);
        let s = sanitize(cfg);
        assert_eq!(s.wellbeing.idle_threshold_secs, 30);
        assert_eq!(s.wellbeing.focus_minutes, 180);
        assert!(s.wellbeing.app_limits.contains_key(r"c:\apps\brave.exe"));
        assert!(!s.wellbeing.app_limits.contains_key("zero.exe"));
        assert_eq!(
            s.wellbeing
                .category_for_context("YouTube", "chrome.exe", "Chrome"),
            AppCategory::AiResearch
        );

        // Desktop app signatures & basename/substring rule matching
        assert_eq!(
            AppCategory::classify(
                r"C:\Users\u\AppData\Local\Programs\UniGetUI\UniGetUI.exe",
                "UniGetUI"
            ),
            AppCategory::Utilities
        );
        assert_eq!(
            AppCategory::classify(
                r"C:\Users\u\AppData\Local\WEB\engine\wallpaper64.exe",
                "Wallpaper Engine"
            ),
            AppCategory::Utilities
        );
        assert_eq!(
            AppCategory::classify(r"C:\Users\u\lumosync.exe", "Lumo Sync Music Player"),
            AppCategory::Audio
        );
        assert_eq!(
            AppCategory::classify(
                r"C:\Program Files\NectarLink\nectarlink-desktop.exe",
                "NectarLink"
            ),
            AppCategory::Communication
        );
        assert_eq!(
            friendly_app_name(
                r"C:\Users\u\AppData\Local\imput\Helium\Application\chrome.exe",
                "chrome.exe"
            ),
            "Helium"
        );
        assert_eq!(
            friendly_app_name(r"C:\Apps\lumosync.exe", ""),
            "Lumo Sync Music Player"
        );

        let mut custom = Config::default();
        custom
            .wellbeing
            .category_overrides
            .insert("customtool.exe".into(), AppCategory::Creative);
        custom
            .wellbeing
            .context_overrides
            .insert("docs.internal".into(), AppCategory::CodeDev);
        custom.wellbeing.app_limits.insert(
            "customtool.exe".into(),
            AppLimitRule {
                daily_mins: 45,
                action: LimitAction::Nudge,
            },
        );
        custom.wellbeing.category_limits.insert(
            AppCategory::Gaming,
            AppLimitRule {
                daily_mins: 90,
                action: LimitAction::Notify,
            },
        );
        let custom = sanitize(custom);
        assert_eq!(
            custom
                .wellbeing
                .category_for(r"D:\Tools\CustomTool.exe", "Custom"),
            AppCategory::Creative
        );
        assert!(custom
            .wellbeing
            .has_category_override(r"D:\Tools\CustomTool.exe"));
        assert_eq!(
            custom
                .wellbeing
                .app_limit_for(r"D:\Tools\CustomTool.exe")
                .unwrap()
                .daily_mins,
            45
        );
        assert_eq!(
            custom
                .wellbeing
                .category_limit_for(AppCategory::Gaming)
                .unwrap()
                .daily_mins,
            90
        );
        assert_eq!(
            custom
                .wellbeing
                .category_for_context("API Spec — docs.internal", "brave.exe", "Brave"),
            AppCategory::CodeDev
        );

        // Day rollover hour, weekend schedules, and custom category labels
        let early_sat = chrono::NaiveDate::from_ymd_opt(2026, 12, 12)
            .unwrap()
            .and_hms_opt(2, 30, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap();
        assert_eq!(
            WellbeingConfig::logical_date(early_sat, 4),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
        );
        assert_eq!(
            WellbeingConfig::logical_date(early_sat, 2),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
        );

        let mut sched = Config::default();
        sched.wellbeing.day_rollover_hour = 20;
        sched.wellbeing.daily_screen_limit_mins = 240;
        sched.wellbeing.weekend_schedule_enabled = true;
        sched.wellbeing.weekend_daily_screen_limit_mins = 420;
        sched.wellbeing.weekend_bedtime_enabled = true;
        sched.wellbeing.weekend_bedtime_start_hour = 1;
        sched.wellbeing.weekend_bedtime_end_hour = 9;
        sched
            .wellbeing
            .custom_categories
            .push(" Side Hustle ".into());
        sched
            .wellbeing
            .custom_app_categories
            .insert("Blender.exe".into(), "3D Lab".into());
        sched
            .wellbeing
            .custom_context_categories
            .insert(" Client Portal ".into(), "Side Hustle".into());
        let sched = sanitize(sched);
        assert_eq!(sched.wellbeing.day_rollover_hour, 12);
        let fri = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let sat = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        assert_eq!(sched.wellbeing.effective_daily_limit_mins(fri), 240);
        assert_eq!(sched.wellbeing.effective_daily_limit_mins(sat), 420);
        assert_eq!(sched.wellbeing.effective_bedtime(sat), (true, 1, 9));
        assert!(sched
            .wellbeing
            .custom_categories
            .contains(&"3D Lab".to_string()));
        assert_eq!(
            sched
                .wellbeing
                .category_label_for_app(r"C:\Apps\blender.exe", "Blender"),
            "3D Lab"
        );
        assert_eq!(
            sched
                .wellbeing
                .category_label_for_context("Client Portal", "brave.exe", "Brave"),
            "Side Hustle"
        );

        // Phase 4: Conditional chips, Bottleneck badge, Auto-profile rules, and JSON round-trip.
        let chips = vec![
            MetricChip::Net,
            MetricChip::Cpu,
            MetricChip::Gpu,
            MetricChip::Disk,
            MetricChip::Ping,
            MetricChip::Battery,
            MetricChip::Focus,
        ];
        let filtered =
            filter_conditional_chips(&chips, 1.2, 0.5, 1024.0, None, true, 100.0, true, false);
        assert_eq!(filtered, vec![MetricChip::Net]);
        let active = filter_conditional_chips(
            &chips,
            18.0,
            44.0,
            2_000_000.0,
            Some(14.0),
            true,
            72.0,
            false,
            true,
        );
        assert_eq!(active, chips);

        assert_eq!(
            bottleneck_badge(35.0, 96.0, 2_000, 8_000),
            Some(BottleneckKind::GpuBound)
        );
        assert_eq!(
            bottleneck_badge(92.0, 48.0, 2_000, 8_000),
            Some(BottleneckKind::CpuBound)
        );
        assert_eq!(
            bottleneck_badge(40.0, 60.0, 7_400, 8_000),
            Some(BottleneckKind::VramHigh)
        );
        assert_eq!(
            bottleneck_badge(35.0, 45.0, 2_000, 8_000),
            Some(BottleneckKind::Balanced)
        );

        let mut p4 = Config {
            auto_profile_switch: true,
            conditional_pill_chips: true,
            osd_auto_fullscreen: true,
            ..Config::default()
        };
        p4.app_profile_rules
            .insert(" Cyberpunk2077.EXE ".into(), PillProfilePreset::GamerHud);
        let json = p4.export_pill_json().unwrap();
        let mut p4_restored = Config::default();
        p4_restored.import_pill_json(&json).unwrap();
        assert!(p4_restored.auto_profile_switch);
        assert!(p4_restored.conditional_pill_chips);
        assert!(p4_restored.osd_auto_fullscreen);
        assert_eq!(
            p4_restored.effective_profile_for_app(r"C:\Games\bin\cyberpunk2077.exe"),
            Some(PillProfilePreset::GamerHud)
        );
        assert_eq!(
            p4_restored.effective_profile_for_app("cyberpunk2077"),
            Some(PillProfilePreset::GamerHud)
        );

        // Phase 5 & 6 config checks: Overview widget order/visibility, Pill JSON size & unknown-field rejection.
        let mut c5 = Config::default();
        assert_eq!(
            c5.visible_overview_widgets().len(),
            OverviewWidget::DEFAULT_ORDER.len()
        );
        c5.overview_hidden_widgets
            .push(OverviewWidget::WellbeingStrip);
        c5.overview_widget_order = vec![OverviewWidget::ComputeKpis, OverviewWidget::NetworkChart];
        let c5 = sanitize(c5);
        assert_eq!(c5.overview_widget_order.len(), 6);
        assert_eq!(c5.overview_widget_order[0], OverviewWidget::ComputeKpis);
        assert!(!c5
            .visible_overview_widgets()
            .contains(&OverviewWidget::WellbeingStrip));

        let mut target = Config::default();
        assert!(target
            .import_pill_json(r#"{"unexpected_field":123}"#)
            .is_err());
        let oversized = format!(
            "{{\"font\":\"{}\"}}",
            "a".repeat(MAX_PILL_PROFILE_BYTES + 128)
        );
        assert!(target.import_pill_json(&oversized).is_err());

        // Default installs start in Simple mode while honoring per-game OSD & metric thresholds.
        assert!(Config::default().studio_basic_mode);
        let mut osd_cfg = Config::default();
        osd_cfg.metric_thresholds.cpu_warn_pct = 90.0;
        osd_cfg.metric_thresholds.cpu_hot_pct = 80.0;
        osd_cfg.osd_game_profiles.insert(
            " EldenRing.EXE ".into(),
            OsdGameProfile {
                corner: OsdCorner::TopRight,
                opacity: 95,
                show_fps: true,
                show_01pct_low: true,
                show_stutters: false,
                show_frametime_graph: false,
                show_bottleneck: true,
                chips: vec![MetricChip::Gpu, MetricChip::Cpu],
            },
        );
        let osd_cfg = sanitize(osd_cfg);
        assert!(osd_cfg.metric_thresholds.cpu_hot_pct >= 92.0);
        let game_osd = osd_cfg.effective_osd_for_app(r"D:\Steam\eldenring.exe");
        assert_eq!(game_osd.corner, OsdCorner::TopRight);
        assert!(!game_osd.show_stutters);
        assert!(!game_osd.show_frametime_graph);
    }

    #[test]
    fn test_runs_isolate_data_dir_from_localappdata() {
        assert!(is_cargo_test_path(std::path::Path::new(
            r"C:\repo\target\debug\deps\omnimeter_storage-0123456789abcdef.exe"
        )));
        assert!(is_cargo_test_path(std::path::Path::new(
            r"C:\repo\target\debug\build\omnimeter-storage\c81bae3b798f1876\out\omnimeter_storage-c81bae3b798f1876.exe"
        )));
        assert!(!is_cargo_test_path(std::path::Path::new(
            r"C:\repo\target\release\omnimeter-studio.exe"
        )));
        assert!(!is_cargo_test_path(std::path::Path::new(
            r"C:\Program Files\OmniMeter\omnimeter.exe"
        )));

        if std::env::var_os("OMNIMETER_DATA_DIR").is_none() {
            let resolved = data_dir();
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                let prod_dir = PathBuf::from(local).join("OmniMeter");
                assert_ne!(resolved, prod_dir);
            }
            assert!(resolved
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("omnimeter-test-")));
        }
    }

    #[test]
    fn tray_icon_mode_defaults_and_roundtrips() {
        let mut cfg = Config::default();
        assert_eq!(cfg.tray_icon_mode, TrayIconMode::Static);

        // Existing configs without `tray_icon_mode` deserialize cleanly to Static.
        let legacy: Config = serde_json::from_str(r#"{"show_tray_icon": true}"#).unwrap();
        assert_eq!(legacy.tray_icon_mode, TrayIconMode::Static);

        for mode in TrayIconMode::ALL {
            cfg.tray_icon_mode = mode;
            let raw = serde_json::to_string(&cfg).unwrap();
            let decoded: Config = serde_json::from_str(&raw).unwrap();
            assert_eq!(decoded.tray_icon_mode, mode);
        }
    }

    #[test]
    fn app_category_override_helpers_prevent_stale_conflicts() {
        let mut wb = WellbeingConfig::default();
        wb.set_app_category_override("unigetui.exe", AppCategory::Utilities);
        assert_eq!(
            wb.category_for(r"C:\Apps\UniGetUI\unigetui.exe", "UniGetUI"),
            AppCategory::Utilities
        );

        // Overriding full path replaces prior exe-only rule and switches custom <-> built-in cleanly.
        assert!(wb.set_app_custom_category(r"C:\Apps\UniGetUI\unigetui.exe", "Package Mgr"));
        assert!(!wb.category_overrides.contains_key("unigetui.exe"));
        assert_eq!(
            wb.custom_category_for_app(r"C:\Apps\UniGetUI\unigetui.exe"),
            Some("Package Mgr")
        );

        wb.set_app_category_override(r"C:\Apps\UniGetUI\unigetui.exe", AppCategory::CodeDev);
        assert_eq!(
            wb.custom_category_for_app(r"C:\Apps\UniGetUI\unigetui.exe"),
            None
        );
        assert_eq!(
            wb.category_for(r"C:\Apps\UniGetUI\unigetui.exe", "UniGetUI"),
            AppCategory::CodeDev
        );

        wb.clear_app_category_override(r"C:\Apps\UniGetUI\unigetui.exe");
        assert!(!wb.has_any_app_override(r"C:\Apps\UniGetUI\unigetui.exe"));
    }

    #[test]
    fn portable_marker_resolves_sibling_data_dir() {
        let root = std::env::temp_dir().join(format!(
            "omnimeter-portable-test-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let fake_exe = root.join("omnimeter.exe");
        std::fs::write(&fake_exe, b"").unwrap();
        let fake_local = root.join("LocalAppData");

        let standard = resolve_data_dir_from(
            None,
            None,
            Some(&fake_exe),
            Some(fake_local.as_os_str().to_os_string()),
            false,
        );
        assert_eq!(standard, fake_local.join("OmniMeter"));

        let env_portable = resolve_data_dir_from(
            None,
            Some(std::ffi::OsString::from("1")),
            Some(&fake_exe),
            Some(fake_local.as_os_str().to_os_string()),
            false,
        );
        assert_eq!(env_portable, root.join("OmniMeterData"));

        std::fs::write(root.join("portable.mode"), b"").unwrap();
        let marker_portable = resolve_data_dir_from(
            None,
            None,
            Some(&fake_exe),
            Some(fake_local.as_os_str().to_os_string()),
            false,
        );
        assert_eq!(marker_portable, root.join("OmniMeterData"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
