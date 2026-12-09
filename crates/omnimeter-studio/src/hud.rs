//! Unified Command Palette & Process/Service Action Inspector
//! (`Ctrl+K` in-window modal + configurable global `--hud`).
//!
//! Features:
//! * Organized empty-state hierarchy: Navigation, Quick System Actions, Top Active Apps,
//!   and Key Services (never cluttered with 90+ raw "End Entire App" rows on open).
//! * Instant search across all running apps, PIDs, paths, Windows services, and commands,
//!   plus automatic 1-Enter "Fast End Task" promotion when typing `kill <app>` / `end <app>`.
//! * Shared toggle & inspector handling between `OmniStudio` and standalone `--hud`.

use crate::app_icons::AppIconCache;
use crate::brand::{brand_mark, studio_app_icon, tabular_nums};
use crate::shader_fx;
use crate::theme_engine;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, IndexPath, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, div, px, App, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable, Hsla,
    IntoElement, KeyDownEvent, Keystroke, ParentElement, Render, SharedString, Styled, Window,
};
use omnimeter_core::config::{self, ThemePreset};
use omnimeter_core::format::{self, UnitMode};
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::shm::{BusSnapshot, StudioPage};
use omnimeter_sensors::processes::{
    self, ProcessEntry, ProcessMonitor, ServiceAction, ServiceEntry, ServiceState,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

pub(crate) const HUD_WINDOW_TITLE: &str = "OmniMeter Command HUD";

actions!(omnimeter_hud, [CloseHud]);
actions!(omnimeter_studio, [TogglePalette]);

#[derive(Clone)]
pub(crate) enum PaletteAction {
    Message(String),
    Error(String),
    Navigate(StudioPage),
    NavigateSection(StudioPage, &'static str),
    CycleTheme,
    ToggleUnits,
    ToggleStacked,
    ToggleGrouping,
    CyclePaletteSize,
    ToggleLanExclusion,
    ToggleQuotaUnit,
    PinPeak,
    ExportHistoryCsv,
    ExportDiagnosticsJson,
    ToggleEtwService,
    QuitAll,
    FindTaskToEnd,
    KillAllByName(String),
    InspectProcess(ProcessEntry),
    InspectService(ServiceEntry),
}

#[derive(Clone, Debug)]
pub(crate) enum PaletteInspect {
    Process(ProcessEntry),
    Service {
        entry: ServiceEntry,
        binary_path: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingKill {
    AllByName(String),
    Process { pid: u32, tree: bool },
}

impl PendingKill {
    pub(crate) fn prompt(&self, group_count: Option<usize>) -> String {
        match self {
            Self::AllByName(name) => match group_count.filter(|&c| c > 1) {
                Some(n) => format!("End all {n} {name} processes?"),
                None => format!("End {name}?"),
            },
            Self::Process { pid, tree: false } => format!("End PID {pid}?"),
            Self::Process { pid, tree: true } => format!("Kill process tree {pid}?"),
        }
    }

    pub(crate) fn matches_pid(&self, name: &str, pid: u32) -> bool {
        match self {
            Self::AllByName(target) => target == name,
            Self::Process { pid: target, .. } => *target == pid,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum PaletteInspectCmd {
    Back,
    KillProcess { pid: u32, tree: bool },
    KillAllByName(String),
    ConfirmKill(PendingKill),
    CancelKill,
    OpenPath(String),
    CopyText(String),
    FilterInActivity(u32),
    ControlService { name: String, action: ServiceAction },
}

pub(crate) type InspectCmdHandler = Rc<dyn Fn(PaletteInspectCmd, &mut Window, &mut App)>;

#[derive(Clone, Debug)]
pub(crate) struct AppGroupSummary {
    pub name: String,
    pub count: usize,
    pub total_ram: u64,
    pub cpu_pct: f32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub disk_bps: f32,
    pub path: String,
}

pub(crate) fn build_app_groups(procs: &[ProcessEntry]) -> Vec<AppGroupSummary> {
    let mut map: HashMap<String, AppGroupSummary> = HashMap::with_capacity(96);
    for p in procs {
        if p.pid <= 4 {
            continue;
        }
        let key = p.name.to_ascii_lowercase();
        let disk_bps = (p.disk_read_bps + p.disk_write_bps).max(0.0);
        map.entry(key)
            .and_modify(|g| {
                g.count += 1;
                g.total_ram = g.total_ram.saturating_add(p.ram_bytes);
                g.cpu_pct += p.cpu_pct.max(0.0);
                g.down_bps += p.down_bps;
                g.up_bps += p.up_bps;
                g.disk_bps += disk_bps;
                if g.path.is_empty() && !p.path.is_empty() {
                    g.path = p.path.clone();
                }
            })
            .or_insert_with(|| AppGroupSummary {
                name: p.name.clone(),
                count: 1,
                total_ram: p.ram_bytes,
                cpu_pct: p.cpu_pct.max(0.0),
                down_bps: p.down_bps,
                up_bps: p.up_bps,
                disk_bps,
                path: p.path.clone(),
            });
    }
    let mut out: Vec<AppGroupSummary> = map.into_values().collect();
    out.sort_by(|a, b| {
        let a_net = a.down_bps + a.up_bps > 128.0;
        let b_net = b.down_bps + b.up_bps > 128.0;
        b_net
            .cmp(&a_net)
            .then_with(|| b.total_ram.cmp(&a.total_ram))
    });
    out
}

pub(crate) fn next_theme_preset(cur: ThemePreset) -> ThemePreset {
    let all = ThemePreset::ALL;
    all.iter()
        .position(|&t| t == cur)
        .map(|i| all[(i + 1) % all.len()])
        .unwrap_or(ThemePreset::ObsidianDither)
}

fn command_feedback(result: Result<control::ControlReply,String>) -> PaletteAction {
    match result {
        Ok(reply) if reply.ok => PaletteAction::Message(reply.message),
        Ok(reply) => PaletteAction::Error(reply.message),
        Err(error) => PaletteAction::Error(format!("Agent command failed: {error}")),
    }
}

pub(crate) fn execute_quick_action(act: &PaletteAction) -> Option<PaletteAction> {
    match act {
        PaletteAction::Message(cmd_id) => match cmd_id.as_str() {
            "trim_ram" => {
                let r = control::send_command(&ControlCommand::TrimStandbyRam);
                Some(command_feedback(r))
            }
            "toggle_osd" => {
                Some(command_feedback(control::send_command(&ControlCommand::ToggleOsd)))
            }
            "refresh_net" => {
                Some(command_feedback(control::send_command(&ControlCommand::ForceAdapterRefresh)))
            }
            "start_focus" => {
                let mins = omnimeter_core::config::load().wellbeing.focus_minutes.clamp(1, 240);
                Some(command_feedback(control::send_command(&ControlCommand::StartFocus { minutes: mins })))
            }
            "stop_focus" => {
                Some(command_feedback(control::send_command(&ControlCommand::StopFocus)))
            }
            "toggle_tracking" => {
                Some(command_feedback(control::send_command(&ControlCommand::ToggleScreenTracking)))
            }
            "toggle_site_ctx" => {
                let orig = omnimeter_core::config::load();
                let mut edited = orig.clone();
                edited.wellbeing.track_window_context = !edited.wellbeing.track_window_context;
                let msg = if edited.wellbeing.track_window_context {
                    "Website & workspace tracking enabled"
                } else {
                    "Website & workspace tracking disabled (exe-only privacy mode)"
                };
                match omnimeter_core::config::save_changes(&orig, &edited) {
                    Ok(_) => {
                        let _ = control::send_command(&ControlCommand::ReloadConfig { history_changed: false });
                        Some(PaletteAction::Message(msg.into()))
                    }
                    Err(e) => Some(PaletteAction::Error(format!("Could not save setting: {e}"))),
                }
            }
            "open_data" => {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(omnimeter_core::config::data_dir())
                    .spawn();
                Some(PaletteAction::Message("Opened OmniMeter data folder".into()))
            }
            _ => None,
        },
        other => Some(other.clone()),
    }
}

fn is_system_noise(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "system"
            | "system idle process"
            | "registry"
            | "memory compression"
            | "secure system"
            | "svchost.exe"
            | "csrss.exe"
            | "smss.exe"
            | "services.exe"
            | "lsass.exe"
            | "wininit.exe"
            | "fontdrvhost.exe"
            | "dwm.exe"
            | "conhost.exe"
            | "runtimebroker.exe"
    )
}

fn palette_badge(tag: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_shrink_0()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(cx.theme().secondary)
        .border_1()
        .border_color(cx.theme().border.opacity(0.6))
        .text_size(px(10.5))
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(cx.theme().muted_foreground)
        .child(tag.into())
}

fn palette_command_row(
    icon: IconName,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    badge: Option<SharedString>,
    accent: Option<Hsla>,
    keywords: &[&str],
) -> CommandItem {
    let title_s: SharedString = title.into();
    let sub_s: SharedString = subtitle.into();
    let kw_vec: Vec<String> = keywords.iter().map(|s| (*s).to_string()).collect();
    CommandItem::new()
        .label(title_s.clone())
        .keywords(kw_vec)
        .child(move |_, cx| {
            let icon_col = accent.unwrap_or_else(|| cx.theme().muted_foreground);
            h_flex()
                .w_full()
                .min_w_0()
                .justify_between()
                .items_center()
                .gap_2()
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(icon).small().text_color(icon_col).flex_shrink_0())
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .text_color(cx.theme().foreground)
                                        .truncate()
                                        .child(title_s.clone()),
                                )
                                .when(!sub_s.is_empty(), |col| {
                                    col.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .truncate()
                                            .child(sub_s.clone()),
                                    )
                                }),
                        ),
                )
                .when_some(badge.clone(), |row, tag| row.child(palette_badge(tag, cx)))
        })
}

fn app_command_row(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    badge: Option<SharedString>,
    path: &str,
    name: &str,
    data: &PalettePanelData<'_>,
) -> CommandItem {
    // Capture the cached image because command rows can be measured more than once.
    let image = data.icon_cache.borrow_mut().icon_for(path, name);
    let title_s: SharedString = title.into();
    let sub_s: SharedString = subtitle.into();
    CommandItem::new().label(title_s.clone()).child(move |_, cx| {
        h_flex()
            .w_full()
            .min_w_0()
            .justify_between()
            .items_center()
            .gap_2()
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .items_center()
                    .child(crate::brand::app_icon_image(image.clone(), 18.0, cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(title_s.clone()))
                            .when(!sub_s.is_empty(), |col| {
                                col.child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(sub_s.clone()))
                            }),
                    ),
            )
            .when_some(badge.clone(), |row, tag| row.child(palette_badge(tag, cx)))
    })
}

