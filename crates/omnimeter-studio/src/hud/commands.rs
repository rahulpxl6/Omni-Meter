use crate::app_icons::AppIconCache;
use crate::hud::inspector::PalettePanelData;
use gpui_kit::assets::IconName;
use gpui_kit::component::command::{CommandGroup, CommandItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Div, Hsla, ParentElement, SharedString, Styled, Window};
use omnimeter_core::config::{self, ThemePreset};
use omnimeter_core::format::{self, UnitMode};
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::shm::{BusSnapshot, StudioPage};
use omnimeter_sensors::processes::{ProcessEntry, ServiceAction, ServiceEntry, ServiceState};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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
    StartTour,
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
            Self::AllByName(target) => target.eq_ignore_ascii_case(name),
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
    RequestServiceAction { name: String, action: ServiceAction },
    CancelServiceAction,
    ControlService { name: String, action: ServiceAction },
}

pub(crate) type InspectCmdHandler = Rc<dyn Fn(PaletteInspectCmd, &mut Window, &mut App)>;

#[derive(Clone, Debug)]
pub(crate) struct AppGroupSummary {
    pub name: String,
    pub count: usize,
    pub total_ram: u64,
    pub hard_faults_per_sec: f32,
    pub cpu_pct: f32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub disk_bps: f32,
    pub est_battery_mw: f32,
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
                g.hard_faults_per_sec += p.hard_faults_per_sec.max(0.0);
                g.cpu_pct += p.cpu_pct.max(0.0);
                g.down_bps += p.down_bps;
                g.up_bps += p.up_bps;
                g.disk_bps += disk_bps;
                g.est_battery_mw += p.est_battery_mw.max(0.0);
                if g.path.is_empty() && !p.path.is_empty() {
                    g.path = p.path.clone();
                }
            })
            .or_insert_with(|| AppGroupSummary {
                name: p.name.clone(),
                count: 1,
                total_ram: p.ram_bytes,
                hard_faults_per_sec: p.hard_faults_per_sec.max(0.0),
                cpu_pct: p.cpu_pct.max(0.0),
                down_bps: p.down_bps,
                up_bps: p.up_bps,
                disk_bps,
                est_battery_mw: p.est_battery_mw.max(0.0),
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

pub(crate) fn command_feedback(result: Result<control::ControlReply, String>) -> PaletteAction {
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
            "toggle_osd" => Some(command_feedback(control::send_command(
                &ControlCommand::ToggleOsd,
            ))),
            "refresh_net" => Some(command_feedback(control::send_command(
                &ControlCommand::ForceAdapterRefresh,
            ))),
            "start_focus" => {
                let mins = omnimeter_core::config::load()
                    .wellbeing
                    .focus_minutes
                    .clamp(1, 240);
                Some(command_feedback(control::send_command(
                    &ControlCommand::StartFocus { minutes: mins },
                )))
            }
            "stop_focus" => Some(command_feedback(control::send_command(
                &ControlCommand::StopFocus,
            ))),
            "toggle_tracking" => Some(command_feedback(control::send_command(
                &ControlCommand::ToggleScreenTracking,
            ))),
            "toggle_privacy_pause" => Some(command_feedback(control::send_command(
                &ControlCommand::TogglePrivacyPause,
            ))),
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
                        let _ = control::send_command(&ControlCommand::ReloadConfig {
                            history_changed: false,
                        });
                        Some(PaletteAction::Message(msg.into()))
                    }
                    Err(e) => Some(PaletteAction::Error(format!("Could not save setting: {e}"))),
                }
            }
            "open_data" => {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(omnimeter_core::config::data_dir())
                    .spawn();
                Some(PaletteAction::Message(
                    "Opened OmniMeter data folder".into(),
                ))
            }
            _ => None,
        },
        other => Some(other.clone()),
    }
}

