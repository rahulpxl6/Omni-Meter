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
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, IndexPath, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, div, px, App, ClipboardItem, Context, Div, Entity, IntoElement, Keystroke, ParentElement,
    Render, Styled, Window,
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
    CycleTheme,
    ToggleUnits,
    ToggleStacked,
    ToggleGrouping,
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

#[derive(Clone, Debug)]
pub(crate) enum PaletteInspectCmd {
    Back,
    KillProcess { pid: u32, tree: bool },
    KillAllByName(String),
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
    pub down_bps: f32,
    pub up_bps: f32,
    pub path: String,
}

pub(crate) fn build_app_groups(procs: &[ProcessEntry]) -> Vec<AppGroupSummary> {
    let mut map: HashMap<String, AppGroupSummary> = HashMap::with_capacity(96);
    for p in procs {
        if p.pid <= 4 {
            continue;
        }
        let key = p.name.to_ascii_lowercase();
        map.entry(key)
            .and_modify(|g| {
                g.count += 1;
                g.total_ram = g.total_ram.saturating_add(p.ram_bytes);
                g.down_bps += p.down_bps;
                g.up_bps += p.up_bps;
                if g.path.is_empty() && !p.path.is_empty() {
                    g.path = p.path.clone();
                }
            })
            .or_insert_with(|| AppGroupSummary {
                name: p.name.clone(),
                count: 1,
                total_ram: p.ram_bytes,
                down_bps: p.down_bps,
                up_bps: p.up_bps,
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
    match cur {
        ThemePreset::ObsidianDither => ThemePreset::CyberHud,
        ThemePreset::CyberHud => ThemePreset::AuroraTeal,
        ThemePreset::AuroraTeal => ThemePreset::CobaltDusk,
        ThemePreset::CobaltDusk => ThemePreset::FluentDark,
        ThemePreset::FluentDark => ThemePreset::FluentLight,
        ThemePreset::FluentLight => ThemePreset::System,
        ThemePreset::System => ThemePreset::ObsidianDither,
    }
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

fn app_command_row(
    label: String,
    path: &str,
    name: &str,
    data: &PalettePanelData<'_>,
) -> CommandItem {
    // Capture the cached image because command rows can be measured more than once.
    let image = data.icon_cache.borrow_mut().icon_for(path, name);
    let display = label.clone();
    CommandItem::new().label(label).child(move |_, cx| {
        h_flex().min_w_0().gap_2().items_center()
            .child(crate::brand::app_icon_image(image.clone(), 18.0, cx))
            .child(div().min_w_0().truncate().text_sm().child(display.clone()))
    })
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

    // Helper: Navigation items
    let nav_specs: [(StudioPage, IconName, &str, &[&str]); 7] = [
        (
            StudioPage::Overview,
            IconName::Activity,
            "Live Monitor  —  Throughput graphs, gauges & core execution",
            &["overview", "live", "monitor", "dashboard", "cpu", "ram", "gpu"],
        ),
        (
            StudioPage::Activity,
            IconName::Layers,
            "Apps & Processes  —  Task manager, ETW traffic & services",
            &["activity", "apps", "processes", "tasks", "kill", "etw"],
        ),
        (
            StudioPage::Hardware,
            IconName::Cpu,
            "System & Health  —  Battery health, component temps, efficiency & specs",
            &["hardware", "battery", "health", "temp", "thermal", "specs", "device"],
        ),
        (
            StudioPage::History,
            IconName::CalendarDays,
            "Usage History  —  Traffic archive, calendar & backup",
            &["history", "calendar", "archive", "backup", "export", "csv"],
        ),
        (
            StudioPage::Diagnostics,
            IconName::Network,
            "Network & Ping  —  ICMP latency, Wi-Fi PHY & TCP sockets",
            &["diagnostics", "ping", "network", "wifi", "sockets", "ports"],
        ),
        (
            StudioPage::Designer,
            IconName::Palette,
            "Pill Studio  —  Floating capsule themes, layout & metrics",
            &["pill", "designer", "theme", "hud", "taskbar", "customize"],
        ),
        (
            StudioPage::Settings,
            IconName::Settings,
            "Preferences  —  Alerts, quotas, telemetry service & startup",
            &["settings", "preferences", "alerts", "quotas", "service", "config"],
        ),
    ];
    let mut nav_group = CommandGroup::new().label("Navigation");
    let mut nav_acts = Vec::new();
    for (pg, icon, label, kws) in nav_specs {
        if is_search && !label.to_ascii_lowercase().contains(&q) && !kws.iter().any(|k| k.contains(&q)) {
            continue;
        }
        let kw_vec: Vec<String> = kws.iter().map(|s| (*s).to_string()).collect();
        nav_group = nav_group.item(CommandItem::new().icon(icon).label(label).keywords(kw_vec));
        nav_acts.push(PaletteAction::Navigate(pg));
    }

    // Helper: System & Quick Actions
    let cmd_specs: [(IconName, &str, &[&str], PaletteAction); 10] = [
        (
            IconName::CircleX,
            "End Task…",
            &["end", "kill", "stop", "terminate", "task"],
            PaletteAction::FindTaskToEnd,
        ),
        (
            IconName::Zap,
            "Trim process working sets",
            &["trim", "ram", "memory", "clean", "free", "standby"],
            PaletteAction::Message("trim_ram".into()),
        ),
        (
            IconName::Palette,
            "Cycle Theme Preset  —  Switch Studio & Pill color palette",
            &["theme", "color", "dark", "light", "appearance", "preset"],
            PaletteAction::CycleTheme,
        ),
        (
            IconName::Monitor,
            "Toggle Gaming OSD  —  Top-left performance overlay",
            &["osd", "overlay", "gaming", "fps", "corner"],
            PaletteAction::Message("toggle_osd".into()),
        ),
        (
            IconName::ArrowDownUp,
            "Cycle Speed Units  —  Switch between Bytes/s and Bits/s",
            &["units", "bytes", "bits", "mbps", "speed"],
            PaletteAction::ToggleUnits,
        ),
        (
            IconName::LayoutGrid,
            "Toggle Pill Grouping  —  Switch Unified vs Separate pills",
            &["grouping", "separate", "unified", "pill", "split"],
            PaletteAction::ToggleGrouping,
        ),
        (
            IconName::SlidersHorizontal,
            "Toggle Pill Layout  —  Switch Stacked vs Inline layout",
            &["layout", "stacked", "inline", "pill", "compact"],
            PaletteAction::ToggleStacked,
        ),
        (
            IconName::RefreshCw,
            "Refresh Network Adapters  —  Re-probe active gateways",
            &["refresh", "adapters", "network", "gateway", "dns"],
            PaletteAction::Message("refresh_net".into()),
        ),
        (
            IconName::HardDrive,
            "Open Data Folder  —  Reveal config.json & telemetry.db",
            &["folder", "data", "config", "database", "logs"],
            PaletteAction::Message("open_data".into()),
        ),
        (
            IconName::CircleX,
            "Quit OmniMeter Completely  —  Close Studio, Agent & Pill",
            &["quit", "exit", "shutdown", "close"],
            PaletteAction::QuitAll,
        ),
    ];
    let mut act_group = CommandGroup::new().label("System Commands");
    let mut act_acts = Vec::new();
    for (icon, label, kws, act) in cmd_specs {
        if is_search
            && !label.to_ascii_lowercase().contains(&q)
            && !kws.iter().any(|k| k.contains(&q))
        {
            continue;
        }
        let kw_vec: Vec<String> = kws.iter().map(|s| (*s).to_string()).collect();
        act_group = act_group.item(CommandItem::new().icon(icon).label(label).keywords(kw_vec));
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
        let nl = g.name.to_ascii_lowercase();
        let pl = g.path.to_ascii_lowercase();
        if is_search {
            let term = kill_prefix.unwrap_or(&q);
            if !term.is_empty() && !nl.contains(term) && !pl.contains(term) {
                continue;
            }
        }
        if let Some(first_proc) = data.procs.iter().find(|p| p.name.eq_ignore_ascii_case(&g.name)) {
            let net_tag = if g.down_bps + g.up_bps > 128.0 {
                format!(
                    " · ↓{} ↑{}",
                    format::speed(g.down_bps as f64, data.cfg.unit, data.cfg.decimals),
                    format::speed(g.up_bps as f64, data.cfg.unit, data.cfg.decimals),
                )
            } else {
                String::new()
            };
            let procs_tag = if g.count > 1 {
                format!(" ({} procs)", g.count)
            } else {
                String::new()
            };
            let label = format!("{}{}  ·  {}{}", g.name, procs_tag, format::bytes(g.total_ram), net_tag);
            app_group = app_group.item(
                app_command_row(label, &g.path, &g.name, data)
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
                format!(" ({} procs)", g.count)
            } else {
                String::new()
            };
            let label = format!("End {}{}  ·  {}", g.name, count_tag, format::bytes(g.total_ram));
            kill_group = kill_group.item(
                CommandItem::new()
                    .icon(IconName::Zap)
                    .label(label)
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
            let nl = p.name.to_ascii_lowercase();
            let pl = p.path.to_ascii_lowercase();
            let pid_s = p.pid.to_string();
            if !nl.contains(&q) && !pl.contains(&q) && !pid_s.contains(&q) {
                continue;
            }
            let net_txt = if p.down_bps + p.up_bps > 128.0 {
                format!(
                    " · ↓{} ↑{}",
                    format::speed(p.down_bps as f64, data.cfg.unit, data.cfg.decimals),
                    format::speed(p.up_bps as f64, data.cfg.unit, data.cfg.decimals),
                )
            } else {
                String::new()
            };
            let label = format!("{}  —  PID {} · {}{}", p.name, p.pid, format::bytes(p.ram_bytes), net_txt);
            proc_group = proc_group.item(
                app_command_row(label, &p.path, &p.name, data)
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
        let dl = s.display_name.to_ascii_lowercase();
        let nl = s.name.to_ascii_lowercase();
        if is_search {
            let term = kill_prefix.unwrap_or(&q);
            if !term.is_empty()
                && !dl.contains(term)
                && !nl.contains(term)
                && !s.state.label().to_ascii_lowercase().contains(term)
            {
                continue;
            }
        } else if !nl.contains("omnimeter") && s.state != ServiceState::Running {
            continue;
        }
        let pid_str = if s.pid > 0 { format!(" · PID {}", s.pid) } else { String::new() };
        let label = format!("{} ({}) · {}{}", s.display_name, s.name, s.state.label(), pid_str);
        svc_group = svc_group.item(
            CommandItem::new()
                .icon(IconName::Server)
                .label(label)
                .keywords([s.display_name.clone(), s.name.clone(), "service".into()]),
        );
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
        .px_2()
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
                .font_features(tabular_nums())
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(value),
        )
}

fn info_cell(label: &str, value: impl Into<String>, mono: bool, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w(px(145.))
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
                .truncate()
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
    on_cmd: InspectCmdHandler,
    cfg: &config::Config,
    cx: &App,
) -> Div {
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
            let path_disp = if has_path { p.path.clone() } else { "System / Protected Image".into() };
            let copy_text = format!("{} (PID {}) — {}", p.name, p.pid, path_disp);
            let cb_kill_all = on_cmd.clone();
            let cb_kill = on_cmd.clone();
            let cb_tree = on_cmd.clone();
            let cb_open = on_cmd.clone();
            let cb_copy = on_cmd.clone();
            let cb_act = on_cmd;
            let pid = p.pid;
            let app_name = p.name.clone();
            let path_for_open = p.path.clone();

            v_flex()
                .flex_1()
                .min_h_0()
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
                                .child(info_cell("Working Set RAM", format::bytes(p.ram_bytes), false, cx))
                                .child(info_cell("Private Memory", format::bytes(p.private_bytes), false, cx))
                                .child(info_cell("CPU Usage", format!("{:.1}%", p.cpu_pct), false, cx))
                                .child(
                                    info_cell(
                                        "Network Down / Up",
                                        format!(
                                            "↓ {}  ↑ {}",
                                            format::speed(p.down_bps as f64, cfg.unit, cfg.decimals),
                                            format::speed(p.up_bps as f64, cfg.unit, cfg.decimals),
                                        ),
                                        false,
                                        cx,
                                    )
                                    .min_w(px(178.)),
                                ),
                        )
                        .child(info_cell("Executable Image Path", path_disp, true, cx)),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("Process Actions"))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    Button::new("insp-kill-all")
                                        .danger()
                                        .small()
                                        .icon(IconName::Zap)
                                        .label(if sibling_count > 1 {
                                            format!("End Entire App ({sibling_count})")
                                        } else {
                                            "End Task".into()
                                        })
                                        .on_click(move |_, w, cx| cb_kill_all(PaletteInspectCmd::KillAllByName(app_name.clone()), w, cx)),
                                )
                                .when(sibling_count > 1, |row| {
                                    row.child(
                                        Button::new("insp-kill-pid")
                                            .outline()
                                            .small()
                                            .icon(IconName::CircleX)
                                            .label(format!("End PID {pid}"))
                                            .on_click(move |_, w, cx| cb_kill(PaletteInspectCmd::KillProcess { pid, tree: false }, w, cx)),
                                    )
                                })
                                .child(
                                    Button::new("insp-kill-tree")
                                        .outline()
                                        .small()
                                        .icon(IconName::Trash)
                                        .label("Kill Tree")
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
                                ),
                        ),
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
                .flex_1()
                .min_h_0()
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
    pub icon_cache: &'a Rc<RefCell<AppIconCache>>,
    pub status_msg: Option<&'a str>,
    pub status_is_err: bool,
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
    let speed = |i: usize| rates.map(|r| format::speed(r[i] as f64, data.cfg.unit, data.cfg.decimals).to_string()).unwrap_or_else(|| "—".into());
    let ram_gb = latest.memory_used_gib();
    let fresh = data.snap.is_fresh();
    let is_dark = cx.theme().is_dark();
    let close_btn_cb = on_close.clone();

    let cur_query = data.cmd_state.read(cx).query(cx).to_string();
    let (groups, action_rows) = build_palette_entries(&cur_query, &data);
    let action_map = Rc::new(action_rows);
    let on_action_rc = Rc::new(on_action);

    let status_fg = if data.status_is_err { cx.theme().red } else { cx.theme().green };

    let mut cmd_widget = Command::new(data.cmd_state)
        .bordered(false)
        .filterable(false)
        .highlight_matches(true)
        .placeholder("Search pages or apps · type end followed by an app name")
        .max_h(px(430.));
    for g in groups {
        cmd_widget = cmd_widget.group(g);
    }

    let confirm_map = action_map.clone();
    let confirm_cb = on_action_rc.clone();
    cmd_widget = cmd_widget
        .on_query(move |_, _, cx| on_query(cx))
        .on_confirm(move |ix: IndexPath, window, cx| {
            if let Some(raw_act) = confirm_map.get(ix.section).and_then(|s| s.get(ix.row)) {
                if let Some(resolved) = execute_quick_action(raw_act) {
                    confirm_cb(resolved, window, cx);
                }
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
            v_flex().gap_2().px_4().py_3()
                .border_b_1().border_color(cx.theme().border).bg(cx.theme().muted)
                .child(h_flex().justify_between().items_center().gap_2()
                    .child(h_flex().gap_2().items_center().min_w_0()
                        .child(brand_mark(22.0))
                        .child(div().truncate().text_sm().font_semibold().child("Command Palette")))
                    .child(Button::new("hud-close-x").ghost().xsmall().icon(IconName::X)
                        .on_click(move |_, window, cx| close_btn_cb(window, cx))))
                .child(h_flex().gap_1p5().items_center().flex_wrap()
                    .child(hud_stat_chip(if fresh { "Live" } else { "Standby" }, String::new(),
                        Some(if fresh { cx.theme().green } else { cx.theme().yellow }), cx))
                    .child(hud_stat_chip("↓", speed(0), Some(cx.theme().chart_1), cx))
                    .child(hud_stat_chip("↑", speed(1), Some(cx.theme().chart_2), cx))
                    .child(hud_stat_chip("CPU", if fresh && latest.cpu_pct.is_finite() { format::percent(latest.cpu_pct) } else { "—".into() }, None, cx))
                    .child(hud_stat_chip("RAM", if fresh && latest.memory_valid() { format!("{ram_gb:.1} GiB") } else { "—".into() }, None, cx)))
                .when_some(data.status_msg.map(str::to_string), |panel, msg| panel.child(
                    div().px_2().py_1().rounded_md().bg(status_fg.opacity(0.12)).text_xs().text_color(status_fg).child(msg))),
        )
        .child(if let Some(target) = data.inspect {
            render_inspector(target, data.procs, data.icon_cache, on_inspect_cmd, data.cfg, cx).into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .px_2()
                .py_1()
                .child(cmd_widget)
                .into_any_element()
        })
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().sidebar)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(Icon::new(IconName::Command).small().text_color(cx.theme().muted_foreground))
                        .child(
                            div()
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
                        .gap_3()
                        .items_center()
                        .when(data.inspect.is_none(), |row| {
                            row.child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(Kbd::new(Keystroke::parse("enter").unwrap()))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Run")),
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
    cfg: config::Config,
    cfg_mtime: Option<std::time::SystemTime>,
    cmd_state: Entity<CommandState>,
    snap: BusSnapshot,
    proc_mon: ProcessMonitor,
    procs: Vec<ProcessEntry>,
    app_groups: Vec<AppGroupSummary>,
    svcs: Vec<ServiceEntry>,
    inspect: Option<PaletteInspect>,
    icon_cache: Rc<RefCell<AppIconCache>>,
    status_msg: Option<String>,
    status_is_err: bool,
    anim_t: f32,
    closing: bool,
    animating: bool,
    anim_last: Instant,
}

impl RaycastHud {
    pub fn new(snap: BusSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cmd_state = cx.new(|cx| CommandState::new(window, cx));
        cmd_state.update(cx, |s, cx| s.focus(window, cx));
        Self {
            cmd_state,
            snap,
            cfg: config::load(),
            cfg_mtime: std::fs::metadata(config::config_path()).and_then(|m|m.modified()).ok(),
            proc_mon: ProcessMonitor::default(),
            procs: Vec::new(),
            app_groups: Vec::new(),
            svcs: Vec::new(),
            inspect: None,
            icon_cache: Rc::new(RefCell::new(AppIconCache::default())),
            status_msg: None,
            status_is_err: false,
            anim_t: 0.0,
            closing: false,
            animating: false,
            anim_last: Instant::now(),
        }
    }

    pub(crate) fn load_initial_results(&self, cx: &mut Context<Self>) {
        let apps = self.snap.apps.clone();
        cx.spawn(async move |view, cx| {
            let (monitor, procs, services) = cx.background_spawn(async move {
                let mut monitor = ProcessMonitor::default();
                let procs = monitor.sample(&apps);
                (monitor, procs, processes::list_services())
            }).await;
            let _ = view.update(cx, |this, cx| {
                this.proc_mon = monitor;
                this.app_groups = build_app_groups(&procs);
                this.procs = procs;
                this.svcs = services;
                cx.notify();
            });
        }).detach();
    }

    pub fn refresh_lists(&mut self) {
        self.procs = self.proc_mon.sample(&self.snap.apps);
        self.procs.sort_by(|a, b| {
            let a_net = a.down_bps + a.up_bps > 128.0;
            let b_net = b.down_bps + b.up_bps > 128.0;
            b_net
                .cmp(&a_net)
                .then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
        });
        self.app_groups = build_app_groups(&self.procs);
        self.svcs = processes::list_services();
    }

    pub fn update_snapshot(&mut self, snap: BusSnapshot, cx: &mut Context<Self>) {
        let modified = std::fs::metadata(config::config_path()).and_then(|m|m.modified()).ok();
        if modified != self.cfg_mtime {
            let next=config::load();
            if self.cfg.theme != next.theme { theme_engine::apply_preset(next.theme,None,cx); }
            self.cfg = next;
            self.cfg_mtime = modified;
        }
        self.snap = snap;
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

    fn execute(&mut self, act: PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            PaletteAction::Error(m) => {
                self.status_msg=Some(m);
                self.status_is_err=true;
            }
            PaletteAction::Message(m) => {
                self.status_msg = Some(m);
                self.status_is_err = false;
            }
            PaletteAction::Navigate(page) => {
                if !control::send_command(&control::open_studio_cmd(page,false)).is_ok_and(|r|r.ok) {
                    let launch=std::env::current_exe().and_then(|exe|std::process::Command::new(exe).args(["--page",page.as_str()]).spawn());
                    if let Err(e)=launch {
                        self.status_msg=Some(format!("Could not open Studio: {e}"));
                        self.status_is_err=true;
                        cx.notify();
                        return;
                    }
                }
                self.start_close(window, cx);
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
                theme_engine::apply_preset(cfg.theme, Some(window), cx);
                let agent_ready=control::send_command(&ControlCommand::ReloadConfig { history_changed: false }).is_ok_and(|reply|reply.ok);
                self.status_msg = Some(format!("Theme switched to {:?}", cfg.theme));
                if !agent_ready { self.status_msg=Some("Settings saved. The agent will apply them when available.".into()); }
                self.status_is_err = false;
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
                let agent_ready=control::send_command(&ControlCommand::ReloadConfig { history_changed: false }).is_ok_and(|reply|reply.ok);
                self.status_msg = Some(format!(
                    "Speed units set to {}",
                    if cfg.unit == UnitMode::Bits { "Bits/s" } else { "Bytes/s" }
                ));
                if !agent_ready { self.status_msg=Some("Settings saved. The agent will apply them when available.".into()); }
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
                let agent_ready=control::send_command(&ControlCommand::ReloadConfig { history_changed: false }).is_ok_and(|reply|reply.ok);
                self.status_msg = Some(format!(
                    "Pill layout set to {}",
                    if cfg.layout == omnimeter_core::config::MeterLayout::Stacked { "Stacked" } else { "Inline" }
                ));
                if !agent_ready { self.status_msg=Some("Settings saved. The agent will apply them when available.".into()); }
                self.status_is_err = false;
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
                let agent_ready=control::send_command(&ControlCommand::ReloadConfig { history_changed: false }).is_ok_and(|reply|reply.ok);
                self.status_msg = Some(format!("Pill grouping set to {:?}", cfg.pill_grouping));
                if !agent_ready { self.status_msg=Some("Settings saved. The agent will apply them when available.".into()); }
                self.status_is_err = false;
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
                match processes::terminate_all_by_name(&name) {
                    Ok(msg) => {
                        self.status_msg = Some(msg);
                        self.status_is_err = false;
                        self.refresh_lists();
                    }
                    Err(e) => {
                        self.status_msg = Some(e);
                        self.status_is_err = true;
                    }
                }
                self.cmd_state.update(cx, |s, cx| s.set_query("", window, cx));
            }
            PaletteAction::InspectProcess(p) => {
                self.inspect = Some(PaletteInspect::Process(p));
                self.status_is_err = false;
            }
            PaletteAction::InspectService(s) => {
                let bin = processes::query_service_binary(&s.name);
                self.inspect = Some(PaletteInspect::Service {
                    entry: s,
                    binary_path: bin,
                });
                self.status_is_err = false;
            }
        }
        cx.notify();
    }

    fn handle_inspect_cmd(&mut self, cmd: PaletteInspectCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.inspect = None;
                self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
            }
            PaletteInspectCmd::KillProcess { pid, tree } => {
                match processes::terminate_process(pid, tree) {
                    Ok(msg) => {
                        self.status_msg = Some(msg);
                        self.status_is_err = false;
                        self.inspect = None;
                        self.refresh_lists();
                        self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
                    }
                    Err(e) => {
                        self.status_msg = Some(e);
                        self.status_is_err = true;
                    }
                }
            }
            PaletteInspectCmd::KillAllByName(name) => {
                match processes::terminate_all_by_name(&name) {
                    Ok(msg) => {
                        self.status_msg = Some(msg);
                        self.status_is_err = false;
                        self.inspect = None;
                        self.refresh_lists();
                        self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
                    }
                    Err(e) => {
                        self.status_msg = Some(e);
                        self.status_is_err = true;
                    }
                }
            }
            PaletteInspectCmd::OpenPath(path) => {
                processes::open_file_location(&path);
            }
            PaletteInspectCmd::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.status_msg = Some("Copied details to clipboard".into());
                self.status_is_err = false;
            }
            PaletteInspectCmd::FilterInActivity(_pid) => {
                let _ = control::send_command(&control::open_studio_cmd(StudioPage::Activity, false));
                window.remove_window();
            }
            PaletteInspectCmd::ControlService { name, action } => {
                match processes::control_service(&name, action) {
                    Ok(msg) => {
                        self.status_msg = Some(msg);
                        self.status_is_err = false;
                        self.refresh_lists();
                        if let Some(updated) = self.svcs.iter().find(|s| s.name == name).cloned() {
                            let bin = processes::query_service_binary(&name);
                            self.inspect = Some(PaletteInspect::Service {
                                entry: updated,
                                binary_path: bin,
                            });
                        }
                    }
                    Err(e) => {
                        self.status_msg = Some(e);
                        self.status_is_err = true;
                    }
                }
            }
        }
        cx.notify();
    }
}

impl Render for RaycastHud {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.kick_anim(window, cx);
        let t = self.anim_t.clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let view = cx.entity().clone();
        let view_cmd = cx.entity().clone();
        let view_query = cx.entity().clone();
        let view_close = cx.entity().clone();

        div()
            .size_full()
            .relative()
            .opacity(ease.max(0.02))
            .on_action(cx.listener(|this, _: &TogglePalette, window, cx| {
                this.start_close(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseHud, window, cx| {
                if this.inspect.is_some() {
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
                    icon_cache: &self.icon_cache,
                    status_msg: self.status_msg.as_deref(),
                    status_is_err: self.status_is_err,
                },
                move |act, window, cx| {
                    view.update(cx, |this, cx| this.execute(act, window, cx));
                },
                Rc::new(move |cmd, window, cx| {
                    view_cmd.update(cx, |this, cx| this.handle_inspect_cmd(cmd, window, cx));
                }),
                move |cx| {
                    view_query.update(cx, |_, cx| cx.notify());
                },
                move |window, cx| {
                    view_close.update(cx, |this, cx| this.start_close(window, cx));
                },
                cx,
            ))
    }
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