fn matches_all_tokens(fields: &[&str], query: &str) -> bool {
    let mut has_token = false;
    for tok in query.split_whitespace() {
        has_token = true;
        if !fields.iter().any(|f| f.to_ascii_lowercase().contains(tok)) {
            return false;
        }
    }
    has_token
}

fn build_palette_entries(
    query: &str,
    data: &PalettePanelData<'_>,
) -> (Vec<CommandGroup>, Vec<Vec<PaletteAction>>) {
    let q = query.trim().to_ascii_lowercase();
    let is_search = !q.is_empty();
    let kill_prefix = q
        .strip_prefix("kill ")
        .or_else(|| q.strip_prefix("end "))
        .or_else(|| q.strip_prefix("stop "))
        .map(str::trim);
    let kill_intent = kill_prefix.is_some() || matches!(q.as_str(), "end" | "kill" | "stop");

    let mut groups: Vec<CommandGroup> = Vec::new();
    let mut actions: Vec<Vec<PaletteAction>> = Vec::new();

    // Helper: Primary Page Navigation items with shortcut badges
    type NavSpec<'a> = (StudioPage, IconName, &'a str, &'a str, &'a str, &'a [&'a str]);
    let nav_specs: [NavSpec<'_>; 8] = [
        (
            StudioPage::Overview,
            IconName::Activity,
            "Live Monitor",
            "Throughput graphs, gauges & core execution",
            "Ctrl+1",
            &["overview", "live", "monitor", "dashboard", "cpu", "ram", "gpu"],
        ),
        (
            StudioPage::Activity,
            IconName::Layers,
            "Apps & Processes",
            "Task manager, By App breakdown, ETW traffic & services",
            "Ctrl+2",
            &["activity", "apps", "processes", "tasks", "kill", "etw"],
        ),
        (
            StudioPage::Hardware,
            IconName::Cpu,
            "System & Health",
            "Battery health, component temps, efficiency & specs",
            "Ctrl+3",
            &["hardware", "battery", "health", "temp", "thermal", "specs", "device"],
        ),
        (
            StudioPage::History,
            IconName::CalendarDays,
            "Usage History",
            "Traffic archive, calendar & backup",
            "Ctrl+4",
            &["history", "calendar", "archive", "backup", "export", "csv"],
        ),
        (
            StudioPage::ScreenTime,
            IconName::Monitor,
            "Screen Time",
            "App screen time, sites, focus timer & limits",
            "Ctrl+8",
            &["screen time", "wellbeing", "focus", "pomodoro", "limits", "websites", "sites"],
        ),
        (
            StudioPage::Diagnostics,
            IconName::Network,
            "Network & Ping",
            "ICMP latency, Wi-Fi PHY, adapters & TCP sockets",
            "Ctrl+5",
            &["diagnostics", "ping", "network", "wifi", "sockets", "ports", "dns", "gateway"],
        ),
        (
            StudioPage::Designer,
            IconName::Palette,
            "Pill Studio",
            "Floating capsule themes, layout & metrics",
            "Ctrl+6",
            &["pill", "designer", "theme", "hud", "taskbar", "customize"],
        ),
        (
            StudioPage::Settings,
            IconName::Settings,
            "Preferences",
            "Alerts, data limits, telemetry service & startup",
            "Ctrl+7",
            &["settings", "preferences", "alerts", "quotas", "limits", "service", "config"],
        ),
    ];
    type SubNavSpec<'a> = (StudioPage, &'static str, IconName, &'a str, &'a str, &'a [&'a str]);
    let sub_nav_specs: [SubNavSpec<'_>; 8] = [
        (StudioPage::Designer, "appearance", IconName::Palette, "Pill Studio → Appearance", "Shape, corner radius, spacing & opacity", &["appearance", "shape", "radius", "spacing", "opacity"]),
        (StudioPage::Designer, "metrics", IconName::SlidersHorizontal, "Pill Studio → Metrics", "Choose metric chips, order, placement & click action", &["metrics", "chips", "placement", "floating", "dock", "click", "click action"]),
        (StudioPage::Designer, "themes", IconName::Palette, "Pill Studio → Themes", "Accent color presets & custom swatch palette", &["themes", "colors", "presets", "swatch", "heatmap"]),
        (StudioPage::Settings, "general", IconName::Settings, "Preferences → General", "Startup, speed & GB/GiB units, hotkeys & tray icon", &["general", "startup", "hotkey", "shortcut", "tray", "gb", "gib", "units"]),
        (StudioPage::Settings, "monitoring", IconName::Activity, "Preferences → Monitoring", "Gaming OSD corner/metrics, alert thresholds & LAN filter", &["monitoring", "alerts", "thresholds", "osd", "corner", "temperature", "battery"]),
        (StudioPage::Settings, "wellbeing", IconName::Monitor, "Preferences → Wellbeing", "Screen Time tracking, sites/workspaces toggle, focus & bedtime", &["wellbeing", "screen time", "focus", "bedtime", "eye rest", "sites", "idle"]),
        (StudioPage::Settings, "quotas", IconName::Database, "Preferences → Data limits", "Daily/weekly/monthly caps, billing day & quota alerts", &["quotas", "data limits", "limits", "cap", "billing"]),
        (StudioPage::Settings, "maintenance", IconName::HardDrive, "Preferences → Maintenance", "Backup, restore, self-cost & ETW capture service", &["maintenance", "backup", "restore", "etw", "self-cost", "reset"]),
    ];

    let mut nav_group = CommandGroup::new().label("Navigation");
    let mut nav_acts = Vec::new();
    for (pg, icon, title, sub, shortcut, kws) in nav_specs {
        if is_search && !matches_all_tokens(&[title, sub, &kws.join(" ")], &q) {
            continue;
        }
        nav_group = nav_group.item(palette_command_row(
            icon,
            title,
            sub,
            Some(shortcut.into()),
            None,
            kws,
        ));
        nav_acts.push(PaletteAction::Navigate(pg));
    }
    if is_search {
        for (pg, sec, icon, title, sub, kws) in sub_nav_specs {
            if !matches_all_tokens(&[title, sub, &kws.join(" ")], &q) {
                continue;
            }
            nav_group = nav_group.item(palette_command_row(
                icon,
                title,
                sub,
                Some("Section".into()),
                None,
                kws,
            ));
            nav_acts.push(PaletteAction::NavigateSection(pg, sec));
        }
    }

    let osd_corner_label = match data.cfg.osd_corner {
        config::OsdCorner::TopLeft => "Top-Left",
        config::OsdCorner::TopRight => "Top-Right",
        config::OsdCorner::BottomLeft => "Bottom-Left",
        config::OsdCorner::BottomRight => "Bottom-Right",
    };
    let osd_desc = format!("Desktop performance overlay ({osd_corner_label})");
    let theme_badge = match data.cfg.theme {
        ThemePreset::ObsidianDither => "Obsidian",
        ThemePreset::CyberHud => "Cyber",
        ThemePreset::AuroraTeal => "Aurora",
        ThemePreset::CobaltDusk => "Cobalt",
        ThemePreset::FluentDark => "Dark",
        ThemePreset::SolarAmber => "Amber",
        ThemePreset::CrimsonNoir => "Crimson",
        ThemePreset::ForestMoss => "Forest",
        ThemePreset::FluentLight => "Light",
        ThemePreset::GlacierMist => "Glacier",
        ThemePreset::System => "System",
        ThemePreset::Custom => "Custom",
    };

    // Helper: System & Quick Actions
    let focus_active = data.snap.is_fresh() && data.snap.screen.focus_active;
    let tracking_paused = data.cfg.wellbeing.paused || (data.snap.is_fresh() && data.snap.screen.tracking_paused);
    let focus_title = if focus_active { "Stop Focus Session" } else { "Start Focus Session" };
    let focus_sub = if focus_active {
        format!("End active focus countdown ({} remaining)", format::countdown_secs(data.snap.screen.focus_remaining_secs))
    } else {
        format!("Start a {}m distraction-free Focus timer", data.cfg.wellbeing.focus_minutes.clamp(1, 240))
    };
    let focus_cmd_id = if focus_active { "stop_focus" } else { "start_focus" };
    let track_title = if tracking_paused { "Resume Screen Time Tracking" } else { "Pause Screen Time Tracking" };
    let site_badge = if data.cfg.wellbeing.track_window_context { "Sites On" } else { "Exe Only" };

    type CmdSpec<'a> = (IconName, &'a str, &'a str, &'a str, &'a [&'a str], PaletteAction);
    let cmd_specs: [CmdSpec<'_>; 20] = [
        (
            IconName::CircleX,
            "End Task…",
            "Search any running app or process to terminate",
            "end <app>",
            &["end", "kill", "stop", "terminate", "task"],
            PaletteAction::FindTaskToEnd,
        ),
        (
            IconName::Flame,
            focus_title,
            focus_sub.as_str(),
            "Focus",
            &["focus", "pomodoro", "timer", "session", "wellbeing"],
            PaletteAction::Message(focus_cmd_id.into()),
        ),
        (
            IconName::Monitor,
            track_title,
            "Toggle private pause for Screen Time recording",
            if tracking_paused { "Paused" } else { "Active" },
            &["screen time", "pause", "resume", "tracking", "privacy", "wellbeing"],
            PaletteAction::Message("toggle_tracking".into()),
        ),
        (
            IconName::AppWindow,
            "Toggle Website & Workspace Contexts",
            "Toggle local recording of sites, workspaces, and window titles",
            site_badge,
            &["websites", "sites", "titles", "context", "privacy", "screen time"],
            PaletteAction::Message("toggle_site_ctx".into()),
        ),
        (
            IconName::Zap,
            "Trim process working sets",
            "Move idle process pages from active RAM into standby",
            "Memory",
            &["trim", "ram", "memory", "clean", "free", "standby"],
            PaletteAction::Message("trim_ram".into()),
        ),
        (
            IconName::Crosshair,
            "Pin Peak",
            "Pin the highest traffic spike on Live Monitor",
            "Monitor",
            &["pin", "peak", "spike", "bookmark", "traffic"],
            PaletteAction::PinPeak,
        ),
        (
            IconName::Download,
            "Export History",
            "Save recorded daily traffic table to CSV",
            "CSV",
            &["export", "history", "csv", "backup"],
            PaletteAction::ExportHistoryCsv,
        ),
        (
            IconName::FileText,
            "Export Diagnostics",
            "Write adapters, ping & TCP socket snapshot JSON",
            "JSON",
            &["export", "diagnostics", "sockets", "adapters", "json"],
            PaletteAction::ExportDiagnosticsJson,
        ),
        (
            IconName::Network,
            "Toggle LAN Exclusion",
            "Include or exclude local LAN speeds from live rates",
            if data.cfg.exclude_lan_from_live_speeds { "WAN only" } else { "All net" },
            &["lan", "wan", "exclude", "local", "internet", "traffic"],
            PaletteAction::ToggleLanExclusion,
        ),
        (
            IconName::Database,
            "Switch GB / GiB",
            "Toggle decimal GB (1000³) vs binary GiB (1024³) across app, pill & HUD",
            if data.cfg.limits.decimal_gb { "GB" } else { "GiB" },
            &["gb", "gib", "decimal", "binary", "quota", "unit", "storage", "ram"],
            PaletteAction::ToggleQuotaUnit,
        ),
        (
            IconName::Shield,
            "Start / Stop ETW Service",
            "Toggle background OmniMeterTelemetry per-app capture service",
            "Service",
            &["etw", "service", "capture", "start", "stop", "telemetry"],
            PaletteAction::ToggleEtwService,
        ),
        (
            IconName::Palette,
            "Cycle Theme Preset",
            "Switch Studio & Pill color palette",
            theme_badge,
            &["theme", "color", "dark", "light", "appearance", "preset"],
            PaletteAction::CycleTheme,
        ),
        (
            IconName::Monitor,
            "Toggle Gaming OSD",
            osd_desc.as_str(),
            if data.cfg.show_osd { "On" } else { "Off" },
            &["osd", "overlay", "gaming", "fps", "corner"],
            PaletteAction::Message("toggle_osd".into()),
        ),
        (
            IconName::ArrowDownUp,
            "Cycle Speed Units",
            "Switch between Bytes/s and Bits/s",
            if data.cfg.unit == UnitMode::Bits { "Bits/s" } else { "Bytes/s" },
            &["units", "bytes", "bits", "mbps", "speed"],
            PaletteAction::ToggleUnits,
        ),
        (
            IconName::LayoutGrid,
            "Toggle Pill Grouping",
            "Switch Unified vs Separate pills",
            if data.cfg.pill_grouping == config::PillGrouping::Unified { "Unified" } else { "Separate" },
            &["grouping", "separate", "unified", "pill", "split"],
            PaletteAction::ToggleGrouping,
        ),
        (
            IconName::SlidersHorizontal,
            "Toggle Pill Layout",
            "Switch Stacked vs Inline layout",
            if data.cfg.layout == config::MeterLayout::Stacked { "Stacked" } else { "Inline" },
            &["layout", "stacked", "inline", "pill", "compact"],
            PaletteAction::ToggleStacked,
        ),
        (
            IconName::LayoutGrid,
            "Cycle Command Palette Size",
            "Switch Compact, Classic, or Custom dimensions",
            data.cfg.palette_size.label(),
            &["palette", "size", "compact", "classic", "custom", "resize", "width"],
            PaletteAction::CyclePaletteSize,
        ),
        (
            IconName::RefreshCw,
            "Refresh Network Adapters",
            "Re-probe active gateways & interfaces",
            "Network",
            &["refresh", "adapters", "network", "gateway", "dns"],
            PaletteAction::Message("refresh_net".into()),
        ),
        (
            IconName::HardDrive,
            "Open Data Folder",
            "Reveal config.json & telemetry.db",
            "Folder",
            &["folder", "data", "config", "database", "logs"],
            PaletteAction::Message("open_data".into()),
        ),
        (
            IconName::CircleX,
            "Quit OmniMeter Completely",
            "Close Studio, Agent & Pill",
            "Exit",
            &["quit", "exit", "shutdown", "close"],
            PaletteAction::QuitAll,
        ),
    ];
    let mut act_group = CommandGroup::new().label("System Commands");
    let mut act_acts = Vec::new();
    for (icon, title, sub, badge, kws, act) in cmd_specs {
        if is_search && !matches_all_tokens(&[title, sub, &kws.join(" ")], &q) {
            continue;
        }
        act_group = act_group.item(palette_command_row(
            icon,
            title,
            sub,
            Some(badge.into()),
            None,
            kws,
        ));
        act_acts.push(act);
    }

    // Helper: Active Apps (Inspect by default)
    let mut app_group = CommandGroup::new().label(if is_search {
        "Matching apps"
    } else {
        "Active apps"
    });
    let mut app_acts = Vec::new();
    let app_cap = if is_search { 16 } else { 8 };
    for g in data.app_groups {
        if !is_search && is_system_noise(&g.name) {
            continue;
        }
        if is_search {
            let term = kill_prefix.unwrap_or(&q);
            if !term.is_empty() && !matches_all_tokens(&[&g.name, &g.path], term) {
                continue;
            }
        }
        if let Some(first_proc) = data.procs.iter().find(|p| p.name.eq_ignore_ascii_case(&g.name)) {
            let net_tag = if g.down_bps + g.up_bps > 128.0 {
                format!(
                    "↓ {} · ↑ {}",
                    format::speed_with_base(g.down_bps as f64, data.cfg.unit, data.cfg.decimals, data.cfg.limits.decimal_gb),
                    format::speed_with_base(g.up_bps as f64, data.cfg.unit, data.cfg.decimals, data.cfg.limits.decimal_gb),
                )
            } else if g.count > 1 {
                format!("{} running instances", g.count)
            } else {
                "Inspect process".into()
            };
            let badge: SharedString = format::bytes_with_unit(g.total_ram, data.cfg.limits.decimal_gb).into();
            app_group = app_group.item(
                app_command_row(g.name.clone(), net_tag, Some(badge), &g.path, &g.name, data)
                    .keywords([g.name.clone(), g.path.clone(), "inspect".into(), "app".into()]),
            );
            app_acts.push(PaletteAction::InspectProcess(first_proc.clone()));
            if app_acts.len() >= app_cap {
                break;
            }
        }
    }

    // Only an explicit end-task query offers group termination.
    let mut kill_group = CommandGroup::new().label("End Task · All processes with this name");
    let mut kill_acts = Vec::new();
    if let Some(term) = kill_prefix.filter(|term| !term.is_empty()) {
        for g in data.app_groups {
            if is_system_noise(&g.name) || matches!(g.name.to_ascii_lowercase().as_str(), "omnimeter.exe" | "omnimeter-studio.exe" | "omnimeter-service.exe") {
                continue;
            }
            let nl = g.name.to_ascii_lowercase();
            let pl = g.path.to_ascii_lowercase();
            if !term.is_empty() && !nl.contains(term) && !pl.contains(term) {
                continue;
            }
            let count_tag = if g.count > 1 {
                format!("All {} instances · terminate entire app", g.count)
            } else {
                "Terminate matching process".into()
            };
            kill_group = kill_group.item(
                palette_command_row(
                    IconName::Zap,
                    format!("End {}", g.name),
                    count_tag,
                    Some(format::bytes_with_unit(g.total_ram, data.cfg.limits.decimal_gb).into()),
                    None,
                    &[],
                )
                .keywords([
                    format!("kill {}", g.name),
                    format!("end {}", g.name),
                    format!("stop {}", g.name),
                    g.name.clone(),
                ]),
            );
            kill_acts.push(PaletteAction::KillAllByName(g.name.clone()));
            if kill_acts.len() >= 14 {
                break;
            }
        }
    }

    // Helper: Individual Processes (search by Name, PID, Path)
    let mut proc_group = CommandGroup::new().label("Processes by PID");
    let mut proc_acts = Vec::new();
    if is_search && !kill_intent {
        for p in data.procs {
            let pid_s = p.pid.to_string();
            if !matches_all_tokens(&[&p.name, &p.path, &pid_s], &q) {
                continue;
            }
            let net_txt = if p.down_bps + p.up_bps > 128.0 {
                format!(
                    "PID {} · ↓{} ↑{}",
                    p.pid,
                    format::speed_with_base(p.down_bps as f64, data.cfg.unit, data.cfg.decimals, data.cfg.limits.decimal_gb),
                    format::speed_with_base(p.up_bps as f64, data.cfg.unit, data.cfg.decimals, data.cfg.limits.decimal_gb),
                )
            } else {
                format!("PID {} · {:.1}% CPU", p.pid, p.cpu_pct)
            };
            proc_group = proc_group.item(
                app_command_row(
                    p.name.clone(),
                    net_txt,
                    Some(format::bytes_with_unit(p.ram_bytes, data.cfg.limits.decimal_gb).into()),
                    &p.path,
                    &p.name,
                    data,
                )
                .keywords([p.name.clone(), pid_s, p.path.clone()]),
            );
            proc_acts.push(PaletteAction::InspectProcess(p.clone()));
            if proc_acts.len() >= 20 {
                break;
            }
        }
    }

    // Helper: Windows Services (featured telemetry + running services when empty; full match on search)
    let mut svc_group = CommandGroup::new().label(if is_search {
        "Windows Services (Start / Stop / Restart)"
    } else {
        "Key Background Services"
    });
    let mut svc_acts = Vec::new();
    let svc_cap = if is_search { 16 } else { 4 };
    for s in data.svcs {
        let nl = s.name.to_ascii_lowercase();
        if is_search {
            let term = kill_prefix.unwrap_or(&q);
            if !term.is_empty()
                && !matches_all_tokens(&[&s.display_name, &s.name, s.state.label(), "service"], term)
            {
                continue;
            }
        } else if !nl.contains("omnimeter") && s.state != ServiceState::Running {
            continue;
        }
        let sub = if s.pid > 0 {
            format!("{} · PID {}", s.name, s.pid)
        } else {
            s.name.clone()
        };
        svc_group = svc_group.item(palette_command_row(
            IconName::Server,
            s.display_name.clone(),
            sub,
            Some(s.state.label().into()),
            None,
            &[s.display_name.as_str(), s.name.as_str(), "service"],
        ));
        svc_acts.push(PaletteAction::InspectService(s.clone()));
        if svc_acts.len() >= svc_cap {
            break;
        }
    }

    // Assemble sections in priority order:
    // * Explicit `kill <app>` / `end <app>` -> Fast End Task at #1
    // * Empty default -> Navigation -> System Commands -> Active Applications -> Key Services
    // * General search -> Navigation/Commands -> Matching Apps -> PIDs -> Services
    let ordered: Vec<(CommandGroup, Vec<PaletteAction>)> = if kill_intent {
        if kill_prefix.is_some() {
            vec![(kill_group, kill_acts)]
        } else {
            vec![(act_group, act_acts)]
        }
    } else if !is_search {
        vec![
            (nav_group, nav_acts),
            (act_group, act_acts),
            (app_group, app_acts),
            (svc_group, svc_acts),
        ]
    } else {
        vec![
            (act_group, act_acts),
            (nav_group, nav_acts),
            (app_group, app_acts),
            (kill_group, kill_acts),
            (proc_group, proc_acts),
            (svc_group, svc_acts),
        ]
    };

    for (g, a) in ordered {
        if !a.is_empty() {
            groups.push(g);
            actions.push(a);
        }
    }

    (groups, actions)
}