pub(crate) fn is_system_noise(name: &str) -> bool {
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

pub(crate) fn palette_badge(tag: impl Into<SharedString>, cx: &App) -> Div {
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
    icon_cache: &Rc<RefCell<AppIconCache>>,
) -> CommandItem {
    // Capture the cached image because command rows can be measured more than once.
    let image = icon_cache.borrow_mut().icon_for(path, name);
    let title_s: SharedString = title.into();
    let sub_s: SharedString = subtitle.into();
    CommandItem::new()
        .label(title_s.clone())
        .child(move |_, cx| {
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

pub(crate) struct PaletteQueryCtx<'a> {
    pub snap: &'a BusSnapshot,
    pub cfg: &'a config::Config,
    pub app_groups: &'a [AppGroupSummary],
    pub procs: &'a [ProcessEntry],
    pub svcs: &'a [ServiceEntry],
    pub icon_cache: &'a Rc<RefCell<AppIconCache>>,
}

pub(crate) fn build_palette_entries(
    query: &str,
    data: &PalettePanelData<'_>,
) -> (Vec<CommandGroup>, Vec<Vec<PaletteAction>>) {
    let ctx = PaletteQueryCtx {
        snap: data.snap,
        cfg: data.cfg,
        app_groups: data.app_groups,
        procs: data.procs,
        svcs: data.svcs,
        icon_cache: data.icon_cache,
    };
    build_palette_entries_for_ctx(query, &ctx)
}

pub(crate) fn build_palette_entries_for_ctx(
    query: &str,
    data: &PaletteQueryCtx<'_>,
) -> (Vec<CommandGroup>, Vec<Vec<PaletteAction>>) {
    let q_raw = query.trim_start().to_ascii_lowercase();
    let q = q_raw.trim_end().to_string();
    let is_search = !q.is_empty();
    let kill_prefix = q_raw
        .strip_prefix("kill ")
        .or_else(|| q_raw.strip_prefix("end "))
        .map(str::trim);
    let stop_prefix = q_raw.strip_prefix("stop ").map(str::trim);
    let end_mode = kill_prefix.is_some() || matches!(q.as_str(), "end" | "kill");
    let stop_mode = stop_prefix.is_some() || q == "stop";
    let kill_intent = end_mode || stop_mode;

    let mut groups: Vec<CommandGroup> = Vec::new();
    let mut actions: Vec<Vec<PaletteAction>> = Vec::new();

    // Helper: Primary Page Navigation items with shortcut badges
    type NavSpec<'a> = (
        StudioPage,
        IconName,
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
    );
    let nav_specs: [NavSpec<'_>; 9] = [
        (
            StudioPage::Overview,
            IconName::Activity,
            "Live Monitor",
            "Throughput graphs, gauges & core execution",
            "Ctrl+1",
            &[
                "overview",
                "live",
                "monitor",
                "dashboard",
                "cpu",
                "ram",
                "gpu",
            ],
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
            "Component temps, platform power, efficiency & specs",
            "Ctrl+3",
            &[
                "hardware", "battery", "power", "health", "temp", "thermal", "specs", "device",
            ],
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
            &[
                "screen time",
                "wellbeing",
                "focus",
                "pomodoro",
                "limits",
                "websites",
                "sites",
            ],
        ),
        (
            StudioPage::Diagnostics,
            IconName::Network,
            "Network & Ping",
            "ICMP latency, Wi-Fi PHY, adapters & TCP sockets",
            "Ctrl+5",
            &[
                "diagnostics",
                "ping",
                "network",
                "wifi",
                "sockets",
                "ports",
                "dns",
                "gateway",
            ],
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
            &[
                "settings",
                "preferences",
                "alerts",
                "quotas",
                "limits",
                "service",
                "config",
            ],
        ),
        (
            StudioPage::Guide,
            IconName::FileText,
            "Visual Guide & Docs",
            "Quick start checklist, feature atlas, workflows & shortcuts",
            "F1",
            &[
                "guide",
                "docs",
                "help",
                "manual",
                "tour",
                "atlas",
                "shortcuts",
            ],
        ),
    ];
    type SubNavSpec<'a> = (
        StudioPage,
        &'static str,
        IconName,
        &'a str,
        &'a str,
        &'a [&'a str],
    );
    let sub_nav_specs: [SubNavSpec<'_>; 13] = [
        (
            StudioPage::Guide,
            "setup",
            IconName::CircleCheck,
            "Visual Guide → Quick Start & Setup",
            "Live telemetry service, sensors, pill dock & hotkey readiness",
            &["guide", "setup", "checklist", "service", "sensors", "help"],
        ),
        (
            StudioPage::Guide,
            "atlas",
            IconName::LayoutGrid,
            "Visual Guide → Feature Atlas",
            "Visual screenshots of every Studio page, Pill & Gaming OSD",
            &["guide", "atlas", "screenshots", "features", "osd", "pill"],
        ),
        (
            StudioPage::Guide,
            "workflows",
            IconName::Zap,
            "Visual Guide → Workflows & PC Screen Time",
            "Step-by-step recipes and PC multitasking state diagrams",
            &["guide", "workflows", "recipes", "tips", "screen time"],
        ),
        (
            StudioPage::Guide,
            "shortcuts",
            IconName::SlidersHorizontal,
            "Visual Guide → Shortcuts & Glossary",
            "Keyboard shortcuts, mouse tips & metric definitions",
            &["guide", "shortcuts", "keys", "glossary", "units"],
        ),
        (
            StudioPage::ScreenTime,
            "rules",
            IconName::SlidersHorizontal,
            "Screen Time → Rules & Budgets",
            "Custom app/site category rules, app limits & category budgets",
            &[
                "rules",
                "budgets",
                "category",
                "limits",
                "overrides",
                "screen time",
            ],
        ),
        (
            StudioPage::Designer,
            "appearance",
            IconName::Palette,
            "Pill Studio → Appearance",
            "Shape, corner radius, spacing & opacity",
            &["appearance", "shape", "radius", "spacing", "opacity"],
        ),
        (
            StudioPage::Designer,
            "metrics",
            IconName::SlidersHorizontal,
            "Pill Studio → Metrics",
            "Choose metric chips, order, placement & click action",
            &[
                "metrics",
                "chips",
                "placement",
                "floating",
                "dock",
                "click",
                "click action",
            ],
        ),
        (
            StudioPage::Designer,
            "themes",
            IconName::Palette,
            "Pill Studio → Themes",
            "Accent color presets & custom swatch palette",
            &["themes", "colors", "presets", "swatch", "heatmap"],
        ),
        (
            StudioPage::Settings,
            "general",
            IconName::Settings,
            "Preferences → General",
            "Startup, speed & GB/GiB units, hotkeys & tray icon",
            &[
                "general", "startup", "hotkey", "shortcut", "tray", "gb", "gib", "units",
            ],
        ),
        (
            StudioPage::Settings,
            "monitoring",
            IconName::Activity,
            "Preferences → Monitoring",
            "Gaming OSD corner/metrics, alert thresholds & LAN filter",
            &[
                "monitoring",
                "alerts",
                "thresholds",
                "osd",
                "corner",
                "temperature",
                "battery",
            ],
        ),
        (
            StudioPage::Settings,
            "wellbeing",
            IconName::Monitor,
            "Preferences → Wellbeing",
            "Screen Time tracking, sites/workspaces toggle, focus & bedtime",
            &[
                "wellbeing",
                "screen time",
                "focus",
                "bedtime",
                "eye rest",
                "sites",
                "idle",
            ],
        ),
        (
            StudioPage::Settings,
            "quotas",
            IconName::Database,
            "Preferences → Data limits",
            "Daily/weekly/monthly caps, billing day & quota alerts",
            &["quotas", "data limits", "limits", "cap", "billing"],
        ),
        (
            StudioPage::Settings,
            "maintenance",
            IconName::HardDrive,
            "Preferences → Maintenance",
            "Scheduled backups, scheduled CSV/JSON exports, GitHub updates & service",
            &[
                "maintenance",
                "backup",
                "restore",
                "export",
                "update",
                "github",
                "etw",
                "self-cost",
                "reset",
            ],
        ),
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
    let tracking_paused =
        data.cfg.wellbeing.paused || (data.snap.is_fresh() && data.snap.screen.tracking_paused);
    let focus_title = if focus_active {
        "Stop Focus Session"
    } else {
        "Start Focus Session"
    };
    let focus_sub = if focus_active {
        format!(
            "End active focus countdown ({} remaining)",
            format::countdown_secs(data.snap.screen.focus_remaining_secs)
        )
    } else {
        format!(
            "Start a {}m distraction-free Focus timer",
            data.cfg.wellbeing.focus_minutes.clamp(1, 240)
        )
    };
    let focus_cmd_id = if focus_active {
        "stop_focus"
    } else {
        "start_focus"
    };
    let track_title = if tracking_paused {
        "Resume Screen Time Tracking"
    } else {
        "Pause Screen Time Tracking"
    };
    let privacy_pause_title = if data.cfg.privacy_pause {
        "Resume All Privacy Logging"
    } else {
        "Global Privacy Pause"
    };
    let site_badge = if data.cfg.wellbeing.track_window_context {
        "Sites On"
    } else {
        "Exe Only"
    };

    type CmdSpec<'a> = (
        IconName,
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
        PaletteAction,
    );
    let cmd_specs: [CmdSpec<'_>; 22] = [
        (
            IconName::Play,
            "Start Interactive Tour",
            "Step-by-step walkthrough of every OmniMeter page & desktop tool",
            "Tour",
            &[
                "tour",
                "walkthrough",
                "onboarding",
                "tutorial",
                "help",
                "guide",
            ],
            PaletteAction::StartTour,
        ),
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
            &[
                "screen time",
                "pause",
                "resume",
                "tracking",
                "privacy",
                "wellbeing",
            ],
            PaletteAction::Message("toggle_tracking".into()),
        ),
        (
            IconName::Shield,
            privacy_pause_title,
            "Suspend Screen Time, per-app history & alert event logging globally",
            if data.cfg.privacy_pause {
                "Paused"
            } else {
                "Live"
            },
            &[
                "privacy",
                "pause",
                "incognito",
                "suspend",
                "logging",
                "history",
            ],
            PaletteAction::Message("toggle_privacy_pause".into()),
        ),
        (
            IconName::AppWindow,
            "Toggle Website & Workspace Contexts",
            "Toggle local recording of sites, workspaces, and window titles",
            site_badge,
            &[
                "websites",
                "sites",
                "titles",
                "context",
                "privacy",
                "screen time",
            ],
            PaletteAction::Message("toggle_site_ctx".into()),
        ),
        (
            IconName::Zap,
            "Trim process working sets",
            "Reclaim idle process working-set pages via EmptyWorkingSet",
            "Memory",
            &["trim", "ram", "memory", "working set", "clean", "free"],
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
            if data.cfg.exclude_lan_from_live_speeds {
                "WAN only"
            } else {
                "All net"
            },
            &["lan", "wan", "exclude", "local", "internet", "traffic"],
            PaletteAction::ToggleLanExclusion,
        ),
        (
            IconName::Database,
            "Switch GB / GiB",
            "Toggle decimal GB (1000³) vs binary GiB (1024³) across app, pill & HUD",
            if data.cfg.limits.decimal_gb {
                "GB"
            } else {
                "GiB"
            },
            &[
                "gb", "gib", "decimal", "binary", "quota", "unit", "storage", "ram",
            ],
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
            if data.cfg.unit == UnitMode::Bits {
                "Bits/s"
            } else {
                "Bytes/s"
            },
            &["units", "bytes", "bits", "mbps", "speed"],
            PaletteAction::ToggleUnits,
        ),
        (
            IconName::LayoutGrid,
            "Toggle Pill Grouping",
            "Switch Unified vs Separate pills",
            if data.cfg.pill_grouping == config::PillGrouping::Unified {
                "Unified"
            } else {
                "Separate"
            },
            &["grouping", "separate", "unified", "pill", "split"],
            PaletteAction::ToggleGrouping,
        ),
        (
            IconName::SlidersHorizontal,
            "Toggle Pill Layout",
            "Switch Stacked vs Inline layout",
            if data.cfg.layout == config::MeterLayout::Stacked {
                "Stacked"
            } else {
                "Inline"
            },
            &["layout", "stacked", "inline", "pill", "compact"],
            PaletteAction::ToggleStacked,
        ),
        (
            IconName::LayoutGrid,
            "Cycle Command Palette Size",
            "Switch Compact, Classic, or Custom dimensions",
            data.cfg.palette_size.label(),
            &[
                "palette", "size", "compact", "classic", "custom", "resize", "width",
            ],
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
        if let Some(first_proc) = data
            .procs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&g.name))
        {
            let net_tag = if g.down_bps + g.up_bps > 128.0 {
                format!(
                    "↓ {} · ↑ {}",
                    format::speed_with_base(
                        g.down_bps as f64,
                        data.cfg.unit,
                        data.cfg.decimals,
                        data.cfg.limits.decimal_gb
                    ),
                    format::speed_with_base(
                        g.up_bps as f64,
                        data.cfg.unit,
                        data.cfg.decimals,
                        data.cfg.limits.decimal_gb
                    ),
                )
            } else if g.count > 1 {
                format!("{} running instances", g.count)
            } else {
                "Inspect process".into()
            };
            let badge: SharedString =
                format::bytes_with_unit(g.total_ram, data.cfg.limits.decimal_gb).into();
            app_group = app_group.item(
                app_command_row(
                    g.name.clone(),
                    net_tag,
                    Some(badge),
                    &g.path,
                    &g.name,
                    data.icon_cache,
                )
                .keywords([
                    g.name.clone(),
                    g.path.clone(),
                    "inspect".into(),
                    "app".into(),
                ]),
            );
            app_acts.push(PaletteAction::InspectProcess(first_proc.clone()));
            if app_acts.len() >= app_cap {
                break;
            }
        }
    }

    // Only an explicit end/stop query offers group termination at top priority.
    let mut kill_group = CommandGroup::new().label("End Task · All processes with this name");
    let mut kill_acts = Vec::new();
    let end_term = kill_prefix
        .or(stop_prefix)
        .or_else(|| matches!(q.as_str(), "end" | "kill").then_some(""));
    if let Some(term) = end_term {
        for g in data.app_groups {
            if is_system_noise(&g.name)
                || matches!(
                    g.name.to_ascii_lowercase().as_str(),
                    "omnimeter.exe" | "omnimeter-studio.exe" | "omnimeter-service.exe"
                )
            {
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
                    format::speed_with_base(
                        p.down_bps as f64,
                        data.cfg.unit,
                        data.cfg.decimals,
                        data.cfg.limits.decimal_gb
                    ),
                    format::speed_with_base(
                        p.up_bps as f64,
                        data.cfg.unit,
                        data.cfg.decimals,
                        data.cfg.limits.decimal_gb
                    ),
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
                    data.icon_cache,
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
            let term = stop_prefix
                .or(kill_prefix)
                .unwrap_or(if stop_mode { "" } else { &q });
            if stop_mode && term.is_empty() && s.state != ServiceState::Running {
                continue;
            }
            if !term.is_empty()
                && !matches_all_tokens(
                    &[&s.display_name, &s.name, s.state.label(), "service"],
                    term,
                )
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
    let ordered: Vec<(CommandGroup, Vec<PaletteAction>)> = if stop_mode {
        vec![(svc_group, svc_acts), (kill_group, kill_acts)]
    } else if kill_intent {
        if !kill_acts.is_empty() || kill_prefix.is_some() {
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

#[cfg(test)]
mod command_feedback_tests {
    use super::*;
    #[test]
    fn failed_agent_commands_are_errors_in_both_palettes() {
        assert!(matches!(
            command_feedback(Err("unreachable".into())),
            PaletteAction::Error(_)
        ));
        assert!(matches!(
            command_feedback(Ok(control::ControlReply::err("rejected"))),
            PaletteAction::Error(_)
        ));
        assert!(matches!(
            command_feedback(Ok(control::ControlReply::ok("accepted"))),
            PaletteAction::Message(_)
        ));
    }

    #[test]
    fn end_and_stop_prefixes_surface_expected_targets() {
        let procs = vec![ProcessEntry {
            pid: 1234,
            name: "chrome.exe".into(),
            path: "C:\\Program Files\\Google\\Chrome\\chrome.exe".into(),
            ..Default::default()
        }];
        let groups = build_app_groups(&procs);
        let svcs = vec![ServiceEntry {
            name: "wuauserv".into(),
            display_name: "Windows Update".into(),
            state: ServiceState::Running,
            pid: 900,
        }];
        let snap = BusSnapshot::default();
        let cfg = config::Config::default();
        let cache = std::rc::Rc::new(std::cell::RefCell::new(AppIconCache::default()));
        let ctx = PaletteQueryCtx {
            snap: &snap,
            cfg: &cfg,
            app_groups: &groups,
            procs: &procs,
            svcs: &svcs,
            icon_cache: &cache,
        };
        let (_, end_acts) = build_palette_entries_for_ctx("end ", &ctx);
        assert!(end_acts
            .iter()
            .flatten()
            .any(|a| matches!(a, PaletteAction::KillAllByName(n) if n == "chrome.exe")));
        let (_, stop_acts) = build_palette_entries_for_ctx("stop wuauserv", &ctx);
        assert!(stop_acts
            .iter()
            .flatten()
            .any(|a| matches!(a, PaletteAction::InspectService(s) if s.name == "wuauserv")));
    }
}
