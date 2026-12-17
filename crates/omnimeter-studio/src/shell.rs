use crate::app_icons::AppIconCache;
use crate::brand::tabular_nums;
use crate::hud::{build_palette_panel, CloseHud, PaletteInspect, PalettePanelData, TogglePalette};
use crate::ui::{accent_icon, sidebar_rail_layout, studio_sidebar_width};
use crate::{
    config_file_mtime, hairline_panel, page_spacing, pages, shader_fx, smooth_scroll, theme_engine,
    ActivityTabMode, ActivityTable, FocusSearch, HistScale, HistoryMetric, OmniStudio, OpenGuide,
    QuitStudio, SocketFilter, SwitchTab1, SwitchTab2, SwitchTab3, SwitchTab4, SwitchTab5,
    SwitchTab6, SwitchTab7, SwitchTab8, SwitchTab9, STUDIO_CONTENT_MAX, STUDIO_NAVIGATION,
};
use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use gpui_kit::component::sidebar::SidebarToggleButton;
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt, TitleBar,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, px, size, App, Bounds, Context, Entity, Focusable, IntoElement, KeyDownEvent,
    Keystroke, ParentElement, Pixels, Point, Render, Role, ScrollEvent, Styled, Window,
    WindowBounds, WindowVisibility,
};
use omnimeter_core::config::{self};
use omnimeter_core::format;
use omnimeter_ipc::control::StudioNavRequest;
use omnimeter_ipc::shm::{BusReader, BusSnapshot, StudioPage};
use omnimeter_sensors::processes::{self, OmniSelfCost, ProcessMonitor, ServiceEntry};
use omnimeter_storage::{self as tsdb};
use smol::Timer;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