fn hud_stat_chip(label: &str, value: String, dot: Option<gpui_kit::Hsla>, cx: &App) -> Div {
    h_flex()
        .gap_1()
        .items_center()
        .px_1()
        .min_w_0()
        .whitespace_nowrap()
        .py_0p5()
        .rounded_md()
        .bg(cx.theme().background.opacity(0.55))
        .when_some(dot, |row, c| {
            row.child(div().w(px(5.)).h(px(5.)).rounded_full().bg(c))
        })
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(label.to_string()))
        .child(
            div()
                .text_xs()
                .truncate()
                .font_features(tabular_nums())
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(value),
        )
}

fn info_cell(label: &str, value: impl Into<String>, mono: bool, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w(px(200.))
        .px_3()
        .py_2()
        .gap_0p5()
        .rounded_lg()
        .bg(cx.theme().muted)
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .child(div().text_size(px(10.5)).font_medium().text_color(cx.theme().muted_foreground).child(label.to_string()))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .map(|d| {
                    if mono {
                        d.font_family(cx.theme().mono_font_family.clone())
                    } else {
                        d.font_features(tabular_nums())
                    }
                })
                .child(value.into()),
        )
}

fn render_inspector(
    target: &PaletteInspect,
    procs: &[ProcessEntry],
    icon_cache: &Rc<RefCell<AppIconCache>>,
    pending_kill: Option<&PendingKill>,
    on_cmd: InspectCmdHandler,
    cfg: &config::Config,
    cx: &App,
) -> impl IntoElement {
    let cb_back = on_cmd.clone();
    match target {
        PaletteInspect::Process(p) => {
            let icon = {
                let mut cache = icon_cache.borrow_mut();
                studio_app_icon(&mut cache, &p.path, &p.name, 26.0, cx)
            };
            let sibling_count = procs
                .iter()
                .filter(|x| x.name.eq_ignore_ascii_case(&p.name))
                .count()
                .max(1);
            let has_path = !p.path.is_empty();
            let process_present = procs.iter().any(|current| {
                current.pid == p.pid
                    && current.name.eq_ignore_ascii_case(&p.name)
                    && (p.path.is_empty() || current.path.eq_ignore_ascii_case(&p.path))
            });
            let path_disp = if has_path { p.path.clone() } else { "System / Protected Image".into() };
            let copy_text = format!("{} (PID {}) — {}", p.name, p.pid, path_disp);
            let cb_kill_all = on_cmd.clone();
            let cb_kill = on_cmd.clone();
            let cb_tree = on_cmd.clone();
            let cb_open = on_cmd.clone();
            let cb_copy = on_cmd.clone();
            let cb_act = on_cmd.clone();
            let pid = p.pid;
            let app_name = p.name.clone();
            let path_for_open = p.path.clone();

            v_flex()
                .id("insp-proc-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .on_scroll(|ev, window, cx| {
                    if f32::from(ev.delta.pixel_delta(window.line_height()).y).abs() > 0.01 {
                        cx.stop_propagation();
                    }
                })
                .p_4()
                .gap_3p5()
                .justify_between()
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .min_w_0()
                                        .child(icon)
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(div().text_base().font_semibold().text_color(cx.theme().foreground).truncate().child(p.name.clone()))
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(format!("PID {} · Parent {} · {} threads · {} instance(s)", p.pid, p.parent_pid, p.threads, sibling_count))),
                                        ),
                                )
                                .child(
                                    Button::new("insp-back")
                                        .outline()
                                        .small()
                                        .icon(IconName::ArrowLeft)
                                        .label("Back")
                                        .on_click(move |_, w, cx| cb_back(PaletteInspectCmd::Back, w, cx)),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(info_cell("Working Set RAM", format::bytes_with_unit(p.ram_bytes, cfg.limits.decimal_gb), false, cx))
                                .child(info_cell("Private Memory", format::bytes_with_unit(p.private_bytes, cfg.limits.decimal_gb), false, cx))
                                .child(info_cell("CPU Usage", format!("{:.1}%", p.cpu_pct), false, cx))
                                .child(
                                    info_cell(
                                        "Network Down / Up",
                                        format!(
                                            "↓ {}  ↑ {}",
                                            format::speed_with_base(p.down_bps as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb),
                                            format::speed_with_base(p.up_bps as f64, cfg.unit, cfg.decimals, cfg.limits.decimal_gb),
                                        ),
                                        false,
                                        cx,
                                    ),
                                )
                                .child(info_cell("Category & Limit", {
                                    let cat = cfg.wellbeing.category_for(&p.path, &p.name).label();
                                    if let Some(rule) = cfg.wellbeing.app_limit_for(&p.path) {
                                        format!("{cat} · Cap {} ({})", format::duration_compact(u64::from(rule.daily_mins) * 60), rule.action.label())
                                    } else {
                                        format!("{cat} · No daily limit")
                                    }
                                }, false, cx)),
                        )
                        .child(info_cell("Executable Image Path", path_disp, true, cx)),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("Process Actions"))
                        .when(!process_present, |panel| {
                            panel.child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(cx.theme().yellow.opacity(0.35))
                                    .bg(cx.theme().yellow.opacity(0.08))
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(cx.theme().yellow.opacity(0.18))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().yellow)
                                            .child("Exited"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("This process has ended; termination controls are disabled."),
                                    ),
                            )
                        })
                        .child({
                            let active_confirm = pending_kill
                                .filter(|k| k.matches_pid(&p.name, pid))
                                .cloned();
                            if let Some(target_kill) = active_confirm {
                                let cb_exec = on_cmd.clone();
                                let cb_cancel = on_cmd.clone();
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().red)
                                            .child(target_kill.prompt(Some(sibling_count))),
                                    )
                                    .child(
                                        Button::new("insp-kill-confirm")
                                            .danger()
                                            .small()
                                            .icon(IconName::Zap)
                                            .label("Confirm End")
                                            .disabled(!process_present)
                                            .on_click(move |_, w, cx| {
                                                cb_exec(PaletteInspectCmd::ConfirmKill(target_kill.clone()), w, cx);
                                            }),
                                    )
                                    .child(
                                        Button::new("insp-kill-cancel")
                                            .outline()
                                            .small()
                                            .label("Cancel")
                                            .on_click(move |_, w, cx| cb_cancel(PaletteInspectCmd::CancelKill, w, cx)),
                                    )
                                    .into_any_element()
                            } else {
                                h_flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        Button::new("insp-kill-all")
                                            .danger()
                                            .small()
                                            .icon(IconName::Zap)
                                            .disabled(!process_present)
                                            .label(if sibling_count > 1 {
                                                format!("End Entire App ({sibling_count})")
                                            } else {
                                                "End Task".into()
                                            })
                                            .on_click(move |_, w, cx| {
                                                let action = if sibling_count > 1 {
                                                    PaletteInspectCmd::KillAllByName(app_name.clone())
                                                } else {
                                                    PaletteInspectCmd::KillProcess { pid, tree: false }
                                                };
                                                cb_kill_all(action, w, cx);
                                            }),
                                    )
                                    .when(sibling_count > 1, |row| {
                                        row.child(
                                            Button::new("insp-kill-pid")
                                                .outline()
                                                .small()
                                                .icon(IconName::CircleX)
                                                .label(format!("End PID {pid}"))
                                                .disabled(!process_present)
                                                .on_click(move |_, w, cx| cb_kill(PaletteInspectCmd::KillProcess { pid, tree: false }, w, cx)),
                                        )
                                    })
                                    .child(
                                        Button::new("insp-kill-tree")
                                            .outline()
                                            .small()
                                            .icon(IconName::Trash)
                                            .label("End process tree")
                                            .disabled(!process_present)
                                            .on_click(move |_, w, cx| cb_tree(PaletteInspectCmd::KillProcess { pid, tree: true }, w, cx)),
                                    )
                                    .when(has_path, |row| {
                                        row.child(
                                            Button::new("insp-open-loc")
                                                .outline()
                                                .small()
                                                .icon(IconName::FolderOpen)
                                                .label("Open Folder")
                                                .on_click(move |_, w, cx| cb_open(PaletteInspectCmd::OpenPath(path_for_open.clone()), w, cx)),
                                        )
                                    })
                                    .child(
                                        Button::new("insp-copy")
                                            .outline()
                                            .small()
                                            .icon(IconName::Copy)
                                            .label("Copy Info")
                                            .on_click(move |_, w, cx| cb_copy(PaletteInspectCmd::CopyText(copy_text.clone()), w, cx)),
                                    )
                                    .child(
                                        Button::new("insp-show-act")
                                            .outline()
                                            .small()
                                            .icon(IconName::Layers)
                                            .label("Apps Tab")
                                            .on_click(move |_, w, cx| cb_act(PaletteInspectCmd::FilterInActivity(pid), w, cx)),
                                    )
                                    .into_any_element()
                            }
                        }),
                )
        }
        PaletteInspect::Service { entry, binary_path } => {
            let running = entry.state == ServiceState::Running;
            let bin = binary_path
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Unavailable / Protected Service".into());
            let copy_text = format!(
                "{} ({}) · {} · PID {} · {}",
                entry.display_name,
                entry.name,
                entry.state.label(),
                entry.pid,
                bin
            );
            let name_start = entry.name.clone();
            let name_stop = entry.name.clone();
            let name_restart = entry.name.clone();
            let bin_open = binary_path.clone().unwrap_or_default();
            let cb_start = on_cmd.clone();
            let cb_stop = on_cmd.clone();
            let cb_restart = on_cmd.clone();
            let cb_open = on_cmd.clone();
            let cb_copy = on_cmd;

            v_flex()
                .id("insp-svc-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .on_scroll(|ev, window, cx| {
                    if f32::from(ev.delta.pixel_delta(window.line_height()).y).abs() > 0.01 {
                        cx.stop_propagation();
                    }
                })
                .p_4()
                .gap_3p5()
                .justify_between()
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .w(px(28.))
                                                .h(px(28.))
                                                .rounded_lg()
                                                .bg(cx.theme().primary.opacity(0.14))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(Icon::new(IconName::Server).small().text_color(cx.theme().primary)),
                                        )
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(div().text_base().font_semibold().text_color(cx.theme().foreground).truncate().child(entry.display_name.clone()))
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(entry.name.clone())),
                                        ),
                                )
                                .child(
                                    Button::new("insp-svc-back")
                                        .outline()
                                        .small()
                                        .icon(IconName::ArrowLeft)
                                        .label("Back")
                                        .on_click(move |_, w, cx| cb_back(PaletteInspectCmd::Back, w, cx)),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(info_cell("Service State", entry.state.label(), false, cx))
                                .child(info_cell(
                                    "Host PID",
                                    if entry.pid > 0 { format!("{}", entry.pid) } else { "—".into() },
                                    true,
                                    cx,
                                )),
                        )
                        .child(info_cell("Service Binary", bin, true, cx)),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("Service Lifecycle Controls"))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .when(!running, |row| {
                                    row.child(
                                        Button::new("svc-start")
                                            .primary()
                                            .small()
                                            .icon(IconName::Play)
                                            .label("Start Service")
                                            .on_click(move |_, w, cx| {
                                                cb_start(
                                                    PaletteInspectCmd::ControlService {
                                                        name: name_start.clone(),
                                                        action: ServiceAction::Start,
                                                    },
                                                    w,
                                                    cx,
                                                )
                                            }),
                                    )
                                })
                                .when(running, |row| {
                                    row.child(
                                        Button::new("svc-stop")
                                            .danger()
                                            .small()
                                            .icon(IconName::Square)
                                            .label("Stop Service")
                                            .on_click(move |_, w, cx| {
                                                cb_stop(
                                                    PaletteInspectCmd::ControlService {
                                                        name: name_stop.clone(),
                                                        action: ServiceAction::Stop,
                                                    },
                                                    w,
                                                    cx,
                                                )
                                            }),
                                    )
                                })
                                .child(
                                    Button::new("svc-restart")
                                        .outline()
                                        .small()
                                        .icon(IconName::RefreshCw)
                                        .label("Restart Service")
                                        .on_click(move |_, w, cx| {
                                            cb_restart(
                                                PaletteInspectCmd::ControlService {
                                                    name: name_restart.clone(),
                                                    action: ServiceAction::Restart,
                                                },
                                                w,
                                                cx,
                                            )
                                        }),
                                )
                                .when(!bin_open.is_empty(), |row| {
                                    row.child(
                                        Button::new("svc-open-bin")
                                            .outline()
                                            .small()
                                            .icon(IconName::FolderOpen)
                                            .label("Open Binary Folder")
                                            .on_click(move |_, w, cx| cb_open(PaletteInspectCmd::OpenPath(bin_open.clone()), w, cx)),
                                    )
                                })
                                .child(
                                    Button::new("svc-copy")
                                        .outline()
                                        .small()
                                        .icon(IconName::Copy)
                                        .label("Copy Details")
                                        .on_click(move |_, w, cx| cb_copy(PaletteInspectCmd::CopyText(copy_text.clone()), w, cx)),
                                ),
                        ),
                )
        }
    }
}

