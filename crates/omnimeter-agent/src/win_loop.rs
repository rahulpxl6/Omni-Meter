use crate::scene::{ink, read_battery_saver};
use crate::tray::{self, ToastStyle};
use crate::wellbeing::WellbeingRuntime;
use crate::widget;
use crate::{
    with, HOTKEY_HUD_ID, HOTKEY_OSD_ID, NIN_BALLOONUSERCLICK, NIN_KEYSELECT, NIN_SELECT,
    PBT_APMSUSPEND_U, TASKBAR_CREATED, TIMER_ANIM, TIMER_TICK, WM_APP_ALERT_CLICK,
    WM_APP_CLEAR_DONE, WM_APP_FLUSH_NOW, WM_APP_HISTORY_IMPORTED, WM_APP_QUIT, WM_APP_RELOAD,
    WM_APP_RESYNC_ADAPTERS, WM_APP_SAMPLE, WM_APP_START_FOCUS, WM_APP_STOP_FOCUS,
    WM_APP_TASKBAR_LAYOUT, WM_APP_TEST_ALERT, WM_APP_TOGGLE_OSD, WM_APP_TOGGLE_PRIVACY_PAUSE,
    WM_APP_TOGGLE_TRACKING, WM_APP_TRAY, WM_APP_WIDGET, WM_WTSSESSION_CHANGE_U, WTS_SESSION_LOCK_U,
    WTS_SESSION_UNLOCK_U,
};
use chrono::Local;
use omnimeter_core::config::{
    self, MetricChip, MultiMonitorMode, OsdShortcut, PaletteShortcut, PillClickAction,
    PillGrouping, Placement,
};
use omnimeter_core::format;
use omnimeter_core::{i18n, sys};
use omnimeter_ipc::shm::{StudioPage, VALID_BATTERY};
use omnimeter_storage::MinuteRecord;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::RemoteDesktop::WTSUnRegisterSessionNotification;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) unsafe extern "system" fn main_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_HISTORY_IMPORTED => {
            with(|a| a.load_totals());
            LRESULT(0)
        }
        WM_APP_FLUSH_NOW => {
            with(|a| {
                a.drain_pending_writes();
                a.flush_bucket();
                a.drain_pending_writes();
            });
            LRESULT(0)
        }
        WM_APP_CLEAR_DONE => {
            let titles_only = wp.0 != 0;
            with(|a| {
                a.wellbeing.current_context.clear();
                a.wellbeing.live_windows.clear();
                a.wellbeing.pending_contexts.clear();
                if !titles_only {
                    let focus_until = a.wellbeing.focus_until;
                    let focus_total_secs = a.wellbeing.focus_total_secs;
                    a.wellbeing = WellbeingRuntime::new(Local::now());
                    a.wellbeing.focus_until = focus_until;
                    a.wellbeing.focus_total_secs = focus_total_secs;
                    a.bucket = MinuteRecord::default();
                    a.minute_apps.clear();
                    a.pending_writes.clear();
                    a.ping_samples.clear();
                    a.cpu_sum = 0.0;
                    a.cpu_samples = 0;
                    a.dns_sum = 0.0;
                    a.dns_samples = 0;
                    a.loss_sum = 0.0;
                    a.loss_samples = 0;
                    a.net_today = (0, 0);
                    a.net_period_before = (0, 0);
                    a.net_period_meta = None;
                    a.daily_baseline_bytes = None;
                    a.daily_baseline_day.clear();
                    a.active_outage_start = None;
                    a.active_outage_miss_streak = 0;
                    a.load_totals();
                }
            });
            LRESULT(0)
        }
        WM_APP_TASKBAR_LAYOUT => {
            with(|a| a.render_all());
            LRESULT(0)
        }
        WM_APP_SAMPLE => {
            with(|a| a.receive_sample());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_TICK => {
            with(|a| a.tick());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            with(|a| {
                if !a.cfg.animations || !a.motion_ok {
                    a.snap_motion();
                    a.render_all();
                    return;
                }
                let now = Instant::now();
                let dt = now
                    .duration_since(a.last_frame)
                    .as_secs_f32()
                    .clamp(0.0, 0.05);
                a.last_frame = now;
                let heat = a.cfg.heat.clone();
                let eff_dark = a.pill_surface_dark();
                let mut moving = a.down.step(dt, &heat, eff_dark, ink(eff_dark));
                moving |= a.up.step(dt, &heat, eff_dark, ink(eff_dark));
                let goal = if a.hover { 1.0 } else { 0.0 };
                if (a.hover_t - goal).abs() > 0.005 {
                    a.hover_t += (goal - a.hover_t) * (1.0 - (-dt / 0.09).exp());
                    moving = true;
                } else {
                    a.hover_t = goal;
                }
                for w in &mut a.widgets {
                    let wg = if w.hover { 1.0 } else { 0.0 };
                    if (w.hover_t - wg).abs() > 0.005 {
                        w.hover_t += (wg - w.hover_t) * (1.0 - (-dt / 0.09).exp());
                        moving = true;
                    } else {
                        w.hover_t = wg;
                    }
                }
                a.render_all();
                if !moving {
                    a.anim_running = false;
                    let _ = KillTimer(a.hwnd, TIMER_ANIM);
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == HOTKEY_HUD_ID => {
            with(|a| a.open_studio(StudioPage::Overview, true));
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == HOTKEY_OSD_ID => {
            let _ = PostMessageW(hwnd, WM_APP_TOGGLE_OSD, WPARAM(0), LPARAM(0));
            LRESULT(0)
        }
        WM_APP_TRAY => {
            match (lp.0 & 0xFFFF) as u32 {
                NIN_SELECT | NIN_KEYSELECT => {
                    with(|a| a.open_studio(StudioPage::Overview, true));
                }
                NIN_BALLOONUSERCLICK => {
                    with(|a| {
                        if let Some((page, section)) = a.tray.take_balloon_target() {
                            a.open_studio_target(page, false, None, section);
                        }
                    });
                }
                WM_CONTEXTMENU => {
                    let x = wp.0 as u16 as i16 as i32;
                    let y = (wp.0 >> 16) as u16 as i16 as i32;
                    show_context_menu(hwnd, Some(POINT { x, y }));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_WIDGET => {
            let src_hwnd = HWND(lp.0 as *mut _);
            match wp.0 {
                widget::EV_HOVER_ON | widget::EV_HOVER_OFF => with(|a| {
                    let on = wp.0 == widget::EV_HOVER_ON;
                    if let Some(w) = a.widgets.iter_mut().find(|w| w.hwnd == src_hwnd) {
                        w.hover = on;
                    }
                    a.hover = a.widgets.iter().any(|w| w.hover);
                    if a.cfg.animations && a.motion_ok {
                        a.start_anim();
                    } else {
                        a.snap_motion();
                    }
                    a.render_all();
                }),
                widget::EV_DESTROYED => with(|a| {
                    a.widgets.retain(|w| w.hwnd != src_hwnd);
                    a.hover = a.widgets.iter().any(|w| w.hover);
                }),
                widget::EV_DPI_CHANGED => with(|a| a.render_all()),
                widget::EV_DOUBLE_CLICK => with(|a| {
                    let chip = a
                        .widgets
                        .iter()
                        .find(|w| w.hwnd == src_hwnd)
                        .and_then(|w| w.chip);
                    let page = match chip {
                        Some(MetricChip::Ping) => StudioPage::Diagnostics,
                        Some(
                            MetricChip::Cpu
                            | MetricChip::Ram
                            | MetricChip::Gpu
                            | MetricChip::Disk
                            | MetricChip::Battery,
                        ) => StudioPage::Hardware,
                        _ => StudioPage::Overview,
                    };
                    a.open_studio(page, false);
                }),
                widget::EV_SINGLE_CLICK => with(|a| {
                    let chip = a
                        .widgets
                        .iter()
                        .find(|w| w.hwnd == src_hwnd)
                        .and_then(|w| w.chip);
                    match a.cfg.pill_click_action {
                        PillClickAction::HudOnSingleStudioOnDouble
                        | PillClickAction::InstantHud => {
                            a.open_studio(StudioPage::Overview, true);
                        }
                        PillClickAction::InstantStudio => {
                            let page = match chip {
                                Some(MetricChip::Ping) => StudioPage::Diagnostics,
                                Some(
                                    MetricChip::Cpu
                                    | MetricChip::Ram
                                    | MetricChip::Gpu
                                    | MetricChip::Disk
                                    | MetricChip::Battery,
                                ) => StudioPage::Hardware,
                                _ => StudioPage::Overview,
                            };
                            a.open_studio(page, false);
                        }
                        PillClickAction::CycleMetric => {
                            let original = a.cfg.clone();
                            if a.cfg.chips.len() > 1 {
                                a.cfg.chips.rotate_left(1);
                            } else {
                                const ORDER: [MetricChip; 7] = [
                                    MetricChip::Net,
                                    MetricChip::Cpu,
                                    MetricChip::Ram,
                                    MetricChip::Gpu,
                                    MetricChip::Ping,
                                    MetricChip::Disk,
                                    MetricChip::Battery,
                                ];
                                let cur = a.cfg.chips.first().copied().unwrap_or(MetricChip::Net);
                                let next = ORDER
                                    .iter()
                                    .position(|&c| c == cur)
                                    .map_or(MetricChip::Net, |i| ORDER[(i + 1) % ORDER.len()]);
                                a.cfg.chips = vec![next];
                            }
                            a.persist_settings(&original);
                        }
                    }
                }),
                widget::EV_RIGHT_CLICK => {
                    show_context_menu(hwnd, None);
                    Some(())
                }
                widget::EV_MOVED => with(|a| {
                    if let Some(w) = a
                        .widgets
                        .iter()
                        .find(|w| w.hwnd == src_hwnd)
                        .or(a.widgets.first())
                    {
                        if w.floating {
                            let r = w.screen_rect();
                            let original = a.cfg.clone();
                            if let Some(chip) = w.chip {
                                a.cfg
                                    .separate_positions
                                    .insert(chip.key().to_string(), (r.left, r.top));
                            } else {
                                a.cfg.floating_pos = Some((r.left, r.top));
                            }
                            a.persist_settings(&original);
                        } else if let Some((tb_hwnd, total_width, final_left)) =
                            widget::take_dock_drop()
                        {
                            let tb_opt = a.taskbars.lock().ok().and_then(|snap| {
                                snap.iter()
                                    .find(|tb| tb.hwnd.0 as isize == tb_hwnd)
                                    .cloned()
                            });
                            if let Some(tb) = tb_opt {
                                let (new_placement, new_offset) =
                                    tb.placement_and_offset_for_x(total_width, final_left);
                                if (a.cfg.placement, a.cfg.offset) != (new_placement, new_offset) {
                                    let original = a.cfg.clone();
                                    a.cfg.placement = new_placement;
                                    a.cfg.offset = new_offset;
                                    a.persist_settings(&original);
                                }
                            }
                        }
                    }
                }),
                _ => None,
            };
            LRESULT(0)
        }
        WM_APP_ALERT_CLICK => {
            with(|a| {
                if let Some((page, section)) = tray::decode_alert_target(wp, lp) {
                    a.open_studio_target(page, false, None, section);
                }
            });
            LRESULT(0)
        }
        WM_APP_RELOAD => {
            with(|a| {
                a.reload_cfg_from_disk(wp.0 != 0);
            });
            LRESULT(0)
        }
        WM_APP_RESYNC_ADAPTERS => {
            with(|a| {
                a.sampler.resync_adapters = true;
                a.sampler.request(&a.cfg);
            });
            LRESULT(0)
        }
        WM_APP_START_FOCUS => {
            with(|a| {
                let mins = (wp.0 as u32).clamp(1, 240);
                a.wellbeing.focus_total_secs = mins.saturating_mul(60);
                a.wellbeing.focus_until = Some(
                    Instant::now() + Duration::from_secs(u64::from(a.wellbeing.focus_total_secs)),
                );
                a.sampler.request(&a.cfg);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_STOP_FOCUS => {
            with(|a| {
                a.wellbeing.focus_until = None;
                a.wellbeing.focus_total_secs = 0;
                a.sampler.request(&a.cfg);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_TOGGLE_TRACKING => {
            with(|a| {
                let original = a.cfg.clone();
                a.cfg.wellbeing.paused = !a.cfg.wellbeing.paused;
                a.persist_settings(&original);
                a.sampler.request(&a.cfg);
            });
            LRESULT(0)
        }
        WM_APP_TOGGLE_PRIVACY_PAUSE => {
            with(|a| {
                let original = a.cfg.clone();
                a.cfg.privacy_pause = !a.cfg.privacy_pause;
                a.persist_settings(&original);
                a.sampler.request(&a.cfg);
            });
            LRESULT(0)
        }
        WM_APP_TOGGLE_OSD => {
            with(|a| {
                let original = a.cfg.clone();
                a.cfg.show_osd = !a.cfg.show_osd;
                a.persist_settings(&original);
                a.render_all();
            });
            LRESULT(0)
        }
        WM_APP_TEST_ALERT => {
            with(|a| {
                let sample = a.last_sample;
                let line1 = format!(
                    "CPU {:.0}% ({:.0}°C) · GPU {:.0}%",
                    sample.cpu_pct,
                    sample.cpu_temp_c.max(0.0),
                    sample.gpu_pct,
                );
                let line2 = format!(
                    "Ping {:.0} ms · Target {}",
                    sample.ping_ms, a.cfg.ping_target,
                );
                a.tray.notify_card(
                    "Telemetry Health Check",
                    &line1,
                    &line2,
                    "Diagnostics · Monitoring Preview",
                    "Open Monitoring",
                    (
                        ToastStyle::Telemetry,
                        (StudioPage::Settings, Some("monitoring")),
                    ),
                );
            });
            LRESULT(0)
        }
        WM_APP_QUIT | WM_CLOSE => {
            with(|a| a.shutdown());
            let _ = WTSUnRegisterSessionNotification(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with(|a| {
                a.tray.refresh_dpi();
                a.sync_tray_icon();
                a.render_all();
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            with(|a| {
                let prev = (a.dark, a.apps_dark);
                a.dark = sys::taskbar_is_dark();
                a.apps_dark = sys::apps_are_dark();
                a.motion_ok = sys::windows_animations_enabled();
                sys::set_menu_theme(a.apps_dark);
                if (a.dark, a.apps_dark) != prev || !a.cfg.animations || !a.motion_ok {
                    a.snap_motion();
                }
                a.render_all();
            });
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE_U => {
            with(|a| {
                if wp.0 == WTS_SESSION_LOCK_U {
                    a.session_locked = true;
                } else if wp.0 == WTS_SESSION_UNLOCK_U {
                    a.session_locked = false;
                    a.wellbeing.last_tick_at = Instant::now();
                    a.sampler.resync_adapters = true;
                }
                a.update_throttle();
                a.render_all();
            });
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMSUSPEND_U => {
            with(|a| {
                a.flush_battery();
                a.flush_bucket();
                if (a.last_sample.valid_mask & VALID_BATTERY) != 0
                    && a.last_sample.battery_remaining_mwh > 0
                {
                    a.sleep_snapshot = Some((
                        chrono::Utc::now().timestamp(),
                        a.last_sample.battery_remaining_mwh,
                        a.last_sample.battery_pct,
                    ));
                    a.sleep_resume_pending = false;
                }
                a.throttled.store(true, Ordering::Release);
            });
            LRESULT(1)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            with(|a| {
                if a.sleep_snapshot.is_some() {
                    a.sleep_resume_pending = true;
                }
                a.spark_down.clear();
                a.last_frame = Instant::now();
                a.wellbeing.last_tick_at = Instant::now();
                a.sampler.reset_baselines = true;
                a.battery_saver = read_battery_saver();
                a.update_throttle();
                a.render_all();
            });
            LRESULT(1)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize => {
            with(|a| {
                a.battery_saver = read_battery_saver();
                a.update_throttle();
            });
            LRESULT(1)
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with(|a| {
                a.widgets.clear();
                crate::taskbar::reset_and_wake(&a.taskbars);
                a.tray.recreate(a.cfg.show_tray_icon);
                a.render_all();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn show_context_menu(hwnd: HWND, anchor: Option<POINT>) {
    let Some((mut cfg, shortcut_registered, osd_shortcut_registered, focus_active, is_desktop_ac)) =
        with(|a| {
            a.menu_open = true;
            for w in &mut a.widgets {
                w.suspend_topmost();
            }
            if let Some(o) = a.osd.as_mut() {
                o.suspend_topmost();
            }
            let has_bat = (a.last_sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0;
            let is_desktop_ac = a.chassis_kind.is_desktop() && !has_bat;
            (
                a.cfg.clone(),
                a.palette_shortcut_registered,
                a.osd_shortcut_registered,
                a.wellbeing.focus_until.is_some_and(|u| u > Instant::now()),
                is_desktop_ac,
            )
        })
    else {
        return;
    };
    let original = cfg.clone();
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            with(|a| {
                a.menu_open = false;
                a.render_all();
            });
            return;
        };
        let add_to = |parent: HMENU, id: u32, label: &str, checked: Option<bool>| {
            let w = sys::wide(&i18n::tr(label));
            let flags = match checked {
                Some(true) => MF_STRING | MF_CHECKED,
                Some(false) => MF_STRING | MF_UNCHECKED,
                None => MF_STRING,
            };
            let _ = AppendMenuW(parent, flags, id as usize, PCWSTR(w.as_ptr()));
        };
        let add_sub = |parent: HMENU, label: &str| -> Option<HMENU> {
            let sub = CreatePopupMenu().ok()?;
            let w = sys::wide(&i18n::tr(label));
            let _ = AppendMenuW(parent, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
            Some(sub)
        };

        add_to(menu, 2, "Command Palette", None);
        if (cfg.palette_shortcut != PaletteShortcut::Off && !shortcut_registered)
            || (cfg.osd_shortcut != OsdShortcut::Off && !osd_shortcut_registered)
        {
            add_to(menu, 17, "Shortcut unavailable", None);
        }
        add_to(menu, 1, "Open Studio", None);
        add_to(menu, 14, "Open Pill Studio", None);

        if let Some(sub_pages) = add_sub(menu, "Go to page") {
            add_to(sub_pages, 10, "Live Monitor", None);
            add_to(sub_pages, 11, "Apps && Processes", None);
            add_to(sub_pages, 16, "System && Health", None);
            add_to(sub_pages, 12, "Usage History", None);
            add_to(sub_pages, 18, "Screen Time", None);
            add_to(sub_pages, 13, "Network && Ping", None);
            add_to(sub_pages, 14, "Pill Studio", None);
            add_to(sub_pages, 15, "Preferences", None);
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        if focus_active {
            add_to(menu, 8, "Stop Focus Session", None);
        } else {
            add_to(menu, 8, "Start Focus Session", None);
        }
        add_to(
            menu,
            4,
            "Pause Screen Time Tracking",
            Some(cfg.wellbeing.paused),
        );
        add_to(
            menu,
            44,
            "Privacy Pause (Suspend All Logging)",
            Some(cfg.privacy_pause),
        );

        if let Some(sub_tray) = add_sub(menu, "Tray icon meter") {
            add_to(
                sub_tray,
                45,
                "Static Brand",
                Some(cfg.tray_icon_mode == config::TrayIconMode::Static),
            );
            add_to(
                sub_tray,
                46,
                "CPU Load Meter",
                Some(cfg.tray_icon_mode == config::TrayIconMode::CpuLoad),
            );
            add_to(
                sub_tray,
                47,
                "Network Bars",
                Some(cfg.tray_icon_mode == config::TrayIconMode::NetBandwidth),
            );
        }

        let pill_menu = add_sub(menu, "Pill quick settings").unwrap_or(menu);
        if let Some(sub_chips) = add_sub(pill_menu, "Visible metrics") {
            let chip_items = [
                (20u32, "Network Throughput", config::MetricChip::Net),
                (21u32, "ICMP Ping / Jitter", config::MetricChip::Ping),
                (22u32, "CPU Utilization", config::MetricChip::Cpu),
                (23u32, "Memory Usage", config::MetricChip::Ram),
                (24u32, "GPU Telemetry", config::MetricChip::Gpu),
                (25u32, "Disk Throughput", config::MetricChip::Disk),
                (26u32, "Battery / Power", config::MetricChip::Battery),
                (27u32, "Screen Time / Focus", config::MetricChip::Focus),
            ];
            for (id, label, chip) in chip_items {
                if chip == config::MetricChip::Battery
                    && is_desktop_ac
                    && !cfg.chips.contains(&chip)
                {
                    continue;
                }
                add_to(sub_chips, id, label, Some(cfg.chips.contains(&chip)));
            }
        }

        if let Some(sub_place) = add_sub(pill_menu, "Placement") {
            add_to(
                sub_place,
                30,
                "Taskbar Right",
                Some(cfg.placement == Placement::TaskbarRight),
            );
            add_to(
                sub_place,
                31,
                "Taskbar Left",
                Some(cfg.placement == Placement::TaskbarLeft),
            );
            add_to(
                sub_place,
                32,
                "Floating Desk Gadget",
                Some(cfg.placement == Placement::Floating),
            );
        }

        if let Some(sub_units) = add_sub(pill_menu, "Speed & data units") {
            let bytes_lbl = if cfg.limits.decimal_gb {
                "Bytes per second (KB/s, MB/s)"
            } else {
                "Bytes per second (KiB/s, MiB/s)"
            };
            add_to(
                sub_units,
                40,
                bytes_lbl,
                Some(cfg.unit == format::UnitMode::Bytes),
            );
            add_to(
                sub_units,
                41,
                "Bits per second (Kbps, Mbps)",
                Some(cfg.unit == format::UnitMode::Bits),
            );
            let _ = AppendMenuW(sub_units, MF_SEPARATOR, 0, None);
            add_to(
                sub_units,
                42,
                "Decimal GB / MB / KB (1000³)",
                Some(cfg.limits.decimal_gb),
            );
            add_to(
                sub_units,
                43,
                "Binary GiB / MiB / KiB (1024³)",
                Some(!cfg.limits.decimal_gb),
            );
        }

        add_to(
            pill_menu,
            6,
            "Separate pills",
            Some(cfg.pill_grouping == PillGrouping::Separate),
        );
        if cfg.placement == Placement::Floating {
            add_to(
                pill_menu,
                7,
                "Always on top",
                Some(cfg.floating_always_on_top),
            );
        } else {
            add_to(
                pill_menu,
                5,
                "Show on all taskbars",
                Some(cfg.multi_monitor == MultiMonitorMode::AllTaskbars),
            );
            add_to(
                pill_menu,
                48,
                "Lock taskbar position",
                Some(cfg.taskbar_lock_position),
            );
        }
        add_to(menu, 3, "Desktop Performance Overlay", Some(cfg.show_osd));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add_to(menu, 9, "Exit OmniMeter", None);

        let pt = anchor
            .filter(|point| (point.x, point.y) != (-1, -1))
            .unwrap_or_else(|| {
                let mut cursor = POINT::default();
                let _ = GetCursorPos(&mut cursor);
                cursor
            });
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        with(|a| {
            a.menu_open = false;
            a.render_all();
        });

        let mut dirty_cfg = false;
        match cmd.0 as u32 {
            1 => {
                with(|a| a.open_studio(StudioPage::Overview, false));
            }
            2 => {
                with(|a| a.open_studio(StudioPage::Overview, true));
            }
            10 => {
                with(|a| a.open_studio(StudioPage::Overview, false));
            }
            11 => {
                with(|a| a.open_studio(StudioPage::Activity, false));
            }
            12 => {
                with(|a| a.open_studio(StudioPage::History, false));
            }
            13 => {
                with(|a| a.open_studio(StudioPage::Diagnostics, false));
            }
            14 => {
                with(|a| a.open_studio(StudioPage::Designer, false));
            }
            15 => {
                with(|a| a.open_studio(StudioPage::Settings, false));
            }
            18 => {
                with(|a| a.open_studio(StudioPage::ScreenTime, false));
            }
            17 => {
                with(|a| a.open_studio_target(StudioPage::Settings, false, None, Some("general")));
            }
            4 => {
                let _ = PostMessageW(hwnd, WM_APP_TOGGLE_TRACKING, WPARAM(0), LPARAM(0));
            }
            44 => {
                let _ = PostMessageW(hwnd, WM_APP_TOGGLE_PRIVACY_PAUSE, WPARAM(0), LPARAM(0));
            }
            45 => {
                cfg.tray_icon_mode = config::TrayIconMode::Static;
                dirty_cfg = true;
            }
            46 => {
                cfg.tray_icon_mode = config::TrayIconMode::CpuLoad;
                dirty_cfg = true;
            }
            47 => {
                cfg.tray_icon_mode = config::TrayIconMode::NetBandwidth;
                dirty_cfg = true;
            }
            8 => {
                if focus_active {
                    let _ = PostMessageW(hwnd, WM_APP_STOP_FOCUS, WPARAM(0), LPARAM(0));
                } else {
                    let mins = cfg.wellbeing.focus_minutes.clamp(1, 240);
                    let _ =
                        PostMessageW(hwnd, WM_APP_START_FOCUS, WPARAM(mins as usize), LPARAM(0));
                }
            }
            id @ 20..=27 => {
                let chip = match id {
                    20 => config::MetricChip::Net,
                    21 => config::MetricChip::Ping,
                    22 => config::MetricChip::Cpu,
                    23 => config::MetricChip::Ram,
                    24 => config::MetricChip::Gpu,
                    25 => config::MetricChip::Disk,
                    26 => config::MetricChip::Battery,
                    _ => config::MetricChip::Focus,
                };
                if let Some(pos) = cfg.chips.iter().position(|c| *c == chip) {
                    if cfg.chips.len() > 1 {
                        cfg.chips.remove(pos);
                    }
                } else {
                    cfg.chips.push(chip);
                }
                dirty_cfg = true;
            }
            30 => {
                if cfg.placement != Placement::TaskbarRight {
                    cfg.offset = 0;
                }
                cfg.placement = Placement::TaskbarRight;
                dirty_cfg = true;
            }
            31 => {
                if cfg.placement != Placement::TaskbarLeft {
                    cfg.offset = 0;
                }
                cfg.placement = Placement::TaskbarLeft;
                dirty_cfg = true;
            }
            32 => {
                cfg.placement = Placement::Floating;
                dirty_cfg = true;
            }
            40 => {
                cfg.unit = format::UnitMode::Bytes;
                dirty_cfg = true;
            }
            41 => {
                cfg.unit = format::UnitMode::Bits;
                dirty_cfg = true;
            }
            42 => {
                cfg.limits.decimal_gb = true;
                dirty_cfg = true;
            }
            43 => {
                cfg.limits.decimal_gb = false;
                dirty_cfg = true;
            }
            3 => {
                let _ = PostMessageW(hwnd, WM_APP_TOGGLE_OSD, WPARAM(0), LPARAM(0));
            }
            6 => {
                cfg.pill_grouping = if cfg.pill_grouping == PillGrouping::Separate {
                    PillGrouping::Unified
                } else {
                    PillGrouping::Separate
                };
                dirty_cfg = true;
            }
            7 => {
                cfg.floating_always_on_top = !cfg.floating_always_on_top;
                dirty_cfg = true;
            }
            5 => {
                cfg.multi_monitor = if cfg.multi_monitor == MultiMonitorMode::AllTaskbars {
                    MultiMonitorMode::PrimaryOnly
                } else {
                    MultiMonitorMode::AllTaskbars
                };
                dirty_cfg = true;
            }
            48 => {
                cfg.taskbar_lock_position = !cfg.taskbar_lock_position;
                dirty_cfg = true;
            }
            16 => {
                with(|a| a.open_studio(StudioPage::Hardware, false));
            }
            9 => {
                let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
        if dirty_cfg {
            with(|a| {
                a.cfg = cfg;
                a.persist_settings(&original);
            });
        }
    }
}
