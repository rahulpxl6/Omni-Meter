use crate::hud::{
    next_theme_preset, PaletteAction, PaletteInspect, PaletteInspectCmd, PendingKill,
    HUD_WINDOW_TITLE,
};
use crate::{is_telemetry_service_running, theme_engine, ActivityTabMode, OmniStudio};
use gpui_kit::prelude::*;
use gpui_kit::{ClipboardItem, Context, Entity, Window};
use omnimeter_core::config::{self};
use omnimeter_core::format;
use omnimeter_ipc::control::StudioNavRequest;
use omnimeter_ipc::service_table::SERVICE_NAME_STR;
use omnimeter_ipc::shm::StudioPage;
use omnimeter_sensors::processes::{self};
use smol::Timer;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindowVisible, PostMessageW, WM_CLOSE,
};

impl OmniStudio {
    pub(crate) fn toggle_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_palette(cx);
        } else {
            // Dismiss any standalone `--hud` popup so two palettes never coexist.
            unsafe {
                let title = HSTRING::from(HUD_WINDOW_TITLE);
                if let Ok(hwnd) = FindWindowW(None, &title) {
                    if !hwnd.is_invalid() {
                        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            self.open_palette(cx);
        }
    }

    pub(crate) fn open_palette(&mut self, cx: &mut Context<Self>) {
        self.open_palette_with(None, cx);
    }

    pub(crate) fn open_palette_with(
        &mut self,
        inspect: Option<PaletteInspect>,
        cx: &mut Context<Self>,
    ) {
        // Close any standalone floating Command HUD so only one palette appears at a time.
        unsafe {
            let hud_title = windows::core::HSTRING::from(HUD_WINDOW_TITLE);
            if let Ok(existing) = FindWindowW(None, &hud_title) {
                if !existing.is_invalid() && IsWindowVisible(existing).as_bool() {
                    let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        if self.palette_open && inspect.is_none() {
            self.pending_palette_focus = true;
            cx.notify();
            return;
        }
        let fresh_open = !self.palette_open;
        if fresh_open {
            self.capture_palette_origin = true;
        }
        self.palette_open = true;
        if fresh_open && inspect.is_none() {
            self.status_toast = None;
            self.status_is_err = false;
            self.pending_palette_reset = true;
        } else if inspect.is_none() {
            self.pending_palette_focus = true;
        }
        self.palette_inspect = inspect;
        self.pending_root_focus = false;

        let needs_refresh = self.proc_snapshot.is_empty()
            || self.svc_snapshot.is_empty()
            || self.palette_last_refresh.elapsed() >= Duration::from_secs(2);
        if needs_refresh {
            cx.spawn(async move |this, cx| {
                Timer::after(Duration::from_millis(85)).await;
                let svcs = cx
                    .background_spawn(async { processes::list_services() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if !this.palette_open {
                        return;
                    }
                    this.svc_snapshot = svcs;
                    this.refresh_activity_snapshot(cx);
                    this.palette_last_refresh = Instant::now();
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn close_palette(&mut self, cx: &mut Context<Self>) {
        self.palette_open = false;
        self.pending_kill = None;
        self.pending_service_action = None;
        self.pending_palette_focus = false;
        self.pending_palette_reset = false;
        self.pending_root_focus = true;
        cx.notify();
    }

    pub(crate) fn should_animate(&self) -> bool {
        self.cfg.effective_animations()
    }

    pub(crate) fn kick_palette_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.palette_open { 1.0 } else { 0.0 };
        if !self.should_animate() {
            if (target - self.palette_t).abs() > 1e-4 {
                self.palette_t = target;
                if target <= 0.01 {
                    self.finalize_palette_close();
                }
            }
            return;
        }
        if self.palette_animating || (target - self.palette_t).abs() <= 0.008 {
            return;
        }
        self.palette_animating = true;
        self.palette_anim_last = Instant::now();
        Self::schedule_palette_frame(cx.entity().clone(), window);
    }

    pub(crate) fn finalize_palette_close(&mut self) {
        self.palette_inspect = None;
        if self.page != StudioPage::Activity {
            self.proc_snapshot.clear();
            self.proc_snapshot.shrink_to_fit();
            self.app_groups.clear();
            self.app_groups.shrink_to_fit();
            self.svc_snapshot.clear();
            self.svc_snapshot.shrink_to_fit();
        }
    }

    pub(crate) fn schedule_palette_frame(view: Entity<Self>, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let target = if this.palette_open { 1.0 } else { 0.0 };
                let now = Instant::now();
                let dt = now
                    .duration_since(this.palette_anim_last)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                this.palette_anim_last = now;
                let duration = if this.palette_open { 0.16 } else { 0.12 };
                let delta = dt / duration;
                this.palette_t = if this.palette_open {
                    (this.palette_t + delta).min(1.0)
                } else {
                    (this.palette_t - delta).max(0.0)
                };
                this.palette_animating = this.palette_t != target;
                keep_going = this.palette_animating;
                if !this.palette_open && !keep_going {
                    this.finalize_palette_close();
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_palette_frame(view, window);
            }
        });
    }

    pub(crate) fn kick_sidebar_anim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.sidebar_collapsed { 0.0 } else { 1.0 };
        if !self.should_animate() {
            if (target - self.sidebar_t).abs() > 1e-4 {
                self.sidebar_t = target;
            }
            self.sidebar_animating = false;
            return;
        }
        if self.sidebar_animating || (target - self.sidebar_t).abs() <= 0.008 {
            return;
        }
        self.sidebar_animating = true;
        self.sidebar_anim_last = Instant::now();
        Self::schedule_sidebar_frame(cx.entity().clone(), window);
    }

    pub(crate) fn schedule_sidebar_frame(view: Entity<Self>, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let target = if this.sidebar_collapsed { 0.0 } else { 1.0 };
                let now = Instant::now();
                let dt = now
                    .duration_since(this.sidebar_anim_last)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                this.sidebar_anim_last = now;
                let diff = target - this.sidebar_t;
                if diff.abs() <= 0.008 {
                    this.sidebar_t = target;
                    this.sidebar_animating = false;
                } else {
                    let k = 1.0 - (-dt / 0.064).exp();
                    this.sidebar_t += diff * k;
                    keep_going = true;
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_sidebar_frame(view, window);
            }
        });
    }

    pub(crate) fn handle_palette_confirm(
        &mut self,
        act: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&act, PaletteAction::KillAllByName(_)) {
            self.pending_kill = None;
        }
        match act {
            PaletteAction::Error(m) => {
                self.status_toast = Some(m);
                self.status_is_err = true;
                self.toast_open_folder = None;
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
                self.close_palette(cx);
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { crate::hud::execute_quick_action(&quick) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.sync_config_from_disk(cx);
                        this.toast_open_folder = None;
                        match res {
                            Some(PaletteAction::Message(m)) => {
                                this.status_toast = Some(m);
                                this.status_is_err = false;
                            }
                            Some(PaletteAction::Error(e)) => {
                                this.status_toast = Some(e);
                                this.status_is_err = true;
                            }
                            _ => {}
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            PaletteAction::Message(m) => {
                self.sync_config_from_disk(cx);
                self.status_toast = Some(m);
                self.status_is_err = false;
                self.toast_open_folder = None;
                self.close_palette(cx);
            }
            PaletteAction::Navigate(pg) => {
                self.navigate_to_page(pg, cx);
                self.close_palette(cx);
            }
            PaletteAction::NavigateSection(pg, section) => {
                self.apply_nav_section(&StudioNavRequest {
                    page: pg,
                    filter_pid: None,
                    section: Some(section.to_string()),
                });
                self.navigate_to_page(pg, cx);
                self.close_palette(cx);
            }
            PaletteAction::PinPeak => {
                self.navigate_to_page(StudioPage::Overview, cx);
                if self.pin_peak_traffic() {
                    self.status_toast = Some("Pinned peak traffic interval on Live Monitor".into());
                    self.status_is_err = false;
                } else {
                    self.status_toast = Some("No traffic samples to pin yet".into());
                    self.status_is_err = true;
                }
                self.close_palette(cx);
            }
            PaletteAction::StartTour => {
                self.start_tour(cx);
            }
            PaletteAction::ExportHistoryCsv => {
                self.export_history_csv(cx);
                self.close_palette(cx);
            }
            PaletteAction::ExportDiagnosticsJson => {
                self.export_diagnostics_json(cx);
                self.close_palette(cx);
            }
            PaletteAction::ToggleLanExclusion => {
                self.cfg.exclude_lan_from_live_speeds = !self.cfg.exclude_lan_from_live_speeds;
                self.close_palette(cx);
                self.status_toast = Some(if self.cfg.exclude_lan_from_live_speeds {
                    "Live speed scope set to Internet (WAN only)".into()
                } else {
                    "Live speed scope set to All interface traffic".into()
                });
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleQuotaUnit => {
                self.cfg.limits.decimal_gb = !self.cfg.limits.decimal_gb;
                self.close_palette(cx);
                self.status_toast = Some(if self.cfg.limits.decimal_gb {
                    "Data units set to decimal GB (1000³)".into()
                } else {
                    "Data units set to binary GiB (1024³)".into()
                });
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleEtwService => {
                self.close_palette(cx);
                if !self.svc_installed {
                    self.trigger_service_action("install", cx);
                } else if self.svc_running {
                    if self.service_busy {
                        return;
                    }
                    self.service_busy = true;
                    self.status_is_err = false;
                    self.status_toast = Some("Stopping telemetry service...".into());
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_spawn(async {
                                let res = processes::control_service(
                                    SERVICE_NAME_STR,
                                    processes::ServiceAction::Stop,
                                );
                                let (inst, run) = is_telemetry_service_running();
                                (res, inst, run)
                            })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.service_busy = false;
                            this.svc_installed = res.1;
                            this.svc_running = res.2;
                            match res.0 {
                                Ok(msg) => {
                                    this.status_toast = Some(msg);
                                    this.status_is_err = false;
                                }
                                Err(e) => {
                                    this.status_toast = Some(e);
                                    this.status_is_err = true;
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    self.trigger_service_action("start", cx);
                }
            }
            PaletteAction::CycleTheme => {
                self.cfg.theme = next_theme_preset(self.cfg.theme);
                self.designer_preview_dark = self.cfg.theme.is_dark_with(
                    omnimeter_core::sys::apps_are_dark(),
                    self.cfg.custom_theme.dark,
                );
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                self.close_palette(cx);
                let name =
                    theme_engine::theme_swatch_for(self.cfg.theme, self.cfg.custom_theme).name;
                self.status_toast = Some(format!("Theme switched to {name}"));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleUnits => {
                self.cfg.unit = match self.cfg.unit {
                    format::UnitMode::Bytes => format::UnitMode::Bits,
                    format::UnitMode::Bits => format::UnitMode::Bytes,
                };
                self.close_palette(cx);
                self.status_toast = Some(format!(
                    "Speed units set to {}",
                    if self.cfg.unit == format::UnitMode::Bits {
                        "Bits/s"
                    } else {
                        "Bytes/s"
                    }
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleStacked => {
                self.cfg.layout = match self.cfg.layout {
                    config::MeterLayout::Stacked => config::MeterLayout::Inline,
                    config::MeterLayout::Inline => config::MeterLayout::Stacked,
                };
                self.close_palette(cx);
                self.status_toast = Some(format!(
                    "Pill layout set to {}",
                    if self.cfg.layout == config::MeterLayout::Stacked {
                        "Stacked"
                    } else {
                        "Inline"
                    }
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::ToggleGrouping => {
                self.cfg.pill_grouping = match self.cfg.pill_grouping {
                    config::PillGrouping::Unified => config::PillGrouping::Separate,
                    config::PillGrouping::Separate => config::PillGrouping::Unified,
                };
                self.close_palette(cx);
                let label = if self.cfg.pill_grouping == config::PillGrouping::Separate {
                    "Separate"
                } else {
                    "Unified"
                };
                self.status_toast = Some(format!("Pill grouping set to {label}"));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::CyclePaletteSize => {
                self.cfg.palette_size = self.cfg.palette_size.next();
                let (pw, ph) = self.cfg.palette_dimensions(true);
                self.status_toast = Some(format!(
                    "Command Palette size: {} ({:.0}×{:.0})",
                    self.cfg.palette_size.label(),
                    pw,
                    ph
                ));
                self.status_is_err = false;
                self.save_and_apply(window, cx);
            }
            PaletteAction::QuitAll => {
                if self.quitting {
                    return;
                }
                self.quitting = true;
                self.status_is_err = false;
                self.status_toast = Some("Stopping OmniMeter...".into());
                self.close_palette(cx);
                self.capture_window_bounds(window);
                self.persist_studio_ui_prefs();
                crate::begin_shutdown_and_quit(cx);
            }
            PaletteAction::FindTaskToEnd => {
                self.status_is_err = false;
                self.status_toast =
                    Some("Type an app name after end, then choose the matching task.".into());
                self.palette_cmd.update(cx, |state, cx| {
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
                self.palette_inspect = Some(PaletteInspect::Process(p));
                self.pending_kill = None;
                self.pending_service_action = None;
                self.pending_root_focus = true;
                self.status_is_err = false;
            }
            PaletteAction::InspectService(s) => {
                let sname = s.name.clone();
                let expect = sname.clone();
                self.palette_inspect = Some(PaletteInspect::Service {
                    entry: s,
                    binary_path: None,
                });
                self.pending_kill = None;
                self.pending_service_action = None;
                self.pending_root_focus = true;
                self.status_is_err = false;
                cx.spawn(async move |this, cx| {
                    let bin = cx
                        .background_spawn(async move { processes::query_service_binary(&sname) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(PaletteInspect::Service { entry, binary_path }) =
                            &mut this.palette_inspect
                        {
                            if entry.name == expect {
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

    pub(crate) fn confirm_pending_kill(&mut self, target: PendingKill, cx: &mut Context<Self>) {
        if self.kill_busy {
            return;
        }
        self.kill_busy = true;
        self.pending_kill = None;
        let pid_hint = match &target {
            PendingKill::Process { pid, .. } => Some(*pid),
            PendingKill::AllByName(_) => None,
        };
        self.status_is_err = false;
        cx.spawn(async move |this, cx| {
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
            let _ = this.update(cx, |this, cx| {
                this.kill_busy = false;
                match res {
                    Ok(msg) => {
                        this.status_toast = Some(msg);
                        this.status_is_err = false;
                        this.palette_inspect = None;
                        if pid_hint.is_none() || this.selected_pid == pid_hint {
                            this.selected_pid = None;
                            this.selected_proc_snapshot = None;
                            this.selected_app_group = None;
                            this.selected_proc_exited = false;
                        }
                        this.refresh_activity_snapshot(cx);
                        this.pending_palette_focus = true;
                    }
                    Err(e) => {
                        this.status_toast = Some(e);
                        this.status_is_err = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn handle_palette_inspect_cmd(
        &mut self,
        cmd: PaletteInspectCmd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            PaletteInspectCmd::Back => {
                self.palette_inspect = None;
                self.pending_kill = None;
                self.pending_service_action = None;
                self.pending_palette_focus = true;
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
            PaletteInspectCmd::CopyText(txt) => {
                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                self.status_toast = Some("Copied details to clipboard".into());
                self.status_is_err = false;
            }
            PaletteInspectCmd::FilterInActivity(pid) => {
                self.close_palette(cx);
                self.palette_inspect = None;
                self.activity_mode = ActivityTabMode::AllProcesses;
                self.selected_app_group = None;
                self.selected_service = None;
                self.activity_search
                    .update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
                self.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
                    t.delegate_mut().set_filter(pid.to_string());
                    t.refresh(cx);
                });
                self.navigate_to_page(StudioPage::Activity, cx);
                self.selected_pid = Some(pid);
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
                self.pending_kill = None;
                self.pending_service_action = None;
                self.status_is_err = false;
                self.status_toast = Some(format!("Updating service {name}..."));
                let expect = name.clone();
                cx.spawn(async move |this, cx| {
                    let (res, svcs, bin) = cx
                        .background_spawn(async move {
                            let res = processes::control_service(&name, action);
                            let svcs = processes::list_services();
                            let bin = processes::query_service_binary(&name);
                            (res, svcs, bin)
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.svc_ctrl_busy = false;
                        this.svc_snapshot = svcs;
                        match res {
                            Ok(msg) => {
                                this.status_toast = Some(msg);
                                this.status_is_err = false;
                                this.refresh_activity_snapshot(cx);
                                if let Some(updated) =
                                    this.svc_snapshot.iter().find(|s| s.name == expect).cloned()
                                {
                                    this.palette_inspect = Some(PaletteInspect::Service {
                                        entry: updated,
                                        binary_path: bin,
                                    });
                                }
                            }
                            Err(e) => {
                                this.status_toast = Some(e);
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