pub(crate) struct PalettePanelData<'a> {
    pub cmd_state: &'a Entity<CommandState>,
    pub snap: &'a BusSnapshot,
    pub cfg: &'a config::Config,
    pub app_groups: &'a [AppGroupSummary],
    pub procs: &'a [ProcessEntry],
    pub svcs: &'a [ServiceEntry],
    pub inspect: Option<&'a PaletteInspect>,
    pub pending_kill: Option<&'a PendingKill>,
    pub icon_cache: &'a Rc<RefCell<AppIconCache>>,
    pub status_msg: Option<&'a str>,
    pub status_is_err: bool,
    pub list_max_h: f32,
}

/// Shared Command Palette surface with organized Navigation, System Commands,
/// Active Apps, fast `kill <app>` mode, and interactive Inspector.
pub(crate) fn build_palette_panel(
    data: PalettePanelData<'_>,
    on_action: impl Fn(PaletteAction, &mut Window, &mut App) + 'static,
    on_inspect_cmd: InspectCmdHandler,
    on_query: impl Fn(&mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Div {
    let latest = data.snap.latest().unwrap_or_default();
    let rates = latest.net_speeds(data.cfg.exclude_lan_from_live_speeds).filter(|_| data.snap.is_fresh());
    let speed = |i: usize| rates.map(|r| format::speed_with_base(r[i] as f64, data.cfg.unit, data.cfg.decimals, data.cfg.limits.decimal_gb).to_string()).unwrap_or_else(|| "—".into());
    let ram_gb = format::gigabytes_value(latest.ram_used_bytes, data.cfg.limits.decimal_gb);
    let ram_unit = format::gigabytes_unit(data.cfg.limits.decimal_gb);
    let fresh = data.snap.is_fresh();
    let is_dark = cx.theme().is_dark();
    let close_btn_cb = on_close.clone();

    let cur_query = data.cmd_state.read(cx).query(cx).to_string();
    let is_end_query = matches!(
        cur_query.split_whitespace().next().map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("kill" | "end")
    );
    let clear_cmd = data.cmd_state.clone();
    let (groups, action_rows) = build_palette_entries(&cur_query, &data);
    let selected_ix = data.cmd_state.read(cx).selected_index();
    let enter_hint: &'static str = if data.pending_kill.is_some() {
        "Confirm end task"
    } else {
        match selected_ix.and_then(|ix| action_rows.get(ix.section).and_then(|s| s.get(ix.row))) {
            Some(PaletteAction::Navigate(_)) | Some(PaletteAction::NavigateSection(_, _)) => "Open page",
            Some(PaletteAction::InspectProcess(_)) | Some(PaletteAction::InspectService { .. }) => "Inspect details",
            Some(PaletteAction::KillAllByName(_)) => "Select to end",
            Some(PaletteAction::FindTaskToEnd) => "Search task to end",
            Some(PaletteAction::PinPeak) => "Pin & inspect",
            Some(PaletteAction::ExportHistoryCsv) | Some(PaletteAction::ExportDiagnosticsJson) => "Export file",
            Some(_) => "Run command",
            None => "Open or run",
        }
    };
    let action_map = Rc::new(action_rows);
    let on_action_rc = Rc::new(on_action);
    let size_cb = on_action_rc.clone();

    let status_fg = if data.status_is_err { cx.theme().red } else { cx.theme().green };

    let mut cmd_widget = Command::new(data.cmd_state)
        .bordered(false)
        .filterable(false)
        .highlight_matches(true)
        .placeholder("Search pages, commands, apps, or services")
        .empty(move |_, _, cx| {
            v_flex()
                .w_full()
                .py_6()
                .px_4()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .child("No matching items found"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(if is_end_query {
                            "No running app matched. Check the name after `end ` or open Apps & Processes."
                        } else {
                            "Try a page name, action, app name, service ID, or PID."
                        }),
                )
        })
        .h_full()
        .max_h(px(data.list_max_h.max(180.0)));
    for g in groups {
        cmd_widget = cmd_widget.group(g);
    }

    let confirm_map = action_map.clone();
    let confirm_cb = on_action_rc.clone();
    cmd_widget = cmd_widget
        .on_query(move |_, _, cx| on_query(cx))
        .on_confirm(move |ix: IndexPath, window, cx| {
            if let Some(raw_act) = confirm_map.get(ix.section).and_then(|s| s.get(ix.row)) {
                confirm_cb(raw_act.clone(), window, cx);
            }
        })
        .on_cancel(move |window, cx| on_close(window, cx));

    v_flex()
        .w_full()
        .h_full()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .rounded_xl()
        .shadow(theme_engine::hud_shadow(is_dark))
        .overflow_hidden()
        .child(shader_fx::top_sheen_line(cx.theme().primary))
        .child(
            v_flex()
                .gap_2()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().muted)
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .min_w_0()
                                .child(brand_mark(22.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .font_semibold()
                                        .child("Command Palette"),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_shrink_0()
                                .when(!cur_query.is_empty(), |row| {
                                    let cmd_clear = clear_cmd.clone();
                                    row.child(
                                        Button::new("hud-query-clear")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::X)
                                            .label("Clear")
                                            .tooltip("Clear search query")
                                            .accessibility_label("Clear search query")
                                            .on_click(move |_, window, cx| {
                                                cmd_clear.update(cx, |s, cx| {
                                                    s.set_query("", window, cx);
                                                    s.focus(window, cx);
                                                });
                                            }),
                                    )
                                })
                                .child(
                                    Button::new("hud-size-cycle")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::SlidersHorizontal)
                                        .label(data.cfg.palette_size.label())
                                        .accessibility_label(format!("Change palette size. Current size {}", data.cfg.palette_size.label()))
                                        .on_click(move |_, window, cx| {
                                            size_cb(PaletteAction::CyclePaletteSize, window, cx)
                                        }),
                                )
                                .child(
                                    Button::new("hud-close-x")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .accessibility_label("Close command palette")
                                        .on_click(move |_, window, cx| close_btn_cb(window, cx)),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .min_h(px(22.))
                        .flex_wrap()
                        .child(hud_stat_chip(
                            if fresh { "Live" } else { "Standby" },
                            String::new(),
                            Some(if fresh {
                                cx.theme().green
                            } else {
                                cx.theme().yellow
                            }),
                            cx,
                        ))
                        .child(hud_stat_chip("↓", speed(0), Some(cx.theme().chart_1), cx))
                        .child(hud_stat_chip("↑", speed(1), Some(cx.theme().chart_2), cx))
                        .child(hud_stat_chip(
                            "CPU",
                            if fresh && latest.cpu_pct.is_finite() {
                                format::percent(latest.cpu_pct)
                            } else {
                                "—".into()
                            },
                            None,
                            cx,
                        ))
                        .child(hud_stat_chip(
                            "RAM",
                            if fresh && latest.memory_valid() {
                                format!("{ram_gb:.1} {ram_unit}")
                            } else {
                                "—".into()
                            },
                            None,
                            cx,
                        ))
                        .when(
                            fresh
                                && (data.snap.screen.focus_active
                                    || data.snap.screen.today_secs > 0),
                            |row| {
                                if data.snap.screen.focus_active {
                                    row.child(hud_stat_chip(
                                        "Focus",
                                        format::countdown_secs(
                                            data.snap.screen.focus_remaining_secs,
                                        ),
                                        Some(cx.theme().green),
                                        cx,
                                    ))
                                } else {
                                    row.child(hud_stat_chip(
                                        "Screen",
                                        format::duration_compact(data.snap.screen.today_secs),
                                        Some(cx.theme().primary),
                                        cx,
                                    ))
                                }
                            },
                        ),
                )
                .when_some(
                    data.pending_kill.filter(|_| data.inspect.is_none()).cloned(),
                    |panel, kill_target| {
                        let count = match &kill_target {
                            PendingKill::AllByName(name) => data
                                .app_groups
                                .iter()
                                .find(|g| &g.name == name)
                                .map(|g| g.count),
                            _ => None,
                        };
                        let cb_confirm = on_inspect_cmd.clone();
                        let cb_cancel = on_inspect_cmd.clone();
                        panel.child(
                            h_flex()
                                .px_2p5()
                                .py_1p5()
                                .gap_2()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .rounded_md()
                                .bg(cx.theme().red.opacity(0.11))
                                .border_1()
                                .border_color(cx.theme().red.opacity(0.35))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(cx.theme().foreground)
                                        .child(kill_target.prompt(count)),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Button::new("pal-kill-confirm")
                                                .danger()
                                                .xsmall()
                                                .label("Confirm End")
                                                .on_click(move |_, w, cx| {
                                                    cb_confirm(
                                                        PaletteInspectCmd::ConfirmKill(kill_target.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new("pal-kill-cancel")
                                                .outline()
                                                .xsmall()
                                                .label("Cancel")
                                                .on_click(move |_, w, cx| {
                                                    cb_cancel(PaletteInspectCmd::CancelKill, w, cx);
                                                }),
                                        ),
                                ),
                        )
                    },
                )
                .when_some(data.status_msg.map(str::to_string), |panel, msg| panel.child(
                    gpui_kit::component::live_region::LiveRegion::new("palette-status-message", msg)
                        .px_2().py_1().rounded_md().bg(status_fg.opacity(0.12)).text_xs().text_color(status_fg))),
        )
        .child(if let Some(target) = data.inspect {
            render_inspector(
                target,
                data.procs,
                data.icon_cache,
                data.pending_kill,
                on_inspect_cmd,
                data.cfg,
                cx,
            )
            .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .px_2()
                .py_1()
                .child(cmd_widget)
                .into_any_element()
        })
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().sidebar)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1p5()
                        .items_center()
                        .child(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if data.snap.iface_name.is_empty() {
                                    format!("Ctrl+K toggle · {} apps · {} procs", data.app_groups.len(), data.procs.len())
                                } else {
                                    format!("{} · {} apps · {} svcs", data.snap.iface_name, data.app_groups.len(), data.svcs.len())
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap_3()
                        .items_center()
                        .when(data.inspect.is_none(), |row| {
                            row.child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Kbd::new(Keystroke::parse("enter").unwrap()))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(enter_hint)),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(Kbd::new(Keystroke::parse("escape").unwrap()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if data.inspect.is_some() { "Back" } else { "Close" })),
                        ),
                ),
        )
}

