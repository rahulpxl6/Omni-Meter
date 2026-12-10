//! User configuration stored atomically in %LOCALAPPDATA%\OmniMeter\config.json.

mod limits;
mod pill;
mod theme;
mod wellbeing;

pub use limits::{AlertRules, AppLimitRule, BarShows, Limit, LimitAction, Limits};
pub use pill::{
    Connection, MeterLayout, MetricChip, MultiMonitorMode, OsdCorner, OsdShortcut,
    PaletteShortcut, PaletteSizeMode, PillAppearance, PillClickAction, PillGrouping,
    PillProfilePreset, PillShadow, PillShape, PillSpacing, Placement,
};
pub use theme::{CustomTheme, Heat, ThemePreset};
pub use wellbeing::{
    AppCategory, ProductivityTier, WellbeingConfig, app_history_identity, canonical_context_name,
    friendly_app_name, is_self_app_exe, is_system_overlay_exe,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaintenanceConfig {
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_days: u32,
    pub auto_backup_keep: u32,
    pub auto_backup_dir: String,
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
            tour_completed: false,
            limits: Limits::default(),
            alerts: AlertRules::default(),
            wellbeing: WellbeingConfig::default(),
            maintenance: MaintenanceConfig::default(),
        }
    }
}

impl Config {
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
        *v = if v.is_finite() { v.clamp(lo, hi) } else { fallback };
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
    c.maintenance.auto_backup_interval_days = c.maintenance.auto_backup_interval_days.clamp(1, 90);
    c.maintenance.auto_backup_keep = c.maintenance.auto_backup_keep.clamp(1, 30);
    c.maintenance.auto_backup_dir = c.maintenance.auto_backup_dir.trim().to_string();
    c.maintenance.auto_export_interval_days = c.maintenance.auto_export_interval_days.clamp(1, 90);
    c.maintenance.auto_export_keep = c.maintenance.auto_export_keep.clamp(1, 30);
    c.maintenance.auto_export_dir = c.maintenance.auto_export_dir.trim().to_string();
    c.maintenance.update_repo = crate::updater::normalize_github_repo(&c.maintenance.update_repo)
        .unwrap_or_else(|_| crate::updater::DEFAULT_GITHUB_REPO.to_string());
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
        assert!(!cfg.alerts.enabled);
        assert!(!cfg.alerts.battery_charge_alerts);
        assert!(!cfg.limits.notify);
        assert_eq!(cfg.wellbeing.eye_rest_interval_mins, 0);
        assert!(!cfg.wellbeing.bedtime_enabled);
        assert_eq!(cfg.wellbeing.daily_screen_limit_mins, 0);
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

        // Desktop app signatures & basename/substring rule matching
        assert_eq!(AppCategory::classify(r"C:\Users\u\AppData\Local\Programs\UniGetUI\UniGetUI.exe", "UniGetUI"), AppCategory::Utilities);
        assert_eq!(AppCategory::classify(r"C:\Users\u\AppData\Local\WEB\engine\wallpaper64.exe", "Wallpaper Engine"), AppCategory::Utilities);
        assert_eq!(AppCategory::classify(r"C:\Users\u\lumosync.exe", "Lumo Sync Music Player"), AppCategory::Audio);
        assert_eq!(AppCategory::classify(r"C:\Program Files\NectarLink\nectarlink-desktop.exe", "NectarLink"), AppCategory::Communication);
        assert_eq!(friendly_app_name(r"C:\Users\u\AppData\Local\imput\Helium\Application\chrome.exe", "chrome.exe"), "Helium");
        assert_eq!(friendly_app_name(r"C:\Apps\lumosync.exe", ""), "Lumo Sync Music Player");

        let mut custom = Config::default();
        custom.wellbeing.category_overrides.insert("customtool.exe".into(), AppCategory::Creative);
        custom.wellbeing.context_overrides.insert("docs.internal".into(), AppCategory::CodeDev);
        custom.wellbeing.app_limits.insert("customtool.exe".into(), AppLimitRule { daily_mins: 45, action: LimitAction::Nudge });
        custom.wellbeing.category_limits.insert(AppCategory::Gaming, AppLimitRule { daily_mins: 90, action: LimitAction::Notify });
        let custom = sanitize(custom);
        assert_eq!(custom.wellbeing.category_for(r"D:\Tools\CustomTool.exe", "Custom"), AppCategory::Creative);
        assert!(custom.wellbeing.has_category_override(r"D:\Tools\CustomTool.exe"));
        assert_eq!(custom.wellbeing.app_limit_for(r"D:\Tools\CustomTool.exe").unwrap().daily_mins, 45);
        assert_eq!(custom.wellbeing.category_limit_for(AppCategory::Gaming).unwrap().daily_mins, 90);
        assert_eq!(custom.wellbeing.category_for_context("API Spec — docs.internal", "brave.exe", "Brave"), AppCategory::CodeDev);
    }
}
