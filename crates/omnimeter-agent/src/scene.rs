use crate::render::{HoverFlyoutScene, OsdScene, PillScene};
use crate::widget::{DockDragMeta, Widget};
use crate::{Agent, TIMER_ANIM};
use omnimeter_core::anim::RowState;
use omnimeter_core::config::{
    self, filter_conditional_chips, friendly_app_name, AppCategory, Config, MetricChip,
    MultiMonitorMode, OsdCorner, PillGrouping, PillProfilePreset, PillSpacing, Placement,
};
use omnimeter_core::format;
use omnimeter_ipc::shm::{ScreenTimeSnapshot, TelemetrySample};
use omnimeter_sensors::network::NetReading;
use std::collections::VecDeque;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) fn ink(dark: bool) -> [u8; 3] {
    omnimeter_core::pill_layout::palette(dark, 0.0, false).ink
}

pub(crate) fn demo_reading(tick: u64) -> NetReading {
    let t = (tick % 24) as f64;
    let down_bps = if t < 14.0 {
        4.0e3 * (80.0e6f64 / 4.0e3).powf(t / 13.0)
    } else if t < 18.0 {
        80.0e6 * (1.0 + 0.08 * (t * 2.7).sin())
    } else {
        20.0e3 * (1.0 + 0.5 * (t * 1.3).sin())
    };
    let up_bps = down_bps * 0.08;
    NetReading {
        measured: true,
        down_bps,
        up_bps,
        rx: down_bps as u64,
        tx: up_bps as u64,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_scene<'a>(
    cfg: &'a Config,
    chips: &'a [MetricChip],
    sample: &TelemetrySample,
    ping_ms: f32,
    down: RowState,
    up: RowState,
    alert_active: bool,
    limit_fraction: Option<f32>,
    spark_down: &'a VecDeque<f32>,
    screen: &ScreenTimeSnapshot,
    dark: bool,
    hover: f32,
    floating: bool,
    scale: f32,
) -> PillScene<'a> {
    let ram_used_gb = if sample.memory_valid() {
        format::gigabytes_value(sample.ram_used_bytes, cfg.limits.decimal_gb) as f32
    } else {
        f32::NAN
    };
    let ram_total_gb =
        format::gigabytes_value(sample.ram_total_bytes, cfg.limits.decimal_gb) as f32;
    let rates = sample.display_net_speeds(cfg.exclude_lan_from_live_speeds);
    PillScene {
        cfg,
        chips,
        down: displayed_rate(rates[0], down),
        up: displayed_rate(rates[1], up),
        ping_ms,
        cpu_pct: sample.cpu_pct,
        cpu_temp_c: sample.cpu_temp_c,
        ram_used_gb,
        ram_total_gb,
        ram_used_bytes: sample.ram_used_bytes,
        ram_total_bytes: sample.ram_total_bytes,
        gpu_pct: if sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
            sample.gpu_pct
        } else {
            f32::NAN
        },
        gpu_temp_c: sample.gpu_temp_c,
        disk_bps: sample.disk_read_bps + sample.disk_write_bps,
        battery_pct: sample.measured_battery_pct(),
        fps: sample.fps,
        screen_secs: screen.today_secs,
        focus_active: screen.focus_active,
        focus_remaining_secs: screen.focus_remaining_secs,
        focus_total_secs: screen.focus_total_secs,
        daily_screen_limit_secs: u64::from(cfg.wellbeing.daily_screen_limit_mins) * 60,
        tracking_paused: screen.tracking_paused,
        alert_active,
        limit_fraction,
        spark_down,
        dark,
        floating,
        hover,
        scale,
    }
}

// An unavailable observation must replace an in-flight animation immediately.
fn displayed_rate(measured: f32, animated: RowState) -> RowState {
    if !measured.is_finite() || !animated.speed.is_finite() {
        RowState {
            speed: measured.into(),
            ..animated
        }
    } else {
        animated
    }
}

fn compact_override(base: &Config) -> Config {
    let mut c = base.clone();
    c.pill_appearance.spacing = PillSpacing::Compact;
    c.show_sparkline_in_taskbar = false;
    c
}

impl Agent {
    fn pill_env_dark(&self, floating: bool) -> bool {
        if floating && self.cfg.theme == config::ThemePreset::System {
            self.apps_dark
        } else {
            self.dark
        }
    }

    pub(crate) fn pill_surface_dark(&self) -> bool {
        if self.cfg.placement == Placement::Floating {
            let env_dark = self.pill_env_dark(true);
            self.cfg
                .theme
                .is_dark_with(env_dark, self.cfg.custom_theme.dark)
        } else {
            self.dark
        }
    }