/// Standalone floating global Command HUD (`omnimeter-studio.exe --hud`, configurable global shortcut).
pub struct RaycastHud {
    focus_handle: FocusHandle,
    cfg: config::Config,
    cfg_mtime: Option<std::time::SystemTime>,
    last_system_dark: bool,
    pending_theme_window_sync: bool,
    cmd_state: Entity<CommandState>,
    snap: BusSnapshot,
    proc_mon: Option<ProcessMonitor>,
    procs: Vec<ProcessEntry>,
    app_groups: Vec<AppGroupSummary>,
    svcs: Vec<ServiceEntry>,
    inspect: Option<PaletteInspect>,
    pending_kill: Option<PendingKill>,
    pending_focus: bool,
    elevated_action_active: bool,
    icon_cache: Rc<RefCell<AppIconCache>>,
    status_msg: Option<String>,
    status_is_err: bool,
    status_seen_msg: Option<String>,
    status_gen: u64,
    anim_t: f32,
    closing: bool,
    animating: bool,
    anim_last: Instant,
    last_palette_dims: (u32, u32),
}

impl Focusable for RaycastHud {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl RaycastHud {
    pub fn new(snap: BusSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cmd_state = cx.new(|cx| CommandState::new(window, cx));
        cmd_state.update(cx, |s, cx| s.focus(window, cx));
        let cfg = config::load();
        let dims = cfg.palette_dimensions(false);
        Self {
            focus_handle: cx.focus_handle(),
            cmd_state,
            snap,
            cfg,
            cfg_mtime: std::fs::metadata(config::config_path()).and_then(|m|m.modified()).ok(),
            last_system_dark: omnimeter_core::sys::apps_are_dark(),
            pending_theme_window_sync: false,
            proc_mon: None,
            procs: Vec::new(),
            app_groups: Vec::new(),
            svcs: Vec::new(),
            inspect: None,
            pending_kill: None,
            pending_focus: false,
            elevated_action_active: false,
            icon_cache: Rc::new(RefCell::new(AppIconCache::default())),
            status_msg: None,
            status_is_err: false,
            status_seen_msg: None,
            status_gen: 0,
            anim_t: 0.0,
            closing: false,
            animating: false,
            anim_last: Instant::now(),
            last_palette_dims: (dims.0.round() as u32, dims.1.round() as u32),
        }
    }

