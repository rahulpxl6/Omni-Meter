use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::smooth_sparkline;
use crate::hud::{PaletteInspect, PendingKill};
use crate::pages::studio_switch;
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
        let q_text = self.activity_search.read(cx).value().to_string();
        let q_len = q_text.len();
        let q_tokens: Vec<String> = q_text.split_whitespace().map(|s| s.to_ascii_lowercase()).collect();
        let startup_filtered: Vec<&processes::StartupEntry> = self
            .startup_items
            .iter()
            .filter(|s| {
                if q_tokens.is_empty() {
                    return true;
                }
                let hay = format!("{} {} {}", s.name, s.command, s.scope).to_ascii_lowercase();
                q_tokens.iter().all(|tok| hay.contains(tok.as_str()))
            })
            .collect();
        let shown = if self.activity_mode == ActivityTabMode::Startup {
            startup_filtered.len()
        } else {
            self.activity_table.read(cx).delegate().rows_count(cx)
        };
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
            ActivityTabMode::Startup => 4,
        };
        let has_selection = (matches!(self.activity_mode, ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive | ActivityTabMode::ByApp) && self.selected_pid.is_some())
            || (self.activity_mode == ActivityTabMode::Services && self.selected_service.is_some());
        let table_h = (vh - if has_selection { 408.0 } else { 286.0 }).max(280.0);

        let selected_proc = if matches!(self.activity_mode, ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive | ActivityTabMode::ByApp) {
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
                                    4 => ActivityTabMode::Startup,
                                    _ => ActivityTabMode::AllProcesses,
                                };
                                this.activity_mode = next;
                                this.selected_pid = None;
                                this.selected_service = None;
                                this.selected_app_group = None;
                                this.pending_kill = None;
                                if next == ActivityTabMode::Startup {
                                    if this.startup_items.is_empty() {
                                        this.reload_startup_items(cx);
                                    }
                                    cx.notify();
                                    return;
                                }
                                if next == ActivityTabMode::Services && this.svc_snapshot.is_empty() {
                                    this.refresh_activity_snapshot(cx);
                                }
                                let procs = this.proc_snapshot.clone();
                                let groups = this.app_groups.clone();
                                let svcs = this.svc_snapshot.clone();
                                let today_map = this.today_app_bytes.clone();
                                let today_focus_map = this.today_app_focus.clone();
                                this.activity_table.update(cx, |t, cx| {
                                    t.clear_selection(cx);
                                    t.delegate_mut().set_mode(next);
                                    t.delegate_mut().today_app_bytes = today_map;
                                    t.delegate_mut().today_app_focus = today_focus_map;
                                    t.delegate_mut().set_data(procs, groups, svcs);
                                    t.refresh(cx);
                                });
                                cx.notify();
                            }))
                            .child(Tab::new().label("All Processes"))
                            .child(Tab::new().label("Network Active"))
                            .child(Tab::new().label("By App"))
                            .child(Tab::new().label("Services"))
                            .child(Tab::new().label("Startup")),
                    )
                    .child(
                        h_flex()
                            .when(vw < 720.0, |r| r.w_full())
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .map(|d| if vw < 720.0 { d.flex_1().min_w(px(180.)) } else { d.w(px(240.)) })
                                    .child(
                                        Input::new(&self.activity_search)
                                            .small()
                                            .cleanable(q_len > 0)
                                            .prefix(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground)),
                                    ),
                            )
                            .when(self.activity_mode != ActivityTabMode::Startup, |r| {
                                r.child(
                                    Button::new("act-pause")
                                        .small()
                                        .when(self.activity_paused, |b| b.primary().icon(IconName::Play).label("Resume"))
                                        .when(!self.activity_paused, |b| b.outline().icon(IconName::Pause).label("Pause"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_activity_pause(cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("act-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.activity_mode == ActivityTabMode::Startup {
                                            this.reload_startup_items(cx);
                                        } else {
                                            this.refresh_activity_snapshot(cx);
                                        }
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
                let app_cat = self.cfg.wellbeing.category_for(&p.path, &p.name);
                let today_focus = if has_path {
                    self.today_app_focus.get(&p.path.to_lowercase()).copied().unwrap_or(0)
                } else {
                    0
                };
                let app_limit = if has_path {
                    self.cfg.wellbeing.app_limit_for(&p.path).cloned()
                } else {
                    None
                };
                let st_key = p.path.clone();
                let st_name = p.name.clone();
                col.child(
                    hairline_panel(cx)
                        .px_4()
                        .py_3()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_start()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_start()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().pt_0p5().flex_shrink_0().child(icon))
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(p.name.clone()))
                                                        .child(div().flex_shrink_0().child(meta_chip(&format!("PID {pid} · {} threads · {}", p.threads, format::bytes_with_unit(p.ram_bytes, self.cfg.limits.decimal_gb)), None, cx)))
                                                        .child(div().flex_shrink_0().child(meta_chip(app_cat.label(), None, cx)))
                                                        .when(today_focus > 0, |r| {
                                                            r.child(div().flex_shrink_0().child(meta_chip(&format!("Screen {}", format::duration_secs(today_focus)), Some(cx.theme().primary), cx)))
                                                        })
                                                        .when_some(app_limit, |r, rule| {
                                                            let cap_s = u64::from(rule.daily_mins) * 60;
                                                            let over = today_focus >= cap_s;
                                                            r.child(div().flex_shrink_0().child(meta_chip(&format!("Cap {}", format::duration_compact(cap_s)), Some(if over { cx.theme().red } else { cx.theme().yellow }), cx)))
                                                        }),
                                                )
                                                .when(has_path, |v| {
                                                    v.child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(p.path.clone()))
                                                })
                                                .when_some(self.proc_sparklines.get(&pid).filter(|(c, _)| c.len() >= 2), |v, (cpu_hist, net_hist)| {
                                                    let max_cpu = cpu_hist.iter().copied().fold(25.0f32, f32::max);
                                                    let max_net = net_hist.iter().copied().fold(1024.0f64, f64::max) as f32;
                                                    let cpu_pts: Vec<f32> = cpu_hist.iter().copied().collect();
                                                    let net_pts: Vec<f32> = net_hist.iter().map(|&n| n as f32).collect();
                                                    let cpu_col = cx.theme().chart_3;
                                                    let net_col = cx.theme().chart_1;
                                                    let sibs: Vec<(u32, u64)> = self
                                                        .proc_snapshot
                                                        .iter()
                                                        .filter(|x| x.name.eq_ignore_ascii_case(&p.name))
                                                        .map(|x| (x.pid, x.ram_bytes))
                                                        .collect();
                                                    let dec = self.cfg.limits.decimal_gb;
                                                    let net_now = format::speed_with_base(
                                                        (p.down_bps + p.up_bps) as f64,
                                                        self.cfg.unit,
                                                        self.cfg.decimals,
                                                        dec,
                                                    )
                                                    .to_string();
                                                    v.child(
                                                        h_flex()
                                                            .pt_0p5()
                                                            .gap_2()
                                                            .items_center()
                                                            .flex_wrap()
                                                            .child(
                                                                h_flex()
                                                                    .px_2()
                                                                    .py_1()
                                                                    .gap_2()
                                                                    .items_center()
                                                                    .rounded_md()
                                                                    .bg(cx.theme().muted)
                                                                    .border_1()
                                                                    .border_color(hairline.opacity(0.65))
                                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("CPU"))
                                                                    .child(
                                                                        div()
                                                                            .w(px(62.))
                                                                            .h(px(14.))
                                                                            .child(smooth_sparkline(cpu_pts, cpu_col, 1.5, 0.22, Some((0.0, max_cpu)), vec![], false)),
                                                                    )
                                                                    .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().foreground).child(format!("{:.1}%", p.cpu_pct))),
                                                            )
                                                            .child(
                                                                h_flex()
                                                                    .px_2()
                                                                    .py_1()
                                                                    .gap_2()
                                                                    .items_center()
                                                                    .rounded_md()
                                                                    .bg(cx.theme().muted)
                                                                    .border_1()
                                                                    .border_color(hairline.opacity(0.65))
                                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Net"))
                                                                    .child(
                                                                        div()
                                                                            .w(px(62.))
                                                                            .h(px(14.))
                                                                            .child(smooth_sparkline(net_pts, net_col, 1.5, 0.22, Some((0.0, max_net)), vec![], false)),
                                                                    )
                                                                    .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().foreground).child(net_now)),
                                                            )
                                                            .when(sibs.len() > 1, |row| {
                                                                row.child(
                                                                    h_flex()
                                                                        .gap_1()
                                                                        .items_center()
                                                                        .flex_wrap()
                                                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} instances:", sibs.len())))
                                                                        .children(sibs.into_iter().take(6).map(|(spid, sram)| {
                                                                            let active = spid == pid;
                                                                            Button::new(format!("sib-pid-{spid}"))
                                                                                .xsmall()
                                                                                .when(active, |b| b.primary())
                                                                                .when(!active, |b| b.outline())
                                                                                .label(format!("{spid} ({})", format::bytes_with_unit(sram, dec)))
                                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                                    this.selected_pid = Some(spid);
                                                                                    this.pending_kill = None;
                                                                                    cx.notify();
                                                                                }))
                                                                        })),
                                                                )
                                                            }),
                                                    )
                                                }),
                                        ),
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
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .pt_2()
                                .border_t_1()
                                .border_color(hairline.opacity(0.6))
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
                                                        let target = target_kill.clone();
                                                        cx.spawn(async move |view, cx| {
                                                            let res = cx.background_spawn(async move {
                                                                match &target {
                                                                    PendingKill::AllByName(name) => processes::terminate_all_by_name(name),
                                                                    PendingKill::Process { pid, tree } => processes::terminate_process(*pid, *tree),
                                                                }
                                                            }).await;
                                                            let _ = view.update(cx, |this, cx| {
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
                                                            });
                                                        }).detach();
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
                                .when(has_path, |row| {
                                    row.child(
                                        Button::new("sel-screen-time")
                                            .outline()
                                            .small()
                                            .icon(IconName::Monitor)
                                            .label("Screen Time")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.jump_to_screentime_app(st_key.clone(), st_name.clone(), cx);
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("sel-inspect-pal")
                                        .outline()
                                        .small()
                                        .icon(IconName::Command)
                                        .label("Inspect")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_palette_with(Some(PaletteInspect::Process(p_insp.clone())), cx);
                                        })),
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
                        .py_3()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_start()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .items_start()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().pt_0p5().flex_shrink_0().child(Icon::new(IconName::Server).small().text_color(if running { cx.theme().green } else { cx.theme().muted_foreground })))
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).truncate().child(s.display_name.clone()))
                                                        .child(div().flex_shrink_0().child(meta_chip(s.state.label(), Some(if running { cx.theme().green } else { cx.theme().muted_foreground }), cx))),
                                                )
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(s.name.clone())),
                                        ),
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
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .pt_2()
                                .border_t_1()
                                .border_color(hairline.opacity(0.6))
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
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                let svc = s_start.clone();
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx.background_spawn(async move {
                                                        processes::control_service(&svc, ServiceAction::Start)
                                                    }).await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        match res {
                                                            Ok(msg) => {
                                                                this.status_is_err = false;
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => {
                                                                this.status_is_err = true;
                                                                this.status_toast = Some(e);
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                }).detach();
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
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                let svc = s_stop.clone();
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx.background_spawn(async move {
                                                        processes::control_service(&svc, ServiceAction::Stop)
                                                    }).await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        match res {
                                                            Ok(msg) => {
                                                                this.status_is_err = false;
                                                                this.status_toast = Some(msg);
                                                                this.refresh_activity_snapshot(cx);
                                                            }
                                                            Err(e) => {
                                                                this.status_is_err = true;
                                                                this.status_toast = Some(e);
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                }).detach();
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("sel-svc-restart")
                                        .outline()
                                        .small()
                                        .icon(IconName::RefreshCw)
                                        .label("Restart")
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            let svc = s_restart.clone();
                                            cx.spawn(async move |view, cx| {
                                                let res = cx.background_spawn(async move {
                                                    processes::control_service(&svc, ServiceAction::Restart)
                                                }).await;
                                                let _ = view.update(cx, |this, cx| {
                                                    match res {
                                                        Ok(msg) => {
                                                            this.status_is_err = false;
                                                            this.status_toast = Some(msg);
                                                            this.refresh_activity_snapshot(cx);
                                                        }
                                                        Err(e) => {
                                                            this.status_is_err = true;
                                                            this.status_toast = Some(e);
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }).detach();
                                        })),
                                )
                                .child(
                                    Button::new("sel-svc-insp")
                                        .outline()
                                        .small()
                                        .icon(IconName::Command)
                                        .label("Inspect")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let svc_entry = s_insp.clone();
                                            let sname = svc_entry.name.clone();
                                            this.open_palette_with(
                                                Some(PaletteInspect::Service {
                                                    entry: svc_entry,
                                                    binary_path: None,
                                                }),
                                                cx,
                                            );
                                            cx.spawn(async move |view, cx| {
                                                let expect = sname.clone();
                                                let bin = cx.background_spawn(async move {
                                                    processes::query_service_binary(&sname)
                                                }).await;
                                                let _ = view.update(cx, |this, cx| {
                                                    if let Some(PaletteInspect::Service { entry, binary_path }) = &mut this.palette_inspect {
                                                        if entry.name == expect {
                                                            *binary_path = bin;
                                                            cx.notify();
                                                        }
                                                    }
                                                });
                                            }).detach();
                                        })),
                                ),
                        ),
                )
            })
            .when(self.activity_mode == ActivityTabMode::Startup, |col| {
                let busy = self.startup_busy;
                let items: Vec<processes::StartupEntry> = startup_filtered.iter().map(|s| (*s).clone()).collect();
                let count = items.len();
                col.child(
                    hairline_panel(cx)
                        .w_full()
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .px_4()
                                .py_2p5()
                                .justify_between()
                                .items_center()
                                .border_b_1()
                                .border_color(hairline)
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child("Windows Startup Applications"))
                                        .child(meta_chip(&format!("{count} shown"), None, cx)),
                                )
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("HKCU / HKLM Run Registry Entries")),
                        )
                        .when(items.is_empty(), |panel| {
                            panel.child(
                                div()
                                    .py_8()
                                    .px_4()
                                    .text_center()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if busy {
                                        "Scanning Windows startup registry entries..."
                                    } else if q_len > 0 {
                                        "No startup entries match your filter."
                                    } else {
                                        "No Windows Run startup entries found."
                                    }),
                            )
                        })
                        .children(items.into_iter().enumerate().map(|(i, item)| {
                            let item_clone = item.clone();
                            let cmd_open = item.command.clone();
                            let enabled = item.enabled;
                            let scope_lbl = item.scope;
                            v_flex()
                                .px_4()
                                .py_2p5()
                                .gap_1()
                                .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_0p5()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).truncate().child(item.name.clone()))
                                                        .child(meta_chip(scope_lbl, None, cx))
                                                        .child(meta_chip(if enabled { "Enabled" } else { "Disabled" }, Some(if enabled { cx.theme().green } else { cx.theme().muted_foreground }), cx)),
                                                )
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).truncate().child(item.command.clone())),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .flex_shrink_0()
                                                .child(
                                                    Button::new(format!("startup-open-{i}"))
                                                        .xsmall()
                                                        .outline()
                                                        .icon(IconName::FolderOpen)
                                                        .label("Folder")
                                                        .on_click(move |_, _, _| processes::open_file_location(&cmd_open)),
                                                )
                                                .child(
                                                    studio_switch(format!("startup-sw-{i}"), enabled, cx)
                                                        .disabled(busy)
                                                        .on_click(cx.listener(move |this, &next, _, cx| {
                                                            this.toggle_startup_item(item_clone.clone(), next, cx);
                                                        })),
                                                ),
                                        ),
                                )
                        })),
                )
            })
            .when(self.activity_mode != ActivityTabMode::Startup, |col| {
                col.child(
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
                                                        "No running process currently matches this filter (apps opened from History only appear while running)."
                                                    } else if self.activity_mode == ActivityTabMode::NetworkActive && !self.svc_installed {
                                                        "Install the Windows Telemetry Service or switch to All Processes."
                                                    } else if self.activity_mode == ActivityTabMode::NetworkActive {
                                                        if capture_live { "Apps appear here when a transfer is measured." } else { "All Processes still shows CPU and memory usage." }
                                                    } else {
                                                        "Refresh the list to check for changes."
                                                    }),
                                            )
                                            .when(q_len > 0, |card| {
                                                card.child(
                                                    Button::new("act-empty-clear")
                                                        .small()
                                                        .outline()
                                                        .label("Clear Filter")
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.activity_search.update(cx, |inp, cx| inp.set_value("", window, cx));
                                                            this.activity_table.update(cx, |t, cx| {
                                                                t.delegate_mut().set_filter(String::new());
                                                                t.refresh(cx);
                                                            });
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    ),
                            )
                        }),
                )
            })
    }
}
