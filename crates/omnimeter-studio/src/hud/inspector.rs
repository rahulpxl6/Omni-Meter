use crate::app_icons::AppIconCache;
use crate::brand::{brand_mark, studio_app_icon, tabular_nums};
use crate::hud::commands::{
    build_palette_entries, AppGroupSummary, InspectCmdHandler, PaletteAction, PaletteInspect,
    PaletteInspectCmd, PendingKill,
};
use crate::{shader_fx, theme_engine};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Icon, IndexPath, Sizable, StyledExt,
};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Div, Entity, Keystroke, ParentElement, Styled, Window};
use omnimeter_core::config;
use omnimeter_core::format;
use omnimeter_ipc::shm::BusSnapshot;
use omnimeter_sensors::processes::{ProcessEntry, ServiceAction, ServiceEntry, ServiceState};
use std::cell::RefCell;
use std::rc::Rc;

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
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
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
        .child(
            div()
                .text_size(px(10.5))
                .font_medium()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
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
    data: &PalettePanelData<'_>,
    on_cmd: InspectCmdHandler,
    cx: &App,
) -> impl IntoElement {
    let procs = data.procs;
    let icon_cache = data.icon_cache;
    let pending_kill = data.pending_kill;
    let pending_service_action = data.pending_service_action;
    let svc_ctrl_busy = data.svc_ctrl_busy;
    let cfg = data.cfg;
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
            let path_disp = if has_path {
                p.path.clone()
            } else {
                "System / Protected Image".into()
            };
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
            let pending_svc = pending_service_action
                .filter(|(n, _)| n.eq_ignore_ascii_case(&entry.name))
                .map(|(_, act)| *act);
            let cb_start = on_cmd.clone();
            let cb_stop = on_cmd.clone();
            let cb_restart = on_cmd.clone();
            let cb_confirm_svc = on_cmd.clone();
            let cb_cancel_svc = on_cmd.clone();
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
                                                .child(
                                                    Icon::new(IconName::Server)
                                                        .small()
                                                        .text_color(cx.theme().primary),
                                                ),
                                        )
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_semibold()
                                                        .text_color(cx.theme().foreground)
                                                        .truncate()
                                                        .child(entry.display_name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(
                                                            cx.theme().mono_font_family.clone(),
                                                        )
                                                        .text_color(cx.theme().muted_foreground)
                                                        .truncate()
                                                        .child(entry.name.clone()),
                                                ),
                                        ),
                                )
                                .child(
                                    Button::new("insp-svc-back")
                                        .outline()
                                        .small()
                                        .icon(IconName::ArrowLeft)
                                        .label("Back")
                                        .on_click(move |_, w, cx| {
                                            cb_back(PaletteInspectCmd::Back, w, cx)
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .child(info_cell("Service State", entry.state.label(), false, cx))
                                .child(info_cell(
                                    "Host PID",
                                    if entry.pid > 0 {
                                        format!("{}", entry.pid)
                                    } else {
                                        "—".into()
                                    },
                                    true,
                                    cx,
                                )),
                        )
                        .child(info_cell("Service Binary", bin, true, cx)),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(cx.theme().muted_foreground)
                                .child("Service Lifecycle Controls"),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .when_some(pending_svc, |panel, pending_act| {
                                    let svc_confirm_name = entry.name.clone();
                                    let act_verb = match pending_act {
                                        ServiceAction::Start => "Start",
                                        ServiceAction::Stop => "Stop",
                                        ServiceAction::Restart => "Restart",
                                    };
                                    panel.child(
                                        h_flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_2()
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(cx.theme().red.opacity(0.11))
                                            .border_1()
                                            .border_color(cx.theme().red.opacity(0.35))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().red)
                                                    .child(format!(
                                                        "{act_verb} service '{}'?",
                                                        entry.display_name
                                                    )),
                                            )
                                            .child(
                                                Button::new("svc-confirm")
                                                    .danger()
                                                    .small()
                                                    .disabled(svc_ctrl_busy)
                                                    .label(format!("Confirm {act_verb}"))
                                                    .on_click(move |_, w, cx| {
                                                        cb_confirm_svc(
                                                            PaletteInspectCmd::ControlService {
                                                                name: svc_confirm_name.clone(),
                                                                action: pending_act,
                                                            },
                                                            w,
                                                            cx,
                                                        )
                                                    }),
                                            )
                                            .child(
                                                Button::new("svc-cancel")
                                                    .outline()
                                                    .small()
                                                    .disabled(svc_ctrl_busy)
                                                    .label("Cancel")
                                                    .on_click(move |_, w, cx| {
                                                        cb_cancel_svc(
                                                            PaletteInspectCmd::CancelServiceAction,
                                                            w,
                                                            cx,
                                                        )
                                                    }),
                                            ),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .when(!running, |row| {
                                            row.child(
                                                Button::new("svc-start")
                                                    .primary()
                                                    .small()
                                                    .disabled(svc_ctrl_busy)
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
                                                    .disabled(svc_ctrl_busy)
                                                    .icon(IconName::Square)
                                                    .label("Stop Service")
                                                    .on_click(move |_, w, cx| {
                                                        cb_stop(
                                                            PaletteInspectCmd::RequestServiceAction {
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
                                                .disabled(svc_ctrl_busy)
                                                .icon(IconName::RefreshCw)
                                                .label("Restart Service")
                                                .on_click(move |_, w, cx| {
                                                    cb_restart(
                                                        PaletteInspectCmd::RequestServiceAction {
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
                                                    .on_click(move |_, w, cx| {
                                                        cb_open(
                                                            PaletteInspectCmd::OpenPath(
                                                                bin_open.clone(),
                                                            ),
                                                            w,
                                                            cx,
                                                        )
                                                    }),
                                            )
                                        })
                                        .child(
                                            Button::new("svc-copy")
                                                .outline()
                                                .small()
                                                .icon(IconName::Copy)
                                                .label("Copy Details")
                                                .on_click(move |_, w, cx| {
                                                    cb_copy(
                                                        PaletteInspectCmd::CopyText(
                                                            copy_text.clone(),
                                                        ),
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                        ),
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
    pub pending_service_action: Option<&'a (String, ServiceAction)>,
    pub svc_ctrl_busy: bool,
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
    let rates = latest
        .net_speeds(data.cfg.exclude_lan_from_live_speeds)
        .filter(|_| data.snap.is_fresh());
    let speed = |i: usize| {
        rates
            .map(|r| {
                format::speed_with_base(
                    r[i] as f64,
                    data.cfg.unit,
                    data.cfg.decimals,
                    data.cfg.limits.decimal_gb,
                )
                .to_string()
            })
            .unwrap_or_else(|| "—".into())
    };
    let ram_gb = format::gigabytes_value(latest.ram_used_bytes, data.cfg.limits.decimal_gb);
    let ram_unit = format::gigabytes_unit(data.cfg.limits.decimal_gb);
    let fresh = data.snap.is_fresh();
    let is_dark = cx.theme().is_dark();
    let close_btn_cb = on_close.clone();

    let cur_query = data.cmd_state.read(cx).query(cx).to_string();
    let is_end_query = matches!(
        cur_query
            .split_whitespace()
            .next()
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("kill" | "end")
    );
    let clear_cmd = data.cmd_state.clone();
    let (groups, action_rows) = build_palette_entries(&cur_query, &data);
    let selected_ix = data.cmd_state.read(cx).selected_index();
    let enter_hint: &'static str = if data.pending_kill.is_some() {
        "Confirm end task"
    } else {
        match selected_ix.and_then(|ix| action_rows.get(ix.section).and_then(|s| s.get(ix.row))) {
            Some(PaletteAction::Navigate(_)) | Some(PaletteAction::NavigateSection(_, _)) => {
                "Open page"
            }
            Some(PaletteAction::InspectProcess(_)) | Some(PaletteAction::InspectService { .. }) => {
                "Inspect details"
            }
            Some(PaletteAction::KillAllByName(_)) => "Select to end",
            Some(PaletteAction::FindTaskToEnd) => "Search task to end",
            Some(PaletteAction::PinPeak) => "Pin & inspect",
            Some(PaletteAction::StartTour) => "Launch tour",
            Some(PaletteAction::ExportHistoryCsv) | Some(PaletteAction::ExportDiagnosticsJson) => {
                "Export file"
            }
            Some(_) => "Run command",
            None => "Open or run",
        }
    };
    let action_map = Rc::new(action_rows);
    let on_action_rc = Rc::new(on_action);
    let size_cb = on_action_rc.clone();

    let status_fg = if data.status_is_err {
        cx.theme().red
    } else {
        cx.theme().green
    };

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
                                        .accessibility_label(format!(
                                            "Change palette size. Current size {}",
                                            data.cfg.palette_size.label()
                                        ))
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
                    data.pending_kill
                        .filter(|_| data.inspect.is_none())
                        .cloned(),
                    |panel, kill_target| {
                        let count = match &kill_target {
                            PendingKill::AllByName(name) => data
                                .app_groups
                                .iter()
                                .find(|g| g.name.eq_ignore_ascii_case(name))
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
                                                        PaletteInspectCmd::ConfirmKill(
                                                            kill_target.clone(),
                                                        ),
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
                .when_some(data.status_msg.map(str::to_string), |panel, msg| {
                    panel.child(
                        gpui_kit::component::live_region::LiveRegion::new(
                            "palette-status-message",
                            msg,
                        )
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(status_fg.opacity(0.12))
                        .text_xs()
                        .text_color(status_fg),
                    )
                }),
        )
        .child(if let Some(target) = data.inspect {
            render_inspector(target, &data, on_inspect_cmd, cx).into_any_element()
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
                        .child(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if data.snap.iface_name.is_empty() {
                                    format!(
                                        "Ctrl+K toggle · {} apps · {} procs",
                                        data.app_groups.len(),
                                        data.procs.len()
                                    )
                                } else {
                                    format!(
                                        "{} · {} apps · {} svcs",
                                        data.snap.iface_name,
                                        data.app_groups.len(),
                                        data.svcs.len()
                                    )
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
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(enter_hint),
                                    ),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(Kbd::new(Keystroke::parse("escape").unwrap()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(if data.inspect.is_some() {
                                            "Back"
                                        } else {
                                            "Close"
                                        }),
                                ),
                        ),
                ),
        )
}