    pub(crate) fn load_initial_results(&mut self, cx: &mut Context<Self>) {
        let apps = self.snap.apps.clone();
        cx.spawn(async move |view, cx| {
            let (monitor, procs, services) = cx.background_spawn(async move {
                let mut monitor = ProcessMonitor::default();
                let mut procs = monitor.sample(&apps);
                sort_hud_procs(&mut procs);
                (monitor, procs, processes::list_services())
            }).await;
            let _ = view.update(cx, |this, cx| {
                this.proc_mon = Some(monitor);
                this.app_groups = build_app_groups(&procs);
                this.procs = procs;
                this.svcs = services;
                cx.notify();
            });
        }).detach();
    }

    pub fn refresh_lists_async(&mut self, include_services: bool, cx: &mut Context<Self>) {
        let Some(mut monitor) = self.proc_mon.take() else { return };
        let apps = self.snap.apps.clone();
        cx.spawn(async move |view, cx| {
            let (monitor, procs, svcs) = cx.background_spawn(async move {
                let mut procs = monitor.sample(&apps);
                sort_hud_procs(&mut procs);
                let svcs = include_services.then(processes::list_services);
                (monitor, procs, svcs)
            }).await;
            let _ = view.update(cx, |this, cx| {
                this.proc_mon = Some(monitor);
                this.app_groups = build_app_groups(&procs);
                this.procs = procs;
                if let Some(svcs) = svcs {
                    this.svcs = svcs;
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn update_snapshot(&mut self, snap: BusSnapshot, cx: &mut Context<Self>) {
        let modified = std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
        let sys_dark = omnimeter_core::sys::apps_are_dark();
        let sys_changed = sys_dark != self.last_system_dark;
        self.last_system_dark = sys_dark;
        if modified != self.cfg_mtime {
            let next = config::load();
            if self.cfg.theme != next.theme
                || self.cfg.custom_theme != next.custom_theme
                || (next.theme == ThemePreset::System && sys_changed)
            {
                theme_engine::apply_theme(next.theme, next.custom_theme, None, cx);
                self.pending_theme_window_sync = true;
            }
            self.cfg = next;
            self.cfg_mtime = modified;
        } else if self.cfg.theme == ThemePreset::System && sys_changed {
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, None, cx);
            self.pending_theme_window_sync = true;
        }
        self.snap = snap;
        let _ = self.icon_cache.borrow_mut().drain_loaded();
        self.refresh_lists_async(false, cx);
        cx.notify();
    }

    pub(crate) fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        if !self.cfg.animations { window.remove_window(); return; }
        self.kick_anim(window, cx);
        cx.notify();
    }

    fn kick_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.closing { 0.0 } else { 1.0 };
        if !self.cfg.animations { self.anim_t = target; return; }
        if self.animating || (target - self.anim_t).abs() <= 0.01 {
            if self.closing && self.anim_t <= 0.01 {
                window.remove_window();
            }
            return;
        }
        self.animating = true;
        self.anim_last = Instant::now();
        Self::schedule_frame(cx.entity().clone(), window);
    }

    fn schedule_frame(view: Entity<Self>, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let now = Instant::now();
                let dt = now
                    .duration_since(this.anim_last)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                this.anim_last = now;
                let target = if this.closing { 0.0 } else { 1.0 };
                let duration = if this.closing { 0.12 } else { 0.16 };
                this.anim_t = if this.closing { (this.anim_t - dt / duration).max(0.0) }
                    else { (this.anim_t + dt / duration).min(1.0) };
                this.animating = this.anim_t != target;
                keep_going = this.animating;
                if this.closing && !keep_going {
                    window.remove_window();
                    return;
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_frame(view, window);
            }
        });
    }

    pub(crate) fn is_elevated_busy(&self) -> bool {
        self.elevated_action_active
    }

    fn reload_agent_async(&self, fallback_msg: &'static str, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let ok = cx
                .background_spawn(async {
                    control::send_command(&ControlCommand::ReloadConfig {
                        history_changed: false,
                    })
                    .is_ok_and(|r| r.ok)
                })
                .await;
            if !ok {
                let _ = view.update(cx, |this, cx| {
                    this.status_msg = Some(fallback_msg.into());
                    this.status_is_err = false;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn execute(&mut self, act: PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            PaletteAction::Error(m) => {
                self.status_msg=Some(m);
                self.status_is_err=true;
            }
            PaletteAction::Message(cmd_id)
                if matches!(
                    cmd_id.as_str(),
                    "trim_ram" | "toggle_osd" | "refresh_net" | "open_data" | "start_focus" | "stop_focus" | "toggle_tracking" | "toggle_site_ctx"
                ) =>
            {
                let quick = PaletteAction::Message(cmd_id);
                cx.spawn(async move |view, cx| {
                    let res = cx
                        .background_spawn(async move { execute_quick_action(&quick) })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        this.cfg = config::load();
                        this.cfg_mtime =
                            std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
                        match res {
                            Some(PaletteAction::Message(m)) => {
                                this.status_msg = Some(m);
                                this.status_is_err = false;
                            }
                            Some(PaletteAction::Error(e)) => {
                                this.status_msg = Some(e);
                                this.status_is_err = true;
                            }
                            _ => {}
                        }
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
            PaletteAction::Message(m) => {
                self.cfg = config::load();
                self.cfg_mtime = std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
                self.status_msg = Some(m);
                self.status_is_err = false;
            }
            PaletteAction::Navigate(page) => {
                if !control::send_command(&control::open_studio_cmd(page, false)).is_ok_and(|r| r.ok) {
                    let launch = std::env::current_exe().and_then(|exe| {
                        std::process::Command::new(exe).args(["--page", page.as_str()]).spawn()
                    });
                    if let Err(e) = launch {
                        self.status_msg = Some(format!("Could not open Studio: {e}"));
                        self.status_is_err = true;
                        cx.notify();
                        return;
                    }
                }
                self.start_close(window, cx);
                return;
            }
            PaletteAction::NavigateSection(page, section) => {
                let cmd = control::open_studio_target_cmd(page, false, None, Some(section));
                if !control::send_command(&cmd).is_ok_and(|r| r.ok) {
                    let launch = std::env::current_exe().and_then(|exe| {
                        std::process::Command::new(exe)
                            .args(["--page", page.as_str(), "--section", section])
                            .spawn()
                    });
                    if let Err(e) = launch {
                        self.status_msg = Some(format!("Could not open Studio: {e}"));
                        self.status_is_err = true;
                        cx.notify();
                        return;
                    }
                }
                self.start_close(window, cx);
                return;
            }
            PaletteAction::PinPeak => {
                let cmd = control::open_studio_target_cmd(StudioPage::Overview, false, None, Some("pin_peak"));
                if !control::send_command(&cmd).is_ok_and(|r| r.ok) {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe)
                            .args(["--page", "overview", "--section", "pin_peak"])
                            .spawn();
                    }
                }
                self.start_close(window, cx);
                return;
            }
            PaletteAction::ExportHistoryCsv => {
                self.status_is_err = false;
                self.status_msg = Some("Exporting history CSV...".into());
                cx.spawn(async move |view, cx| {
                    let res = cx.background_spawn(async {
                        omnimeter_storage::open_readonly(&config::db_path())
                            .map_err(|e| e.to_string())
                            .and_then(|db| {
                                let out = config::data_dir().join("omnimeter-export.csv");
                                omnimeter_storage::export_days_csv(&db, &out)
                                    .map(|n| (n, out))
                                    .map_err(|e| e.to_string())
                            })
                    }).await;
                    let _ = view.update(cx, |this, cx| {
                        match res {
                            Ok((n, out)) => {
                                this.status_msg = Some(format!("Exported {n} rows to {}", out.display()));
                                this.status_is_err = false;
                            }
                            Err(e) => {
                                this.status_msg = Some(format!("Export error: {e}"));
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                }).detach();
            }
            PaletteAction::ExportDiagnosticsJson => {
                let ping_target = self.cfg.ping_target.clone();
                self.status_is_err = false;
                self.status_msg = Some("Exporting diagnostics JSON...".into());
                cx.spawn(async move |view, cx| {
                    let res = cx.background_spawn(async move {
                        let out = config::data_dir().join("omnimeter-diagnostics-export.json");
                        let adapters = omnimeter_sensors::network::list_adapters();
                        let sockets = omnimeter_sensors::sockets::list_all_sockets();
                        let payload = serde_json::json!({
                            "exported_at": chrono::Local::now().to_rfc3339(),
                            "ping_target": ping_target,
                            "adapters": adapters.iter().map(|a| serde_json::json!({
                                "name": a.name, "description": a.description, "up": a.up,
                                "ipv4": a.ipv4, "gateways": a.gateways, "dns_servers": a.dns_servers,
                                "link_speed_bps": a.link_speed,
                            })).collect::<Vec<_>>(),
                            "socket_count": sockets.len(),
                        });
                        serde_json::to_string_pretty(&payload)
                            .map_err(|e| e.to_string())
                            .and_then(|s| std::fs::write(&out, s).map_err(|e| e.to_string()))
                            .map(|()| out)
                    }).await;
                    let _ = view.update(cx, |this, cx| {
                        match res {
                            Ok(out) => {
                                this.status_msg = Some(format!("Exported diagnostics to {}", out.display()));
                                this.status_is_err = false;
                            }
                            Err(e) => {
                                this.status_msg = Some(format!("Diagnostics export failed: {e}"));
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                }).detach();
            }
            PaletteAction::ToggleLanExclusion | PaletteAction::ToggleQuotaUnit => {
                let mut cfg = config::load();
                let original = cfg.clone();
                let msg = if matches!(act, PaletteAction::ToggleLanExclusion) {
                    cfg.exclude_lan_from_live_speeds = !cfg.exclude_lan_from_live_speeds;
                    if cfg.exclude_lan_from_live_speeds {
                        "Live speed scope set to Internet (WAN only)"
                    } else {
                        "Live speed scope set to All interface traffic"
                    }
                } else {
                    cfg.limits.decimal_gb = !cfg.limits.decimal_gb;
                    if cfg.limits.decimal_gb {
                        "Data units set to decimal GB (1000³)"
                    } else {
                        "Data units set to binary GiB (1024³)"
                    }
                };
                match config::save_changes(&original, &cfg) {
                    Ok(merged) => {
                        self.cfg = merged;
                        self.status_msg = Some(msg.into());
                        self.status_is_err = false;
                        self.reload_agent_async("Settings saved. The agent will apply them when available.", cx);
                    }
                    Err(error) => {
                        self.status_msg = Some(format!("Settings were not saved: {error}"));
                        self.status_is_err = true;
                    }
                }
            }
            PaletteAction::ToggleEtwService => {
                self.elevated_action_active = true;
                cx.spawn(async move |view, cx| {
                    let res = cx.background_spawn(async move {
                        let (installed, running) = crate::is_telemetry_service_running();
                        if !installed {
                            crate::manage_service_elevated(true).map(|()| "Telemetry Service installed")
                        } else if running {
                            processes::control_service(
                                omnimeter_ipc::service_table::SERVICE_NAME_STR,
                                ServiceAction::Stop,
                            )
                            .map(|_| "Telemetry Service stopped")
                        } else {
                            crate::start_service_elevated().map(|()| "Telemetry Service started")
                        }
                    }).await;
                    let _ = view.update(cx, |this, cx| {
                        this.elevated_action_active = false;
                        match res {
                            Ok(m) => {
                                this.status_msg = Some(m.into());
                                this.status_is_err = false;
                            }
                            Err(e) => {
                                this.status_msg = Some(e);
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                }).detach();
                return;
            }
            PaletteAction::CycleTheme => {
                let mut cfg = omnimeter_core::config::load();
                let original=cfg.clone();
                cfg.theme = next_theme_preset(cfg.theme);
                let cfg=match config::save_changes(&original,&cfg) {
                    Ok(merged)=>merged,
                    Err(error)=>{
                        self.status_msg=Some(format!("Settings were not saved: {error}"));
                        self.status_is_err=true;
                        cx.notify();
                        return;
                    }
                };
                self.cfg = cfg.clone();
                theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
                self.status_msg = Some(format!("Theme switched to {:?}", cfg.theme));
                self.status_is_err = false;
                self.reload_agent_async("Settings saved. The agent will apply them when available.", cx);
            }
            PaletteAction::ToggleUnits => {
                let mut cfg = omnimeter_core::config::load();
                let original=cfg.clone();
                cfg.unit = match cfg.unit {
                    UnitMode::Bytes => UnitMode::Bits,
                    UnitMode::Bits => UnitMode::Bytes,
                };
                let cfg=match config::save_changes(&original,&cfg) {
                    Ok(merged)=>merged,
                    Err(error)=>{
                        self.status_msg=Some(format!("Settings were not saved: {error}"));
                        self.status_is_err=true;
                        cx.notify();
                        return;
                    }
                };
                self.cfg = cfg.clone();
                self.status_msg = Some(format!(
                    "Speed units set to {}",
                    if cfg.unit == UnitMode::Bits { "Bits/s" } else { "Bytes/s" }
                ));
                self.status_is_err = false;
                self.reload_agent_async("Settings saved. The agent will apply them when available.", cx);
            }
            PaletteAction::CyclePaletteSize => {
                let mut cfg = omnimeter_core::config::load();
                let original = cfg.clone();
                cfg.palette_size = cfg.palette_size.next();
                let cfg = match config::save_changes(&original, &cfg) {
                    Ok(merged) => merged,
                    Err(error) => {
                        self.status_msg = Some(format!("Settings were not saved: {error}"));
                        self.status_is_err = true;
                        cx.notify();
                        return;
                    }
                };
                self.cfg = cfg.clone();
                let (w, h) = cfg.palette_dimensions(false);
                self.last_palette_dims = (w.round() as u32, h.round() as u32);
                window.resize(gpui_kit::size(px(w), px(h)));
                let _ = control::send_command(&ControlCommand::ReloadConfig { history_changed: false });
                self.status_msg = Some(format!(
                    "Command Palette size: {} ({:.0}×{:.0})",
                    cfg.palette_size.label(),
                    w,
                    h
                ));
                self.status_is_err = false;
            }
            PaletteAction::ToggleStacked => {
                let mut cfg = omnimeter_core::config::load();
                let original=cfg.clone();
                cfg.layout = match cfg.layout {
                    omnimeter_core::config::MeterLayout::Stacked => omnimeter_core::config::MeterLayout::Inline,
                    omnimeter_core::config::MeterLayout::Inline => omnimeter_core::config::MeterLayout::Stacked,
                };
                let cfg=match config::save_changes(&original,&cfg) {
                    Ok(merged)=>merged,
                    Err(error)=>{
                        self.status_msg=Some(format!("Settings were not saved: {error}"));
                        self.status_is_err=true;
                        cx.notify();
                        return;
                    }
                };
                self.cfg = cfg.clone();
                self.status_msg = Some(format!(
                    "Pill layout set to {}",
                    if cfg.layout == omnimeter_core::config::MeterLayout::Stacked { "Stacked" } else { "Inline" }
                ));
                self.status_is_err = false;
                self.reload_agent_async("Settings saved. The agent will apply them when available.", cx);
            }
            PaletteAction::ToggleGrouping => {
                let mut cfg = omnimeter_core::config::load();
                let original=cfg.clone();
                cfg.pill_grouping = match cfg.pill_grouping {
                    omnimeter_core::config::PillGrouping::Unified => omnimeter_core::config::PillGrouping::Separate,
                    omnimeter_core::config::PillGrouping::Separate => omnimeter_core::config::PillGrouping::Unified,
                };
                let cfg=match config::save_changes(&original,&cfg) {
                    Ok(merged)=>merged,
                    Err(error)=>{
                        self.status_msg=Some(format!("Settings were not saved: {error}"));
                        self.status_is_err=true;
                        cx.notify();
                        return;
                    }
                };
                self.cfg = cfg.clone();
                self.status_msg = Some(format!("Pill grouping set to {:?}", cfg.pill_grouping));
                self.status_is_err = false;
                self.reload_agent_async("Settings saved. The agent will apply them when available.", cx);
            }
            PaletteAction::QuitAll => {
                if let PaletteAction::Error(error)=command_feedback(control::send_command(&ControlCommand::QuitAll)) {
                    self.status_msg=Some(error);
                    self.status_is_err=true;
                    cx.notify();
                    return;
                }
                window.remove_window();
                cx.quit();
                return;
            }
            PaletteAction::FindTaskToEnd => {
                self.status_is_err = false;
                self.status_msg = Some("Type an app name after end, then choose the matching task.".into());
                self.cmd_state.update(cx, |state, cx| {
                    state.set_query("end ", window, cx);
                    state.focus(window, cx);
                });
            }
            PaletteAction::KillAllByName(name) => {
                let target = PendingKill::AllByName(name);
                if self.pending_kill.as_ref() == Some(&target) {
                    self.pending_kill = None;
                    self.confirm_pending_kill(target, cx);
                } else {
                    self.pending_kill = Some(target);
                    self.status_is_err = false;
                }
            }
            PaletteAction::InspectProcess(p) => {
                self.inspect = Some(PaletteInspect::Process(p));
                self.pending_kill = None;
                self.status_is_err = false;
                window.focus(&self.focus_handle, cx);
            }
            PaletteAction::InspectService(s) => {
                self.inspect = Some(PaletteInspect::Service {
                    entry: s.clone(),
                    binary_path: None,
                });
                self.pending_kill = None;
                self.status_is_err = false;
                window.focus(&self.focus_handle, cx);
                let svc_name = s.name.clone();
                let expect_name = s.name;
                cx.spawn(async move |view, cx| {
                    let bin = cx.background_spawn(async move {
                        processes::query_service_binary(&svc_name)
                    }).await;
                    let _ = view.update(cx, |this, cx| {
                        if let Some(PaletteInspect::Service { entry, binary_path }) = &mut this.inspect {
                            if entry.name == expect_name {
                                *binary_path = bin;
                                cx.notify();
                            }
                        }
                    });
                }).detach();
            }
        }
        cx.notify();
    }

    fn confirm_pending_kill(&mut self, target: PendingKill, cx: &mut Context<Self>) {
        self.pending_kill = None;
        self.status_is_err = false;
        cx.spawn(async move |view, cx| {
            let res = cx
                .background_spawn(async move {
                    match target {
                        PendingKill::AllByName(name) => processes::terminate_all_by_name(&name),
                        PendingKill::Process { pid, tree } => processes::terminate_process(pid, tree),
                    }
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                match res {
                    Ok(msg) => {
                        this.status_msg = Some(msg);
                        this.status_is_err = false;
                        this.inspect = None;
                        this.pending_focus = true;
                        this.refresh_lists_async(true, cx);
                    }
                    Err(e) => {
                        this.status_msg = Some(e);
                        this.status_is_err = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_inspect_cmd(&mut self, cmd: PaletteInspectCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.inspect = None;
                self.pending_kill = None;
                self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
            }
            PaletteInspectCmd::KillProcess { pid, tree } => {
                self.pending_kill = Some(PendingKill::Process { pid, tree });
                self.status_is_err = false;
            }
            PaletteInspectCmd::KillAllByName(name) => {
                self.pending_kill = Some(PendingKill::AllByName(name));
                self.status_is_err = false;
            }
            PaletteInspectCmd::CancelKill => {
                self.pending_kill = None;
            }
            PaletteInspectCmd::ConfirmKill(target) => {
                self.confirm_pending_kill(target, cx);
            }
            PaletteInspectCmd::OpenPath(path) => {
                processes::open_file_location(&path);
            }
            PaletteInspectCmd::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.status_msg = Some("Copied details to clipboard".into());
                self.status_is_err = false;
            }
            PaletteInspectCmd::FilterInActivity(pid) => {
                let cmd = control::open_studio_target_cmd(StudioPage::Activity, false, Some(pid), None);
                if !control::send_command(&cmd).is_ok_and(|r| r.ok) {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe)
                            .args(["--page", "activity", "--pid", &pid.to_string()])
                            .spawn();
                    }
                }
                self.start_close(window, cx);
                return;
            }
            PaletteInspectCmd::ControlService { name, action } => {
                let expect = name.clone();
                cx.spawn(async move |view, cx| {
                    let (res, svcs, bin) = cx.background_spawn(async move {
                        let res = processes::control_service(&name, action);
                        let svcs = processes::list_services();
                        let bin = processes::query_service_binary(&name);
                        (res, svcs, bin)
                    }).await;
                    let _ = view.update(cx, |this, cx| {
                        this.svcs = svcs;
                        match res {
                            Ok(msg) => {
                                this.status_msg = Some(msg);
                                this.status_is_err = false;
                                if let Some(updated) = this.svcs.iter().find(|s| s.name == expect).cloned() {
                                    this.inspect = Some(PaletteInspect::Service {
                                        entry: updated,
                                        binary_path: bin,
                                    });
                                }
                            }
                            Err(e) => {
                                this.status_msg = Some(e);
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                }).detach();
            }
        }
        cx.notify();
    }
}

impl Render for RaycastHud {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_theme_window_sync {
            self.pending_theme_window_sync = false;
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
        }
        if self.status_msg != self.status_seen_msg {
            self.status_seen_msg = self.status_msg.clone();
            self.status_gen = self.status_gen.wrapping_add(1);
            if self.status_msg.is_some() && !self.status_is_err {
                let gen_id = self.status_gen;
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                    let _ = view.update(cx, |this, cx| {
                        if this.status_gen == gen_id {
                            this.status_msg = None;
                            this.status_seen_msg = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        if self.pending_focus {
            self.pending_focus = false;
            self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
        }
        let (target_w, target_h) = self.cfg.palette_dimensions(false);
        let target_dims = (target_w.round() as u32, target_h.round() as u32);
        if target_dims != self.last_palette_dims {
            self.last_palette_dims = target_dims;
            window.resize(gpui_kit::size(px(target_w), px(target_h)));
        }
        self.kick_anim(window, cx);
        let t = self.anim_t.clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let vh = f32::from(window.viewport_size().height);
        let view = cx.entity().clone();
        let view_cmd = cx.entity().clone();
        let view_query = cx.entity().clone();
        let view_close = cx.entity().clone();

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .opacity(ease.max(0.02))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.pending_kill.is_some()
                    && ev.keystroke.key == "enter"
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                {
                    if let Some(target) = this.pending_kill.take() {
                        this.confirm_pending_kill(target, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    return;
                }
                if this.pending_kill.is_some() && ev.keystroke.key == "escape" {
                    this.pending_kill = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.inspect.is_some() && ev.keystroke.key == "backspace" {
                    if this.pending_kill.is_some() {
                        this.pending_kill = None;
                    } else {
                        this.inspect = None;
                        this.cmd_state.update(cx, |s, cx| s.focus(window, cx));
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &crate::QuitStudio, window, cx| {
                this.start_close(window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab1, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Overview), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab2, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Activity), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab3, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Hardware), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab4, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::History), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab5, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Diagnostics), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab6, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Designer), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab7, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Settings), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SwitchTab8, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::ScreenTime), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::FocusSearch, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Activity), window, cx);
            }))
            .on_action(cx.listener(|this, _: &TogglePalette, window, cx| {
                this.start_close(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseHud, window, cx| {
                if this.pending_kill.is_some() {
                    this.pending_kill = None;
                    cx.notify();
                } else if this.inspect.is_some() {
                    this.inspect = None;
                    this.cmd_state.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                } else {
                    this.start_close(window, cx);
                }
            }))
            .child(build_palette_panel(
                PalettePanelData {
                    cmd_state: &self.cmd_state,
                    snap: &self.snap,
                    cfg: &self.cfg,
                    app_groups: &self.app_groups,
                    procs: &self.procs,
                    svcs: &self.svcs,
                    inspect: self.inspect.as_ref(),
                    pending_kill: self.pending_kill.as_ref(),
                    icon_cache: &self.icon_cache,
                    status_msg: self.status_msg.as_deref(),
                    status_is_err: self.status_is_err,
                    list_max_h: (vh - 154.0).max(180.0),
                },
                move |act, window, cx| {
                    view.update(cx, |this, cx| this.execute(act, window, cx));
                },
                Rc::new(move |cmd, window, cx| {
                    view_cmd.update(cx, |this, cx| this.handle_inspect_cmd(cmd, window, cx));
                }),
                move |cx| {
                    view_query.update(cx, |this, cx| {
                        this.pending_kill = None;
                        cx.notify();
                    });
                },
                move |window, cx| {
                    view_close.update(cx, |this, cx| this.start_close(window, cx));
                },
                cx,
            ))
    }
}

fn sort_hud_procs(procs: &mut [ProcessEntry]) {
    procs.sort_by(|a, b| {
        let a_net = a.down_bps + a.up_bps > 128.0;
        let b_net = b.down_bps + b.up_bps > 128.0;
        b_net
            .cmp(&a_net)
            .then_with(|| b.cpu_pct.total_cmp(&a.cpu_pct))
            .then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
    });
}

#[cfg(test)]
mod command_feedback_tests {
    use super::*;
    #[test]
    fn failed_agent_commands_are_errors_in_both_palettes() {
        assert!(matches!(command_feedback(Err("unreachable".into())),PaletteAction::Error(_)));
        assert!(matches!(command_feedback(Ok(control::ControlReply::err("rejected"))),PaletteAction::Error(_)));
        assert!(matches!(command_feedback(Ok(control::ControlReply::ok("accepted"))),PaletteAction::Message(_)));
    }
}