    pub(crate) fn snap_motion(&mut self) {
        let [down, up] = self
            .last_sample
            .display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let dark = self.pill_surface_dark();
        self.down.snap(down.into(), &self.cfg.heat, dark, ink(dark));
        self.up.snap(up.into(), &self.cfg.heat, dark, ink(dark));
        self.hover_t = u8::from(self.hover).into();
        for widget in &mut self.widgets {
            widget.hover_t = u8::from(widget.hover).into();
        }
        if self.anim_running {
            self.anim_running = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }

    pub(crate) fn start_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_frame = Instant::now();
            unsafe { SetTimer(self.hwnd, TIMER_ANIM, 16, None) };
        }
    }

    pub(crate) fn render_all(&mut self) {
        if self.session_locked {
            for w in &self.widgets {
                w.set_visible(false);
            }
            if let Some(o) = &self.osd {
                o.set_visible(false);
            }
            if let Some(f) = &self.flyout {
                f.set_visible(false);
            }
            return;
        }
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        let screen_snap = self.wellbeing.snapshot(&self.cfg, self.session_locked);
        let auto_preset = self
            .cfg
            .effective_profile_for_app(&screen_snap.runtime_fg_app_key);
        let mut effective_cfg_owned = None;
        if let Some(preset) = auto_preset {
            let mut c = self.cfg.clone();
            preset.apply(&mut c);
            effective_cfg_owned = Some(c);
        }
        let cfg_eff = effective_cfg_owned.as_ref().unwrap_or(&self.cfg);
        let floating = cfg_eff.placement == Placement::Floating;
        let floating_topmost = cfg_eff.floating_always_on_top && !self.menu_open;
        let separate = cfg_eff.pill_grouping == PillGrouping::Separate;
        let float_dark = self.pill_env_dark(true);
        let pill_ping = self.recent_ping.map(|(_, _, rtt)| rtt).unwrap_or(f32::NAN);
        let alert_active = self.alert_active_until.is_some_and(|u| u > Instant::now());
        let fs_mon = active_fullscreen_monitor();
        let tbs: Vec<_> = if floating {
            Vec::new()
        } else {
            self.taskbars
                .lock()
                .map(|g| {
                    g.iter()
                        .filter(|tb| unsafe { IsWindow(tb.hwnd).as_bool() })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        };
        let target_tbs: Vec<_> = if floating {
            Vec::new()
        } else if cfg_eff.multi_monitor == MultiMonitorMode::AllTaskbars {
            tbs
        } else {
            tbs.into_iter().take(1).collect()
        };

        let raw_chips: Vec<MetricChip> = if cfg_eff.chips.is_empty() {
            vec![MetricChip::Net]
        } else {
            cfg_eff.chips.clone()
        };
        let chips_list = if cfg_eff.conditional_pill_chips {
            let gpu_val = if self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
                self.last_sample.gpu_pct
            } else {
                f32::NAN
            };
            let disk_val = self.last_sample.disk_read_bps + self.last_sample.disk_write_bps;
            let ping_opt = pill_ping.is_finite().then_some(pill_ping);
            let has_bat = self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY != 0;
            let ac_on = self.last_sample.battery_ac_online != 0;
            filter_conditional_chips(
                &raw_chips,
                self.last_sample.cpu_pct,
                gpu_val,
                disk_val,
                ping_opt,
                has_bat,
                self.last_sample.battery_pct,
                ac_on,
                screen_snap.focus_active,
            )
        } else {
            raw_chips
        };

        let mut dock_no_space = false;
        let mut auto_compacted = false;
        if floating {
            if separate {
                let need_rebuild = self.widgets.len() != chips_list.len()
                    || self
                        .widgets
                        .iter()
                        .zip(&chips_list)
                        .any(|(w, &c)| !w.floating || !w.alive() || w.chip != Some(c));
                if need_rebuild && !self.widgets.iter().any(Widget::is_dragging) {
                    self.widgets.clear();
                    for &c in &chips_list {
                        if let Some(w) =
                            Widget::create(true, false, floating_topmost, None, Some(c))
                        {
                            self.widgets.push(w);
                        }
                    }
                }
                let origin = self
                    .cfg
                    .floating_pos
                    .unwrap_or_else(|| Widget::default_floating_origin(360, 40));
                let mut cascade_x = origin.0;
                let mut cascade_y = origin.1;
                let mut row_max_h = 0i32;
                for (w, &chip) in self.widgets.iter_mut().zip(&chips_list) {
                    let live_pos = w.is_dragging().then(|| {
                        let r = w.screen_rect();
                        (
                            r.left + (r.right - r.left) / 2,
                            r.top + (r.bottom - r.top) / 2,
                        )
                    });
                    let hint_pos = live_pos
                        .or_else(|| self.cfg.separate_positions.get(chip.key()).copied())
                        .unwrap_or((cascade_x, cascade_y));
                    let scale =
                        monitor_scale_for_point(hint_pos.0, hint_pos.1).unwrap_or_else(|| {
                            unsafe { GetDpiForWindow(w.hwnd) }.max(96) as f32 / 96.0
                        });
                    let slice = [chip];
                    if let Ok((pw, ph)) = renderer.measure(cfg_eff, &slice, true, scale, None) {
                        let gap_px = (omnimeter_core::pill_layout::separate_pill_gap(cfg_eff)
                            * scale)
                            .round() as i32;
                        let (target_x, target_y) = if let Some(&(fx, fy)) =
                            self.cfg.separate_positions.get(chip.key())
                        {
                            (fx, fy)
                        } else {
                            if let Some(work) = Widget::work_area_for(cascade_x, cascade_y, pw, ph)
                            {
                                if cascade_x > origin.0 && cascade_x + pw > work.right - 12 {
                                    cascade_x = origin.0;
                                    cascade_y += row_max_h + gap_px;
                                    row_max_h = 0;
                                }
                            }
                            let pos = (cascade_x, cascade_y);
                            row_max_h = row_max_h.max(ph);
                            cascade_x += pw + gap_px;
                            pos
                        };
                        let scale = if let Some(lp) = live_pos {
                            monitor_scale_for_point(lp.0, lp.1).unwrap_or(scale)
                        } else {
                            monitor_scale_for_point(target_x, target_y).unwrap_or(scale)
                        };
                        let (pw, ph) = renderer
                            .measure(cfg_eff, &slice, true, scale, None)
                            .unwrap_or((pw, ph));
                        w.preposition_for_dpi(target_x, target_y);
                        let fs_hidden = fs_mon.is_some_and(|m| {
                            let work = Widget::work_area_for(target_x, target_y, pw, ph);
                            let (cx, cy) = work
                                .map(|wk| {
                                    (
                                        target_x.clamp(wk.left, (wk.right - pw).max(wk.left)),
                                        target_y.clamp(wk.top, (wk.bottom - ph).max(wk.top)),
                                    )
                                })
                                .unwrap_or((target_x, target_y));
                            rect_on_monitor(
                                RECT {
                                    left: cx,
                                    top: cy,
                                    right: cx + pw,
                                    bottom: cy + ph,
                                },
                                m,
                            )
                        });
                        if !fs_hidden {
                            let scene = build_scene(
                                cfg_eff,
                                &slice,
                                &self.last_sample,
                                pill_ping,
                                self.down.row,
                                self.up.row,
                                alert_active && chip == MetricChip::Net,
                                if chip == MetricChip::Net {
                                    self.limit_bar
                                } else {
                                    None
                                },
                                &self.spark_down,
                                &screen_snap,
                                float_dark,
                                w.hover_t,
                                true,
                                scale,
                            );
                            if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                                let _ = w.present(dc, pw, ph);
                            }
                        }
                        w.place_floating(target_x, target_y, pw, ph, floating_topmost, !fs_hidden);
                        w.set_visible(!fs_hidden);
                        if floating_topmost && !fs_hidden && fs_mon.is_some() {
                            w.reassert_topmost();
                        }
                    }
                }
            } else {
                if !self.widgets.iter().any(Widget::is_dragging)
                    && (self.widgets.len() != 1
                        || !self.widgets[0].floating
                        || !self.widgets[0].alive()
                        || self.widgets[0].chip.is_some())
                {
                    self.widgets.clear();
                    if let Some(w) = Widget::create(true, false, floating_topmost, None, None) {
                        self.widgets.push(w);
                    }
                }
                if let Some(w) = self.widgets.first_mut() {
                    let hint_pos = if w.is_dragging() {
                        let r = w.screen_rect();
                        (
                            r.left + (r.right - r.left) / 2,
                            r.top + (r.bottom - r.top) / 2,
                        )
                    } else {
                        self.cfg
                            .floating_pos
                            .unwrap_or_else(|| Widget::default_floating_origin(260, 40))
                    };
                    let scale =
                        monitor_scale_for_point(hint_pos.0, hint_pos.1).unwrap_or_else(|| {
                            unsafe { GetDpiForWindow(w.hwnd) }.max(96) as f32 / 96.0
                        });
                    if let Ok((pw, ph)) = renderer.measure(cfg_eff, &chips_list, true, scale, None)
                    {
                        let (target_x, target_y) = self
                            .cfg
                            .floating_pos
                            .unwrap_or_else(|| Widget::default_floating_origin(pw, ph));
                        w.preposition_for_dpi(target_x, target_y);
                        let fs_hidden = fs_mon.is_some_and(|m| {
                            let work = Widget::work_area_for(target_x, target_y, pw, ph);
                            let (cx, cy) = work
                                .map(|wk| {
                                    (
                                        target_x.clamp(wk.left, (wk.right - pw).max(wk.left)),
                                        target_y.clamp(wk.top, (wk.bottom - ph).max(wk.top)),
                                    )
                                })
                                .unwrap_or((target_x, target_y));
                            rect_on_monitor(
                                RECT {
                                    left: cx,
                                    top: cy,
                                    right: cx + pw,
                                    bottom: cy + ph,
                                },
                                m,
                            )
                        });
                        if !fs_hidden {
                            let scene = build_scene(
                                cfg_eff,
                                &chips_list,
                                &self.last_sample,
                                pill_ping,
                                self.down.row,
                                self.up.row,
                                alert_active,
                                self.limit_bar,
                                &self.spark_down,
                                &screen_snap,
                                float_dark,
                                w.hover_t,
                                true,
                                scale,
                            );
                            if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                                let _ = w.present(dc, pw, ph);
                            }
                        }
                        w.place_floating(target_x, target_y, pw, ph, floating_topmost, !fs_hidden);
                        w.set_visible(!fs_hidden);
                        if floating_topmost && !fs_hidden && fs_mon.is_some() {
                            w.reassert_topmost();
                        }
                    }
                }
            }
        } else if separate {
            let expected: Vec<(HWND, MetricChip)> = target_tbs
                .iter()
                .flat_map(|tb| chips_list.iter().copied().map(move |c| (tb.hwnd, c)))
                .collect();
            let need_rebuild = self.widgets.len() != expected.len()
                || self
                    .widgets
                    .iter()
                    .zip(&expected)
                    .any(|(w, (tb_hwnd, chip))| {
                        !w.alive() || w.floating || w.parent != *tb_hwnd || w.chip != Some(*chip)
                    });
            if need_rebuild {
                self.widgets.clear();
                for &(tb_hwnd, chip) in &expected {
                    if let Some(w) = Widget::create(false, false, false, Some(tb_hwnd), Some(chip))
                    {
                        self.widgets.push(w);
                    }
                }
            }
            let per_tb = chips_list.len().max(1);
            for (tb_idx, tb) in target_tbs.iter().enumerate() {
                let start = tb_idx * per_tb;
                let end = (start + per_tb).min(self.widgets.len());
                let Some(slice_w) = self.widgets.get_mut(start..end) else {
                    continue;
                };
                if !tb.visible {
                    for w in slice_w {
                        w.set_visible(false);
                    }
                    continue;
                }
                struct SeparateMeasure {
                    dims: Vec<(i32, i32, MetricChip)>,
                    gap_px: i32,
                    fit_count: usize,
                    slot: Option<RECT>,
                }
                let scale = tb.scale();
                let compact_cfg_opt = cfg_eff
                    .taskbar_auto_compact
                    .then(|| compact_override(cfg_eff));
                let mut measure_sep = |cfg_m: &Config| -> SeparateMeasure {
                    let dims: Vec<(i32, i32, MetricChip)> = chips_list
                        .iter()
                        .filter_map(|&c| {
                            renderer
                                .measure(cfg_m, &[c], false, scale, Some(tb.height()))
                                .ok()
                                .map(|(w, h)| (w, h, c))
                        })
                        .collect();
                    let gap_px = (omnimeter_core::pill_layout::separate_pill_gap(cfg_m) * scale)
                        .round() as i32;
                    let measured = dims.len() == chips_list.len();
                    let mut fit_count = dims.len();
                    let mut slot = None;
                    if measured && slice_w.len() == dims.len() {
                        while fit_count > 0 {
                            let width = dims[..fit_count].iter().map(|(w, _, _)| w).sum::<i32>()
                                + gap_px * fit_count.saturating_sub(1) as i32;
                            if let Some(found) = tb.slot(cfg_m.placement, width, cfg_m.offset) {
                                slot = Some(found);
                                break;
                            }
                            fit_count -= 1;
                        }
                    }
                    SeparateMeasure {
                        dims,
                        gap_px,
                        fit_count,
                        slot,
                    }
                };
                let mut sep_m = measure_sep(cfg_eff);
                let mut sep_render_cfg = cfg_eff;
                if let Some(ref compact_cfg) = compact_cfg_opt {
                    if sep_m.slot.is_none() || sep_m.fit_count < chips_list.len() {
                        let c_res = measure_sep(compact_cfg);
                        if c_res.slot.is_some() && c_res.fit_count > sep_m.fit_count {
                            sep_m = c_res;
                            sep_render_cfg = compact_cfg;
                            auto_compacted = true;
                        }
                    }
                }
                let SeparateMeasure {
                    dims,
                    gap_px,
                    fit_count,
                    slot,
                } = sep_m;
                let Some(base) = slot else {
                    dock_no_space |= (tb.primary && !tb.buttons.is_empty() || !tb.primary)
                        && dims.len() == chips_list.len();
                    for w in slice_w {
                        w.set_visible(false);
                    }
                    continue;
                };
                if fit_count < dims.len() {
                    for w in &mut slice_w[fit_count..] {
                        w.clear_dock_drag_meta();
                        w.set_visible(false);
                    }
                }
                let tb_h = tb.height();
                let group_total_w = dims[..fit_count].iter().map(|(w, _, _)| *w).sum::<i32>()
                    + gap_px * fit_count.saturating_sub(1) as i32;
                let ranges = tb.free_slots(group_total_w);
                let mut siblings = Vec::with_capacity(fit_count);
                let mut rel_x = 0i32;
                for (w, (pw, _, _)) in slice_w[..fit_count].iter().zip(dims.iter().take(fit_count))
                {
                    siblings.push((w.hwnd.0 as isize, rel_x, *pw, tb_h));
                    rel_x += *pw + gap_px;
                }
                let mut x = base.left;
                for (w, (pw, ph, chip)) in slice_w[..fit_count]
                    .iter_mut()
                    .zip(dims.into_iter().take(fit_count))
                {
                    let slot = windows::Win32::Foundation::RECT {
                        left: x,
                        top: base.top,
                        right: x + pw,
                        bottom: base.bottom,
                    };
                    x += pw + gap_px;
                    let chip_arr = [chip];
                    let scene = build_scene(
                        sep_render_cfg,
                        &chip_arr,
                        &self.last_sample,
                        pill_ping,
                        self.down.row,
                        self.up.row,
                        alert_active && chip == MetricChip::Net,
                        if chip == MetricChip::Net {
                            self.limit_bar
                        } else {
                            None
                        },
                        &self.spark_down,
                        &screen_snap,
                        self.dark,
                        w.hover_t,
                        false,
                        scale,
                    );
                    if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                        let _ = w.present(dc, pw, ph);
                        if !w.is_dragging() {
                            w.set_dock_drag_meta(DockDragMeta {
                                tb_hwnd: tb.hwnd.0 as isize,
                                group_left: base.left,
                                total_width: group_total_w,
                                tb_top: tb.rect.top,
                                ranges: ranges.clone(),
                                siblings: siblings.clone(),
                            });
                            w.place_docked(slot);
                        }
                        w.set_visible(true);
                    } else {
                        w.clear_dock_drag_meta();
                        w.set_visible(false);
                    }
                }
            }
        } else {
            if self.widgets.len() != target_tbs.len()
                || self.widgets.iter().zip(&target_tbs).any(|(w, tb)| {
                    !w.alive() || w.floating || w.parent != tb.hwnd || w.chip.is_some()
                })
            {
                self.widgets.clear();
                for tb in &target_tbs {
                    if let Some(w) = Widget::create(false, false, false, Some(tb.hwnd), None) {
                        self.widgets.push(w);
                    }
                }
            }
            for (w, tb) in self.widgets.iter_mut().zip(&target_tbs) {
                if !tb.visible {
                    w.clear_dock_drag_meta();
                    w.set_visible(false);
                    continue;
                }
                let scale = tb.scale();
                let mut try_fit_all = |cfg_m: &Config| -> Option<(i32, i32, RECT)> {
                    let (pw, ph) = renderer
                        .measure(cfg_m, &chips_list, false, scale, Some(tb.height()))
                        .ok()?;
                    tb.slot(cfg_m.placement, pw, cfg_m.offset)
                        .map(|slot| (pw, ph, slot))
                };
                let compact_cfg_opt = cfg_eff
                    .taskbar_auto_compact
                    .then(|| compact_override(cfg_eff));
                let mut render_cfg = cfg_eff;
                let mut fitted =
                    try_fit_all(cfg_eff).map(|(pw, ph, slot)| (&chips_list[..], pw, ph, slot));
                if fitted.is_none() {
                    if let Some(ref compact_cfg) = compact_cfg_opt {
                        if let Some((pw, ph, slot)) = try_fit_all(compact_cfg) {
                            render_cfg = compact_cfg;
                            auto_compacted = true;
                            fitted = Some((&chips_list[..], pw, ph, slot));
                        } else {
                            render_cfg = compact_cfg;
                            auto_compacted = true;
                        }
                    }
                }
                if fitted.is_none() {
                    let mut fit_len = chips_list.len().saturating_sub(1);
                    while fit_len > 0 {
                        let sub = &chips_list[..fit_len];
                        if let Ok((pw, ph)) =
                            renderer.measure(render_cfg, sub, false, scale, Some(tb.height()))
                        {
                            if let Some(slot) = tb.slot(render_cfg.placement, pw, render_cfg.offset)
                            {
                                fitted = Some((sub, pw, ph, slot));
                                break;
                            }
                        }
                        fit_len -= 1;
                    }
                }
                if let Some((fit_chips, pw, ph, slot)) = fitted {
                    let scene = build_scene(
                        render_cfg,
                        fit_chips,
                        &self.last_sample,
                        pill_ping,
                        self.down.row,
                        self.up.row,
                        alert_active,
                        self.limit_bar,
                        &self.spark_down,
                        &screen_snap,
                        self.dark,
                        w.hover_t,
                        false,
                        scale,
                    );
                    if let Ok(dc) = renderer.draw(&scene, pw, ph) {
                        let _ = w.present(dc, pw, ph);
                        if !w.is_dragging() {
                            let ranges = tb.free_slots(pw);
                            let tb_h = tb.height();
                            w.set_dock_drag_meta(DockDragMeta {
                                tb_hwnd: tb.hwnd.0 as isize,
                                group_left: slot.left,
                                total_width: pw,
                                tb_top: tb.rect.top,
                                ranges,
                                siblings: vec![(w.hwnd.0 as isize, 0, pw, tb_h)],
                            });
                            w.place_docked(slot);
                        }
                        w.set_visible(true);
                    } else {
                        w.clear_dock_drag_meta();
                        w.set_visible(false);
                    }
                } else {
                    dock_no_space |= tb.primary && !tb.buttons.is_empty() || !tb.primary;
                    w.clear_dock_drag_meta();
                    w.set_visible(false);
                }
            }
        }

        // Hover-to-Expand Flyout card anchored smoothly above docked taskbar or beside floating pill
        let hovered_anchor = if cfg_eff.pill_hover_expand && !self.menu_open {
            self.widgets
                .iter()
                .find(|w| {
                    w.alive() && w.hover_t > 0.15 && unsafe { IsWindowVisible(w.hwnd).as_bool() }
                })
                .map(|w| (w.screen_rect(), w.floating))
        } else {
            None
        };
        if let Some((anchor_rect, anchor_floating)) = hovered_anchor {
            if self.flyout.as_ref().is_none_or(|f| !f.alive()) {
                self.flyout = Widget::create(true, true, true, None, None);
            }
            if let Some(fly) = self.flyout.as_mut() {
                let scale = monitor_scale_for_rect(anchor_rect).unwrap_or(1.0);
                let finite_rate = |a: &crate::LiveApp| -> f64 {
                    let d = if a.down_bps.is_finite() {
                        a.down_bps.max(0.0) as f64
                    } else {
                        0.0
                    };
                    let u = if a.up_bps.is_finite() {
                        a.up_bps.max(0.0) as f64
                    } else {
                        0.0
                    };
                    d + u
                };
                let finite_cpu = |a: &crate::LiveApp| -> f32 {
                    if a.cpu_pct.is_finite() {
                        a.cpu_pct.max(0.0)
                    } else {
                        -1.0
                    }
                };
                let top_app = self.last_live_apps.iter().max_by(|a, b| {
                    finite_rate(a)
                        .total_cmp(&finite_rate(b))
                        .then_with(|| finite_cpu(a).total_cmp(&finite_cpu(b)))
                });
                let top_name = top_app
                    .map(|a| friendly_app_name(&a.key, ""))
                    .unwrap_or_default();
                let fg_cat = if screen_snap.fg_app_key.is_empty() {
                    ""
                } else {
                    self.cfg
                        .wellbeing
                        .category_for(&screen_snap.fg_app_key, &screen_snap.fg_app_name)
                        .label()
                };
                let fly_scene = HoverFlyoutScene {
                    cfg: cfg_eff,
                    app_name: &screen_snap.fg_app_name,
                    context: &screen_snap.fg_context,
                    category: fg_cat,
                    top_app_name: &top_name,
                    top_down_bps: top_app.map_or(0.0, |a| a.down_bps as f64),
                    top_up_bps: top_app.map_or(0.0, |a| a.up_bps as f64),
                    top_cpu_pct: top_app.map_or(0.0, |a| a.cpu_pct),
                    cpu_pct: self.last_sample.cpu_pct,
                    cpu_temp_c: self.last_sample.cpu_temp_c,
                    gpu_pct: if self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
                        self.last_sample.gpu_pct
                    } else {
                        f32::NAN
                    },
                    gpu_temp_c: self.last_sample.gpu_temp_c,
                    ram_used_bytes: self.last_sample.ram_used_bytes,
                    ram_total_bytes: self.last_sample.ram_total_bytes,
                    ping_ms: pill_ping,
                    dns_rtt_ms: if self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_DNS_PING
                        != 0
                    {
                        self.last_sample.dns_rtt_ms
                    } else {
                        f32::NAN
                    },
                    has_battery: self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY
                        != 0,
                    battery_pct: self.last_sample.measured_battery_pct(),
                    battery_watts: self.last_sample.battery_watts,
                    ac_online: self.last_sample.battery_ac_online != 0,
                    screen_secs: screen_snap.today_secs,
                    focus_active: screen_snap.focus_active,
                    focus_remaining_secs: screen_snap.focus_remaining_secs,
                    active_preset: auto_preset.map(PillProfilePreset::label),
                    auto_compacted,
                    dark: float_dark,
                };
                if let Ok((dc, fw, fh)) = renderer.draw_hover_flyout(&fly_scene, scale) {
                    let gap = (8.0 * scale).round() as i32;
                    let aw = (anchor_rect.right - anchor_rect.left).max(40);
                    let fx = anchor_rect.left + (aw - fw) / 2;
                    let work = Widget::work_area_for(anchor_rect.left, anchor_rect.top, aw, 32);
                    let fy = if work.is_some_and(|wk| anchor_rect.top - fh - gap >= wk.top)
                        || (!anchor_floating && anchor_rect.top - fh - gap >= 0)
                    {
                        anchor_rect.top - fh - gap
                    } else {
                        anchor_rect.bottom + gap
                    };
                    let _ = fly.present(dc, fw, fh);
                    if let Some(wk) = work {
                        fly.place_floating_in(wk, [fx, fy, fw, fh], true, true);
                    } else {
                        fly.place_floating(fx, fy, fw, fh, true, true);
                    }
                    fly.set_visible(true);
                }
            }
        } else if !cfg_eff.pill_hover_expand {
            self.flyout = None;
        } else if let Some(fly) = &self.flyout {
            fly.set_visible(false);
        }

        // Gaming HUD / Performance OSD v2 (click-through, foreground-monitor anchored, DPI-scaled, 1% / 0.1% lows, stutters, frametime spark & bottleneck tag)
        let fg_is_gaming = !screen_snap.runtime_fg_app_key.is_empty()
            && self.cfg.wellbeing.category_for(
                &screen_snap.runtime_fg_app_key,
                &screen_snap.runtime_fg_app_name,
            ) == AppCategory::Gaming
            && self.last_sample.fps.is_finite()
            && self.last_sample.fps > 10.0;
        let show_osd_now = cfg_eff.show_osd
            || (self.cfg.osd_auto_fullscreen && (fs_mon.is_some() || fg_is_gaming));
        if show_osd_now {
            if self.osd.as_ref().is_none_or(|o| !o.alive()) {
                self.osd = Widget::create_with_title(
                    true,
                    true,
                    !self.menu_open,
                    None,
                    None,
                    windows::core::w!("OmniMeter Gaming OSD"),
                );
            }
            if let Some(osd) = self.osd.as_mut() {
                let mut osd_cfg_storage = cfg_eff.clone();
                let osd_prof = self
                    .cfg
                    .effective_osd_for_app(&screen_snap.runtime_fg_app_key);
                osd_cfg_storage.osd_corner = osd_prof.corner;
                osd_cfg_storage.osd_opacity = osd_prof.opacity;
                osd_cfg_storage.osd_show_fps = osd_prof.show_fps;
                osd_cfg_storage.osd_show_01pct_low = osd_prof.show_01pct_low;
                osd_cfg_storage.osd_show_stutters = osd_prof.show_stutters;
                osd_cfg_storage.osd_show_frametime_graph = osd_prof.show_frametime_graph;
                osd_cfg_storage.osd_show_bottleneck = osd_prof.show_bottleneck;
                osd_cfg_storage.osd_chips = osd_prof.chips;
                let target_mon = active_osd_monitor_rect(fs_mon.is_some());
                let scale = monitor_scale_for_rect(target_mon)
                    .unwrap_or_else(|| unsafe { GetDpiForWindow(osd.hwnd) }.max(96) as f32 / 96.0);
                let speeds = self
                    .last_sample
                    .display_net_speeds(osd_cfg_storage.exclude_lan_from_live_speeds);
                let osd_fts: Vec<f32> = self.osd_frametimes.iter().copied().collect();
                let oscene = OsdScene {
                    cfg: &osd_cfg_storage,
                    fps: self.last_sample.fps,
                    frametime_ms: self.last_sample.frametime_ms,
                    fps_1pct_low: self.last_sample.fps_1pct_low,
                    fps_01pct_low: self.last_sample.fps_01pct_low,
                    frametime_p99_ms: self.last_sample.frametime_p99_ms,
                    fps_stutters: self.last_sample.fps_stutters,
                    frametimes: &osd_fts,
                    cpu_pct: self.last_sample.cpu_pct,
                    cpu_temp_c: self.last_sample.cpu_temp_c,
                    gpu_pct: if self.last_sample.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
                        self.last_sample.gpu_pct
                    } else {
                        f32::NAN
                    },
                    gpu_temp_c: self.last_sample.gpu_temp_c,
                    gpu_power_w: self.last_sample.gpu_power_w,
                    vram_used_bytes: self.last_sample.vram_used_bytes,
                    vram_total_bytes: self.last_sample.vram_total_bytes,
                    ram_used_bytes: self.last_sample.ram_used_bytes,
                    ram_total_bytes: self.last_sample.ram_total_bytes,
                    disk_bps: self.last_sample.disk_read_bps + self.last_sample.disk_write_bps,
                    battery_pct: self.last_sample.measured_battery_pct(),
                    down_bps: speeds[0] as f64,
                    up_bps: speeds[1] as f64,
                    ping_ms: pill_ping,
                    screen_secs: screen_snap.today_secs,
                    focus_active: screen_snap.focus_active,
                    focus_remaining_secs: screen_snap.focus_remaining_secs,
                    dark: true,
                };
                if let Ok((dc, ow, oh)) = renderer.draw_osd(&oscene, scale) {
                    let (ox, oy) =
                        osd_corner_coords(target_mon, osd_cfg_storage.osd_corner, ow, oh, scale);
                    let _ = osd.present(dc, ow, oh);
                    osd.place_floating_in(target_mon, [ox, oy, ow, oh], !self.menu_open, true);
                    osd.set_visible(true);
                    if fs_mon.is_some() && !self.menu_open {
                        osd.reassert_topmost();
                    }
                }
            }
        } else {
            self.osd = None;
        }
        self.dock_no_space = dock_no_space;
        self.last_sample.pill_dock_no_space = u32::from(dock_no_space);
        self.renderer = Some(renderer);
    }
}

