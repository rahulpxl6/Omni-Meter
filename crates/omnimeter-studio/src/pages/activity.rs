use crate::brand::studio_app_icon;
use crate::hud::{PaletteInspect, PendingKill};
use crate::{
    hairline_panel, meta_chip, page_header, page_spacing, ActivityTabMode, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{DataTable, TableDelegate};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, ClipboardItem, Context, IntoElement, ParentElement, Styled};
use omnimeter_core::format;
use omnimeter_sensors::processes::{self, ServiceAction, ServiceState};

impl OmniStudio {
    pub(crate) fn render_activity(&self, vw: f32, vh: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let q_len = self.activity_search.read(cx).value().len();
        let shown = self.activity_table.read(cx).delegate().rows_count(cx);
        let total_procs = self.proc_snapshot.len();
        let net_procs = self.proc_snapshot.iter().filter(|p| p.down_bps + p.up_bps > 1.0).count();
        let total_ram: u64 = self.proc_snapshot.iter().map(|p| p.ram_bytes).sum();
        let running_svcs = self.svc_snapshot.iter().filter(|s| s.state == ServiceState::Running).count();
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds).filter(|_| self.snap.is_fresh());
        let rate = |i: usize| rates.map(|r| format::speed_with_base(r[i] as f64, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb).to_string()).unwrap_or_else(|| "—".into());
        let mode_ix = match self.activity_mode {
            ActivityTabMode::AllProcesses => 0,
            ActivityTabMode::NetworkActive => 1,
            ActivityTabMode::ByApp => 2,
            ActivityTabMode::Services => 3,
        };
        let has_selection = (self.activity_mode != ActivityTabMode::Services && self.selected_pid.is_some())
            || (self.activity_mode == ActivityTabMode::Services && self.selected_service.is_some());
        let table_h = (vh - if has_selection { 350.0 } else { 286.0 }).max(280.0);

        let selected_proc = if self.activity_mode != ActivityTabMode::Services {
            self.selected_pid
                .and_then(|pid| self.proc_snapshot.iter().find(|p| p.pid == pid))
                .cloned()
        } else {
            None
        };
        let selected_svc = if self.activity_mode == ActivityTabMode::Services {
            self.selected_service
                .as_ref()
                .and_then(|name| self.svc_snapshot.iter().find(|s| &s.name == name))
                .cloned()
        } else {
            None
        };

        use omnimeter_ipc::shm::AppsServiceState;
        let capture_live = self.snap.is_fresh() && self.snap.apps_state == AppsServiceState::Counting
            && self.snap.apps_exclude_lan == self.cfg.exclude_lan_from_live_speeds;
        let capture_status = if capture_live && self.snap.etw_events_lost > 0 {
            "Capture active · events dropped"
        } else if capture_live {
            "Capture active"
        } else if !self.svc_installed {
            "Capture service not installed"
        } else if !self.svc_running {
            "Capture service stopped"
        } else if !self.snap.is_fresh() {
            "Waiting for the agent"
        } else if self.snap.apps_state == AppsServiceState::Error {
            "Capture unavailable"
        } else {
            "Waiting for traffic counters"
        };
        let proc_cell = self.kpi_cell(
            "RUNNING PROCESSES",
            format!("{total_procs}"),
            if capture_live { format!("{net_procs} active this second") } else { "App rates unavailable".into() },
            cx.theme().primary,
            IconName::Layers,
            cx,
        );
        let ram_cell = self.kpi_cell(
            "PROCESS WORKING SET",
            format::bytes_with_unit(total_ram, self.cfg.limits.decimal_gb),
            "Includes shared process memory".into(),
            cx.theme().green,
            IconName::MemoryStick,
            cx,
        );
        let net_cell = self.kpi_cell(
            if self.cfg.exclude_lan_from_live_speeds { "INTERNET TRAFFIC" } else { "INTERFACE TRAFFIC" },
            format!("↓ {}", rate(0)),
            format!("↑ {}", rate(1)),
            cx.theme().chart_1,
            IconName::ArrowDownUp,
            cx,
        );
        let svc_cell = self.kpi_cell(
            "WINDOWS SERVICES",
            format!("{running_svcs} running"),
            format!("{} total registered", self.svc_snapshot.len()),
            cx.theme().chart_2,
            IconName::Server,
            cx,
        );

