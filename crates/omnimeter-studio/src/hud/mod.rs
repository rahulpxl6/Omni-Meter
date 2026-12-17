//! Unified Command Palette & Process/Service Action Inspector
//! (`Ctrl+K` in-window modal + configurable global `--hud`).
//!
//! Features:
//! * Organized empty-state hierarchy: Navigation, Quick System Actions, Top Active Apps,
//!   and Key Services (never cluttered with 90+ raw "End Entire App" rows on open).
//! * Instant search across all running apps, PIDs, paths, Windows services, and commands,
//!   plus automatic 1-Enter "Fast End Task" promotion when typing `kill <app>` / `end <app>`.
//! * Shared toggle & inspector handling between `OmniStudio` and standalone `--hud`.

mod commands;
mod inspector;

pub(crate) use commands::{
    build_app_groups, command_feedback, execute_quick_action, next_theme_preset, AppGroupSummary,
    PaletteAction, PaletteInspect, PaletteInspectCmd, PendingKill,
};
pub(crate) use inspector::{build_palette_panel, PalettePanelData};

use crate::app_icons::AppIconCache;
use crate::theme_engine;
use gpui_kit::component::command::CommandState;
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, div, px, App, ClipboardItem, Context, Entity, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, ParentElement, Render, Styled, Window,
};
use omnimeter_core::config::{self, ThemePreset};
use omnimeter_core::format::UnitMode;
use omnimeter_ipc::control::{self, ControlCommand};
use omnimeter_ipc::shm::{BusSnapshot, StudioPage};
use omnimeter_sensors::processes::{
    self, ProcessEntry, ProcessMonitor, ServiceAction, ServiceEntry,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

pub(crate) const HUD_WINDOW_TITLE: &str = "OmniMeter Command HUD";

actions!(omnimeter_hud, [CloseHud]);
actions!(omnimeter_studio, [TogglePalette]);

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
    pending_service_action: Option<(String, ServiceAction)>,
    pending_focus: bool,
    kill_busy: bool,
    svc_ctrl_busy: bool,
    elevated_action_active: bool,
    quitting: bool,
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
            cfg_mtime: std::fs::metadata(config::config_path())
                .and_then(|m| m.modified())
                .ok(),
            last_system_dark: omnimeter_core::sys::apps_are_dark(),
            pending_theme_window_sync: false,
            proc_mon: None,
            procs: Vec::new(),
            app_groups: Vec::new(),
            svcs: Vec::new(),
            inspect: None,
            pending_kill: None,
            pending_service_action: None,
            pending_focus: false,
            kill_busy: false,
            svc_ctrl_busy: false,
            elevated_action_active: false,
            quitting: false,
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
            let (monitor, procs, services) = cx
                .background_spawn(async move {
                    let mut monitor = ProcessMonitor::default();
                    let mut procs = monitor.sample(&apps);
                    sort_hud_procs(&mut procs);
                    (monitor, procs, processes::list_services())
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.proc_mon = Some(monitor);
                this.app_groups = build_app_groups(&procs);
                this.procs = procs;
                this.svcs = services;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_lists_async(&mut self, include_services: bool, cx: &mut Context<Self>) {
        let Some(mut monitor) = self.proc_mon.take() else {
            return;
        };
        let apps = self.snap.apps.clone();
        cx.spawn(async move |view, cx| {
            let (monitor, procs, svcs) = cx
                .background_spawn(async move {
                    let mut procs = monitor.sample(&apps);
                    sort_hud_procs(&mut procs);
                    let svcs = include_services.then(processes::list_services);
                    (monitor, procs, svcs)
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.proc_mon = Some(monitor);
                this.app_groups = build_app_groups(&procs);
                this.procs = procs;
                if let Some(svcs) = svcs {
                    this.svcs = svcs;
                }
                if let Some(pk) = &this.pending_kill {
                    let alive = match pk {
                        PendingKill::Process { pid, .. } => {
                            this.procs.iter().any(|p| p.pid == *pid)
                        }
                        PendingKill::AllByName(name) => {
                            this.procs.iter().any(|p| p.name.eq_ignore_ascii_case(name))
                        }
                    };
                    if !alive {
                        this.pending_kill = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_snapshot(&mut self, snap: BusSnapshot, cx: &mut Context<Self>) {
        self.snap = snap;
        let _ = self.icon_cache.borrow_mut().drain_loaded();
        let prev_mtime = self.cfg_mtime;
        let prev_dark = self.last_system_dark;
        let cur_theme = self.cfg.theme;
        let cur_custom = self.cfg.custom_theme;
        cx.spawn(async move |this, cx| {
            let (modified, sys_dark, loaded_cfg) = cx
                .background_spawn(async move {
                    let modified = std::fs::metadata(config::config_path())
                        .and_then(|m| m.modified())
                        .ok();
                    let sys_dark = omnimeter_core::sys::apps_are_dark();
                    let loaded_cfg = (modified != prev_mtime).then(config::load);
                    (modified, sys_dark, loaded_cfg)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let sys_changed = sys_dark != prev_dark;
                this.last_system_dark = sys_dark;
                if let Some(next) = loaded_cfg {
                    if cur_theme != next.theme
                        || cur_custom != next.custom_theme
                        || (next.theme == ThemePreset::System && sys_changed)
                    {
                        theme_engine::apply_theme(next.theme, next.custom_theme, None, cx);
                        this.pending_theme_window_sync = true;
                    }
                    this.cfg = next;
                    this.cfg_mtime = modified;
                    cx.notify();
                } else if this.cfg.theme == ThemePreset::System && sys_changed {
                    theme_engine::apply_theme(this.cfg.theme, this.cfg.custom_theme, None, cx);
                    this.pending_theme_window_sync = true;
                    cx.notify();
                }
            });
        })
        .detach();
        self.refresh_lists_async(false, cx);
        cx.notify();
    }

    pub(crate) fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.pending_kill = None;
        self.pending_service_action = None;
        self.closing = true;
        if !self.cfg.effective_animations() {
            window.remove_window();
            return;
        }
        self.kick_anim(window, cx);
        cx.notify();
    }

    fn kick_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.closing { 0.0 } else { 1.0 };
        if !self.cfg.effective_animations() {
            self.anim_t = target;
            return;
        }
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
                this.anim_t = if this.closing {
                    (this.anim_t - dt / duration).max(0.0)
                } else {
                    (this.anim_t + dt / duration).min(1.0)
                };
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

    fn open_studio_async(
        &mut self,
        cmd: ControlCommand,
        fallback_args: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        cx.spawn(async move |view, cx| {
            let res = cx
                .background_spawn(async move {
                    if control::send_command(&cmd).is_ok_and(|r| r.ok) {
                        Ok(())
                    } else {
                        let exe = std::env::current_exe()
                            .map_err(|e| format!("Could not open Studio: {e}"))?;
                        std::process::Command::new(exe)
                            .args(&fallback_args)
                            .spawn()
                            .map(|_| ())
                            .map_err(|e| format!("Could not open Studio: {e}"))
                    }
                })
                .await;
            match res {
                Ok(()) => {
                    cx.update(|cx| cx.quit());
                }
                Err(msg) => {
                    let _ = view.update(cx, |this, cx| {
                        this.quitting = false;
                        this.status_msg = Some(msg);
                        this.status_is_err = true;
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn execute(&mut self, act: PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&act, PaletteAction::KillAllByName(_)) {
            self.pending_kill = None;
        }
        self.pending_service_action = None;
        match act {
            PaletteAction::Error(m) => {
                self.status_msg = Some(m);
                self.status_is_err = true;
            }
            PaletteAction::Message(cmd_id)
                if matches!(
                    cmd_id.as_str(),
                    "trim_ram"
                        | "toggle_osd"
                        | "refresh_net"
                        | "open_data"
                        | "start_focus"
                        | "stop_focus"
                        | "toggle_tracking"
                        | "toggle_privacy_pause"
                        | "toggle_site_ctx"
                ) =>
            {
                let quick = PaletteAction::Message(cmd_id);
                cx.spawn(async move |view, cx| {
                    let res = cx
                        .background_spawn(async move { execute_quick_action(&quick) })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        this.cfg = config::load();
                        this.cfg_mtime = std::fs::metadata(config::config_path())
                            .and_then(|m| m.modified())
                            .ok();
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
                self.cfg_mtime = std::fs::metadata(config::config_path())
                    .and_then(|m| m.modified())
                    .ok();
                self.status_msg = Some(m);
                self.status_is_err = false;
            }
            PaletteAction::Navigate(page) => {
                self.open_studio_async(
                    control::open_studio_cmd(page, false),
                    vec!["--page".into(), page.as_str().into()],
                    cx,
                );
                return;
            }
            PaletteAction::NavigateSection(page, section) => {
                self.open_studio_async(
                    control::open_studio_target_cmd(page, false, None, Some(section)),
                    vec![
                        "--page".into(),
                        page.as_str().into(),
                        "--section".into(),
                        section.into(),
                    ],
                    cx,
                );
                return;
            }
            PaletteAction::PinPeak => {
                self.open_studio_async(
                    control::open_studio_target_cmd(
                        StudioPage::Overview,
                        false,
                        None,
                        Some("pin_peak"),
                    ),
                    vec![
                        "--page".into(),
                        "overview".into(),
                        "--section".into(),
                        "pin_peak".into(),
                    ],
                    cx,
                );
                return;
            }
            PaletteAction::StartTour => {
                self.open_studio_async(
                    control::open_studio_target_cmd(StudioPage::Guide, false, None, Some("tour")),
                    vec![
                        "--page".into(),
                        "guide".into(),
                        "--section".into(),
                        "tour".into(),
                    ],
                    cx,
                );
                return;
            }
            PaletteAction::ExportHistoryCsv => {
                self.status_is_err = false;
                self.status_msg = Some("Exporting history CSV...".into());
                cx.spawn(async move |view, cx| {
                    let res = cx
                        .background_spawn(async {
                            omnimeter_storage::open_readonly(&config::db_path())
                                .map_err(|e| e.to_string())
                                .and_then(|db| {
                                    let out = config::data_dir().join("omnimeter-export.csv");
                                    omnimeter_storage::export_days_csv(&db, &out)
                                        .map(|n| (n, out))
                                        .map_err(|e| e.to_string())
                                })
                        })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        match res {
                            Ok((n, out)) => {
                                this.status_msg =
                                    Some(format!("Exported {n} rows to {}", out.display()));
                                this.status_is_err = false;
                            }
                            Err(e) => {
                                this.status_msg = Some(format!("Export error: {e}"));
                                this.status_is_err = true;
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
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
                        self.reload_agent_async(
                            "Settings saved. The agent will apply them when available.",
                            cx,
                        );
                    }
                    Err(error) => {
                        self.status_msg = Some(format!("Settings were not saved: {error}"));
                        self.status_is_err = true;
                    }
                }
            }
            PaletteAction::ToggleEtwService => {
                if self.elevated_action_active {
                    return;
                }
                self.elevated_action_active = true;
                cx.spawn(async move |view, cx| {
                    let res = cx
                        .background_spawn(async move {
                            let (installed, running) = crate::is_telemetry_service_running();
                            if !installed {
                                crate::manage_service_elevated(true)
                                    .map(|()| "Telemetry Service installed")
                            } else if running {
                                processes::control_service(
                                    omnimeter_ipc::service_table::SERVICE_NAME_STR,
                                    ServiceAction::Stop,
                                )
                                .map(|_| "Telemetry Service stopped")
                            } else {
                                crate::start_service_elevated()
                                    .map(|()| "Telemetry Service started")
                            }
                        })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        this.elevated_action_active = false;
                        match res {
                            Ok(m) => {
                                this.status_msg = Some(m.into());
                                this.status_is_err = false;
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
                return;
            }
            PaletteAction::CycleTheme => {
                let mut cfg = omnimeter_core::config::load();
                let original = cfg.clone();
                cfg.theme = next_theme_preset(cfg.theme);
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
                theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
                let theme_name = theme_engine::theme_swatch_for(cfg.theme, cfg.custom_theme).name;
                self.status_msg = Some(format!("Theme switched to {theme_name}"));
                self.status_is_err = false;
                self.reload_agent_async(
                    "Settings saved. The agent will apply them when available.",
                    cx,
                );
            }
            PaletteAction::ToggleUnits => {
                let mut cfg = omnimeter_core::config::load();
                let original = cfg.clone();
                cfg.unit = match cfg.unit {
                    UnitMode::Bytes => UnitMode::Bits,
                    UnitMode::Bits => UnitMode::Bytes,
                };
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
                self.status_msg = Some(format!(
                    "Speed units set to {}",
                    if cfg.unit == UnitMode::Bits {
                        "Bits/s"
                    } else {
                        "Bytes/s"
                    }
                ));
                self.status_is_err = false;
                self.reload_agent_async(
                    "Settings saved. The agent will apply them when available.",
                    cx,
                );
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
                self.status_msg = Some(format!(
                    "Command Palette size: {} ({:.0}×{:.0})",
                    cfg.palette_size.label(),
                    w,
                    h
                ));
                self.status_is_err = false;
                self.reload_agent_async(
                    "Palette size saved. The agent will sync when available.",
                    cx,
                );
            }
            PaletteAction::ToggleStacked => {
                let mut cfg = omnimeter_core::config::load();
                let original = cfg.clone();
                cfg.layout = match cfg.layout {
                    omnimeter_core::config::MeterLayout::Stacked => {
                        omnimeter_core::config::MeterLayout::Inline
                    }
                    omnimeter_core::config::MeterLayout::Inline => {
                        omnimeter_core::config::MeterLayout::Stacked
                    }
                };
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
                self.status_msg = Some(format!(
                    "Pill layout set to {}",
                    if cfg.layout == omnimeter_core::config::MeterLayout::Stacked {
                        "Stacked"
                    } else {
                        "Inline"
                    }
                ));
                self.status_is_err = false;
                self.reload_agent_async(
                    "Settings saved. The agent will apply them when available.",
                    cx,
                );
            }
            PaletteAction::ToggleGrouping => {
                let mut cfg = omnimeter_core::config::load();
                let original = cfg.clone();
                cfg.pill_grouping = match cfg.pill_grouping {
                    omnimeter_core::config::PillGrouping::Unified => {
                        omnimeter_core::config::PillGrouping::Separate
                    }
                    omnimeter_core::config::PillGrouping::Separate => {
                        omnimeter_core::config::PillGrouping::Unified
                    }
                };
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
                let label = if cfg.pill_grouping == omnimeter_core::config::PillGrouping::Separate {
                    "Separate"
                } else {
                    "Unified"
                };
                self.status_msg = Some(format!("Pill grouping set to {label}"));
                self.status_is_err = false;
                self.reload_agent_async(
                    "Settings saved. The agent will apply them when available.",
                    cx,
                );
            }
            PaletteAction::QuitAll => {
                if self.quitting {
                    return;
                }
                self.quitting = true;
                self.status_msg = Some("Stopping OmniMeter...".into());
                self.status_is_err = false;
                cx.notify();
                cx.spawn(async move |view, cx| {
                    let fb = cx
                        .background_spawn(async {
                            command_feedback(control::send_command(&ControlCommand::QuitAll))
                        })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        if let PaletteAction::Error(error) = fb {
                            this.quitting = false;
                            this.status_msg = Some(error);
                            this.status_is_err = true;
                            cx.notify();
                        } else {
                            cx.quit();
                        }
                    });
                })
                .detach();
                return;
            }
            PaletteAction::FindTaskToEnd => {
                self.status_is_err = false;
                self.status_msg =
                    Some("Type an app name after end, then choose the matching task.".into());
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
                self.pending_service_action = None;
                self.status_is_err = false;
                window.focus(&self.focus_handle, cx);
            }
            PaletteAction::InspectService(s) => {
                self.inspect = Some(PaletteInspect::Service {
                    entry: s.clone(),
                    binary_path: None,
                });
                self.pending_kill = None;
                self.pending_service_action = None;
                self.status_is_err = false;
                window.focus(&self.focus_handle, cx);
                let svc_name = s.name.clone();
                let expect_name = s.name;
                cx.spawn(async move |view, cx| {
                    let bin = cx
                        .background_spawn(async move { processes::query_service_binary(&svc_name) })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        if let Some(PaletteInspect::Service { entry, binary_path }) =
                            &mut this.inspect
                        {
                            if entry.name == expect_name {
                                *binary_path = bin;
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn confirm_pending_kill(&mut self, target: PendingKill, cx: &mut Context<Self>) {
        if self.kill_busy {
            return;
        }
        self.kill_busy = true;
        self.pending_kill = None;
        self.status_is_err = false;
        cx.spawn(async move |view, cx| {
            let res = cx
                .background_spawn(async move {
                    match target {
                        PendingKill::AllByName(name) => processes::terminate_all_by_name(&name),
                        PendingKill::Process { pid, tree } => {
                            processes::terminate_process(pid, tree)
                        }
                    }
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.kill_busy = false;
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

    fn handle_inspect_cmd(
        &mut self,
        cmd: PaletteInspectCmd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.inspect = None;
                self.pending_kill = None;
                self.pending_service_action = None;
                self.cmd_state.update(cx, |s, cx| s.focus(window, cx));
            }
            PaletteInspectCmd::KillProcess { pid, tree } => {
                self.pending_kill = Some(PendingKill::Process { pid, tree });
                self.pending_service_action = None;
                self.status_is_err = false;
            }
            PaletteInspectCmd::KillAllByName(name) => {
                self.pending_kill = Some(PendingKill::AllByName(name));
                self.pending_service_action = None;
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
                self.open_studio_async(
                    control::open_studio_target_cmd(StudioPage::Activity, false, Some(pid), None),
                    vec![
                        "--page".into(),
                        "activity".into(),
                        "--pid".into(),
                        pid.to_string(),
                    ],
                    cx,
                );
                return;
            }
            PaletteInspectCmd::RequestServiceAction { name, action } => {
                self.pending_service_action = Some((name, action));
                self.status_is_err = false;
            }
            PaletteInspectCmd::CancelServiceAction => {
                self.pending_service_action = None;
            }
            PaletteInspectCmd::ControlService { name, action } => {
                if self.svc_ctrl_busy {
                    return;
                }
                self.svc_ctrl_busy = true;
                self.pending_service_action = None;
                self.status_is_err = false;
                self.status_msg = Some(format!("Updating service {name}..."));
                let expect = name.clone();
                cx.spawn(async move |view, cx| {
                    let (res, svcs, bin) = cx
                        .background_spawn(async move {
                            let res = processes::control_service(&name, action);
                            let svcs = processes::list_services();
                            let bin = processes::query_service_binary(&name);
                            (res, svcs, bin)
                        })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        this.svc_ctrl_busy = false;
                        this.svcs = svcs;
                        match res {
                            Ok(msg) => {
                                this.status_msg = Some(msg);
                                this.status_is_err = false;
                                if let Some(updated) =
                                    this.svcs.iter().find(|s| s.name == expect).cloned()
                                {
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
                })
                .detach();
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
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(4))
                        .await;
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
                if (this.pending_kill.is_some() || this.pending_service_action.is_some())
                    && ev.keystroke.key == "escape"
                {
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.inspect.is_some() && ev.keystroke.key == "backspace" {
                    if this.pending_kill.is_some() {
                        this.pending_kill = None;
                    } else if this.pending_service_action.is_some() {
                        this.pending_service_action = None;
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
            .on_action(cx.listener(|this, _: &crate::SwitchTab9, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Guide), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::OpenGuide, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Guide), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::FocusSearch, window, cx| {
                this.execute(PaletteAction::Navigate(StudioPage::Activity), window, cx);
            }))
            .on_action(cx.listener(|this, _: &TogglePalette, window, cx| {
                this.start_close(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseHud, window, cx| {
                if this.pending_kill.is_some() || this.pending_service_action.is_some() {
                    this.pending_kill = None;
                    this.pending_service_action = None;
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
                    pending_service_action: self.pending_service_action.as_ref(),
                    svc_ctrl_busy: self.svc_ctrl_busy,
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
                        this.pending_service_action = None;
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