pub(crate) fn read_battery_saver() -> bool {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
        (sps.SystemStatusFlag & 1) != 0
    } else {
        false
    }
}

fn active_fullscreen_monitor() -> Option<RECT> {
    let state = unsafe { SHQueryUserNotificationState() }.ok()?;
    let d3d_or_pres = state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE;
    if !d3d_or_pres && state != QUNS_BUSY {
        return None;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || IsIconic(fg).as_bool() {
            return None;
        }
        let mut cls = [0u16; 48];
        let n = GetClassNameW(fg, &mut cls);
        if n > 0 {
            let name = String::from_utf16_lossy(&cls[..n as usize]);
            if matches!(
                name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return None;
            }
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        if d3d_or_pres {
            return Some(mi.rcMonitor);
        }
        // Only treat QUNS_BUSY as fullscreen when the foreground window actually covers the
        // full monitor bounds (ignoring normal/maximized windows or Focus Assist transitions).
        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return None;
        }
        let r = mi.rcMonitor;
        let w = mi.rcWork;
        let covers_monitor = fg_rect.left <= r.left
            && fg_rect.top <= r.top
            && fg_rect.right >= r.right
            && fg_rect.bottom >= r.bottom;
        let extends_over_taskbar =
            w.bottom < r.bottom || w.top > r.top || w.left > r.left || w.right < r.right;
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && (style & WS_CAPTION.0) != 0 {
            return None;
        }
        if covers_monitor && (extends_over_taskbar || (style & WS_CAPTION.0) == 0) {
            Some(r)
        } else {
            None
        }
    }
}