        let kpi_band = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if vw >= 950.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(proc_cell.border_r_1().border_color(hairline))
                    .child(ram_cell.border_r_1().border_color(hairline))
                    .child(net_cell.border_r_1().border_color(hairline))
                    .child(svc_cell)
                    .into_any_element()
            } else if vw >= 660.0 {
                v_flex()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .border_b_1()
                            .border_color(hairline)
                            .child(proc_cell.border_r_1().border_color(hairline))
                            .child(ram_cell),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .child(net_cell.border_r_1().border_color(hairline))
                            .child(svc_cell),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(proc_cell.border_b_1().border_color(hairline))
                    .child(ram_cell.border_b_1().border_color(hairline))
                    .child(net_cell.border_b_1().border_color(hairline))
                    .child(svc_cell)
                    .into_any_element()
            });

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header(
                "Inspect running apps, services and traffic",
                IconName::Layers,
                "Apps & Processes",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .when(self.activity_paused, |bar| {
                        bar.child(meta_chip("Paused · Space", Some(cx.theme().yellow), cx))
                    })
                    .child(meta_chip(&format!("{shown} shown · {capture_status}"),
                        Some(if capture_live { cx.theme().green } else { cx.theme().yellow }), cx))
                    .when(!self.svc_installed || !self.svc_running, |bar| {
                        let action = if !self.svc_installed { "install" } else { "start" };
                        let label = if self.service_busy {
                            "Working..."
                        } else if !self.svc_installed {
                            "Install ETW Service"
                        } else {
                            "Start ETW Service"
                        };
                        bar.child(
                            Button::new("enable-etw")
                                .small()
                                .primary()
                                .icon(IconName::Shield)
                                .label(label)
                                .disabled(self.service_busy)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.trigger_service_action(action, cx);
                                })),
                        )
                    })
                    .into_any_element(),
                cx,
            ))
            .child(kpi_band)
            // Mode Segmented Switch + Search Filter
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2p5()
                    .child(
                        TabBar::new("act-mode")
                            .segmented()
                            .small()
                            .selected_index(mode_ix)
                            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                let next = match *ix {
                                    1 => ActivityTabMode::NetworkActive,
                                    2 => ActivityTabMode::ByApp,
                                    3 => ActivityTabMode::Services,
                                    _ => ActivityTabMode::AllProcesses,
                                };
                                this.activity_mode = next;
                                this.selected_pid = None;
                                this.selected_service = None;
                                this.pending_kill = None;
                                if next == ActivityTabMode::Services && this.svc_snapshot.is_empty() {
                                    this.refresh_activity_snapshot(cx);
                                }
                                let procs = this.proc_snapshot.clone();
                                let groups = this.app_groups.clone();
                                let svcs = this.svc_snapshot.clone();
                                let today_map = this.today_app_bytes.clone();
                                this.activity_table.update(cx, |t, cx| {
                                    t.delegate_mut().set_mode(next);
                                    t.delegate_mut().today_app_bytes = today_map;
                                    t.delegate_mut().set_data(procs, groups, svcs);
                                    t.refresh(cx);
                                });
                                cx.notify();
                            }))
                            .child(Tab::new().label("All Processes"))
                            .child(Tab::new().label("Network Active"))
                            .child(Tab::new().label("By App"))
                            .child(Tab::new().label("Services")),
                    )
                    .child(
                        h_flex()
                            .when(vw < 720.0, |r| r.w_full())
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .map(|d| if vw < 720.0 { d.flex_1().min_w(px(180.)) } else { d.w(px(260.)) })
                                    .child(
                                        Input::new(&self.activity_search)
                                            .small()
                                            .cleanable(q_len > 0)
                                            .prefix(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground)),
                                    ),
                            )
                            .child(
                                Button::new("act-pause")
                                    .small()
                                    .when(self.activity_paused, |b| b.primary().icon(IconName::Play).label("Resume"))
                                    .when(!self.activity_paused, |b| b.outline().icon(IconName::Pause).label("Pause"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_activity_pause(cx);
                                    })),
                            )
                            .child(
                                Button::new("act-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_activity_snapshot(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Selected Process Action & Inspector Strip
            .when_some(selected_proc, |col, p| {
                let icon = {
                    let mut cache = self.icon_cache.borrow_mut();
                    studio_app_icon(&mut cache, &p.path, &p.name, 22.0, cx)
                };
                let pid = p.pid;
                let has_path = !p.path.is_empty();
                let path_open = p.path.clone();
                let path_copy = p.path.clone();
                let p_insp = p.clone();
                col.child(
                    hairline_panel(cx)
                        .px_4()
                        .py_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .flex_1()
                                        .min_w_0()
                                        .child(icon)
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(p.name.clone()))
                                                        .child(meta_chip(&format!("PID {pid} · {} threads · {}", p.threads, format::bytes_with_unit(p.ram_bytes, self.cfg.limits.decimal_gb)), None, cx)),
                                                )
                                                .when(has_path, |v| {
                                                    v.child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(p.path.clone()))
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .child({
                                            let active_confirm = self
                                                .pending_kill
                                                .as_ref()
                                                .filter(|k| k.matches_pid(&p.name, pid))
                                                .cloned();
                                            let app_count = self
                                                .app_groups
                                                .iter()
                                                .find(|g| g.name.eq_ignore_ascii_case(&p.name))
                                                .map(|g| g.count);
                                            if let Some(target_kill) = active_confirm {
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_wrap()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(cx.theme().red)
                                                            .child(target_kill.prompt(app_count)),
                                                    )
                                                    .child(
                                                        Button::new("sel-kill-confirm")
                                                            .danger()
                                                            .small()
                                                            .icon(IconName::Zap)
                                                            .label("Confirm End")
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.pending_kill = None;
                                                                let res = match &target_kill {
                                                                    PendingKill::AllByName(name) => processes::terminate_all_by_name(name),
                                                                    PendingKill::Process { pid, tree } => processes::terminate_process(*pid, *tree),
                                                                };
                                                                match res {
                                                                    Ok(msg) => {
                                                                        this.status_toast = Some(msg);
                                                                        this.status_is_err = false;
                                                                        this.selected_pid = None;
                                                                        this.refresh_activity_snapshot(cx);
                                                                    }
                                                                    Err(e) => {
                                                                        this.status_toast = Some(e);
                                                                        this.status_is_err = true;
                                                                    }
                                                                }
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("sel-kill-cancel")
                                                            .outline()
                                                            .small()
                                                            .label("Cancel")
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.pending_kill = None;
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .into_any_element()
                                            } else {
                                                let name_arm = p.name.clone();
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .flex_wrap()
                                                    .child(
                                                        Button::new("sel-kill-all")
                                                            .danger()
                                                            .small()
                                                            .icon(IconName::Zap)
                                                            .label("End Entire App")
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.pending_kill = Some(PendingKill::AllByName(name_arm.clone()));
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("sel-kill")
                                                            .outline()
                                                            .small()
                                                            .icon(IconName::CircleX)
                                                            .label("End PID")
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.pending_kill = Some(PendingKill::Process { pid, tree: false });
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .child(
                                                        Button::new("sel-kill-tree")
                                                            .outline()
                                                            .small()
                                                            .icon(IconName::Trash)
                                                            .label("Kill Tree")
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.pending_kill = Some(PendingKill::Process { pid, tree: true });
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .into_any_element()
                                            }
                                        })
                                        .when(has_path, |row| {
                                            row.child(
                                                Button::new("sel-open-loc")
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::FolderOpen)
                                                    .label("Open Folder")
                                                    .on_click(move |_, _, _| processes::open_file_location(&path_open)),
                                            )
                                            .child(
                                                Button::new("sel-copy-path")
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::Copy)
                                                    .label("Copy Path")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.write_to_clipboard(ClipboardItem::new_string(path_copy.clone()));
                                                        this.status_is_err = false;
                                                        this.status_toast = Some(format!("Copied path: {path_copy}"));
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sel-sockets")
                                                .outline()
                                                .small()
                                                .icon(IconName::Network)
                                                .label("Sockets")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.jump_to_diagnostics_pid(pid, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-inspect-pal")
                                                .outline()
                                                .small()
                                                .icon(IconName::Command)
                                                .label("Inspect")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_palette_with(Some(PaletteInspect::Process(p_insp.clone())), cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-deselect-proc")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::X)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.selected_pid = None;
                                                    this.pending_kill = None;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            // Selected Service Action & Inspector Strip
            .when_some(selected_svc, |col, s| {
                let running = s.state == ServiceState::Running;
                let s_start = s.name.clone();
                let s_stop = s.name.clone();
                let s_restart = s.name.clone();
                let s_insp = s.clone();
                col.child(
                    hairline_panel(cx)
                        .px_4()
                        .py_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_center()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Icon::new(IconName::Server).small().text_color(if running { cx.theme().green } else { cx.theme().muted_foreground }))
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(s.display_name.clone()))
                                                        .child(meta_chip(s.state.label(), Some(if running { cx.theme().green } else { cx.theme().muted_foreground }), cx)),
                                                )
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(s.name.clone())),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .when(!running, |row| {
                                            row.child(
                                                Button::new("sel-svc-start")
                                                    .primary()
                                                    .small()
                                                    .icon(IconName::Play)
                                                    .label("Start")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        match processes::control_service(&s_start, ServiceAction::Start) {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => this.status_toast = Some(e),
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .when(running, |row| {
                                            row.child(
                                                Button::new("sel-svc-stop")
                                                    .danger()
                                                    .small()
                                                    .icon(IconName::Square)
                                                    .label("Stop")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        match processes::control_service(&s_stop, ServiceAction::Stop) {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => this.status_toast = Some(e),
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sel-svc-restart")
                                                .outline()
                                                .small()
                                                .icon(IconName::RefreshCw)
                                                .label("Restart")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    match processes::control_service(&s_restart, ServiceAction::Restart) {
                                                        Ok(msg) => {
                                                            this.status_toast = Some(msg);
                                                            this.refresh_activity_snapshot(cx);
                                                        }
                                                        Err(e) => this.status_toast = Some(e),
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-svc-insp")
                                                .outline()
                                                .small()
                                                .icon(IconName::Command)
                                                .label("Inspect")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let bin = processes::query_service_binary(&s_insp.name);
                                                    this.open_palette_with(
                                                        Some(PaletteInspect::Service {
                                                            entry: s_insp.clone(),
                                                            binary_path: bin,
                                                        }),
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("sel-deselect-svc")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::X)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.selected_service = None;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            .child(
                hairline_panel(cx)
                    .relative()
                    .w_full()
                    .h(px(table_h))
                    .overflow_hidden()
                    .child(
                        DataTable::new(&self.activity_table)
                            .bordered(false)
                            .scrollbar_mode(ScrollbarMode::Always),
                    )
                    .when(shown == 0, |panel| {
                        panel.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    v_flex()
                                        .items_center()
                                        .gap_2()
                                        .px_6()
                                        .py_5()
                                        .rounded_xl()
                                        .bg(cx.theme().secondary.opacity(0.92))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .child(Icon::new(IconName::AppWindow).size(px(22.)).text_color(cx.theme().muted_foreground))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child(if q_len > 0 {
                                                    "No items match your search"
                                                } else if self.activity_mode == ActivityTabMode::NetworkActive {
                                                    if capture_live { "No measured transfers right now" } else { capture_status }
                                                } else {
                                                    "Scanning running processes..."
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(if q_len > 0 {
                                                    "Clear the filter box or search by name, service ID, or PID."
                                                } else if self.activity_mode == ActivityTabMode::NetworkActive && !self.svc_installed {
                                                    "Install the Windows Telemetry Service or switch to All Processes."
                                                } else if self.activity_mode == ActivityTabMode::NetworkActive {
                                                    if capture_live { "Apps appear here when a transfer is measured." } else { "All Processes still shows CPU and memory usage." }
                                                } else {
                                                    "Refresh the list to check for changes."
                                                }),
                                        ),
                                ),
                        )
                    }),
            )
    }
}