impl OmniStudio {
    pub(crate) fn new(
        initial_req: StudioNavRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_page = initial_req.page;
        let cfg = config::load();
        let cfg_mtime = config_file_mtime();
        theme_engine::apply_theme(cfg.theme, cfg.custom_theme, Some(window), cx);
        let studio_hwnd = window_hwnd(window).map(|h| h.0 as isize);

        // Enforce unified shutdown when Studio window closes unless Keep Background is enabled.
        let view_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let (keep_bg, should_shutdown, already_quitting) = view_close
                .update(cx, |this, _| {
                    let prev_quitting = this.quitting;
                    if !prev_quitting {
                        this.capture_window_bounds(window);
                        this.persist_studio_ui_prefs();
                        if !this.cfg.keep_background_on_close {
                            this.quitting = true;
                        }
                    }
                    (
                        this.cfg.keep_background_on_close,
                        !prev_quitting && !this.cfg.keep_background_on_close,
                        prev_quitting,
                    )
                })
                .unwrap_or((true, false, false));
            if should_shutdown {
                crate::begin_shutdown_and_quit(cx);
                return false;
            }
            keep_bg || !already_quitting
        });
        cx.observe_window_activation(window, |this, window, cx| {
            if this.palette_open && !window.is_window_active() && !this.service_busy {
                this.close_palette(cx);
            }
        })
        .detach();
        cx.observe_window_visibility(window, |this, visibility, window, cx| {
            let now_visible = matches!(visibility, WindowVisibility::Visible)
                && !hwnd_is_hidden_or_minimized(this.studio_hwnd);
            let became_visible = now_visible && !this.window_visible;
            this.window_visible = now_visible;
            if became_visible {
                this.studio_hwnd = window_hwnd(window)
                    .map(|h| h.0 as isize)
                    .or(this.studio_hwnd);
                this.refresh_on_wake(cx);
            }
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| {
            let is_narrow = f32::from(window.viewport_size().width) < 860.0;
            if is_narrow != this.prev_narrow {
                this.prev_narrow = is_narrow;
                this.sidebar_collapsed = if is_narrow {
                    true
                } else {
                    this.cfg.studio_sidebar_collapsed
                };
                this.kick_sidebar_anim(window, cx);
                cx.notify();
            }
            if !this.is_ui_visible() || window.is_maximized() {
                return;
            }
            if this.capture_window_bounds(window) {
                this.bounds_dirty_at = Some(Instant::now());
            }
        })
        .detach();

        let icon_cache = Rc::new(RefCell::new(AppIconCache::default()));
        let init_unit = cfg.unit;
        let init_decimals = cfg.decimals;
        let init_decimal_gb = cfg.limits.decimal_gb;
        let init_col_mask = cfg.studio_activity_col_mask;
        let init_col_widths = cfg.studio_activity_col_widths.clone();
        let initial_activity_mode = if cfg.studio_basic_mode {
            ActivityTabMode::ByApp
        } else {
            ActivityTabMode::AllProcesses
        };
        let activity_table = cx.new(|cx| {
            let mut del = ActivityTable::new(icon_cache.clone());
            del.unit = init_unit;
            del.decimals = init_decimals;
            del.decimal_gb = init_decimal_gb;
            del.col_widths = init_col_widths.into_iter().collect();
            del.set_col_mask(init_col_mask);
            del.set_mode(initial_activity_mode);
            TableState::new(del, window, cx)
                .col_selectable(false)
                .col_movable(false)
        });
        let activity_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter name, path, or PID...")
                .clean_on_escape()
        });
        let socket_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter PID, endpoint, or state...")
                .clean_on_escape()
        });
        let ping_initial = cfg.ping_target.clone();
        let ping_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Custom host / IP (e.g. 1.1.1.1)");
            st.set_value(ping_initial.clone(), window, cx);
            st
        });
        let trace_input = cx.new(|cx| {
            let mut st =
                InputState::new(window, cx).placeholder("Host / domain (e.g. one.one.one.one)");
            st.set_value(ping_initial, window, cx);
            st
        });
        let st_rule_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Executable or domain (e.g. unigetui.exe or reddit.com)")
                .clean_on_escape()
        });
        let pill_rule_app_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Executable (e.g. Code.exe, cs2.exe)")
                .clean_on_escape()
        });
        let st_custom_cat_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New custom category (e.g. Side Hustle)")
                .clean_on_escape()
        });
        let privacy_rule_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Exclude app (keepass.exe) or domain (bank.com)")
                .clean_on_escape()
        });
        let net_quota_ssid_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Wi-Fi SSID or interface (e.g. Pixel Hotspot)")
                .clean_on_escape()
        });
        let net_quota_gb_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Daily cap (e.g. 2.5)")
                .clean_on_escape()
        });
        let lan_cidr_initial = cfg.custom_lan_cidrs.clone();
        let lan_cidr_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder("Optional extra LAN CIDRs (e.g. 198.18.0.0/15)");
            st.set_value(lan_cidr_initial, window, cx);
            st
        });
        let repo_initial = cfg.maintenance.update_repo.clone();
        let update_repo_input = cx.new(|cx| {
            let mut st =
                InputState::new(window, cx).placeholder("owner/repo (e.g. rahulpxl6/Omni-Meter)");
            st.set_value(repo_initial, window, cx);
            st
        });
        let settings_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings (e.g. backup, CGNAT, 12h, privacy, OSD)")
        });
        let backup_pass_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Passphrase (blank = Windows DPAPI)")
                .masked(true)
        });
        let restore_modal_pass = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Enter .ombak passphrase")
                .masked(true)
        });
        let osd_rule_app_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Game exe (e.g. cs2.exe, cyberpunk2077.exe)")
                .clean_on_escape()
        });
        let cmp_today = Local::now().date_naive();
        let cmp_a0_init = (cmp_today - chrono::Duration::days(6))
            .format("%Y-%m-%d")
            .to_string();
        let cmp_a1_init = cmp_today.format("%Y-%m-%d").to_string();
        let cmp_b0_init = (cmp_today - chrono::Duration::days(13))
            .format("%Y-%m-%d")
            .to_string();
        let cmp_b1_init = (cmp_today - chrono::Duration::days(7))
            .format("%Y-%m-%d")
            .to_string();
        let make_date_input = |val: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder("YYYY-MM-DD");
                st.set_value(val, window, cx);
                st
            })
        };
        let hist_cmp_from_a_input = make_date_input(cmp_a0_init, window, cx);
        let hist_cmp_to_a_input = make_date_input(cmp_a1_init, window, cx);
        let hist_cmp_from_b_input = make_date_input(cmp_b0_init, window, cx);
        let hist_cmp_to_b_input = make_date_input(cmp_b1_init, window, cx);
        let palette_cmd = cx.new(|cx| CommandState::new(window, cx));

        let sub_act = cx.subscribe_in(
            &activity_search,
            window,
            |this, inp, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let q = inp.read(cx).value().to_string();
                    let still_visible = this.activity_table.update(cx, |t, cx| {
                        if t.delegate_mut().set_filter(q) {
                            t.refresh(cx);
                        } else {
                            cx.notify();
                        }
                        t.delegate()
                            .selection_row(
                                this.selected_pid,
                                this.selected_app_group.as_deref(),
                                this.selected_service.as_deref(),
                            )
                            .is_some()
                    });
                    if !still_visible
                        && (this.selected_pid.is_some()
                            || this.selected_app_group.is_some()
                            || this.selected_service.is_some())
                    {
                        this.selected_pid = None;
                        this.selected_proc_snapshot = None;
                        this.selected_proc_exited = false;
                        this.selected_app_group = None;
                        this.selected_service = None;
                        this.pending_kill = None;
                        this.pending_service_action = None;
                        this.activity_table
                            .update(cx, |t, cx| t.clear_selection(cx));
                    }
                    cx.notify();
                }
            },
        );
        let sub_sock =
            cx.subscribe_in(&socket_search, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let _ = &this.socket_search;
                    cx.notify();
                }
            });
        let sub_ping = cx.subscribe_in(
            &ping_input,
            window,
            |this, inp, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) && this.ping_error.is_some() {
                    this.ping_error = None;
                    cx.notify();
                } else if matches!(ev, InputEvent::PressEnter { .. }) {
                    let target = inp.read(cx).value().to_string();
                    this.apply_ping_target(&target, window, cx);
                }
            },
        );
        let sub_trace =
            cx.subscribe_in(&trace_input, window, |this, inp, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    let host = inp.read(cx).value().to_string();
                    this.run_traceroute_async(host, cx);
                }
            });
        let sub_rule_in = cx.subscribe_in(
            &st_rule_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_wellbeing_rule_from_input(window, cx);
                }
            },
        );
        let sub_pill_rule_in = cx.subscribe_in(
            &pill_rule_app_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_pill_app_rule_from_input(window, cx);
                }
            },
        );
        let sub_osd_rule_in = cx.subscribe_in(
            &osd_rule_app_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_osd_game_profile_from_input(window, cx);
                }
            },
        );
        let sub_custom_cat_in = cx.subscribe_in(
            &st_custom_cat_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_custom_category_from_input(window, cx);
                }
            },
        );
        let sub_privacy_in = cx.subscribe_in(
            &privacy_rule_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_privacy_exclusion_from_input(window, cx);
                }
            },
        );
        let sub_net_quota_in = cx.subscribe_in(
            &net_quota_gb_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.add_network_quota_from_inputs(window, cx);
                }
            },
        );
        let sub_lan_cidr_in = cx.subscribe_in(
            &lan_cidr_input,
            window,
            |this, inp, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let raw = inp.read(cx).value().trim().to_string();
                    if raw != this.cfg.custom_lan_cidrs {
                        this.cfg.custom_lan_cidrs = raw;
                        this.save_and_apply(window, cx);
                    }
                }
            },
        );
        let sub_settings_search = cx.subscribe_in(
            &settings_search_input,
            window,
            |_, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let sub_repo_in = cx.subscribe_in(
            &update_repo_input,
            window,
            |this, inp, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let raw = inp.read(cx).value().to_string();
                    match omnimeter_core::updater::normalize_github_repo(&raw) {
                        Ok(slug) if slug != this.cfg.maintenance.update_repo => {
                            this.cfg.maintenance.update_repo = slug.clone();
                            inp.update(cx, |s, cx| s.set_value(slug, window, cx));
                            this.save_and_apply(window, cx);
                        }
                        Ok(slug) => {
                            if raw.trim() != slug {
                                inp.update(cx, |s, cx| s.set_value(slug, window, cx));
                            }
                        }
                        Err(_) if matches!(ev, InputEvent::Blur) => {
                            let back = this.cfg.maintenance.update_repo.clone();
                            inp.update(cx, |s, cx| s.set_value(back, window, cx));
                        }
                        Err(msg) => {
                            this.status_is_err = true;
                            this.status_toast = Some(msg.into());
                            cx.notify();
                        }
                    }
                }
            },
        );

        let sub_table = cx.subscribe_in(
            &activity_table,
            window,
            |this, tbl, ev: &TableEvent, window, cx| match ev {
                TableEvent::SelectRow(ix) => {
                    let ix = *ix;
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    tbl.read_with(cx, |t, _| {
                        let d = t.delegate();
                        if let Some(p) = d.row_process(ix) {
                            this.selected_pid = Some(p.pid);
                            this.selected_proc_snapshot = Some(p.clone());
                            this.selected_proc_exited = false;
                            this.selected_service = None;
                            this.selected_app_group = None;
                        } else if let Some(g) = d.row_group(ix) {
                            this.selected_app_group = Some(g.name.clone());
                            let best = this
                                .proc_snapshot
                                .iter()
                                .filter(|p| p.name.eq_ignore_ascii_case(&g.name))
                                .max_by_key(|p| p.ram_bytes);
                            this.selected_pid = best.map(|p| p.pid);
                            this.selected_proc_snapshot = best.cloned();
                            this.selected_proc_exited = false;
                            this.selected_service = None;
                        } else if let Some(s) = d.row_service(ix) {
                            this.selected_service = Some(s.name.clone());
                            this.selected_pid = None;
                            this.selected_proc_snapshot = None;
                            this.selected_proc_exited = false;
                            this.selected_app_group = None;
                        }
                    });
                    cx.notify();
                }
                TableEvent::DoubleClickedRow(ix) => {
                    let ix = *ix;
                    let group_filter = tbl.read_with(cx, |t, _| {
                        t.delegate()
                            .row_group(ix)
                            .filter(|g| g.count > 1)
                            .map(|g| g.name.clone())
                    });
                    if let Some(app_name) = group_filter {
                        this.jump_to_activity_app(&app_name, window, cx);
                        return;
                    }
                    enum DoubleTarget {
                        Insp(PaletteInspect),
                        Svc(ServiceEntry),
                    }
                    let target = tbl.read_with(cx, |t, _| {
                        let d = t.delegate();
                        if let Some(p) = d.row_process(ix) {
                            Some(DoubleTarget::Insp(PaletteInspect::Process(p.clone())))
                        } else if let Some(g) = d.row_group(ix) {
                            this.proc_snapshot
                                .iter()
                                .find(|p| p.name.eq_ignore_ascii_case(&g.name))
                                .cloned()
                                .map(|p| DoubleTarget::Insp(PaletteInspect::Process(p)))
                        } else {
                            d.row_service(ix).cloned().map(DoubleTarget::Svc)
                        }
                    });
                    match target {
                        Some(DoubleTarget::Insp(insp)) => this.open_palette_with(Some(insp), cx),
                        Some(DoubleTarget::Svc(s)) => {
                            let sname = s.name.clone();
                            this.open_palette_with(
                                Some(PaletteInspect::Service {
                                    entry: s,
                                    binary_path: None,
                                }),
                                cx,
                            );
                            cx.spawn(async move |view, cx| {
                                let expect = sname.clone();
                                let bin = cx
                                    .background_spawn(async move {
                                        processes::query_service_binary(&sname)
                                    })
                                    .await;
                                let _ = view.update(cx, |this, cx| {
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
                        None => {}
                    }
                }
                TableEvent::ColumnWidthsChanged(widths) => {
                    let widths_f32: Vec<f32> = widths.iter().map(|w| w.as_f32()).collect();
                    let persisted = tbl.update(cx, |t, _| {
                        let d = t.delegate_mut();
                        d.save_column_widths(&widths_f32);
                        d.col_widths
                            .iter()
                            .map(|(k, &v)| (k.clone(), v.round()))
                            .collect()
                    });
                    if this.cfg.studio_activity_col_widths != persisted {
                        this.cfg.studio_activity_col_widths = persisted;
                        this.persist_studio_ui_prefs();
                    }
                }
                TableEvent::ClearSelection => {
                    this.selected_pid = None;
                    this.selected_proc_snapshot = None;
                    this.selected_proc_exited = false;
                    this.selected_service = None;
                    this.selected_app_group = None;
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    cx.notify();
                }
                _ => {}
            },
        );

        let (svc_installed, svc_running) = (false, false);
        let last_system_dark = omnimeter_core::sys::apps_are_dark();
        let designer_preview_dark = cfg
            .theme
            .is_dark_with(last_system_dark, cfg.custom_theme.dark);
        let applied_pill_radius = cfg.pill_appearance.radius;
        let pill_radius_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(25.)
                .step(1.)
                .default_value(f32::from(applied_pill_radius))
        });
        let sub_radius = cx.subscribe_in(
            &pill_radius_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                if matches!(event, SliderEvent::Change(_)) {
                    cx.notify();
                }
                if let SliderEvent::Release(SliderValue::Single(radius)) = *event {
                    this.cfg.pill_appearance.radius = radius.round() as u8;
                    this.save_and_apply(window, cx);
                    let saved_radius = f32::from(this.cfg.pill_appearance.radius);
                    this.pill_radius_slider
                        .update(cx, |slider, cx| slider.set_value(saved_radius, window, cx));
                }
            },
        );

        let applied_custom_theme = cfg.custom_theme.sanitized();
        let (acc_h, _, _) = config::CustomTheme::rgb_to_hsl(applied_custom_theme.accent_rgb);
        let (sec_h, _, _) = config::CustomTheme::rgb_to_hsl(applied_custom_theme.secondary_rgb);
        let custom_accent_hue_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(359.)
                .step(1.)
                .default_value(acc_h.round().clamp(0., 359.))
        });
        let custom_secondary_hue_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(359.)
                .step(1.)
                .default_value(sec_h.round().clamp(0., 359.))
        });
        let mut make_hex_input = |initial_rgb: u32| {
            cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder("#RRGGBB");
                st.set_value(config::CustomTheme::format_hex(initial_rgb), window, cx);
                st
            })
        };
        let custom_accent_hex = make_hex_input(applied_custom_theme.accent_rgb);
        let custom_secondary_hex = make_hex_input(applied_custom_theme.secondary_rgb);
        let custom_surface_hex = make_hex_input(applied_custom_theme.surface_rgb);

        let hue_to_vivid_rgb = |current_rgb: u32, hue: f32, dark: bool| -> u32 {
            let (_, cur_s, cur_l) = config::CustomTheme::rgb_to_hsl(current_rgb);
            let s = if cur_s < 0.22 {
                0.82
            } else {
                cur_s.clamp(0.60, 0.94)
            };
            let l = if dark {
                if cur_s < 0.22 {
                    0.62
                } else {
                    cur_l.clamp(0.45, 0.72)
                }
            } else {
                if cur_s < 0.22 {
                    0.44
                } else {
                    cur_l.clamp(0.32, 0.56)
                }
            };
            config::CustomTheme::hsl_to_rgb(hue, s, l)
        };
        let sub_custom_acc_hue = cx.subscribe_in(
            &custom_accent_hue_slider,
            window,
            move |this, _, event: &SliderEvent, window, cx| match *event {
                SliderEvent::Change(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.accent_rgb = hue_to_vivid_rgb(next.accent_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, false, window, cx);
                }
                SliderEvent::Release(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.accent_rgb = hue_to_vivid_rgb(next.accent_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, true, window, cx);
                }
                _ => {}
            },
        );
        let sub_custom_sec_hue = cx.subscribe_in(
            &custom_secondary_hue_slider,
            window,
            move |this, _, event: &SliderEvent, window, cx| match *event {
                SliderEvent::Change(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.secondary_rgb = hue_to_vivid_rgb(next.secondary_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, false, window, cx);
                }
                SliderEvent::Release(SliderValue::Single(h)) => {
                    let mut next = this.cfg.custom_theme.sanitized();
                    next.secondary_rgb = hue_to_vivid_rgb(next.secondary_rgb, h, next.dark);
                    this.preview_custom_theme_live(next, true, window, cx);
                }
                _ => {}
            },
        );
        #[derive(Clone, Copy)]
        enum HexField {
            Accent,
            Secondary,
            Surface,
        }
        let subscribe_hex = |entity: &Entity<InputState>,
                             field: HexField,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
            cx.subscribe_in(
                entity,
                window,
                move |this, inp, ev: &InputEvent, window, cx| {
                    let raw = inp.read(cx).value().to_string();
                    let current_field_rgb = |c: config::CustomTheme| match field {
                        HexField::Accent => c.accent_rgb,
                        HexField::Secondary => c.secondary_rgb,
                        HexField::Surface => c.surface_rgb,
                    };
                    let set_field_rgb = |c: &mut config::CustomTheme, rgb: u32| match field {
                        HexField::Accent => c.accent_rgb = rgb,
                        HexField::Secondary => c.secondary_rgb = rgb,
                        HexField::Surface => c.surface_rgb = rgb,
                    };
                    match ev {
                        InputEvent::Change => {
                            let clean = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
                            if clean.len() == 6 {
                                if let Some(rgb) = config::CustomTheme::parse_hex(clean) {
                                    let mut next = this.cfg.custom_theme.sanitized();
                                    if current_field_rgb(next) != rgb {
                                        set_field_rgb(&mut next, rgb);
                                        this.preview_custom_theme_live(next, false, window, cx);
                                    }
                                }
                            }
                        }
                        InputEvent::PressEnter { .. } | InputEvent::Blur => {
                            if let Some(rgb) = config::CustomTheme::parse_hex(&raw) {
                                let mut next = this.cfg.custom_theme.sanitized();
                                set_field_rgb(&mut next, rgb);
                                this.preview_custom_theme_live(next, true, window, cx);
                            } else {
                                let fallback = config::CustomTheme::format_hex(current_field_rgb(
                                    this.cfg.custom_theme,
                                ));
                                inp.update(cx, |st, cx| st.set_value(fallback, window, cx));
                            }
                        }
                        _ => {}
                    }
                },
            )
        };
        let sub_custom_acc_hex = subscribe_hex(&custom_accent_hex, HexField::Accent, window, cx);
        let sub_custom_sec_hex =
            subscribe_hex(&custom_secondary_hex, HexField::Secondary, window, cx);
        let sub_custom_surf_hex = subscribe_hex(&custom_surface_hex, HexField::Surface, window, cx);
        let root_focus = cx.focus_handle();
        window.focus(&root_focus, cx);
        let is_narrow_init = f32::from(window.viewport_size().width) < 860.0;
        let initial_collapsed = cfg.studio_sidebar_collapsed || is_narrow_init;

        let scroll = smooth_scroll::SmoothScroll::new();
        let st_init_logical_day = cfg.wellbeing.logical_day_of(Local::now());
        let mut studio = Self {
            page: initial_page,
            saved_cfg: cfg.clone(),
            cfg,
            cfg_mtime,
            pending_ping_sync: false,
            pending_repo_sync: false,
            pending_trace_sync: false,
            sidebar_collapsed: initial_collapsed,
            sidebar_t: if initial_collapsed { 0.0 } else { 1.0 },
            sidebar_animating: false,
            sidebar_anim_last: Instant::now(),
            palette_open: false,
            palette_t: 0.0,
            palette_animating: false,
            palette_anim_last: Instant::now(),
            palette_last_refresh: Instant::now() - Duration::from_secs(10),
            root_focus,
            pending_navigation: None,
            pending_filter_pid: None,
            pending_pin_peak: false,
            studio_hwnd,
            window_visible: !hwnd_is_hidden_or_minimized(studio_hwnd),
            live_points_dirty: false,
            pending_svc_check: true,
            bounds_dirty_at: None,
            pending_root_focus: false,
            pending_clear_activity_search: false,
            capture_palette_origin: false,
            palette_origin: None,
            pending_palette_focus: false,
            pending_palette_reset: false,
            pending_search_focus: None,
            palette_cmd,
            reader: BusReader::open(),
            cursor: None,
            snap: BusSnapshot::default(),
            live_window_secs: 60,
            live_paused: false,
            points: VecDeque::with_capacity(300),
            db_minute_cache: Vec::new(),
            db_minute_last: Instant::now() - Duration::from_secs(60),
            was_fresh: false,
            maintenance_busy: false,
            activity_table,
            activity_search,
            socket_search,
            trace_input,
            ping_error: None,
            trace_target_ran: String::new(),
            trace_hops: Vec::new(),
            trace_busy: false,
            trace_error: None,
            dns_result: None,
            dns_busy: false,
            dns_error: None,
            socket_limit: 64,
            socket_filter: SocketFilter::All,
            selected_socket: None,
            rdns_cache: HashMap::new(),
            rdns_pending: HashSet::new(),
            rdns_busy: false,
            ping_input,
            hist_scale: HistScale::Month,
            hist_metric: HistoryMetric::Network,
            hist_anchor: Local::now().date_naive(),
            hist_pinned_hour: None,
            hist_hour_loading: false,
            hist_hour_apps: Vec::new(),
            hist_selected_app: None,
            hist_app_series: Vec::new(),
            hist_bar_hit: Rc::new(RefCell::new(None)),
            hist_bar_keys: RefCell::new(Vec::new()),
            hist_focus_bar: None,
            hist_app_focus_bar: None,
            hist_last_minute_key: Local::now().timestamp() / 60,
            hist_last_date: Local::now().date_naive(),
            st_last_logical_date: st_init_logical_day,
            diag_focus_ix: None,
            hist_pending_refresh_at: None,
            hist_rows: Vec::new(),
            history_icons_checked: None,
            history_day_total: None,
            hist_db_today: (String::new(), 0, 0),
            hist_refreshed_at: Instant::now() - Duration::from_secs(60),
            hist_apps: Vec::new(),
            hist_apps_tab: 0,
            hist_app_sort: 0,
            history_trend_loading: false,
            history_trend_anchor: gpui_kit::ScrollAnchor::for_handle(scroll.handle.clone()),
            screen_trend_anchor: gpui_kit::ScrollAnchor::for_handle(scroll.handle.clone()),
            history_loaded_period: None,
            screen_trend_loading: false,
            screen_loaded_period: None,
            history_db_error: None,
            st_db_error: None,
            hist_prev_comparison: None,
            battery_history: Vec::new(),
            battery_sleep_sessions: Vec::new(),
            srum_rows: Vec::new(),
            srum_totals: (0, 0),
            srum_busy: false,
            db_stats: tsdb::DbStats::default(),
            hist_category_filter: None,
            hist_custom_category_filter: None,
            captured_period_bytes: 0,
            st_scale: HistScale::Day,
            st_anchor: st_init_logical_day,
            st_pinned_hour: None,
            st_hour_loading: false,
            st_hour_apps: Vec::new(),
            st_hour_contexts: Vec::new(),
            st_selected_app: None,
            st_selected_context: None,
            st_app_series: Vec::new(),
            st_bar_hit: Rc::new(RefCell::new(None)),
            st_bar_keys: RefCell::new(Vec::new()),
            st_focus_bar: None,
            st_rows: Vec::new(),
            st_apps: Vec::new(),
            st_contexts: Vec::new(),
            st_today_apps: Vec::new(),
            st_today_contexts: Vec::new(),
            st_day_total: tsdb::FocusDayTotals::default(),
            st_weekly_digest: tsdb::FocusWeeklyDigest::default(),
            st_weekly_digest_loaded: false,
            st_db_today: (String::new(), 0, 0, 0, 0),
            st_refreshed_at: Instant::now() - Duration::from_secs(60),
            st_busy: false,
            st_chart_mode: 0,
            st_state_filter: 0,
            st_apps_tab: 0,
            st_category_filter: None,
            st_custom_category_filter: None,
            st_ctx_group_mode: 0,
            st_ctx_app_filter: None,
            st_ctx_collapsed: std::collections::HashSet::new(),
            st_apps_scroll: smooth_scroll::SmoothScroll::new(),
            st_show_rules: false,
            st_rule_is_site: false,
            st_rule_cat: config::AppCategory::Utilities,
            st_rule_custom_cat: None,
            st_rule_input,
            st_custom_cat_input,
            privacy_rule_input,
            privacy_rule_is_domain: false,
            net_quota_ssid_input,
            net_quota_gb_input,
            lan_cidr_input,
            update_repo_input,
            update_release_url: None,
            update_download_url: None,
            update_download_sha256: None,
            update_download_busy: false,
            update_download_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            update_download_pct: 0.0,
            update_downloaded_outcome: None,
            auto_backup_status: None,
            auto_export_status: None,
            maintenance_meta_checked: None,
            adapters: Vec::new(),
            show_all_adapters: false,
            sockets: Vec::new(),
            pid_names: HashMap::new(),
            speedtest_busy: false,
            speedtest_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            speedtest_result: None,
            speedtest_error: None,
            upload_speedtest_busy: false,
            upload_speedtest_result: None,
            upload_speedtest_error: None,
            net_breakdown: Vec::new(),
            recent_outages: Vec::new(),
            svc_installed,
            svc_running,
            service_busy: false,
            svc_check_busy: false,
            history_busy: false,
            history_reload_pending: false,
            st_reload_pending: false,
            db_minute_busy: false,
            display_cpu: 0.0,
            display_ram: 0.0,
            display_gpu: 0.0,
            display_cpu_temp: 0.0,
            display_gpu_temp: 0.0,
            display_soc_temp: 0.0,
            display_board_temp: 0.0,
            display_bat_temp: 0.0,
            display_bat_health: 0.0,
            metric_animating: false,
            metric_anim_last: Instant::now(),
            bat_rate_samples: VecDeque::with_capacity(16),
            pinned_spike: None,
            live_scrub_range: None,
            live_drag_anchor: None,
            live_crosshair_ix: None,
            live_focus_ix: None,
            net_chart_hit: Rc::new((Cell::new(Bounds::default()), Cell::new(36.0))),
            compute_chart_hit: Rc::new((Cell::new(Bounds::default()), Cell::new(36.0))),
            self_cost: OmniSelfCost::default(),
            self_cost_checked: None,
            last_render_ms: 0.0,
            proc_mon: Some(ProcessMonitor::default()),
            proc_cost_mon: Some(ProcessMonitor::default()),
            proc_refresh_pending: false,
            kill_busy: false,
            svc_ctrl_busy: false,
            bat_fix_busy: false,
            quota_busy: false,
            diagnostics_busy: false,
            proc_snapshot: Vec::new(),
            proc_sparklines: HashMap::new(),
            app_groups: Vec::new(),
            today_app_bytes: HashMap::new(),
            today_app_focus: HashMap::new(),
            today_apps_checked: None,
            svc_snapshot: Vec::new(),
            startup_items: Vec::new(),
            startup_busy: false,
            activity_mode: initial_activity_mode,
            activity_paused: false,
            selected_pid: None,
            selected_proc_snapshot: None,
            selected_proc_exited: false,
            selected_service: None,
            selected_app_group: None,
            pending_kill: None,
            pending_service_action: None,
            palette_inspect: None,
            alert_events: Vec::new(),
            alert_events_loaded: false,
            update_check_busy: false,
            update_check_status: None,
            update_is_available: false,
            designer_preview_hover: false,
            designer_preview_dark,
            last_system_dark,
            pending_theme_window_sync: false,
            pill_backdrop_dark: true,
            pill_preview_zoom: 1.0,
            pill_studio_tab: 0,
            pill_rule_preset: omnimeter_core::config::PillProfilePreset::DevWorkstation,
            pill_rule_app_input,
            chip_move_handles: [
                omnimeter_core::config::MetricChip::Net,
                omnimeter_core::config::MetricChip::Ping,
                omnimeter_core::config::MetricChip::Cpu,
                omnimeter_core::config::MetricChip::Ram,
                omnimeter_core::config::MetricChip::Gpu,
                omnimeter_core::config::MetricChip::Disk,
                omnimeter_core::config::MetricChip::Battery,
                omnimeter_core::config::MetricChip::Focus,
            ]
            .into_iter()
            .map(|c| (c, (cx.focus_handle(), cx.focus_handle())))
            .collect(),
            pill_radius_slider,
            applied_pill_radius,
            custom_accent_hue_slider,
            custom_secondary_hue_slider,
            custom_accent_hex,
            custom_secondary_hex,
            custom_surface_hex,
            applied_custom_theme,
            settings_section: pages::SettingsSection::General,
            guide_section: pages::GuideSection::Setup,
            tour_open: false,
            tour_step: 0,
            tour_focus: cx.focus_handle(),
            quota_usage: Vec::new(),
            quota_checked: None,
            confirm_clear_history: false,
            confirm_clear_context_history: false,
            confirm_reset_defaults: false,
            confirm_clear_alerts: false,
            confirm_reset_db_dir: false,
            confirm_clear_srum: false,
            quitting: false,
            battery_env: Default::default(),
            host_chassis: (omnimeter_ipc::shm::ChassisKind::Unknown, String::new()),
            icon_cache,
            scroll,
            page_scroll: HashMap::new(),
            nav_return: None,
            hist_apps_scroll: smooth_scroll::SmoothScroll::new(),
            dither_tex: shader_fx::build_bayer_dither_texture(5),
            prev_narrow: is_narrow_init,
            status_toast: None,
            toast_open_folder: None,
            toast_folder_msg: None,
            visible_toast: None,
            toast_reveal: 0.0,
            motion_at: Instant::now(),
            motion_panel: None,
            panel_entered: Instant::now(),
            status_is_err: false,
            toast_seen_msg: None,
            toast_expires_at: None,
            settings_search_input,
            backup_pass_input,
            restore_modal: None,
            restore_merge_hours: true,
            restore_replace_existing: false,
            restore_modal_pass,
            restore_modal_focus: cx.focus_handle(),
            settings_show_advanced: false,
            activity_col_mask: init_col_mask,
            hist_zoom_offset: 1.0,
            hist_cmp_from_a_input,
            hist_cmp_to_a_input,
            hist_cmp_from_b_input,
            hist_cmp_to_b_input,
            osd_bench_active: false,
            osd_bench_started: None,
            osd_bench_samples: Vec::new(),
            osd_bench_last: None,
            osd_rule_app_input,
            osd_rule_fps: true,
            osd_rule_ft_graph: true,
            osd_rule_p01: true,
            osd_rule_stutters: true,
            osd_rule_bottleneck: true,
            overview_customizing: false,
            hist_zoom_slice: 0,
            hist_compare_open: false,
            hist_cmp_a: (
                chrono::Local::now().date_naive() - chrono::Duration::days(6),
                chrono::Local::now().date_naive(),
            ),
            hist_cmp_b: (
                chrono::Local::now().date_naive() - chrono::Duration::days(13),
                chrono::Local::now().date_naive() - chrono::Duration::days(7),
            ),
            hist_cmp_result: None,
            hist_cmp_busy: false,
            custom_db_dir: config::custom_db_dir_override(),
            export_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            export_busy: false,
            export_progress_label: None,
            _subs: vec![
                sub_settings_search,
                sub_act,
                sub_sock,
                sub_ping,
                sub_trace,
                sub_rule_in,
                sub_pill_rule_in,
                sub_osd_rule_in,
                sub_custom_cat_in,
                sub_privacy_in,
                sub_net_quota_in,
                sub_lan_cidr_in,
                sub_repo_in,
                sub_table,
                sub_radius,
                sub_custom_acc_hue,
                sub_custom_sec_hue,
                sub_custom_acc_hex,
                sub_custom_sec_hex,
                sub_custom_surf_hex,
            ],
        };
        studio.apply_nav_section(&initial_req);
        if !studio.cfg.tour_completed
            && initial_req.page == StudioPage::Overview
            && initial_req.filter_pid.is_none()
            && initial_req.section.is_none()
            && (!config::is_isolated_instance()
                || std::env::var_os("OMNIMETER_SHOW_FIRST_RUN_TOUR").is_some())
        {
            studio.tour_open = true;
            studio.tour_step = 0;
        }
        studio.pending_filter_pid = initial_req.filter_pid;
        studio.pending_navigation = None;
        studio.poll_bus(cx);
        cx.spawn(async move |this, cx| {
            let (adapters, chassis) = cx
                .background_spawn(async {
                    (
                        omnimeter_sensors::network::list_adapters(),
                        omnimeter_sensors::specs::detect_smbios_chassis(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.adapters = adapters;
                if this.host_chassis.1.is_empty() {
                    this.host_chassis = chassis;
                }
                if !this.is_desktop_ac_pc() {
                    this.scan_battery_env_async(false, cx);
                }
                cx.notify();
            });
        })
        .detach();
        if matches!(initial_page, StudioPage::History | StudioPage::Hardware) {
            studio.reload_history_async(cx);
        }
        if initial_page == StudioPage::ScreenTime {
            studio.reload_screentime_async(cx);
        }
        studio.refresh_service_status_async(cx);
        if studio.cfg.auto_update && !config::is_isolated_instance() {
            studio.check_version_status_async(true, cx);
        }
        if initial_page == StudioPage::Settings
            && studio.settings_section == pages::SettingsSection::Maintenance
        {
            studio.refresh_maintenance_meta_async(cx);
        }
        if initial_page == StudioPage::Diagnostics {
            studio.refresh_diagnostics(cx);
        } else if initial_page == StudioPage::Activity {
            studio.refresh_activity_snapshot(cx);
        }

        cx.spawn(async move |this, cx| {
            let mut ticks = 0u64;
            loop {
                Timer::after(Duration::from_millis(450)).await;
                ticks += 1;
                let res = this.update(cx, |this, cx| {
                    if let Some(r) = &this.reader {
                        if r.is_shutting_down() {
                            this.persist_studio_ui_prefs();
                            cx.quit();
                            return;
                        }
                    }
                    if let Ok(mut request) = STUDIO_NAVIGATION.lock() {
                        if let Some(req) = request.take() {
                            if req.section.as_deref() == Some("close_palette") {
                                if this.palette_open {
                                    this.close_palette(cx);
                                }
                            } else {
                                this.apply_nav_request(req, cx);
                                restore_studio_hwnd(this.studio_hwnd);
                                this.window_visible = true;
                                cx.notify();
                            }
                        }
                    }
                    if let Some(dirty_at) = this.bounds_dirty_at {
                        if dirty_at.elapsed() >= Duration::from_millis(700) {
                            this.bounds_dirty_at = None;
                            this.persist_studio_ui_prefs();
                        }
                    }
                    this.tick_toast_auto_dismiss(cx);
                    if !this.is_ui_visible() {
                        this.live_points_dirty = true;
                        this.pending_svc_check = true;
                        return;
                    }
                    this.sync_config_from_disk(cx);
                    this.sync_system_theme(cx);
                    this.poll_bus(cx);
                    if matches!(this.page, StudioPage::History | StudioPage::ScreenTime)
                        && (!this.hist_apps.is_empty() || !this.st_apps.is_empty())
                        && this
                            .history_icons_checked
                            .is_none_or(|at| at.elapsed() >= Duration::from_secs(20))
                    {
                        this.history_icons_checked = Some(Instant::now());
                        this.refresh_history_icons(cx);
                    }
                    if ticks.is_multiple_of(4)
                        && this.page == StudioPage::Activity
                        && !this.palette_open
                        && !this.activity_paused
                    {
                        this.refresh_activity_snapshot(cx);
                    }
                    if matches!(
                        this.page,
                        StudioPage::Activity | StudioPage::History | StudioPage::Settings
                    ) && (ticks.is_multiple_of(6) || this.pending_svc_check)
                    {
                        this.pending_svc_check = false;
                        this.refresh_service_status_async(cx);
                    }
                    if ticks.is_multiple_of(6)
                        && this.cfg.limits.any()
                        && this
                            .quota_checked
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
                    {
                        this.refresh_quota_usage(cx);
                    }
                    if ticks.is_multiple_of(6) && this.page == StudioPage::Diagnostics {
                        this.refresh_diagnostics(cx);
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        })
        .detach();

        studio
    }
}

impl Render for OmniStudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_theme_window_sync {
            self.pending_theme_window_sync = false;
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
        }
        let radius = self.cfg.pill_appearance.radius;
        if self.applied_pill_radius != radius {
            self.applied_pill_radius = radius;
            self.pill_radius_slider.update(cx, |slider, cx| {
                slider.set_value(f32::from(radius), window, cx)
            });
        }
        let synced_custom = self.cfg.custom_theme.sanitized();
        if self.applied_custom_theme != synced_custom {
            self.sync_custom_theme_widgets(synced_custom, window, cx);
        }
        if let Some(page) = self.pending_navigation.take() {
            self.navigate_to_page(page, cx);
            window.activate_window();
        }
        if self.pending_pin_peak {
            self.pending_pin_peak = false;
            self.poll_bus(cx);
            if self.pin_peak_traffic() {
                self.status_toast = Some("Pinned peak traffic interval on Live Monitor".into());
                self.status_is_err = false;
            } else {
                self.status_toast = Some("No traffic samples to pin yet".into());
                self.status_is_err = true;
            }
        }
        if let Some(pid) = self.pending_filter_pid.take() {
            let pid_text = pid.to_string();
            if self.page == StudioPage::Diagnostics {
                self.socket_filter = SocketFilter::All;
                self.selected_socket = None;
                self.socket_search
                    .update(cx, |s, cx| s.set_value(pid_text, window, cx));
            } else {
                self.activity_mode = ActivityTabMode::AllProcesses;
                self.selected_pid = Some(pid);
                self.selected_service = None;
                self.selected_app_group = None;
                self.activity_search
                    .update(cx, |s, cx| s.set_value(pid_text.clone(), window, cx));
                self.activity_table.update(cx, |t, cx| {
                    t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
                    t.delegate_mut().set_filter(pid_text);
                    t.refresh(cx);
                });
            }
        }

        if self.pending_ping_sync {
            self.pending_ping_sync = false;
            let next_t = self.cfg.ping_target.clone();
            self.ping_input
                .update(cx, |s, cx| s.set_value(next_t, window, cx));
        }
        if self.pending_repo_sync {
            self.pending_repo_sync = false;
            let next_r = self.cfg.maintenance.update_repo.clone();
            self.update_repo_input
                .update(cx, |s, cx| s.set_value(next_r, window, cx));
        }
        if self.pending_trace_sync {
            self.pending_trace_sync = false;
            let next_tr = self.cfg.ping_target.clone();
            self.trace_input
                .update(cx, |s, cx| s.set_value(next_tr, window, cx));
        }
        if std::mem::take(&mut self.capture_palette_origin) && self.palette_open {
            self.palette_origin = window.focused(cx).map(|handle| (self.page, handle));
        }
        if self.pending_palette_reset {
            self.pending_palette_reset = false;
            self.pending_palette_focus = false;
            self.palette_cmd.update(cx, |s, cx| {
                s.set_query("", window, cx);
                s.set_selected_index(None, window, cx);
                s.focus(window, cx);
            });
        } else if self.pending_palette_focus {
            self.pending_palette_focus = false;
            self.palette_cmd.update(cx, |s, cx| s.focus(window, cx));
        }
        if self.pending_clear_activity_search {
            self.pending_clear_activity_search = false;
            self.activity_search
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
        }
        if self.pending_root_focus {
            self.pending_root_focus = false;
            if self.tour_open && !self.palette_open {
                window.focus(&self.tour_focus, cx);
            } else {
                let origin = if self.palette_open {
                    None
                } else {
                    self.palette_origin.take()
                };
                let target = origin
                    .as_ref()
                    .filter(|(page, handle)| *page == self.page && handle.is_rendered(window))
                    .map(|(_, handle)| handle)
                    .unwrap_or(&self.root_focus);
                window.focus(target, cx);
            }
        }
        if let Some(target) = self.pending_search_focus.take() {
            match target {
                StudioPage::Diagnostics => {
                    window.focus(&self.socket_search.focus_handle(cx), cx);
                }
                StudioPage::Settings => {
                    window.focus(&self.settings_search_input.focus_handle(cx), cx);
                }
                _ => {
                    window.focus(&self.activity_search.focus_handle(cx), cx);
                }
            }
        }
        self.kick_palette_anim(window, cx);
        let render_started = Instant::now();
        let latest_for_ease = self.snap.latest().unwrap_or_default();
        let ram_target = if latest_for_ease.memory_valid() && latest_for_ease.ram_total_bytes > 0 {
            (latest_for_ease.ram_used_bytes as f64 / latest_for_ease.ram_total_bytes as f64 * 100.0)
                as f32
        } else {
            f32::NAN
        };
        let ui_visible = self.is_ui_visible();
        let animate_now = ui_visible && self.should_animate();
        let ease_overview = animate_now && self.page == StudioPage::Overview;
        let ease_hardware = animate_now && self.page == StudioPage::Hardware;
        let now_ease = Instant::now();
        let dt_ease = now_ease
            .duration_since(self.metric_anim_last)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.metric_anim_last = now_ease;
        let ease_k = 1.0 - (-dt_ease / 0.052).exp();
        let mut anim_needs_frame = false;
        let ease_step = |cur: &mut f32, target: f32, anim_on: bool, need_next: &mut bool| {
            if !anim_on || !target.is_finite() || !cur.is_finite() {
                *cur = target;
            } else {
                let diff = target - *cur;
                if diff.abs() <= 0.15 {
                    *cur = target;
                } else {
                    *cur += diff * ease_k;
                    *need_next = true;
                }
            }
        };
        ease_step(
            &mut self.display_cpu,
            if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_CPU) != 0 {
                latest_for_ease.cpu_pct
            } else {
                f32::NAN
            },
            ease_overview,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_ram,
            ram_target,
            ease_overview,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_gpu,
            if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_GPU) != 0 {
                latest_for_ease.gpu_pct
            } else {
                f32::NAN
            },
            ease_overview,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_cpu_temp,
            if latest_for_ease.cpu_temp_c > 0.0 {
                latest_for_ease.cpu_temp_c
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_gpu_temp,
            if latest_for_ease.gpu_temp_c > 0.0 {
                latest_for_ease.gpu_temp_c
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_soc_temp,
            if latest_for_ease.soc_temp_c > 0.0 {
                latest_for_ease.soc_temp_c
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_board_temp,
            if latest_for_ease.board_temp_c > 0.0 {
                latest_for_ease.board_temp_c
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_bat_temp,
            if latest_for_ease.battery_temp_c > 0.0 {
                latest_for_ease.battery_temp_c
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        ease_step(
            &mut self.display_bat_health,
            if (latest_for_ease.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0 {
                latest_for_ease.battery_health_pct
            } else {
                0.0
            },
            ease_hardware,
            &mut anim_needs_frame,
        );
        if anim_needs_frame && !self.metric_animating {
            self.metric_animating = true;
            let view = cx.entity().clone();
            window.on_next_frame(move |_, cx| {
                view.update(cx, |this, cx| {
                    this.metric_animating = false;
                    cx.notify();
                });
            });
        }
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        self.kick_sidebar_anim(window, cx);
        let animate_motion = self.should_animate();
        let now = Instant::now();
        let dt = now
            .duration_since(self.motion_at)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.motion_at = now;
        let (subtab, metric) = match self.page {
            StudioPage::Activity => (self.activity_mode as usize, 0),
            StudioPage::Designer => (self.pill_studio_tab, 0),
            StudioPage::Settings => (self.settings_section as usize, 0),
            StudioPage::Guide => (self.guide_section as usize, 0),
            StudioPage::History => (self.hist_scale as usize, self.hist_metric as u8),
            StudioPage::ScreenTime => (self.st_scale as usize, self.st_chart_mode as u8),
            _ => (0, 0),
        };
        let panel = (self.page as u8, subtab, metric);
        if self
            .motion_panel
            .replace(panel)
            .is_some_and(|previous| previous != panel)
        {
            self.panel_entered = now;
        }
        let panel_progress = if animate_motion {
            (now.duration_since(self.panel_entered).as_secs_f32() / 0.17).min(1.0)
        } else {
            1.0
        };
        let panel_opacity = 1.0 - 0.38 * (1.0 - panel_progress).powi(3);
        let toast_target =
            if let Some(msg) = self.status_toast.as_ref().filter(|_| !self.palette_open) {
                self.visible_toast = Some((msg.clone(), self.status_is_err));
                1.0
            } else {
                0.0
            };
        if animate_motion {
            self.toast_reveal += (toast_target - self.toast_reveal) * (1.0 - (-dt / 0.046).exp());
        }
        let toast_moving = animate_motion && (toast_target - self.toast_reveal).abs() > 0.012;
        if !toast_moving {
            self.toast_reveal = toast_target;
        }
        if self.toast_reveal == 0.0 {
            self.visible_toast = None;
        }
        if (toast_moving || panel_progress < 1.0) && ui_visible {
            let view = cx.entity().clone();
            window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
        }
        let compact_sidebar = self.sidebar_collapsed;
        let text_scale = pages::text_scale(cx);
        let content_width =
            (vw - studio_sidebar_width(self.sidebar_t, text_scale)).min(STUDIO_CONTENT_MAX);
        if self.page == StudioPage::Activity && !self.sidebar_animating {
            let (pad, _) = page_spacing(content_width);
            let table_inner_w = (content_width - f32::from(pad) * 2.0 - 18.0).max(520.0);
            if (self.activity_table.read(cx).delegate().viewport_w - table_inner_w).abs() >= 2.0 {
                self.activity_table.update(cx, |t, cx| {
                    if t.delegate_mut().set_viewport_width(table_inner_w) {
                        t.refresh(cx);
                    }
                });
            }
        }
        let dither = self.dither_tex.clone();
        let ambient_accent = cx.theme().primary;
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
        let fresh = self.snap.is_fresh();
        let view_pal = cx.entity().clone();
        let view_close = cx.entity().clone();

        let telemetry_nav: Vec<_> = [
            (StudioPage::Overview, "Live Monitor", IconName::Activity),
            (StudioPage::Activity, "Apps & Processes", IconName::Layers),
            (StudioPage::Hardware, "System & Health", IconName::Cpu),
            (StudioPage::History, "Usage History", IconName::CalendarDays),
            (StudioPage::ScreenTime, "Screen Time", IconName::Monitor),
            (StudioPage::Diagnostics, "Network & Ping", IconName::Network),
        ]
        .into_iter()
        .filter(|(pg, _, _)| {
            !self.cfg.studio_basic_mode
                || matches!(
                    pg,
                    StudioPage::Overview
                        | StudioPage::Activity
                        | StudioPage::Hardware
                        | StudioPage::History
                        | StudioPage::ScreenTime
                )
                || self.page == *pg
        })
        .collect();
        let studio_nav: Vec<_> = [
            (StudioPage::Designer, "Pill Studio", IconName::Palette),
            (StudioPage::Settings, "Preferences", IconName::Settings),
            (StudioPage::Guide, "Visual Guide", IconName::FileText),
        ]
        .into_iter()
        .filter(|(pg, _, _)| {
            !self.cfg.studio_basic_mode
                || matches!(
                    pg,
                    StudioPage::Designer | StudioPage::Settings | StudioPage::Guide
                )
                || self.page == *pg
        })
        .collect();

        let page_title = match self.page {
            StudioPage::Overview => "Live Monitor",
            StudioPage::Activity => "Apps & Processes",
            StudioPage::Hardware => "System & Health",
            StudioPage::History => "Usage History",
            StudioPage::ScreenTime => "Screen Time",
            StudioPage::Diagnostics => "Network & Ping",
            StudioPage::Designer => "Pill Studio",
            StudioPage::Settings => "Preferences",
            StudioPage::Guide => "Visual Guide & Docs",
        };
        let status_label = if self.snap.iface_name.is_empty() || vw < 680.0 {
            if fresh {
                "Live".into()
            } else {
                "Standby".into()
            }
        } else {
            format!(
                "{} · {}",
                if fresh { "Live" } else { "Standby" },
                self.snap.iface_name
            )
        };
        let hdr_quota = self
            .quota_usage
            .iter()
            .max_by(|a, b| a.fraction().total_cmp(&b.fraction()))
            .filter(|u| u.fraction() >= 0.75);
        let hdr_today = if fresh {
            Some(format::bytes_with_unit(
                self.snap.today_rx + self.snap.today_tx,
                self.cfg.limits.decimal_gb,
            ))
        } else {
            None
        };

        let root_el = v_flex()
            .id("studio-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.palette_open
                    && this.pending_kill.is_some()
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
                if this.palette_open
                    && (this.pending_kill.is_some() || this.pending_service_action.is_some())
                    && ev.keystroke.key == "escape"
                {
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.restore_modal.is_some()
                    && ev.keystroke.key == "backspace"
                    && !this.restore_modal_pass.focus_handle(cx).is_focused(window)
                {
                    this.restore_modal = None;
                    this.pending_root_focus = true;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.palette_open && this.palette_inspect.is_some() && ev.keystroke.key == "backspace" {
                    if this.pending_kill.is_some() {
                        this.pending_kill = None;
                    } else if this.pending_service_action.is_some() {
                        this.pending_service_action = None;
                    } else {
                        this.palette_inspect = None;
                        this.pending_palette_focus = true;
                    }
                    cx.notify();
                    return;
                }
                if let Some((_, needs_pass, _)) = &this.restore_modal {
                    if ev.keystroke.key == "tab" && !ev.keystroke.modifiers.control {
                        let in_pass = this.restore_modal_pass.focus_handle(cx).is_focused(window);
                        let in_dialog = this.restore_modal_focus.contains_focused(window, cx);
                        if *needs_pass && !in_dialog {
                            window.focus(&this.restore_modal_pass.focus_handle(cx), cx);
                            cx.stop_propagation();
                            return;
                        } else if !in_dialog && !in_pass {
                            window.focus(&this.restore_modal_focus, cx);
                            cx.stop_propagation();
                            return;
                        }
                    }
                }
                if let Some((_, needs_pass, _)) = &this.restore_modal {
                    if ev.keystroke.key == "tab" && !ev.keystroke.modifiers.control {
                        let in_pass = this.restore_modal_pass.focus_handle(cx).is_focused(window);
                        let in_dialog = this.restore_modal_focus.contains_focused(window, cx);
                        if *needs_pass && !in_dialog {
                            window.focus(&this.restore_modal_pass.focus_handle(cx), cx);
                            cx.stop_propagation();
                            return;
                        } else if !in_dialog && !in_pass {
                            window.focus(&this.restore_modal_focus, cx);
                            cx.stop_propagation();
                            return;
                        }
                    }
                }
                if this.tour_open
                    && !this.palette_open
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                {
                    let total = crate::pages::guide::TOUR_STEPS.len();
                    match ev.keystroke.key.as_str() {
                        "right" | "enter" => {
                            if this.tour_step + 1 >= total {
                                this.finish_tour(false, cx);
                            } else {
                                this.go_tour_step(this.tour_step + 1, cx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        "left" => {
                            if this.tour_step > 0 {
                                this.go_tour_step(this.tour_step - 1, cx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        "tab" => {
                            cx.stop_propagation();
                            return;
                        }
                        _ => {}
                    }
                }
                let mods = &ev.keystroke.modifiers;
                if ev.keystroke.key == "space"
                    && !mods.control
                    && !mods.alt
                    && !mods.platform
                    && !mods.shift
                {
                    let typing = this.palette_open
                        || this.restore_modal.is_some()
                        || this.activity_search.focus_handle(cx).is_focused(window)
                        || this.socket_search.focus_handle(cx).is_focused(window)
                        || this.ping_input.focus_handle(cx).is_focused(window)
                        || this.trace_input.focus_handle(cx).is_focused(window)
                        || this.custom_accent_hex.focus_handle(cx).is_focused(window)
                        || this.custom_secondary_hex.focus_handle(cx).is_focused(window)
                        || this.custom_surface_hex.focus_handle(cx).is_focused(window);
                    let focus_ok = window.focused(cx).is_none_or(|h| {
                        h == this.root_focus || h == this.activity_table.focus_handle(cx)
                    });
                    if !typing && focus_ok {
                        match this.page {
                            StudioPage::Overview => this.toggle_live_pause(cx),
                            StudioPage::Activity => this.toggle_activity_pause(cx),
                            _ => {}
                        }
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &QuitStudio, window, cx| {
                this.capture_window_bounds(window);
                this.persist_studio_ui_prefs();
                if !this.cfg.keep_background_on_close {
                    if this.quitting {
                        return;
                    }
                    this.quitting = true;
                    this.status_is_err = false;
                    this.status_toast = Some("Stopping OmniMeter...".into());
                    cx.notify();
                    crate::begin_shutdown_and_quit(cx);
                } else {
                    cx.quit();
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePalette, _, cx| {
                this.toggle_palette(cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab1, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Overview, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab2, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Activity, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab3, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Hardware, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab4, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::History, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab5, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Diagnostics, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab6, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Designer, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab7, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Settings, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab8, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::ScreenTime, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchTab9, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                this.nav_return = None;
                this.navigate_to_page(StudioPage::Guide, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenGuide, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                if this.tour_open {
                    this.finish_tour(true, cx);
                } else {
                    this.nav_return = None;
                    this.navigate_to_page(StudioPage::Guide, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                if this.palette_open { this.close_palette(cx); }
                match this.page {
                    StudioPage::Diagnostics => {
                        this.pending_search_focus = Some(StudioPage::Diagnostics);
                    }
                    StudioPage::Settings => {
                        this.pending_search_focus = Some(StudioPage::Settings);
                    }
                    _ => {
                        if this.page != StudioPage::Activity {
                            this.navigate_to_page(StudioPage::Activity, cx);
                        }
                        this.pending_search_focus = Some(StudioPage::Activity);
                    }
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseHud, window, cx| {
                if this.restore_modal.is_some() {
                    this.restore_modal = None;
                    this.pending_root_focus = true;
                    cx.notify();
                } else if this.pending_kill.is_some() || this.pending_service_action.is_some() {
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    cx.notify();
                } else if this.palette_open {
                    if this.palette_inspect.is_some() {
                        this.palette_inspect = None;
                        this.pending_palette_focus = true;
                        cx.notify();
                    } else {
                        this.close_palette(cx);
                    }
                } else if this.tour_open {
                    this.finish_tour(false, cx);
                } else if this.confirm_clear_history
                    || this.confirm_clear_context_history
                    || this.confirm_reset_defaults
                    || this.confirm_clear_alerts
                    || this.confirm_reset_db_dir
                    || this.confirm_clear_srum
                {
                    this.confirm_clear_history = false;
                    this.confirm_clear_context_history = false;
                    this.confirm_reset_defaults = false;
                    this.confirm_clear_alerts = false;
                    this.confirm_reset_db_dir = false;
                    this.confirm_clear_srum = false;
                    cx.notify();
                } else if this.page == StudioPage::Activity
                    && (this.selected_pid.is_some()
                        || this.selected_service.is_some()
                        || this.selected_app_group.is_some()
                        || this.pending_kill.is_some()
                        || this.pending_service_action.is_some())
                {
                    this.selected_pid = None;
                    this.selected_proc_snapshot = None;
                    this.selected_proc_exited = false;
                    this.selected_service = None;
                    this.selected_app_group = None;
                    this.pending_kill = None;
                    this.pending_service_action = None;
                    this.activity_table.update(cx, |t, cx| t.clear_selection(cx));
                    cx.notify();
                } else if this.page == StudioPage::Diagnostics
                    && (this.diag_focus_ix.is_some() || this.selected_socket.is_some())
                {
                    if this.diag_focus_ix.is_some() {
                        this.diag_focus_ix = None;
                    } else {
                        this.selected_socket = None;
                    }
                    cx.notify();
                } else if this.page == StudioPage::Overview
                    && (this.live_focus_ix.is_some()
                        || this.pinned_spike.is_some()
                        || this.live_scrub_range.is_some())
                {
                    this.live_focus_ix = None;
                    this.live_crosshair_ix = None;
                    this.pinned_spike = None;
                    this.live_scrub_range = None;
                    cx.notify();
                } else if this.page == StudioPage::History
                    && (this.hist_app_focus_bar.is_some()
                        || this.hist_focus_bar.is_some()
                        || this.hist_pinned_hour.is_some()
                        || this.hist_selected_app.is_some()
                        || this.hist_category_filter.is_some()
                        || this.hist_custom_category_filter.is_some())
                {
                    if this.hist_app_focus_bar.is_some() {
                        this.hist_app_focus_bar = None;
                    } else if this.hist_focus_bar.is_some() {
                        this.hist_focus_bar = None;
                    } else if this.hist_pinned_hour.is_some() {
                        this.hist_pinned_hour = None;
                        this.hist_hour_apps.clear();
                    } else {
                        this.hist_selected_app = None;
                        this.hist_app_series.clear();
                        this.hist_category_filter = None;
                        this.hist_custom_category_filter = None;
                    }
                    cx.notify();
                } else if this.page == StudioPage::ScreenTime
                    && (this.st_focus_bar.is_some()
                        || this.st_pinned_hour.is_some()
                        || this.st_selected_app.is_some()
                        || this.st_selected_context.is_some()
                        || this.st_ctx_app_filter.is_some()
                        || this.st_category_filter.is_some()
                        || this.st_custom_category_filter.is_some())
                {
                    if this.st_focus_bar.is_some() {
                        this.st_focus_bar = None;
                    } else if this.st_pinned_hour.is_some() {
                        this.st_pinned_hour = None;
                        this.st_hour_apps.clear();
                        this.st_hour_contexts.clear();
                    } else {
                        this.st_selected_app = None;
                        this.st_selected_context = None;
                        this.st_ctx_app_filter = None;
                        this.st_category_filter = None;
                        this.st_custom_category_filter = None;
                        this.st_app_series.clear();
                    }
                    cx.notify();
                } else if this.page == StudioPage::Settings
                    && !this.settings_search_input.read(cx).value().is_empty()
                {
                    this.settings_search_input
                        .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    window.focus(&this.root_focus, cx);
                    cx.notify();
                } else if this.page == StudioPage::Activity && !this.activity_search.read(cx).value().is_empty() {
                    this.activity_search.update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    this.activity_table.update(cx, |t, cx| {
                        if t.delegate_mut().set_filter(String::new()) {
                            t.refresh(cx);
                        } else {
                            cx.notify();
                        }
                    });
                    window.focus(&this.root_focus, cx);
                    cx.notify();
                } else if this.page == StudioPage::Diagnostics && !this.socket_search.read(cx).value().is_empty() {
                    this.socket_search.update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    window.focus(&this.root_focus, cx);
                    cx.notify();
                }
            }))
            // Responsive TitleBar (Wordmark + Breadcrumb + Clickable Live Telemetry pills + Command Palette trigger)
            .child(
                TitleBar::new()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .gap_2()
                            .items_center()
                            .h_full()
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .pl_1()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child("OmniMeter"),
                                    ),
                            )
                            .when(vw >= 480.0, |bar| {
                                bar.child(
                                    div()
                                        .w(px(1.))
                                        .h(px(12.))
                                        .bg(cx.theme().border.opacity(0.75))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_medium()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(page_title),
                                )
                            })
                            .when(vw >= 420.0, |bar| {
                                let net_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                let hover_bg = cx.theme().secondary_hover;
                                bar.child(
                                    h_flex()
                                        .id("hdr-net-status")
                                        .role(Role::Button)
                                        .focusable()
                                        .tab_stop(true)
                                        .focus_visible({
                                            let ring = cx.theme().ring;
                                            move |s| s.border_color(ring)
                                        })
                                        .aria_label(format!("{status_label}. Open Network & Ping"))
                                        .flex_shrink_0()
                                        .h(px(20.))
                                        .px_2()
                                        .gap_1p5()
                                        .items_center()
                                        .rounded_full()
                                        .bg(cx.theme().secondary.opacity(0.55))
                                        .border_1()
                                        .border_color(cx.theme().border.opacity(0.55))
                                        .hover(move |s| {
                                            s.bg(hover_bg)
                                                .border_color(net_col.opacity(0.55))
                                        })
                                        .cursor_pointer()
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Click to inspect Network & Ping").build(window, cx)
                                        })
                                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        })
                                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                this.navigate_to_page(StudioPage::Diagnostics, cx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate_to_page(StudioPage::Diagnostics, cx);
                                            cx.notify();
                                        }))
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(net_col))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_medium()
                                                .text_color(cx.theme().foreground)
                                                .child(status_label),
                                        ),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .mr_2()
                            .gap_1p5()
                            .items_center()
                            .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .when(vw >= 1040.0 && (hdr_quota.is_some() || hdr_today.is_some()), |mut bar| {
                                if let Some(q) = hdr_quota {
                                    let pct = (q.fraction() * 100.0).clamp(0.0, 999.0);
                                    let q_col = if pct >= 95.0 { cx.theme().red } else { cx.theme().yellow };
                                    bar = bar.child(
                                        h_flex()
                                            .id("hdr-quota-pill")
                                            .h(px(22.))
                                            .px_2()
                                            .gap_1()
                                            .items_center()
                                            .rounded_md()
                                            .bg(q_col.opacity(0.14))
                                            .border_1()
                                            .border_color(q_col.opacity(0.45))
                                            .hover(move |s| s.bg(q_col.opacity(0.22)))
                                            .cursor_pointer()
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Data quota warning · Click for Data limits")
                                                    .build(window, cx)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_section = pages::SettingsSection::Quotas;
                                                this.navigate_to_page(StudioPage::Settings, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_features(tabular_nums())
                                                    .font_semibold()
                                                    .text_color(q_col)
                                                    .child(format!("Quota {pct:.0}%")),
                                            ),
                                    );
                                }
                                if !self.cfg.studio_basic_mode {
                                    if let Some(today) = hdr_today {
                                        bar = bar.child(
                                            h_flex()
                                                .id("hdr-today-pill")
                                                .role(Role::Button)
                                                .focusable()
                                                .tab_stop(true)
                                                .focus_visible({
                                                    let ring = cx.theme().ring;
                                                    move |s| s.border_color(ring)
                                                })
                                                .aria_label(format!("Today {today}. Open Usage History"))
                                                .h(px(22.))
                                                .px_2()
                                                .items_center()
                                                .rounded_md()
                                                .bg(cx.theme().secondary.opacity(0.45))
                                                .border_1()
                                                .border_color(cx.theme().border.opacity(0.55))
                                                .hover(|s| s.bg(cx.theme().secondary_hover))
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    Tooltip::new("Today's cumulative transfer · Click for Usage History")
                                                        .build(window, cx)
                                                })
                                                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                                    if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                        this.navigate_to_page(StudioPage::History, cx);
                                                        cx.stop_propagation();
                                                        cx.notify();
                                                    }
                                                }))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.navigate_to_page(StudioPage::History, cx);
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .font_features(tabular_nums())
                                                        .font_medium()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(format!("Today {today}")),
                                                ),
                                        );
                                    }
                                    if fresh && (self.snap.screen.focus_active || self.snap.screen.today_secs > 0) {
                                        let (screen_lbl, screen_col) = if self.snap.screen.focus_active {
                                            (
                                                format!("Focus {}", format::countdown_secs(self.snap.screen.focus_remaining_secs)),
                                                cx.theme().green,
                                            )
                                        } else {
                                            (
                                                format!("Screen {}", format::duration_compact(self.snap.screen.today_secs)),
                                                cx.theme().muted_foreground,
                                            )
                                        };
                                        bar = bar.child(
                                            h_flex()
                                                .id("hdr-screen-pill")
                                                .role(Role::Button)
                                                .focusable()
                                                .tab_stop(true)
                                                .focus_visible({
                                                    let ring = cx.theme().ring;
                                                    move |s| s.border_color(ring)
                                                })
                                                .aria_label(format!("{screen_lbl}. Open Screen Time"))
                                                .min_h(px(22.))
                                                .px_2()
                                                .items_center()
                                                .rounded_md()
                                                .bg(cx.theme().secondary.opacity(0.45))
                                                .border_1()
                                                .border_color(cx.theme().border.opacity(0.55))
                                                .hover(|s| s.bg(cx.theme().secondary_hover))
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    Tooltip::new("Today's active Screen Time & Focus · Click for Screen Time")
                                                        .build(window, cx)
                                                })
                                                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                                    if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                        this.navigate_to_page(StudioPage::ScreenTime, cx);
                                                        cx.stop_propagation();
                                                        cx.notify();
                                                    }
                                                }))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.navigate_to_page(StudioPage::ScreenTime, cx);
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .font_features(tabular_nums())
                                                        .font_medium()
                                                        .text_color(screen_col)
                                                        .child(screen_lbl),
                                                ),
                                        );
                                    }
                                }
                                bar
                            })
                            .when(vw >= 720.0, |bar| {
                                let is_basic = self.cfg.studio_basic_mode;
                                bar.child(
                                    Button::new("hdr-density-toggle")
                                        .ghost()
                                        .xsmall()
                                        .label(if is_basic { "Simple" } else { "Pro" })
                                        .accessibility_label("Toggle Simple or Pro Studio view")
                                        .tooltip("Switch between Simple everyday mode and Pro diagnostics mode")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.studio_basic_mode = !this.cfg.studio_basic_mode;
                                            if this.cfg.studio_basic_mode
                                                && this.activity_mode == ActivityTabMode::AllProcesses
                                            {
                                                this.activity_mode = ActivityTabMode::ByApp;
                                                this.activity_table.update(cx, |t, cx| {
                                                    t.delegate_mut().set_mode(ActivityTabMode::ByApp);
                                                    t.refresh(cx);
                                                });
                                            }
                                            this.save_and_apply(window, cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("hdr-guide")
                                    .ghost()
                                    .map(|b| if text_scale >= 1.25 { b.xsmall() } else { b.small() })
                                    .icon(IconName::Info)
                                    .accessibility_label("Visual Guide and Tour (F1)")
                                    .tooltip("Visual Guide & Interactive Tour (F1)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.page == StudioPage::Guide && !this.tour_open {
                                            this.start_tour(cx);
                                        } else {
                                            this.nav_return = None;
                                            this.navigate_to_page(StudioPage::Guide, cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("hdr-hud")
                                    .outline()
                                    .map(|b| if text_scale >= 1.25 { b.xsmall() } else { b.small() })
                                    .icon(IconName::Search)
                                    .accessibility_label("Open Command Palette (Ctrl+K)")
                                    .when(vw >= 540.0 * text_scale.clamp(1.0, 1.5), |b| {
                                        b.child(Kbd::new(Keystroke::parse("ctrl-k").unwrap()))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_palette(cx))),
                            ),
                    ),
            )
            // Main Split Workspace: Centered Icon-Rail Sidebar (with integrated collapse control) + Scroll Viewport
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child({
                        let t = self.sidebar_t;
                        let sidebar_w = studio_sidebar_width(t, text_scale);
                        let label_alpha = ((t - 0.22) / 0.78).clamp(0.0, 1.0);
                        let collapsed_pill_alpha = (1.0 - t * 1.35).clamp(0.0, 1.0);
                        let show_labels = t > 0.16;
                        // Keep navigation rows at a fixed comfortable rhythm regardless of window height;
                        // on shorter windows the nav rail scrolls independently behind the z-layered footer dock.
                        let rail = sidebar_rail_layout(
                            text_scale,
                            t,
                            self.page != StudioPage::Overview,
                        );
                        let nav_item_h = if vh < 660.0 { (rail.item_h - 4.0).max(28.0) } else { rail.item_h };
                        let nav_hdr_h = if vh < 660.0 { (rail.hdr_h - 2.0).max(16.0) } else { rail.hdr_h };
                        let nav_gap = if vh < 660.0 { 3.0 } else { rail.gap };
                        let nav_py = if vh < 660.0 { 6.0 } else { rail.py };
                        let nav_div_py = if vh < 660.0 { 4.0 } else { rail.div_py };
                        let compact_footer = vh < 580.0;
                        let render_group = |title: &'static str,
                                            items: Vec<(StudioPage, &'static str, IconName)>,
                                            cx: &mut Context<Self>| {
                            v_flex()
                                .w_full()
                                .gap(px(nav_gap))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .h(px(nav_hdr_h))
                                        .items_center()
                                        .when(show_labels, |h| {
                                            h.px(px(10.)).child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_medium()
                                                    .text_color(cx.theme().muted_foreground.opacity(label_alpha))
                                                    .whitespace_nowrap()
                                                    .overflow_hidden()
                                                    .child(title),
                                            )
                                        })
                                        .when(!show_labels, |h| {
                                            h.justify_center().child(
                                                div()
                                                    .w(px(20.))
                                                    .h(px(1.))
                                                    .rounded_full()
                                                    .bg(cx.theme().border.opacity(0.55)),
                                            )
                                        }),
                                )
                                .children(items.into_iter().map(|(pg, label, icon)| {
                                    let active = self.page == pg;
                                    let row_bg = if active {
                                        cx.theme().primary.opacity(0.16)
                                    } else {
                                        cx.theme().secondary.opacity(0.48 * collapsed_pill_alpha)
                                    };
                                    let row_border = if active {
                                        cx.theme().primary.opacity(0.45)
                                    } else {
                                        cx.theme().border.opacity(0.42 * collapsed_pill_alpha)
                                    };
                                    let hover_bg = if active {
                                        cx.theme().primary.opacity(0.22)
                                    } else {
                                        cx.theme().secondary_hover
                                    };
                                    let hover_border = if active {
                                        cx.theme().primary.opacity(0.60)
                                    } else {
                                        cx.theme().border.opacity(0.70)
                                    };
                                    let icon_col = if active {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    };
                                    let text_col = if active {
                                        cx.theme().foreground.opacity(label_alpha)
                                    } else {
                                        cx.theme().muted_foreground.opacity(label_alpha)
                                    };
                                    h_flex()
                                        .id(("omni-nav-item", pg as usize))
                                        .role(Role::TreeItem)
                                        .aria_label(label)
                                        .aria_selected(active)
                                        .aria_keyshortcuts(pages::page_shortcut_label(pg))
                                        .focusable()
                                        .tab_stop(true)
                                        .focus_visible({
                                            let ring = cx.theme().ring;
                                            move |style| style.border_color(ring)
                                        })
                                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                                this.nav_return = None;
                                                this.navigate_to_page(pg, cx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }))
                                        .cursor_pointer()
                                        .w_full()
                                        .h(px(nav_item_h))
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(row_border)
                                        .bg(row_bg)
                                        .overflow_hidden()
                                        .items_center()
                                        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
                                        .when(compact_sidebar, |el| {
                                            el.tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.nav_return = None;
                                            this.navigate_to_page(pg, cx);
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .relative()
                                                .w(px(38.))
                                                .h_full()
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(active, |slot| {
                                                    slot.child(
                                                        div()
                                                            .absolute()
                                                            .left(px(0.))
                                                            .w(px(3.))
                                                            .h(px(16.))
                                                            .rounded_full()
                                                            .bg(cx.theme().primary),
                                                    )
                                                })
                                                .child(Icon::new(icon).size(px(16.)).text_color(icon_col)),
                                        )
                                        .when(show_labels, |row| {
                                            row.child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .pr(px(10.))
                                                    .text_sm()
                                                    .when(active, |d| d.font_semibold())
                                                    .when(!active, |d| d.font_medium())
                                                    .text_color(text_col)
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .child(label),
                                            )
                                        })
                                }))
                        };

                        v_flex()
                            .id("omni-nav")
                            .relative()
                            .w(px(sidebar_w))
                            .flex_shrink_0()
                            .h_full()
                            .overflow_hidden()
                            .bg(cx.theme().sidebar)
                            .border_r_1()
                            .border_color(cx.theme().sidebar_border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(12.))
                                    .pt(px(nav_py))
                                    .pb(px(6.))
                                    .flex_shrink_0()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .h(px(36.))
                                            .items_center()
                                            .justify_between()
                                            .overflow_hidden()
                                            .when(show_labels, |h| {
                                                h.child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .pl(px(10.))
                                                        .text_size(px(11.))
                                                        .font_semibold()
                                                        .text_color(cx.theme().muted_foreground.opacity(label_alpha))
                                                        .whitespace_nowrap()
                                                        .truncate()
                                                        .child("WORKSPACE"),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .when(!show_labels, |d| d.w(px(40.)))
                                                    .when(show_labels, |d| d.w(px(32.)))
                                                    .h(px(32.))
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        SidebarToggleButton::new()
                                                            .collapsed(compact_sidebar)
                                                            .accessibility_label(if compact_sidebar {
                                                                "Expand navigation sidebar"
                                                            } else {
                                                                "Collapse navigation sidebar"
                                                            })
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.sidebar_collapsed = !this.sidebar_collapsed;
                                                                this.cfg.studio_sidebar_collapsed = this.sidebar_collapsed;
                                                                this.persist_studio_ui_prefs();
                                                                cx.notify();
                                                            })),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .id("omni-nav-scroll")
                                    .w_full()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .restrict_scroll_to_axis()
                                    .on_scroll(|_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .px(px(12.))
                                            .pb(px(nav_py))
                                            .child(render_group("Monitoring", telemetry_nav.to_vec(), cx))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .px(px(10.))
                                                    .py(px(nav_div_py))
                                                    .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.45))),
                                            )
                                            .child(render_group("Studio", studio_nav.to_vec(), cx)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .id("omni-rail-footer")
                                    .flex_shrink_0()
                                    .w_full()
                                    .px(px(12.))
                                    .pt(px(if compact_footer { 6.0 } else { nav_div_py + 2.0 }))
                                    .pb(px(if compact_footer { 8.0 } else { nav_py }))
                                    .bg(cx.theme().sidebar)
                                    .border_t_1()
                                    .border_color(cx.theme().border.opacity(0.55))
                                    .on_scroll(|_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(if t < 0.72 {
                                        let orb_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                        div()
                                            .id("rail-status-orb")
                                            .role(Role::Button)
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible({
                                                let ring = cx.theme().ring;
                                                move |s| s.border_color(ring)
                                            })
                                            .aria_label(if fresh {
                                                "Telemetry live. Open Network & Ping"
                                            } else {
                                                "Telemetry in standby. Open Network & Ping"
                                            })
                                            .opacity(((0.72 - t) / 0.22).clamp(0.0, 1.0))
                                            .flex_shrink_0()
                                            .w(px(40.))
                                            .h(px(36.))
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(orb_col.opacity(0.35))
                                    .bg(cx.theme().secondary.opacity(0.48))
                                    .hover(|s| s.bg(cx.theme().secondary_hover).border_color(orb_col.opacity(0.65)))
                                    .cursor_pointer()
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(if fresh { "Live Sync · Click for Network & Ping" } else { "Standby · Click for Network & Ping" }).build(window, cx)
                                    })
                                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                        if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                            this.navigate_to_page(StudioPage::Diagnostics, cx);
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    }))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_to_page(StudioPage::Diagnostics, cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(18.))
                                            .h(px(18.))
                                            .flex_shrink_0()
                                            .rounded_full()
                                            .bg(orb_col.opacity(0.22))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(px(8.))
                                                    .flex_shrink_0()
                                                    .rounded_full()
                                                    .bg(orb_col),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                let sync_col = if fresh { cx.theme().green } else { cx.theme().yellow };
                                let card_alpha = ((t - 0.72) / 0.28).clamp(0.0, 1.0);
                                v_flex()
                                    .w_full()
                                    .when(compact_footer, |d| d.p_1p5().gap_1())
                                    .when(!compact_footer, |d| d.p_2p5().gap_2())
                                    .rounded_xl()
                                    .opacity(card_alpha)
                                    .bg(cx.theme().muted)
                                    .border_1()
                                    .border_color(cx.theme().border.opacity(0.75 * card_alpha))
                                    .child(
                                        h_flex()
                                            .id("rail-diag-btn")
                                            .role(Role::Button)
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible({
                                                let ring = cx.theme().ring;
                                                move |s| s.border_1().border_color(ring)
                                            })
                                            .aria_label(if fresh {
                                                "Live telemetry. Open Network & Ping"
                                            } else {
                                                "Standby. Open Network & Ping"
                                            })
                                            .cursor_pointer()
                                            .rounded_md()
                                            .px_1()
                                            .py_0p5()
                                            .pb_1p5()
                                            .border_b_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Open Network & Ping").build(window, cx)
                                            })
                                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                                if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                    this.navigate_to_page(StudioPage::Diagnostics, cx);
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                }
                                            }))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::Diagnostics, cx);
                                                cx.notify();
                                            }))
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(sync_col))
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(if fresh { "Live telemetry" } else { "Standby" })),
                                            )
                                            .child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_md()
                                                    .bg(cx.theme().background.opacity(0.70))
                                                    .text_size(px(10.5))
                                                    .font_features(tabular_nums())
                                                    .font_medium()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child({
                                                        if !fresh {
                                                            "—".into()
                                                        } else {
                                                            match omnimeter_ipc::shm::TelemetrySample::recent_ping_for_target(&self.snap.samples, &self.cfg.ping_target, 2) {
                                                                Some((ms, 0)) => format::latency(ms),
                                                                Some((ms, missed)) => format!("{} · {missed}m", format::latency(ms)),
                                                                None => "—".into(),
                                                            }
                                                        }
                                                    }),
                                            ),
                                    )
                                    .when(self.page != StudioPage::Overview && !compact_footer, |card| {
                                        card.child(
                                            h_flex()
                                                .w_full()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .gap_0p5()
                                                        .child(div().text_size(px(9.5)).font_medium().text_color(cx.theme().muted_foreground).child("DOWN"))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_features(tabular_nums())
                                                                .font_semibold()
                                                                .text_color(cx.theme().chart_1)
                                                                .truncate()
                                                                .child(rate(0)),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .items_end()
                                                        .gap_0p5()
                                                        .child(div().text_size(px(9.5)).font_medium().text_color(cx.theme().muted_foreground).child("UP"))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_features(tabular_nums())
                                                                .font_semibold()
                                                                .text_color(cx.theme().chart_2)
                                                                .truncate()
                                                                .child(rate(1)),
                                                        ),
                                                ),
                                        )
                                    })
                                    .child(
                                        h_flex()
                                            .id("rail-hist-btn")
                                            .role(Role::Button)
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible({
                                                let ring = cx.theme().ring;
                                                move |s| s.border_1().border_color(ring)
                                            })
                                            .aria_label("Open Usage History")
                                            .cursor_pointer()
                                            .rounded_md()
                                            .px_1()
                                            .py_0p5()
                                            .pt_1p5()
                                            .border_t_1()
                                            .border_color(cx.theme().border.opacity(0.55))
                                            .hover(|s| s.bg(cx.theme().secondary_hover))
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Open Usage History").build(window, cx)
                                            })
                                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                                if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                    this.navigate_to_page(StudioPage::History, cx);
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                }
                                            }))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to_page(StudioPage::History, cx);
                                                cx.notify();
                                            }))
                                            .justify_between()
                                            .gap_1p5()
                                            .text_size(px(10.5))
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(div().truncate().child(if fresh { format!("Day {}", format::bytes_with_unit(self.snap.today_rx + self.snap.today_tx, self.cfg.limits.decimal_gb)) } else { "Day —".into() }))
                                            .child(div().truncate().child(if fresh { format!("Mo {}", format::bytes_with_unit(self.snap.month_rx + self.snap.month_tx, self.cfg.limits.decimal_gb)) } else { "Mo —".into() })),
                                    )
                                    .into_any_element()
                            }),
                    )
                    })
                    .child(
                        div()
                            .id("studio-scroll-host")
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(self.cfg.dither_fx, |this| {
                                this.child(
                                    canvas(
                                        |_, _, _| {},
                                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                                            let tile = px(256.0);
                                            let mut y = bounds.origin.y;
                                            while y < bounds.origin.y + bounds.size.height {
                                                let mut x = bounds.origin.x;
                                                while x < bounds.origin.x + bounds.size.width {
                                                    let tb = Bounds::new(Point::new(x, y), size(tile, tile));
                                                    let _ = window.paint_image(bounds, tb, px(0.).into(), dither.clone(), 0, false);
                                                    x += tile;
                                                }
                                                y += tile;
                                            }
                                            shader_fx::paint_ambient_sheen(bounds, ambient_accent, window);
                                        },
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                            })
                            .map(|host| {
                                host.child(
                                    v_flex().size_full()
                                        .when_some(self.nav_return_banner(content_width, cx), |host, bar| host.child(bar))
                                        .when(self.page == StudioPage::History, |host| host.child(self.render_history_period_bar(content_width, cx)))
                                        .when(self.page == StudioPage::ScreenTime, |host| host.child(self.render_screen_period_bar(content_width, cx)))
                                        .child(div()
                                        .id("studio-scroll")
                                        .w_full().flex_1().min_h_0()
                                        .track_scroll(&self.scroll.handle)
                                        .overflow_y_scroll()
                                        .restrict_scroll_to_axis()
                                        .child(
                                            div()
                                                .w_full()
                                                .min_h_full()
                                                .opacity(panel_opacity)
                                                .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                                                    if this.should_animate() {
                                                        this.scroll.on_wheel(ev, window, cx, |s| &mut s.scroll);
                                                    }
                                                }))
                                                .map(|this| match self.page {
                                                    StudioPage::Overview if !fresh => this.child(
                                                        v_flex()
                                                            .w_full()
                                                            .min_h(px(460.))
                                                            .items_center()
                                                            .justify_center()
                                                            .p_6()
                                                            .child(
                                                                hairline_panel(cx)
                                                                    .p_6()
                                                                    .gap_4()
                                                                    .w_full()
                                                                    .max_w(px(520.))
                                                                    .items_start()
                                                                    .child(accent_icon(IconName::Activity, cx.theme().yellow, 42.0))
                                                                    .child(div().text_2xl().font_semibold().child(if self.snap.samples.is_empty() { "Waiting for telemetry" } else { "Telemetry interrupted" }))
                                                                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child("Studio will resume live readings when the agent publishes a sample."))
                                                                    .child(h_flex().gap_2().flex_wrap()
                                                                        .child(Button::new("offline-start").primary().small().label("Start agent")
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.launch_agent();
                                                                                cx.notify();
                                                                            })))
                                                                        .child(Button::new("offline-history").outline().small().label("View usage history")
                                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                                            this.navigate_to_page(StudioPage::History, cx);
                                                                            cx.notify();
                                                                        })))),
                                                            ),
                                                    ),
                                                    StudioPage::Overview => this.child(self.render_overview(content_width, cx)),
                                                    StudioPage::Activity => this.child(self.render_activity(content_width, vh, cx)),
                                                    StudioPage::Hardware => this.child(self.render_hardware(content_width, cx)),
                                                    StudioPage::History => this.child(self.render_history(content_width, cx)),
                                                    StudioPage::ScreenTime => this.child(self.render_screentime(content_width, cx)),
                                                    StudioPage::Diagnostics => this.child(self.render_diagnostics(content_width, cx)),
                                                    StudioPage::Designer => this.child(self.render_designer(content_width, cx)),
                                                    StudioPage::Settings => this.child(self.render_settings(content_width, cx)),
                                                    StudioPage::Guide => this.child(self.render_guide(content_width, cx)),
                                                }),
                                        ),
                                )
                                .child(
                                    div().absolute().inset_0().child(
                                        Scrollbar::new(&self.scroll.handle)
                                            .id("studio-scrollbar")
                                            .axis(ScrollbarAxis::Vertical)
                                            .viewport_from_layout(),
                                    ),
                                ))
                            }),
                    ),
            )
            // Interactive First-Run / Replayable Product Tour Card (floating bottom-right over light scrim)
            .when(self.tour_open && !self.palette_open, |root| {
                root.child(self.render_tour_overlay(vw, vh, cx))
            })
            // Verified Backup Restore Strategy & Passphrase Modal
            .when(self.restore_modal.is_some(), |root| {
                root.child(self.render_restore_modal(vw, cx))
            })
            // Global In-Window Command Palette Modal Overlay (Smooth fade/slide open & close; Ctrl+K, Esc, backdrop, or [X])
            .when(self.palette_open || self.palette_t > 0.01, |root| {
                let t = self.palette_t.clamp(0.0, 1.0);
                let ease = t * t * (3.0 - 2.0 * t);
                let (pref_w, pref_h) = self.cfg.palette_dimensions(true);
                let top_pad = if vh < 620.0 { 42.0 } else { 58.0 };
                let modal_w = pref_w.min((vw - 24.0).max(340.0)).max(340.0);
                let modal_h = pref_h.min((vh - top_pad - 12.0).max(280.0)).max(280.0);
                let view_insp = cx.entity().clone();
                let view_query = cx.entity().clone();
                root.child(
                    div()
                        .id("palette-backdrop")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .bg(cx.theme().background.opacity(0.68 * ease))
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(top_pad + 8.0 * (1.0 - ease)))
                        .child(
                            div()
                                .id("palette-dialog-box")
                                .w(px(modal_w))
                                .h(px(modal_h))
                                .opacity(ease.max(0.02))
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    if this.palette_open {
                                        this.close_palette(cx);
                                    }
                                }))
                                .child(build_palette_panel(
                                    PalettePanelData {
                                        cmd_state: &self.palette_cmd,
                                        snap: &self.snap,
                                        cfg: &self.cfg,
                                        app_groups: &self.app_groups,
                                        procs: &self.proc_snapshot,
                                        svcs: &self.svc_snapshot,
                                        inspect: self.palette_inspect.as_ref(),
                                        pending_kill: self.pending_kill.as_ref(),
                                        pending_service_action: self.pending_service_action.as_ref(),
                                        svc_ctrl_busy: self.svc_ctrl_busy,
                                        icon_cache: &self.icon_cache,
                                        status_msg: self.status_toast.as_deref(),
                                        status_is_err: self.status_is_err,
                                        list_max_h: (modal_h - 154.0).max(180.0),
                                    },
                                    move |act, window, cx| {
                                        view_pal.update(cx, |this, cx| this.handle_palette_confirm(act, window, cx));
                                    },
                                    Rc::new(move |cmd, window, cx| {
                                        view_insp.update(cx, |this, cx| this.handle_palette_inspect_cmd(cmd, window, cx));
                                    }),
                                    move |cx| {
                                        view_query.update(cx, |this, cx| {
                                            this.pending_kill = None;
                                            cx.notify();
                                        });
                                    },
                                    move |_, cx| {
                                        view_close.update(cx, |this, cx| this.close_palette(cx));
                                    },
                                    cx,
                                )),
                        ),
                )
            })
            .when(latest.storage_status != 0, |root| root.child(
                div().px_4().py_2().text_sm().text_color(cx.theme().red)
                    .child(if latest.storage_status == 2 {
                        "History storage unavailable. History recording is paused until space or access is restored."
                    } else if latest.storage_status == 3 {
                        "Some history records need recovery. New history is saving. See the .pending folder in the data directory."
                    } else {
                        "History writes are pending. OmniMeter is retrying storage."
                    })
            ))
            // Clean Status Notification Bar (suppressed while Command Palette modal shows its own inline banner)
            .when_some(self.visible_toast.clone(), |this, (msg, is_error)| {
                let accent_col = if is_error { cx.theme().red } else { cx.theme().green };
                let badge_icon = if is_error { IconName::TriangleAlert } else { IconName::Check };
                this.child(
                    div()
                        .when(self.toast_reveal < 0.99, |d| d.h(px(40.0 * self.toast_reveal)))
                        .when(self.toast_reveal >= 0.99, |d| d.min_h(px(40.0)))
                        .flex_shrink_0()
                        .overflow_hidden()
                    .child(h_flex()
                        .min_h(px(40.0))
                        .py_1p5()
                        .opacity(self.toast_reveal)
                        .px_4()
                        .gap_3()
                        .justify_between()
                        .items_center()
                        .border_t_1()
                        .border_color(if is_error { cx.theme().red.opacity(0.35) } else { cx.theme().border })
                        .bg(cx.theme().sidebar)
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .size(px(20.))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(accent_col.opacity(0.16))
                                        .child(Icon::new(badge_icon).size(px(12.)).text_color(accent_col)),
                                )
                                .child(if msg.ends_with("...") || msg.ends_with('…') {
                                    div().flex_1().min_w_0().truncate().child(msg).into_any_element()
                                } else {
                                    gpui_kit::component::live_region::LiveRegion::new("studio-status-message", msg)
                                        .flex_1().min_w_0().truncate().into_any_element()
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_shrink_0()
                                .when(
                                    !is_error
                                        && self.toast_open_folder.is_some()
                                        && self.toast_folder_msg.as_ref() == self.status_toast.as_ref(),
                                    |row| {
                                    let folder_path = self.toast_open_folder.clone().unwrap();
                                    row.child(
                                        Button::new("toast-open-folder")
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::FolderOpen)
                                            .label("Open Folder")
                                            .on_click(cx.listener(move |_, _, _, _| {
                                                let arg = format!("/select,{}", folder_path.display());
                                                let _ = std::process::Command::new("explorer.exe")
                                                    .arg(arg)
                                                    .spawn();
                                            })),
                                    )
                                })
                                .child(Button::new("toast-close").outline().xsmall().label("Dismiss").on_click(cx.listener(|this, _, _, cx| {
                                    this.status_toast = None;
                                    this.status_is_err = false;
                                    this.toast_open_folder = None;
                                    this.toast_folder_msg = None;
                                    this.toast_seen_msg = None;
                                    this.toast_expires_at = None;
                                    cx.notify();
                                }))),
                        )),
                )
            });
        self.last_render_ms = render_started.elapsed().as_secs_f32() * 1000.0;
        root_el
    }
}