fn rect_on_monitor(r: RECT, mon: RECT) -> bool {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    cx >= mon.left && cx < mon.right && cy >= mon.top && cy < mon.bottom
}

fn active_osd_monitor_rect(fullscreen: bool) -> RECT {
    unsafe {
        let fg = GetForegroundWindow();
        let mon = if !fg.is_invalid() {
            MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
        } else {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            if fullscreen {
                mi.rcMonitor
            } else {
                mi.rcWork
            }
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        }
    }
}

fn monitor_scale(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<f32> {
    unsafe {
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
            Some(dpi_x.max(96) as f32 / 96.0)
        } else {
            None
        }
    }
}

fn monitor_scale_for_point(x: i32, y: i32) -> Option<f32> {
    monitor_scale(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

fn monitor_scale_for_rect(r: RECT) -> Option<f32> {
    monitor_scale_for_point((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

fn osd_corner_coords(area: RECT, corner: OsdCorner, w: i32, h: i32, scale: f32) -> (i32, i32) {
    let pad = (18.0 * scale).round() as i32;
    match corner {
        OsdCorner::TopLeft => (area.left + pad, area.top + pad),
        OsdCorner::TopRight => ((area.right - w - pad).max(area.left), area.top + pad),
        OsdCorner::BottomLeft => (area.left + pad, (area.bottom - h - pad).max(area.top)),
        OsdCorner::BottomRight => (
            (area.right - w - pad).max(area.left),
            (area.bottom - h - pad).max(area.top),
        ),
    }
}
