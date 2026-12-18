use crate::brand::{studio_app_icon, tabular_nums};
use crate::charts::smooth_sparkline;
use crate::hud::{PaletteInspect, PendingKill};
use crate::pages::{eff_viewport_w, section_heading, segmented_tabs, studio_switch, SegSize};
use crate::{
    hairline_panel, meta_chip, page_header_for, page_spacing, ActivityTabMode, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::table::{DataTable, TableDelegate};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, Anchor, ClipboardItem, Context, IntoElement, ParentElement, Styled};
use omnimeter_core::format;
use omnimeter_sensors::processes::{self, ServiceAction, ServiceState};

impl OmniStudio {
    pub(crate) fn render_activity(&self, vw: f32, vh: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let eff_vw = eff_viewport_w(vw, cx);
        let hairline = cx.theme().border.opacity(0.70);
        let q_text = self.activity_search.read(cx).value().to_string();
        let q_len = q_text.len();
        let search_label = match self.activity_mode {
            ActivityTabMode::Services => "Service name, ID, or PID",
            ActivityTabMode::Startup => "Startup name, command, or scope",
            ActivityTabMode::ByApp => "App name or path",
            ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive => {
                "Process name, path, or PID"
            }
        };
        let q_tokens: Vec<String> = q_text
            .split_whitespace()
            .map(|s| s.to_ascii_lowercase())
            .collect();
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
        let net_procs = self
            .proc_snapshot
            .iter()
            .filter(|p| p.down_bps + p.up_bps > 1.0)
            .count();
        let total_ram: u64 = self.proc_snapshot.iter().map(|p| p.ram_bytes).sum();
        let running_svcs = self
            .svc_snapshot
            .iter()
            .filter(|s| s.state == ServiceState::Running)
            .count();
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest
            .net_speeds(self.cfg.exclude_lan_from_live_speeds)
            .filter(|_| self.snap.is_fresh());
        let rate = |i: usize| {
            rates
                .map(|r| {
                    format::speed_with_base(
                        r[i] as f64,
                        self.cfg.unit,
                        self.cfg.decimals,
                        self.cfg.limits.decimal_gb,
                    )
                    .to_string()
                })
                .unwrap_or_else(|| "—".into())
        };
        let mode_ix = match self.activity_mode {
            ActivityTabMode::AllProcesses => 0,
            ActivityTabMode::NetworkActive => 1,
            ActivityTabMode::ByApp => 2,
            ActivityTabMode::Services => 3,
            ActivityTabMode::Startup => 4,
        };
        let proc_selection = if matches!(
            self.activity_mode,
            ActivityTabMode::AllProcesses | ActivityTabMode::NetworkActive | ActivityTabMode::ByApp
        ) {
            self.selected_pid.and_then(|pid| {
                let live = self.proc_snapshot.iter().find(|p| {
                    p.pid == pid
                        && self
                            .selected_proc_snapshot
                            .as_ref()
                            .is_none_or(|prev| prev.name.eq_ignore_ascii_case(&p.name))
                });
                if let Some(p) = live {
                    Some((p.clone(), false))
                } else if self.selected_proc_exited {
                    self.selected_proc_snapshot
                        .as_ref()
                        .filter(|p| p.pid == pid)
                        .cloned()
                        .map(|p| (p, true))
                } else {
                    None
                }
            })
        } else {
            None
        };
        let has_selection = proc_selection.is_some()
            || (self.activity_mode == ActivityTabMode::Services && self.selected_service.is_some());
        let table_h = (vh - if has_selection { 408.0 } else { 286.0 }).max(if vh < 620.0 {
            175.0
        } else {
            260.0
        });
        let selected_svc = if self.activity_mode == ActivityTabMode::Services {
            self.selected_service
                .as_ref()
                .and_then(|name| self.svc_snapshot.iter().find(|s| &s.name == name))
                .cloned()
        } else {
            None
        };

        use omnimeter_ipc::shm::{AppsServiceState, FLAG_ETW_INCOMPLETE};
        let capture_live = self.snap.is_fresh()
            && self.snap.apps_state == AppsServiceState::Counting
            && self.snap.apps_exclude_lan == self.cfg.exclude_lan_from_live_speeds;
        let interval_incomplete = self
            .snap
            .latest()
            .is_some_and(|s| (s.valid_mask & FLAG_ETW_INCOMPLETE) != 0);
        let capture_status = if capture_live && interval_incomplete {
            "Capture active · interval incomplete"
        } else if capture_live && self.snap.etw_events_lost > 0 {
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
            if capture_live {
                format!("{net_procs} active this second")
            } else {
                "App rates unavailable".into()
            },
            cx.theme().primary,
            IconName::Layers,
            cx,
        );
        let ram_cell = self.kpi_cell(
            "PROCESS WORKING SET",
            format::bytes_with_unit(total_ram, self.cfg.limits.decimal_gb),
            "Private working set (total when unavailable)".into(),
            cx.theme().green,
            IconName::MemoryStick,
            cx,
        );
        let net_cell = self.kpi_cell(
            if self.cfg.exclude_lan_from_live_speeds {
                "INTERNET TRAFFIC"
            } else {
                "INTERFACE TRAFFIC"
            },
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

        let show_svc_kpi =
            !self.cfg.studio_basic_mode || self.activity_mode == ActivityTabMode::Services;
        let kpi_band = hairline_panel(cx).w_full().overflow_hidden().child(
            if eff_vw >= 950.0 || (eff_vw >= 720.0 && !show_svc_kpi) {
                let row = h_flex()
                    .w_full()
                    .items_stretch()
                    .child(proc_cell.border_r_1().border_color(hairline))
                    .child(ram_cell.border_r_1().border_color(hairline));
                if show_svc_kpi {
                    row.child(net_cell.border_r_1().border_color(hairline))
                        .child(svc_cell)
                } else {
                    row.child(net_cell)
                }
                .into_any_element()
            } else if eff_vw >= 660.0 && show_svc_kpi {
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
                    .child(if show_svc_kpi {
                        net_cell.border_b_1().border_color(hairline)
                    } else {
                        net_cell
                    })
                    .when(show_svc_kpi, |c| c.child(svc_cell))
                    .into_any_element()
            },
        );

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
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
            .when(
                !capture_live
                    && matches!(
                        self.activity_mode,
                        ActivityTabMode::ByApp
                            | ActivityTabMode::AllProcesses
                            | ActivityTabMode::NetworkActive
                    ),
                |col| {
                    let needs_install = !self.svc_installed;
                    let needs_start = self.svc_installed && !self.svc_running;
                    col.child(
                        hairline_panel(cx)
                            .w_full()
                            .px_4()
                            .py_2p5()
                            .bg(cx.theme().yellow.opacity(0.08))
                            .border_color(cx.theme().yellow.opacity(0.32))
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Icon::new(IconName::Shield).small().text_color(cx.theme().yellow))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().foreground)
                                                    .child(if needs_install {
                                                        "Per-app Down/s & Up/s speeds are paused because the optional Telemetry Service is not installed."
                                                    } else if needs_start {
                                                        "Per-app Down/s & Up/s speeds are paused because the Telemetry Service is stopped."
                                                    } else {
                                                        "Telemetry Service is starting up — per-app speeds will appear shortly."
                                                    }),
                                            ),
                                    )
                                    .when(needs_install || needs_start, |row| {
                                        let action = if needs_install { "install" } else { "start" };
                                        row.child(
                                            Button::new("act-etw-banner-btn")
                                                .small()
                                                .primary()
                                                .disabled(self.service_busy)
                                                .icon(IconName::Shield)
                                                .label(if self.service_busy {
                                                    "Enabling…"
                                                } else if needs_install {
                                                    "Enable per-app internet speeds"
                                                } else {
                                                    "Start Telemetry Service"
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.trigger_service_action(action, cx);
                                                })),
                                        )
                                    }),
                            ),
                    )
                },
            )
            // Mode Segmented Switch + Search Filter
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2p5()
                    .child(segmented_tabs(
                        "act-mode",
                        mode_ix,
                        SegSize::Small,
                        ["All Processes", "Network Active", "By App", "Services", "Startup"],
                        cx.listener(|this, ix: &usize, _, cx| {
                            let next = match *ix {
                                1 => ActivityTabMode::NetworkActive,
                                2 => ActivityTabMode::ByApp,
                                3 => ActivityTabMode::Services,
                                4 => ActivityTabMode::Startup,
                                _ => ActivityTabMode::AllProcesses,
                            };
                            this.activity_mode = next;
                            this.selected_pid = None;
                            this.selected_proc_snapshot = None;
                            this.selected_proc_exited = false;
                            this.selected_service = None;
                            this.selected_app_group = None;
                            this.pending_kill = None;
                            this.pending_service_action = None;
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
                        }),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .when(eff_vw < 720.0, |r| r.w_full())
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .map(|d| if eff_vw < 720.0 { d.flex_1().min_w(px(180.)) } else { d.w(px(250.)) })
                                    .child(
                                        Input::new(&self.activity_search)
                                            .small()
                                            .aria_label(search_label)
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
                            .when(
                                !matches!(
                                    self.activity_mode,
                                    ActivityTabMode::Services | ActivityTabMode::Startup
                                ),
                                |r| {
                                    let view = cx.entity().downgrade();
                                    let mask = self.activity_col_mask;
                                    let grouped = self.activity_mode == ActivityTabMode::ByApp;
                                    r.child(
                                        Button::new("act-cols-btn")
                                            .small()
                                            .outline()
                                            .icon(IconName::SlidersHorizontal)
                                            .label("Columns ▾")
                                            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                                                menu = menu.label("Visible Columns");
                                                let defs: &[(u16, &str, bool)] = &[
                                                    (crate::ACT_COL_CPU, "CPU %", true),
                                                    (crate::ACT_COL_DOWN, "Download /s", true),
                                                    (crate::ACT_COL_UP, "Upload /s", true),
                                                    (crate::ACT_COL_DISK, "Process I/O", true),
                                                    (crate::ACT_COL_TODAY, "App Today ↓ / ↑", grouped),
                                                    (crate::ACT_COL_SCREEN, "Screen Time", grouped),
                                                    (crate::ACT_COL_RAM, "Memory", true),
                                                    (
                                                        crate::ACT_COL_PID,
                                                        if grouped { "Instances" } else { "PID" },
                                                        true,
                                                    ),
                                                ];
                                                for &(bit, lbl, applicable) in defs {
                                                    if !applicable {
                                                        continue;
                                                    }
                                                    let checked = (mask & bit) != 0;
                                                    let v = view.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(format!(
                                                            "{} {lbl}",
                                                            if checked { "✓" } else { "  " }
                                                        ))
                                                        .on_click(move |_, _, cx| {
                                                            let _ = v.update(cx, |this, cx| {
                                                                let next = if (this.activity_col_mask & bit) != 0 {
                                                                    this.activity_col_mask & !bit
                                                                } else {
                                                                    this.activity_col_mask | bit
                                                                };
                                                                this.activity_col_mask = if next == 0 {
                                                                    crate::ACT_COL_ALL
                                                                } else {
                                                                    next
                                                                };
                                                                let m = this.activity_col_mask;
                                                                this.cfg.studio_activity_col_mask = m;
                                                                this.persist_studio_ui_prefs();
                                                                this.activity_table.update(cx, |t, cx| {
                                                                    t.delegate_mut().set_col_mask(m);
                                                                    t.refresh(cx);
                                                                });
                                                                cx.notify();
                                                            });
                                                        }),
                                                    );
                                                }
                                                menu
                                            }),
                                    )
                                },
                            )
                            .child(
                                Button::new("act-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .tooltip("Refresh results")
                                    .accessibility_label("Refresh results")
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
            .when_some(proc_selection, |col, (p, exited)| {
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
                                                        .when(exited, |r| {
                                                            r.child(div().flex_shrink_0().child(meta_chip(&format!("Exited · PID {pid}"), Some(cx.theme().red), cx)))
                                                        })
                                                        .when(!exited, |r| {
                                                            r.child(div().flex_shrink_0().child(meta_chip(&format!("PID {pid} · {} threads · {}", p.threads, format::bytes_with_unit(p.ram_bytes, self.cfg.limits.decimal_gb)), None, cx)))
                                                        })
                                                        .child(div().flex_shrink_0().child(meta_chip(app_cat.label(), None, cx)))
                                                        .when(p.est_battery_mw >= 50.0, |r| {
                                                            r.child(div().flex_shrink_0().child(meta_chip(&format!("~{:.2} W est.", p.est_battery_mw / 1000.0), Some(cx.theme().chart_4), cx)))
                                                        })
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
                                                                                    this.selected_proc_snapshot = this.proc_snapshot.iter().find(|x| x.pid == spid).cloned();
                                                                                    this.selected_proc_exited = false;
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
                                        .accessibility_label("Deselect process")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.selected_pid = None;
                                            this.selected_proc_snapshot = None;
                                            this.selected_proc_exited = false;
                                            this.pending_kill = None;
                                            this.activity_table.update(cx, |t, cx| t.clear_selection(cx));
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
                                        let prompt = match &target_kill {
                                            PendingKill::Process { pid, tree: false } => format!("End {} (PID {pid})?", p.name),
                                            PendingKill::Process { pid, tree: true } => format!("End {} (PID {pid}) and its child processes?", p.name),
                                            PendingKill::AllByName(_) => target_kill.prompt(app_count),
                                        };
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_wrap()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().red)
                                                    .child(prompt),
                                            )
                                            .child(
                                                Button::new("sel-kill-confirm")
                                                    .danger()
                                                    .small()
                                                    .disabled(self.kill_busy)
                                                    .icon(IconName::Zap)
                                                    .label("Confirm End")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if this.kill_busy {
                                                            return;
                                                        }
                                                        this.kill_busy = true;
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
                                                                this.kill_busy = false;
                                                                match res {
                                                                    Ok(msg) => {
                                                                        this.status_toast = Some(msg);
                                                                        this.status_is_err = false;
                                                                        this.selected_pid = None;
                                                                        this.selected_proc_snapshot = None;
                                                                        this.selected_app_group = None;
                                                                        this.selected_proc_exited = false;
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
                                    } else if exited {
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(meta_chip("Process exited — live actions unavailable", Some(cx.theme().muted_foreground), cx))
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
                                        .disabled(exited)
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
                                        .icon(IconName::Search)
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
                                        .accessibility_label("Deselect service")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.selected_service = None;
                                            this.pending_service_action = None;
                                            this.activity_table.update(cx, |t, cx| t.clear_selection(cx));
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child({
                            let active_svc_confirm = self
                                .pending_service_action
                                .as_ref()
                                .filter(|(name, _)| *name == s.name)
                                .map(|(_, act)| *act);
                            if let Some(svc_act) = active_svc_confirm {
                                let act_word = match svc_act {
                                    ServiceAction::Stop => "Stop",
                                    ServiceAction::Restart => "Restart",
                                    ServiceAction::Start => "Start",
                                };
                                let svc_exec = s.name.clone();
                                h_flex()
                                    .w_full()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(hairline.opacity(0.6))
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().red)
                                            .child(format!("{act_word} Windows service '{}' ({})?", s.display_name, s.name)),
                                    )
                                    .child(
                                        Button::new("sel-svc-confirm")
                                            .danger()
                                            .small()
                                            .disabled(self.svc_ctrl_busy)
                                            .icon(IconName::Zap)
                                            .label(format!("Confirm {act_word}"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.svc_ctrl_busy {
                                                    return;
                                                }
                                                this.svc_ctrl_busy = true;
                                                this.pending_service_action = None;
                                                let svc = svc_exec.clone();
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx.background_spawn(async move {
                                                        processes::control_service(&svc, svc_act)
                                                    }).await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        this.svc_ctrl_busy = false;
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
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("sel-svc-cancel")
                                            .outline()
                                            .small()
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pending_service_action = None;
                                                cx.notify();
                                            })),
                                    )
                            } else {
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
                                            .disabled(self.svc_ctrl_busy)
                                            .icon(IconName::Play)
                                            .label("Start")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.svc_ctrl_busy {
                                                    return;
                                                }
                                                this.svc_ctrl_busy = true;
                                                let svc = s_start.clone();
                                                this.pending_service_action = None;
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx.background_spawn(async move {
                                                        processes::control_service(&svc, ServiceAction::Start)
                                                    }).await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        this.svc_ctrl_busy = false;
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
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pending_service_action = Some((s_stop.clone(), ServiceAction::Stop));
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
                                            this.pending_service_action = Some((s_restart.clone(), ServiceAction::Restart));
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("sel-svc-insp")
                                        .outline()
                                        .small()
                                        .icon(IconName::Search)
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
                                )
                            }
                        }),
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
                                        .child(section_heading(None, "Windows Startup Applications", cx))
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
                            let item_name_copy = item.name.clone();
                            let cmd_open = item.command.clone();
                            let cmd_copy = item.command.clone();
                            let enabled = item.enabled;
                            let scope_lbl = item.scope;
                            let scope_friendly = if scope_lbl.contains("HKLM") {
                                "All Users (HKLM · Admin)"
                            } else {
                                "Current User (HKCU)"
                            };
                            v_flex()
                                .px_4()
                                .py_2p5()
                                .gap_1()
                                .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.6)))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .flex_wrap()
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
                                                        .child(meta_chip(scope_friendly, None, cx))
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
                                                    Button::new(format!("startup-copy-{i}"))
                                                        .xsmall()
                                                        .outline()
                                                        .icon(IconName::Copy)
                                                        .label("Copy cmd")
                                                        .accessibility_label(format!("Copy startup command for {}", item.name))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                                                            this.status_is_err = false;
                                                            this.status_toast = Some(format!("Copied command: {item_name_copy}"));
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    Button::new(format!("startup-open-{i}"))
                                                        .xsmall()
                                                        .outline()
                                                        .icon(IconName::FolderOpen)
                                                        .label("Open folder")
                                                        .accessibility_label(format!("Open folder for {} ({scope_friendly})", item.name))
                                                        .on_click(move |_, _, _| processes::open_file_location(&cmd_open)),
                                                )
                                                .child(
                                                    studio_switch(format!("startup-sw-{i}"), enabled, cx)
                                                        .accessibility_label(format!("Start {} with Windows ({scope_friendly})", item.name))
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
                        .on_scroll(|ev, window, cx| {
                            if f32::from(ev.delta.pixel_delta(window.line_height()).y).abs() > 0.01 {
                                cx.stop_propagation();
                            }
                        })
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
                                                            let still_visible = this.activity_table.update(cx, |t, cx| {
                                                                t.delegate_mut().set_filter(String::new());
                                                                t.refresh(cx);
                                                                t.delegate()
                                                                    .selection_row(
                                                                        this.selected_pid,
                                                                        this.selected_app_group.as_deref(),
                                                                        this.selected_service.as_deref(),
                                                                    )
                                                                    .is_some()
                                                            });
                                                            if !still_visible {
                                                                this.selected_pid = None;
                                                                this.selected_proc_snapshot = None;
                                                                this.selected_proc_exited = false;
                                                                this.selected_app_group = None;
                                                                this.selected_service = None;
                                                                this.pending_kill = None;
                                                                this.pending_service_action = None;
                                                                this.activity_table.update(cx, |t, cx| t.clear_selection(cx));
                                                            }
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