impl OmniStudio {
    fn render_restore_modal(&self, vw: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((path, needs_pass, is_encrypted)) = &self.restore_modal else {
            return div().into_any_element();
        };
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("backup")
            .to_string();
        let needs_pass = *needs_pass;
        let is_encrypted = *is_encrypted;
        let modal_w = (vw - 32.0).clamp(320.0, 480.0);
        let strategy = if self.restore_replace_existing {
            2u8
        } else if self.restore_merge_hours {
            0u8
        } else {
            1u8
        };
        div()
            .id("restore-modal-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(cx.theme().background.opacity(0.68))
            .flex()
            .justify_center()
            .items_center()
            .p_4()
            .child(
                hairline_panel(cx)
                    .id("restore-modal-dialog")
                    .track_focus(&self.restore_modal_focus)
                    .w(px(modal_w))
                    .p_5()
                    .gap_4()
                    .shadow(theme_engine::hud_shadow(cx.theme().is_dark()))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.restore_modal = None;
                        this.pending_root_focus = true;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_start()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2p5()
                                    .items_center()
                                    .child(accent_icon(IconName::Upload, cx.theme().primary, 36.0))
                                    .child(
                                        v_flex()
                                            .gap_0p5()
                                            .child(div().text_base().font_semibold().text_color(cx.theme().foreground).child("Restore Backup Snapshot"))
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                                                "{file_label} · {}",
                                                if needs_pass {
                                                    "AES-256-GCM Passphrase (.ombak)"
                                                } else if is_encrypted {
                                                    "Windows DPAPI Encrypted (.ombak)"
                                                } else {
                                                    "SQLite Snapshot (.db)"
                                                }
                                            ))),
                                    ),
                            )
                            .child(
                                Button::new("restore-modal-close")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .accessibility_label("Cancel restore")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.restore_modal = None;
                                        this.pending_root_focus = true;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2()
                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).child("Import strategy (automatic safety backup created first)"))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_1p5()
                                    .flex_wrap()
                                    .child(
                                        Button::new("restore-strat-merge")
                                            .map(|b| if strategy == 0 { b.primary() } else { b.outline() })
                                            .xsmall()
                                            .label("Merge missing hours")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.restore_replace_existing = false;
                                                this.restore_merge_hours = true;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("restore-strat-days")
                                            .map(|b| if strategy == 1 { b.primary() } else { b.outline() })
                                            .xsmall()
                                            .label("Missing days only")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.restore_replace_existing = false;
                                                this.restore_merge_hours = false;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("restore-strat-replace")
                                            .map(|b| if strategy == 2 { b.primary() } else { b.outline() })
                                            .xsmall()
                                            .label("Replace matching days")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.restore_replace_existing = true;
                                                this.restore_merge_hours = false;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(match strategy {
                                0 => "Recommended: imports missing days AND backfills missing hours on partial days without overwriting existing hours.",
                                1 => "Conservative: skips any date already present locally and imports whole missing days only.",
                                _ => "Overwrite mode: replaces matching calendar days from this snapshot after writing a safety backup.",
                            })),
                    )
                    .when(needs_pass, |col| {
                        col.child(
                            v_flex()
                                .w_full()
                                .gap_1p5()
                                .child(div().text_xs().font_medium().text_color(cx.theme().foreground).child("Backup Passphrase"))
                                .child(Input::new(&self.restore_modal_pass).small().aria_label("Enter backup passphrase"))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Required to decrypt and verify the AES-256-GCM snapshot.")),
                        )
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("restore-modal-cancel")
                                    .outline()
                                    .small()
                                    .label("Cancel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.restore_modal = None;
                                        this.pending_root_focus = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("restore-modal-confirm")
                                    .primary()
                                    .small()
                                    .disabled(self.maintenance_busy)
                                    .icon(IconName::Check)
                                    .label("Start Restore")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_restore_modal(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

pub(crate) fn window_hwnd(window: &Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut _))
}

pub(crate) fn hwnd_is_hidden_or_minimized(hwnd_raw: Option<isize>) -> bool {
    let Some(raw) = hwnd_raw else { return false };
    let hwnd = HWND(raw as *mut _);
    unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() }
}

pub(crate) fn restore_studio_hwnd(hwnd_raw: Option<isize>) {
    let Some(raw) = hwnd_raw else { return };
    let hwnd = HWND(raw as *mut _);
    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(crate) fn window_restore_rect(window: &Window) -> Option<(i32, i32, i32, i32)> {
    let b = window.window_bounds().get_bounds();
    let w = f32::from(b.size.width).round() as i32;
    let h = f32::from(b.size.height).round() as i32;
    if w < 640 || h < 520 {
        return None;
    }
    Some((
        f32::from(b.origin.x).round() as i32,
        f32::from(b.origin.y).round() as i32,
        w,
        h,
    ))
}

pub(crate) fn clamp_rect_to_displays(
    saved: (i32, i32, i32, i32),
    displays: &[(i32, i32, i32, i32)],
) -> Option<(i32, i32, i32, i32)> {
    let (sx, sy, sw, sh) = saved;
    if sw < 320 || sh < 240 || displays.is_empty() {
        return None;
    }
    let sx2 = sx.saturating_add(sw);
    let sy2 = sy.saturating_add(sh);
    let cx = sx + sw / 2;
    let cy = sy + sh / 2;
    let target = displays.iter().copied().max_by_key(|&(dx, dy, dw, dh)| {
        let ix = (sx2.min(dx + dw) - sx.max(dx)).max(0) as i64;
        let iy = (sy2.min(dy + dh) - sy.max(dy)).max(0) as i64;
        let area = ix * iy;
        let dcx = (cx - (dx + dw / 2)) as i64;
        let dcy = (cy - (dy + dh / 2)) as i64;
        let dist_sq = dcx * dcx + dcy * dcy;
        (area > 0, area, -dist_sq)
    })?;
    let (vx, vy, vw, vh) = target;
    let min_w = vw.min(640);
    let min_h = vh.min(520);
    let w = sw.clamp(min_w, vw);
    let h = sh.clamp(min_h, vh);
    let x = sx.clamp(vx, vx.saturating_add((vw - w).max(0)));
    let y = sy.clamp(vy, vy.saturating_add((vh - h).max(0)));
    Some((x, y, w, h))
}

pub(crate) fn restored_studio_bounds(
    saved: Option<(i32, i32, i32, i32)>,
    cx: &App,
) -> WindowBounds {
    if let Some(rect) = saved {
        let displays: Vec<(i32, i32, i32, i32)> = cx
            .displays()
            .into_iter()
            .map(|d| {
                let b = d.visible_bounds();
                (
                    f32::from(b.origin.x).round() as i32,
                    f32::from(b.origin.y).round() as i32,
                    f32::from(b.size.width).round() as i32,
                    f32::from(b.size.height).round() as i32,
                )
            })
            .filter(|(_, _, w, h)| *w >= 320 && *h >= 240)
            .collect();
        if let Some((x, y, w, h)) = clamp_rect_to_displays(rect, &displays) {
            return WindowBounds::Windowed(Bounds::new(
                Point::new(px(x as f32), px(y as f32)),
                size(px(w as f32), px(h as f32)),
            ));
        }
    }
    WindowBounds::centered(None, size(px(1240.), px(820.)), cx)
}

pub(crate) fn set_windows_icon(window: &Window) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, SM_CXICON,
        SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON,
    };

    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (slot, x, y) in [
            (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
            (ICON_BIG, SM_CXICON, SM_CYICON),
        ] {
            // Integer resource ID 1 is the shared icon embedded in all OmniMeter executables.
            let resource = PCWSTR(std::ptr::without_provenance(1));
            if let Ok(icon) = LoadImageW(
                module,
                resource,
                IMAGE_ICON,
                GetSystemMetricsForDpi(x, dpi),
                GetSystemMetricsForDpi(y, dpi),
                LR_SHARED,
            ) {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(slot as usize),
                    LPARAM(icon.0 as isize),
                );
            }
        }
    }
}
