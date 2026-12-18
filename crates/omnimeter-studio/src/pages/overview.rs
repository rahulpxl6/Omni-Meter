use crate::brand::{tabular_nums, usage_accent};
use crate::charts::{ChartSeries, TelemetryAreaChart};
use crate::pages::{
    chart_readout_slot, eff_viewport_w, section_heading, segmented_tabs, step_chart_focus, SegSize,
    COMPACT_PAGE_MAX_WIDTH,
};
use crate::{
    hairline_panel, meta_chip, page_header_for, page_spacing, AppSortCol, ChartPoint, HistScale,
    OmniStudio, STUDIO_CONTENT_MAX,
};
use chrono::{Local, TimeZone, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, Anchor, Context, Hsla, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Role, ScrollEvent, Stateful, Styled,
};
use omnimeter_core::config::{OperatingMode, MB};
use omnimeter_core::format;
use omnimeter_core::health::{evaluate_system_health, HealthSeverity};
use omnimeter_ipc::control::ControlCommand;
use omnimeter_ipc::shm::StudioPage;

fn wire_kpi_button<F>(
    card: Stateful<gpui_kit::Div>,
    label: &'static str,
    ring: Hsla,
    cx: &Context<OmniStudio>,
    on_activate: F,
) -> Stateful<gpui_kit::Div>
where
    F: Fn(&mut OmniStudio, &mut Context<OmniStudio>) + 'static,
{
    let on_activate = std::rc::Rc::new(on_activate);
    let click_fn = on_activate.clone();
    card.role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            click_fn(this, cx);
        }))
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                on_activate(this, cx);
                cx.stop_propagation();
            }
        }))
}

fn handle_live_chart_key(
    this: &mut OmniStudio,
    ev: &KeyDownEvent,
    cx: &mut Context<OmniStudio>,
    slice_offset: usize,
    chart_pts_len: usize,
) {
    let key = ev.keystroke.key.as_str();
    let cur_rel = this
        .live_focus_ix
        .and_then(|ix| ix.checked_sub(slice_offset))
        .filter(|&i| i < chart_pts_len);
    if let Some(next_rel) = step_chart_focus(cur_rel, key, chart_pts_len) {
        match next_rel {
            Some(rel) => {
                this.live_focus_ix = Some(slice_offset + rel);
                this.live_crosshair_ix = Some(rel);
            }
            None => {
                this.live_focus_ix = None;
                this.live_crosshair_ix = None;
                this.pinned_spike = None;
                this.live_scrub_range = None;
            }
        }
        cx.stop_propagation();
        cx.notify();
    } else if matches!(key, "enter" | "space") && chart_pts_len > 0 {
        let rel = cur_rel.unwrap_or(chart_pts_len - 1);
        this.live_focus_ix = Some(slice_offset + rel);
        this.pin_chart_index(slice_offset + rel);
        cx.stop_propagation();
        cx.notify();
    }
}

impl OmniStudio {
    pub(crate) fn render_overview(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let latest = self.snap.latest().unwrap_or_default();
        let rates = latest.net_speeds(self.cfg.exclude_lan_from_live_speeds);
        let unit = self.cfg.unit;
        let decimals = self.cfg.decimals;
        let dec = self.cfg.limits.decimal_gb;
        let rate_label = |i: usize| {
            rates
                .map(|r| format::speed_with_base(r[i] as f64, unit, decimals, dec).to_string())
                .unwrap_or_else(|| "Unavailable".into())
        };
        let ram_pct = latest.memory_percent();
        let cpu_pct_disp = latest.cpu_pct;
        let gpu_pct_disp = if latest.valid_mask & omnimeter_ipc::shm::VALID_GPU != 0 {
            latest.gpu_pct
        } else {
            f32::NAN
        };
        let data: Vec<_> = self.points.iter().cloned().collect();

        let ranges = [(60usize, "1m"), (300, "5m"), (900, "15m"), (3600, "1h")];
        let resolution = match self.live_window_secs {
            0..=60 => "1 s buckets",
            61..=300 => "5 s averages",
            301..=900 => "15 s averages",
            _ => "1 min averages",
        };
        let range_ix = ranges
            .iter()
            .position(|(s, _)| *s == self.live_window_secs)
            .unwrap_or(0);

        let cores = &self.snap.core_pcts;
        let eff_vw = eff_viewport_w(vw, cx);
        let compact_page = eff_vw < COMPACT_PAGE_MAX_WIDTH;
        let core_cols = if eff_vw >= 840.0 {
            4
        } else if eff_vw >= 460.0 {
            3
        } else {
            2
        };
        let shown_cores_len = if compact_page {
            cores.len().min(8)
        } else {
            cores.len()
        };
        let core_rows: Vec<&[f32]> = cores[..shown_cores_len].chunks(core_cols).collect();
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);

        let chart_focus_ring = cx.theme().ring;
        let hover_bg = cx.theme().secondary_hover;
        let scope = if self.cfg.exclude_lan_from_live_speeds {
            "Internet traffic"
        } else {
            "Interface traffic"
        };
        let down = wire_kpi_button(
            self.kpi_cell(
                "Download",
                rate_label(0),
                format!(
                    "Interface today · {}",
                    format::bytes_with_unit(self.snap.today_rx, dec)
                ),
                cx.theme().chart_1,
                IconName::Download,
                cx,
            )
            .id("ov-kpi-down")
            .hover(move |s| s.bg(hover_bg)),
            "Open download Usage History",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.push_nav_return("Live Monitor", cx);
                this.hist_scale = HistScale::Day;
                this.hist_anchor = Local::now().date_naive();
                this.hist_pinned_hour = None;
                this.hist_hour_apps.clear();
                this.hist_selected_app = None;
                this.pending_svc_check = true;
                this.navigate_to_page(StudioPage::History, cx);
                cx.notify();
            },
        );
        let up = wire_kpi_button(
            self.kpi_cell(
                "Upload",
                rate_label(1),
                format!(
                    "Interface today · {}",
                    format::bytes_with_unit(self.snap.today_tx, dec)
                ),
                cx.theme().chart_2,
                IconName::Upload,
                cx,
            )
            .id("ov-kpi-up")
            .hover(move |s| s.bg(hover_bg)),
            "Open upload Usage History",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.push_nav_return("Live Monitor", cx);
                this.hist_scale = HistScale::Day;
                this.hist_anchor = Local::now().date_naive();
                this.hist_pinned_hour = None;
                this.hist_hour_apps.clear();
                this.hist_selected_app = None;
                this.pending_svc_check = true;
                this.navigate_to_page(StudioPage::History, cx);
                cx.notify();
            },
        );
        let (latency, ping_missed) = self.recent_ping_headline();
        let latency_sub = if ping_missed {
            format!("{} · transient miss", self.cfg.ping_target)
        } else {
            self.cfg.ping_target.clone()
        };
        let latency_cell = wire_kpi_button(
            self.kpi_cell(
                "Round trip",
                latency,
                latency_sub,
                cx.theme().chart_3,
                IconName::Activity,
                cx,
            )
            .id("ov-kpi-ping")
            .hover(move |s| s.bg(hover_bg)),
            "Open Network and Ping Diagnostics",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.push_nav_return("Live Monitor", cx);
                this.navigate_to_page(StudioPage::Diagnostics, cx);
                cx.notify();
            },
        );
        let network_header = if eff_vw >= 640.0 {
            h_flex()
                .w_full()
                .items_stretch()
                .child(down.border_r_1().border_color(hairline))
                .child(up.border_r_1().border_color(hairline))
                .child(latency_cell)
        } else {
            v_flex()
                .w_full()
                .items_stretch()
                .child(down.border_b_1().border_color(hairline))
                .child(up.border_b_1().border_color(hairline))
                .child(latency_cell)
        };

        let cpu_pct_disp = if self.cfg.effective_animations() && self.display_cpu.is_finite() {
            self.display_cpu
        } else {
            cpu_pct_disp
        };
        let cpu_cell = wire_kpi_button(
            self.radial_cell(
                "ov-cpu-ring",
                "CPU COMPUTE",
                cpu_pct_disp,
                format::ghz(latest.cpu_mhz),
                if self.snap.specs.cpu_threads > 0 {
                    format!("{} logical threads", self.snap.specs.cpu_threads)
                } else {
                    "Thread count unavailable".into()
                },
                if latest.cpu_temp_c > 0.0 && latest.cpu_power_w > 0.0 {
                    format!(
                        "{} · {:.1} W · {}",
                        format::temp_c(latest.cpu_temp_c),
                        latest.cpu_power_w,
                        latest.cpu_temperature_label()
                    )
                } else if latest.cpu_temp_c > 0.0 {
                    format!(
                        "{} · {}",
                        format::temp_c(latest.cpu_temp_c),
                        latest.cpu_temperature_label()
                    )
                } else if latest.cpu_power_w > 0.0 {
                    format!("{:.1} W · {}", latest.cpu_power_w, latest.cpu_power_label())
                } else {
                    "Processor Load".into()
                },
                cx.theme().chart_3,
                IconName::Cpu,
                cx,
            )
            .id("ov-kpi-cpu")
            .hover(move |s| s.bg(hover_bg)),
            "Open Apps and Processes sorted by CPU",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.open_activity_sorted(AppSortCol::Cpu, cx);
            },
        );

        let ram_pct_disp = if self.cfg.effective_animations() && self.display_ram.is_finite() {
            self.display_ram
        } else {
            ram_pct
        };
        let ram_sub1 = if latest.memory_valid() {
            let avail = format::bytes_with_unit(
                latest.ram_total_bytes.saturating_sub(latest.ram_used_bytes),
                dec,
            );
            if self.snap.ram_standby_bytes > 0 {
                format!(
                    "{avail} available · {} standby",
                    format::bytes_with_unit(self.snap.ram_standby_bytes, dec)
                )
            } else {
                format!("{avail} available")
            }
        } else {
            "Waiting for memory reading".into()
        };
        let ram_cell = wire_kpi_button(
            self.radial_cell(
                "ov-ram-ring",
                "MEMORY",
                ram_pct_disp,
                if latest.memory_valid() {
                    format::ram_pair_text(latest.ram_used_bytes, latest.ram_total_bytes, dec)
                } else {
                    "Unavailable".into()
                },
                ram_sub1,
                if self.cfg.studio_basic_mode {
                    "System memory".into()
                } else if self.snap.ram_speed_mts > 0 {
                    format!("{} MT/s", self.snap.ram_speed_mts)
                } else {
                    "Memory speed unavailable".into()
                },
                cx.theme().chart_2,
                IconName::MemoryStick,
                cx,
            )
            .id("ov-kpi-ram")
            .hover(move |s| s.bg(hover_bg)),
            "Open Apps and Processes sorted by RAM",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.open_activity_sorted(AppSortCol::Ram, cx);
            },
        );

        let selected_gpu =
            omnimeter_sensors::gpu::select_gpu(&self.snap.gpus, &self.cfg.preferred_gpu);
        let gpu_headline = selected_gpu
            .map(|(_, g)| {
                g.name
                    .replace("(TM)", "")
                    .replace("(R)", "")
                    .replace("  ", " ")
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "DXGI Adapter".into());
        let gpu_temp_val = selected_gpu
            .map(|(_, g)| g.temp_c)
            .filter(|&t| t > 0.0)
            .unwrap_or(latest.gpu_temp_c);
        let gpu_mhz_val = selected_gpu
            .map(|(_, g)| g.core_mhz)
            .filter(|&m| m > 0)
            .unwrap_or(latest.gpu_core_mhz);
        let gpu_vram_used = selected_gpu
            .map(|(_, g)| g.vram_used_bytes)
            .filter(|&u| u != u64::MAX)
            .unwrap_or(latest.vram_used_bytes);
        let gpu_vram_total = selected_gpu
            .map(|(_, g)| g.vram_total_bytes)
            .filter(|&t| t > 0)
            .unwrap_or(latest.vram_total_bytes);
        let gpu_util_raw = if let Some((_, g)) = selected_gpu {
            if g.util_3d_pct.is_finite() && g.util_3d_pct >= 0.0 {
                g.util_3d_pct
            } else {
                f32::NAN
            }
        } else {
            gpu_pct_disp
        };
        let gpu_asleep = selected_gpu.is_some()
            && !gpu_util_raw.is_finite()
            && gpu_temp_val <= 0.0
            && gpu_mhz_val == 0;
        let gpu_sub2 = if self.cfg.studio_basic_mode {
            if gpu_asleep {
                "Power-saving standby".into()
            } else if gpu_temp_val > 0.0 {
                format!("Thermal {}", format::temp_c(gpu_temp_val))
            } else if !gpu_util_raw.is_finite() {
                "Sensor unavailable".into()
            } else {
                "Active display adapter".into()
            }
        } else {
            match (gpu_temp_val > 0.0, gpu_mhz_val > 0) {
                (true, true) => format!("{} · {} MHz", format::temp_c(gpu_temp_val), gpu_mhz_val),
                (true, false) => format!("Thermal {}", format::temp_c(gpu_temp_val)),
                (false, true) => format!("{} MHz", gpu_mhz_val),
                (false, false) => {
                    if gpu_asleep {
                        "Sleeping (RTD3 / zero-power)".into()
                    } else if !gpu_util_raw.is_finite() {
                        "Sensor unavailable".into()
                    } else {
                        "Graphics Pipeline".into()
                    }
                }
            }
        };
        let gpu_pct_disp = if selected_gpu.is_some_and(|(idx, _)| idx > 0) {
            gpu_util_raw
        } else if !gpu_util_raw.is_finite() {
            f32::NAN
        } else if self.cfg.effective_animations() && self.display_gpu.is_finite() {
            self.display_gpu
        } else {
            gpu_util_raw
        };
        let gpu_title = if self.snap.gpus.len() > 1 {
            format!(
                "GPU ENGINE ({}/{})",
                selected_gpu.map(|(i, _)| i + 1).unwrap_or(1),
                self.snap.gpus.len()
            )
        } else {
            "GPU ENGINE".into()
        };
        let gpu_cell = wire_kpi_button(
            self.radial_cell(
                "ov-gpu-ring",
                &gpu_title,
                gpu_pct_disp,
                gpu_headline,
                format!(
                    "VRAM {} / {}",
                    format::sensor_bytes_with_unit(gpu_vram_used, dec),
                    format::bytes_with_unit(gpu_vram_total, dec)
                ),
                gpu_sub2,
                cx.theme().chart_4,
                IconName::Flame,
                cx,
            )
            .id("ov-kpi-gpu")
            .hover(move |s| s.bg(hover_bg)),
            "Open System and Health",
            chart_focus_ring,
            cx,
            |this, cx| {
                this.push_nav_return("Live Monitor", cx);
                this.navigate_to_page(StudioPage::Hardware, cx);
                cx.notify();
            },
        );

        let kpi_band = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if eff_vw >= 780.0 {
                h_flex()
                    .items_stretch()
                    .child(cpu_cell.border_r_1().border_color(hairline))
                    .child(ram_cell.border_r_1().border_color(hairline))
                    .child(gpu_cell)
                    .into_any_element()
            } else {
                v_flex()
                    .items_stretch()
                    .child(cpu_cell.border_b_1().border_color(hairline))
                    .child(ram_cell.border_b_1().border_color(hairline))
                    .child(gpu_cell)
                    .into_any_element()
            });

        let (slice_offset, view_data) = if let Some((a, b)) = self.live_scrub_range {
            if data.len() >= 4 {
                let lo = a.min(b).min(data.len().saturating_sub(2));
                let hi = a.max(b).min(data.len().saturating_sub(1)).max(lo + 1);
                (lo, data[lo..=hi].to_vec())
            } else {
                (0usize, data.clone())
            }
        } else {
            (0usize, data.clone())
        };
        let drag_preview_range = self.live_drag_anchor.and_then(|anchor| {
            let cur = self.live_crosshair_ix?;
            let rel_a = anchor
                .saturating_sub(slice_offset)
                .min(view_data.len().saturating_sub(1));
            let rel_b = (cur + slice_offset)
                .saturating_sub(slice_offset)
                .min(view_data.len().saturating_sub(1));
            if rel_a.abs_diff(rel_b) >= 2 {
                Some((rel_a.min(rel_b), rel_a.max(rel_b)))
            } else {
                None
            }
        });
        let peak_dn = view_data
            .iter()
            .filter_map(|d| d.down_mb.is_finite().then_some(d.down_mb))
            .fold(0.0f64, f64::max);
        let peak_up = view_data
            .iter()
            .filter_map(|d| d.up_mb.is_finite().then_some(d.up_mb))
            .fold(0.0f64, f64::max);
        let has_samples = view_data
            .iter()
            .any(|p| p.down_mb.is_finite() || p.up_mb.is_finite());

        let is_bits = unit == format::UnitMode::Bits;
        let peak_dn_bytes = peak_dn * MB;
        let peak_up_bytes = peak_up * MB;
        let peak_raw = peak_dn_bytes.max(peak_up_bytes) * if is_bits { 8.0 } else { 1.0 };
        let use_kb = peak_raw < 1_000_000.0;
        let divisor = if is_bits {
            if use_kb {
                1_000.0
            } else {
                1_000_000.0
            }
        } else if use_kb {
            if dec {
                1_000.0
            } else {
                1024.0
            }
        } else if dec {
            1_000_000.0
        } else {
            MB
        };
        let scale_factor = MB * (if is_bits { 8.0 } else { 1.0 }) / divisor;
        let net_unit_lbl = match (is_bits, dec, use_kb) {
            (false, false, false) => "MiB/s",
            (false, false, true) => "KiB/s",
            (false, true, false) => "MB/s",
            (false, true, true) => "KB/s",
            (true, _, false) => "Mbps",
            (true, _, true) => "Kbps",
        };
        let peak_dn_disp = peak_dn * scale_factor;
        let peak_up_disp = peak_up * scale_factor;
        let min_net_ceil = 1.0;
        let net_y_ceil = (peak_dn_disp.max(peak_up_disp) * 1.12).max(min_net_ceil);
        let plot_h = (vw * 0.23 * super::text_scale(cx).clamp(1.0, 1.35)).clamp(170.0, 320.0);

        let pinned_ix = self.pinned_spike.as_ref().and_then(|pin| {
            view_data
                .iter()
                .position(|p| p.ts_ms == pin.ts_ms)
                .or_else(|| {
                    pin.index
                        .checked_sub(slice_offset)
                        .filter(|&i| i < view_data.len())
                })
        });
        let peak_ix = view_data
            .iter()
            .enumerate()
            .filter(|(_, p)| p.down_mb.is_finite() || p.up_mb.is_finite())
            .max_by(|(_, a), (_, b)| {
                let ta = a.down_mb.max(0.0) + a.up_mb.max(0.0);
                let tb = b.down_mb.max(0.0) + b.up_mb.max(0.0);
                ta.total_cmp(&tb)
            })
            .map(|(i, _)| slice_offset + i);
        let chart_pts_len = view_data.len();
        let crosshair_ix = self.live_crosshair_ix.filter(|&i| i < view_data.len());
        let focused_ix = self
            .live_focus_ix
            .and_then(|ix| ix.checked_sub(slice_offset))
            .filter(|&i| i < chart_pts_len);
        let inspect_ix = focused_ix.or(crosshair_ix).or(pinned_ix);
        let net_readout = if let Some(pt) = inspect_ix.and_then(|i| view_data.get(i)) {
            let dn = format::speed_with_base(pt.down_mb * MB, unit, decimals, dec).to_string();
            let up = format::speed_with_base(pt.up_mb * MB, unit, decimals, dec).to_string();
            format!("{} · ↓ {} · ↑ {}", pt.t, dn, up)
        } else if has_samples {
            "Focus chart: ←/→ step · Enter pin · Esc clear".into()
        } else {
            "Waiting for network telemetry samples…".into()
        };
        let compute_readout = if let Some(pt) = inspect_ix.and_then(|i| view_data.get(i)) {
            let cpu_s = if pt.cpu_pct.is_finite() {
                format!("{:.1}%", pt.cpu_pct)
            } else {
                "—".into()
            };
            let gpu_s = if pt.gpu_pct.is_finite() {
                format!("{:.1}%", pt.gpu_pct)
            } else {
                "—".into()
            };
            format!("{} · CPU {} · GPU {}", pt.t, cpu_s, gpu_s)
        } else if has_samples {
            "Focus chart: ←/→ step · Enter pin · Esc clear".into()
        } else {
            "Waiting for compute telemetry samples…".into()
        };
        let zoom_badge = self.live_scrub_range.and_then(|_| {
            let first = view_data.first()?;
            let last = view_data.last()?;
            Some(format!("{}–{} ({} pts)", first.t, last.t, view_data.len()))
        });
        let net_chart = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .min_w_0()
                            .child(section_heading(None, scope, cx))
                            .child(meta_chip(net_unit_lbl, None, cx))
                            .when_some(zoom_badge, |header, z| header.child(meta_chip(&format!("Zoom {z}"), Some(cx.theme().primary), cx)))
                            .when(self.live_paused, |header| header.child(meta_chip("Paused · Space", Some(cx.theme().yellow), cx)))
                            .when(!self.cfg.studio_basic_mode && vw >= 440.0 && !self.live_paused && self.live_scrub_range.is_none(), |header| header.child(meta_chip(resolution, None, cx))),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .when(self.live_scrub_range.is_some(), |row| {
                                row.child(
                                    Button::new("ov-reset-zoom")
                                        .xsmall()
                                        .primary()
                                        .icon(IconName::RotateCcw)
                                        .label("Reset zoom")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.live_scrub_range = None;
                                            this.live_drag_anchor = None;
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(has_samples, |row| row
                                .child(meta_chip(&format!("Peak ↓ {:.1} {net_unit_lbl}", peak_dn_disp), Some(cx.theme().chart_1), cx).min_w(px(138.0)).whitespace_nowrap())
                                .child(meta_chip(&format!("Peak ↑ {:.1} {net_unit_lbl}", peak_up_disp), Some(cx.theme().chart_2), cx).min_w(px(138.0)).whitespace_nowrap()))
                            .when(!has_samples, |row| row.child(meta_chip("No samples in this window", None, cx)))
                            .when(!self.cfg.studio_basic_mode, |row| {
                                row.when_some(peak_ix, |row, ix| {
                                    row.child(
                                        Button::new("ov-pin-peak")
                                            .xsmall()
                                            .outline()
                                            .icon(IconName::Crosshair)
                                            .label("Pin Peak")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pin_chart_index(ix);
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(self.pinned_spike.is_none(), |bar| {
                                    bar.child(
                                        Button::new("ov-inspect-history")
                                            .xsmall()
                                            .outline()
                                            .icon(IconName::CalendarDays)
                                            .label("Inspect in History")
                                            .tooltip("Open today's hourly usage and per-app breakdown (or click any chart point first to pin its exact hour)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_pinned_spike_in_history(cx);
                                                cx.notify();
                                            })),
                                    )
                                })
                            }),
                    ),
            )
            .when_some(self.pinned_spike.clone(), |col, spike| {
                let rate = |bps: f64| {
                    if bps.is_finite() {
                        format::speed_with_base(bps, unit, decimals, dec).to_string()
                    } else {
                        "No sample".to_string()
                    }
                };
                let use_24h = self.cfg.use_24h_clock();
                let pin_hour_lbl = chrono::Local
                    .timestamp_millis_opt(spike.ts_ms)
                    .single()
                    .map(|dt| format!("Open {} in History", format::clock_hour_point(dt.hour(), use_24h)))
                    .unwrap_or_else(|| "Open Hour in History".into());
                col.child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .rounded_md()
                        .bg(cx.theme().primary.opacity(0.08))
                        .border_1()
                        .border_color(cx.theme().primary.opacity(0.32))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .text_xs()
                                .child(Icon::new(IconName::Crosshair).xsmall().text_color(cx.theme().primary))
                                .child(div().text_size(px(12.)).line_height(px(16.)).font_features(tabular_nums()).font_semibold().text_color(cx.theme().foreground).child(format!("Pinned {}", spike.label)))
                                .child(meta_chip(&format!("↓ {}", rate(spike.down_bps)), Some(cx.theme().chart_1), cx))
                                .child(meta_chip(&format!("↑ {}", rate(spike.up_bps)), Some(cx.theme().chart_2), cx))
                                .child(div().text_color(cx.theme().muted_foreground).child(format!("{} · {}", spike.scope, spike.adapter))),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(
                                    Button::new("pin-open-hist")
                                        .xsmall()
                                        .primary()
                                        .icon(IconName::CalendarDays)
                                        .label(pin_hour_lbl)
                                        .tooltip("Jump to this hour in Usage & History to see which apps drove this traffic")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_pinned_spike_in_history(cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("pin-clear")
                                        .xsmall()
                                        .ghost()
                                        .label("Clear")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.pinned_spike = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .id("ov-net-chart-hit")
                    .role(Role::Image)
                    .aria_label("Live network throughput chart. Use Left and Right arrow keys to inspect samples, Enter to pin.")
                    .focusable()
                    .tab_stop(true)
                    .rounded_md()
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |s| s.border_color(chart_focus_ring))
                    .cursor_pointer()
                    .w_full()
                    .h(px(plot_h))
                    .pt_1()
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                        handle_live_chart_key(this, ev, cx, slice_offset, chart_pts_len);
                    }))
                    .on_scroll({
                        let total_len = data.len();
                        cx.listener(move |this, ev: &ScrollEvent, window, cx| {
                            if ev.modifiers.control {
                                let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
                                if dy.abs() > 0.5 && total_len >= 8 {
                                    let (cur_lo, cur_hi) = this.live_scrub_range.unwrap_or((0, total_len - 1));
                                    let cur_span = cur_hi.saturating_sub(cur_lo).max(6);
                                    let step = (cur_span / 5).max(2);
                                    if dy > 0.0 {
                                        let next_lo = (cur_lo + step).min(cur_hi.saturating_sub(6));
                                        let next_hi = cur_hi.saturating_sub(step / 2).max(next_lo + 5);
                                        this.live_scrub_range = Some((next_lo, next_hi));
                                    } else {
                                        let next_lo = cur_lo.saturating_sub(step);
                                        let next_hi = (cur_hi + step).min(total_len - 1);
                                        if next_lo == 0 && next_hi >= total_len - 1 {
                                            this.live_scrub_range = None;
                                        } else {
                                            this.live_scrub_range = Some((next_lo, next_hi));
                                        }
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }
                        })
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        let (bounds, y_gap) = (this.net_chart_hit.0.get(), this.net_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        if rel_x >= 0.0 && rel_x <= plot_w && chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            let ix = (frac * chart_pts_len.saturating_sub(1) as f32).round() as usize;
                            this.live_drag_anchor = Some(slice_offset + ix);
                            this.live_crosshair_ix = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                        let (bounds, y_gap) = (this.net_chart_hit.0.get(), this.net_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        let next_ix = if rel_x >= 0.0 && rel_x <= plot_w && chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            Some((frac * chart_pts_len.saturating_sub(1) as f32).round() as usize)
                        } else {
                            None
                        };
                        if next_ix != this.live_crosshair_ix {
                            this.live_crosshair_ix = next_ix;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered && this.live_crosshair_ix.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |this, ev: &gpui_kit::MouseUpEvent, _, cx| {
                        let Some(anchor) = this.live_drag_anchor.take() else { return; };
                        let (bounds, y_gap) = (this.net_chart_hit.0.get(), this.net_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        let ix = if chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            (frac * chart_pts_len.saturating_sub(1) as f32).round() as usize
                        } else {
                            0
                        };
                        let abs_ix = slice_offset + ix;
                        if anchor.abs_diff(abs_ix) >= 3 {
                            this.live_scrub_range = Some((anchor.min(abs_ix), anchor.max(abs_ix)));
                            this.live_crosshair_ix = None;
                        } else {
                            this.pin_chart_index(abs_ix);
                        }
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.live_drag_anchor.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .child(
                        TelemetryAreaChart::new("ov-net-chart", view_data.clone(), |d: &ChartPoint| d.t.clone().into())
                            .interactive(!self.palette_open && self.palette_t <= 0.01)
                            .min_y_label_gap(50.0)
                            .pinned_index(pinned_ix)
                            .focused_index(focused_ix)
                            .crosshair_index(crosshair_ix)
                            .selection_range(drag_preview_range)
                            .track_layout(self.net_chart_hit.clone())
                            .series(
                                ChartSeries::new("Download", cx.theme().chart_1, 2.25, move |d: &ChartPoint| d.down_mb * scale_factor)
                                    .fill_alpha(0.28, 0.01),
                            )
                            .series(
                                ChartSeries::new("Upload", cx.theme().chart_2, 1.85, move |d: &ChartPoint| d.up_mb * scale_factor)
                                    .fill_alpha(0.18, 0.01),
                            )
                            .y_domain(0.0, net_y_ceil)
                            .min_y_ceil(min_net_ceil)
                            .y_tick_count(4)
                            .y_tick_format(|v| {
                                if v < 0.05 {
                                    "0".to_string()
                                } else if v < 10.0 {
                                    format!("{v:.1}")
                                } else {
                                    format!("{v:.0}")
                                }
                            })
                            .x_tick_count(if vw >= 740.0 { 5 } else { 3 })
                            .tooltip_value(move |d: &ChartPoint, i, _| {
                                let bps = if i == 0 { d.down_mb } else { d.up_mb } * MB;
                                format::speed_with_base(bps, unit, decimals, dec).to_string()
                            }),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(chart_readout_slot(net_readout.clone(), inspect_ix.is_some(), cx))
                    .when(inspect_ix.is_some(), |r| {
                        r.child(div().w(px(1.)).h(px(1.)).overflow_hidden().child(LiveRegion::new("ov-net-aria", net_readout)))
                    }),
            );

        let compute_cpu_chip = if latest.valid_mask & omnimeter_ipc::shm::VALID_CPU != 0
            && latest.cpu_pct.is_finite()
        {
            format!("Current CPU {:.0}%", latest.cpu_pct)
        } else {
            "Current CPU unavailable".into()
        };
        let compute_gpu_chip = if gpu_util_raw.is_finite() {
            format!("Current GPU {:.0}%", gpu_util_raw)
        } else {
            "Current GPU unavailable".into()
        };
        let compute_chart = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(section_heading(None, "Compute Utilization", cx))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .child(meta_chip(&compute_cpu_chip, Some(cx.theme().chart_3), cx))
                            .child(meta_chip(&compute_gpu_chip, Some(cx.theme().chart_4), cx)),
                    ),
            )
            .child(
                div()
                    .id("ov-compute-chart-hit")
                    .role(Role::Image)
                    .aria_label("Live CPU and GPU utilization chart. Use Left and Right arrow keys to inspect samples, Enter to pin.")
                    .focusable()
                    .tab_stop(true)
                    .rounded_md()
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |s| s.border_color(chart_focus_ring))
                    .cursor_pointer()
                    .w_full()
                    .h(px(plot_h))
                    .pt_1()
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                        handle_live_chart_key(this, ev, cx, slice_offset, chart_pts_len);
                    }))
                    .on_scroll({
                        let total_len = data.len();
                        cx.listener(move |this, ev: &ScrollEvent, window, cx| {
                            if ev.modifiers.control {
                                let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
                                if dy.abs() > 0.5 && total_len >= 8 {
                                    let (cur_lo, cur_hi) = this.live_scrub_range.unwrap_or((0, total_len - 1));
                                    let cur_span = cur_hi.saturating_sub(cur_lo).max(6);
                                    let step = (cur_span / 5).max(2);
                                    if dy > 0.0 {
                                        let next_lo = (cur_lo + step).min(cur_hi.saturating_sub(6));
                                        let next_hi = cur_hi.saturating_sub(step / 2).max(next_lo + 5);
                                        this.live_scrub_range = Some((next_lo, next_hi));
                                    } else {
                                        let next_lo = cur_lo.saturating_sub(step);
                                        let next_hi = (cur_hi + step).min(total_len - 1);
                                        if next_lo == 0 && next_hi >= total_len - 1 {
                                            this.live_scrub_range = None;
                                        } else {
                                            this.live_scrub_range = Some((next_lo, next_hi));
                                        }
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }
                        })
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        let (bounds, y_gap) = (this.compute_chart_hit.0.get(), this.compute_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        if rel_x >= 0.0 && rel_x <= plot_w && chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            let ix = (frac * chart_pts_len.saturating_sub(1) as f32).round() as usize;
                            this.live_drag_anchor = Some(slice_offset + ix);
                            this.live_crosshair_ix = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                        let (bounds, y_gap) = (this.compute_chart_hit.0.get(), this.compute_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        let next_ix = if rel_x >= 0.0 && rel_x <= plot_w && chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            Some((frac * chart_pts_len.saturating_sub(1) as f32).round() as usize)
                        } else {
                            None
                        };
                        if next_ix != this.live_crosshair_ix {
                            this.live_crosshair_ix = next_ix;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered && this.live_crosshair_ix.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |this, ev: &gpui_kit::MouseUpEvent, _, cx| {
                        let Some(anchor) = this.live_drag_anchor.take() else { return; };
                        let (bounds, y_gap) = (this.compute_chart_hit.0.get(), this.compute_chart_hit.1.get());
                        let plot_left = bounds.left().as_f32() + y_gap;
                        let plot_w = (bounds.size.width.as_f32() - y_gap).max(1.0);
                        let rel_x = ev.position.x.as_f32() - plot_left;
                        let ix = if chart_pts_len > 0 {
                            let frac = (rel_x / plot_w).clamp(0.0, 1.0);
                            (frac * chart_pts_len.saturating_sub(1) as f32).round() as usize
                        } else {
                            0
                        };
                        let abs_ix = slice_offset + ix;
                        if anchor.abs_diff(abs_ix) >= 3 {
                            this.live_scrub_range = Some((anchor.min(abs_ix), anchor.max(abs_ix)));
                            this.live_crosshair_ix = None;
                        } else {
                            this.pin_chart_index(abs_ix);
                        }
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.live_drag_anchor.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .child(
                        TelemetryAreaChart::new("ov-compute-chart", view_data, |d: &ChartPoint| d.t.clone().into())
                            .interactive(!self.palette_open && self.palette_t <= 0.01)
                            .min_y_label_gap(50.0)
                            .pinned_index(pinned_ix)
                            .focused_index(focused_ix)
                            .crosshair_index(crosshair_ix)
                            .selection_range(drag_preview_range)
                            .track_layout(self.compute_chart_hit.clone())
                            .series(
                                ChartSeries::new("CPU", cx.theme().chart_3, 2.25, |d: &ChartPoint| d.cpu_pct)
                                    .fill_alpha(0.26, 0.01),
                            )
                            .series(
                                ChartSeries::new("GPU", cx.theme().chart_4, 1.85, |d: &ChartPoint| d.gpu_pct)
                                    .fill_alpha(0.18, 0.01),
                            )
                            .y_domain(0.0, 100.0)
                            .y_tick_count(5)
                            .y_tick_format(|v| format!("{:.0}%", v.round()))
                            .x_tick_count(if vw >= 740.0 { 5 } else { 3 })
                            .reference_lines(vec![50.0, 100.0])
                            .tooltip_value(|_, _, v| format!("{v:.1}%")),
                    ),
            )
            .child(chart_readout_slot(compute_readout, inspect_ix.is_some(), cx));

        let network_panel = hairline_panel(cx)
            .overflow_hidden()
            .child(network_header)
            .child(net_chart.w_full().p_4().border_t_1().border_color(hairline));
        let compute_panel = hairline_panel(cx)
            .w_full()
            .p_4()
            .child(compute_chart.w_full());

        // Upgraded Logical Core Execution observatory with peak/average summary & crisp core cells
        let finite_cores: Vec<(usize, f32)> = cores
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| v.is_finite().then_some((i, v)))
            .collect();
        let (peak_idx, peak_val) = finite_cores
            .iter()
            .copied()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0));
        let avg_core = if finite_cores.is_empty() {
            0.0
        } else {
            finite_cores.iter().map(|(_, v)| *v).sum::<f32>() / finite_cores.len() as f32
        };
        let core_section = v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(
                h_flex()
                    .id("ov-core-head")
                    .cursor_pointer()
                    .rounded_md()
                    .px_1()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_activity_sorted(AppSortCol::Cpu, cx);
                    }))
                    .child(section_heading(None, "CPU use by logical core", cx))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .when_some(latest.cpu_throttle_summary(), |r, thr| {
                                r.child(meta_chip(
                                    &format!("Throttle: {thr}"),
                                    Some(cx.theme().yellow),
                                    cx,
                                ))
                            })
                            .when(!finite_cores.is_empty(), |r| {
                                r.child(meta_chip(
                                    &format!("Peak C{peak_idx:02} · {peak_val:.0}%"),
                                    Some(usage_accent(peak_val, cx)),
                                    cx,
                                ))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if finite_cores.is_empty() {
                                        "Per-core readings unavailable".to_owned()
                                    } else {
                                        format!("Avg {avg_core:.0}% · {} threads", cores.len())
                                    }),
                            ),
                    ),
            )
            .children(core_rows.into_iter().enumerate().map(|(row_i, slice)| {
                let mut padded_row: Vec<Option<(usize, f32)>> = slice
                    .iter()
                    .enumerate()
                    .map(|(c_i, &p)| Some((row_i * core_cols + c_i, p)))
                    .collect();
                while padded_row.len() < core_cols {
                    padded_row.push(None);
                }
                h_flex()
                    .gap_2p5()
                    .children(padded_row.into_iter().map(|slot| match slot {
                        Some((idx, p)) => {
                            let clamped = p.clamp(0.0, 100.0);
                            let accent = usage_accent(clamped, cx);
                            let active = clamped >= 15.0;
                            let core_kind = self.snap.core_kinds.get(idx).copied().unwrap_or(0);
                            let core_lbl = match core_kind {
                                2 => format!("P·C{idx:02}"),
                                1 => format!("E·C{idx:02}"),
                                _ => format!("C{idx:02}"),
                            };
                            let core_mhz = self.snap.core_mhzs.get(idx).copied().unwrap_or(0.0);
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .px_2()
                                .py_2()
                                .gap_1p5()
                                .rounded_lg()
                                .border_1()
                                .border_color(if clamped >= 65.0 {
                                    accent.opacity(0.45)
                                } else {
                                    cx.theme().border.opacity(0.55)
                                })
                                .bg(if active {
                                    cx.theme().muted
                                } else {
                                    cx.theme().secondary.opacity(0.65)
                                })
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .justify_between()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .min_w_0()
                                                .flex_shrink_0()
                                                .child(div().w(px(5.)).h(px(5.)).rounded_full().bg(
                                                    if active {
                                                        accent
                                                    } else {
                                                        cx.theme().muted_foreground.opacity(0.35)
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .font_family(
                                                            cx.theme().mono_font_family.clone(),
                                                        )
                                                        .whitespace_nowrap()
                                                        .text_color(if core_kind == 2 {
                                                            cx.theme().chart_3
                                                        } else if core_kind == 1 {
                                                            cx.theme().chart_2
                                                        } else {
                                                            cx.theme().muted_foreground
                                                        })
                                                        .child(core_lbl),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_features(tabular_nums())
                                                .font_semibold()
                                                .text_color(if clamped >= 65.0 {
                                                    accent
                                                } else {
                                                    cx.theme().foreground
                                                })
                                                .child(if core_mhz >= 400.0 && clamped >= 5.0 {
                                                    format!(
                                                        "{:.0}% · {:.1}G",
                                                        clamped,
                                                        core_mhz / 1000.0
                                                    )
                                                } else {
                                                    format!("{:.0}%", clamped)
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(5.))
                                        .rounded_full()
                                        .bg(cx.theme().background.opacity(0.65))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .w(gpui_kit::relative(clamped / 100.0))
                                                .h_full()
                                                .rounded_full()
                                                .bg(accent),
                                        ),
                                )
                                .into_any_element()
                        }
                        None => div().flex_1().into_any_element(),
                    }))
            }))
            .when(
                cores.len() > shown_cores_len || cores.len() > core_cols * 12,
                |col| {
                    col.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                            "Showing {} of {} logical threads · open System & Health for full list",
                            shown_cores_len.min(core_cols * 12),
                            cores.len()
                        )),
                    )
                },
            );

        // Clean hairline Storage & Power ledger (NO stacked nested boxes!)
        let storage_section = v_flex()
            .map(|c| {
                if vw >= 920.0 {
                    c.w(px(360.)).flex_shrink_0()
                } else {
                    c.w_full().min_w_0()
                }
            })
            .gap_3()
            .child(
                h_flex()
                    .id("ov-stor-head")
                    .cursor_pointer()
                    .rounded_md()
                    .px_1()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.push_nav_return("Live Monitor", cx);
                        this.navigate_to_page(StudioPage::Hardware, cx);
                        cx.notify();
                    }))
                    .child(section_heading(None, "Storage & Power", cx))
                    .child(meta_chip(
                        &if (latest.valid_mask & omnimeter_ipc::shm::VALID_DISK_IO) != 0
                            && latest.disk_read_bps.is_finite()
                            && latest.disk_write_bps.is_finite()
                        {
                            format!(
                                "I/O {}",
                                format::speed_with_base(
                                    (latest.disk_read_bps.max(0.0) + latest.disk_write_bps.max(0.0))
                                        as f64,
                                    self.cfg.unit,
                                    self.cfg.decimals,
                                    dec
                                )
                            )
                        } else {
                            "I/O —".into()
                        },
                        None,
                        cx,
                    )),
            )
            .children(
                self.snap
                    .disks
                    .iter()
                    .take(if compact_page { 2 } else { 4 })
                    .enumerate()
                    .map(|(i, d)| {
                        let used = d.total_bytes.saturating_sub(d.free_bytes);
                        let pct = if d.total_bytes > 0 {
                            (used as f64 / d.total_bytes as f64 * 100.0) as f32
                        } else {
                            0.0
                        };
                        let rw = format::speed_with_base(
                            (d.read_bps + d.write_bps) as f64,
                            self.cfg.unit,
                            self.cfg.decimals,
                            dec,
                        );
                        let bus_label = if d.bus_type.is_empty() {
                            "Disk"
                        } else {
                            d.bus_type.as_str()
                        };
                        v_flex()
                            .py_1p5()
                            .gap_1p5()
                            .border_b_1()
                            .border_color(hairline.opacity(0.6))
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .min_w_0()
                                            .child(
                                                Icon::new(IconName::HardDrive)
                                                    .small()
                                                    .flex_shrink_0()
                                                    .text_color(cx.theme().muted_foreground),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .flex_shrink_0()
                                                    .child(d.mount.clone()),
                                            )
                                            .child(meta_chip(bus_label, None, cx)),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_wrap()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_features(tabular_nums())
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!(
                                                        "{rw} · {} free",
                                                        format::bytes_with_unit(d.free_bytes, dec)
                                                    )),
                                            )
                                            .when(d.temp_c > 0.0, |t| {
                                                t.child(meta_chip(
                                                    &format::temp_c(d.temp_c),
                                                    Some(crate::brand::temp_accent(
                                                        d.temp_c,
                                                        self.cfg.alerts.nvme_temp_c,
                                                        cx,
                                                    )),
                                                    cx,
                                                ))
                                            }),
                                    ),
                            )
                            .child(
                                Progress::new(format!("ov-disk-{i}"))
                                    .xsmall()
                                    .color(usage_accent(pct, cx))
                                    .value(pct),
                            )
                    }),
            )
            .when(
                self.snap.disks.len() > if compact_page { 2 } else { 4 },
                |v| {
                    let shown_d = if compact_page { 2 } else { 4 };
                    v.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "+{} more drives · view in System & Health",
                                self.snap.disks.len() - shown_d
                            )),
                    )
                },
            )
            .when(
                (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0,
                |v| {
                    let has_health =
                        (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
                    let health_col = if latest.battery_health_pct >= 80.0 {
                        cx.theme().green
                    } else if latest.battery_health_pct >= 60.0 {
                        cx.theme().yellow
                    } else {
                        cx.theme().red
                    };
                    let bat_pct = latest.measured_battery_pct();
                    let pct_txt = if bat_pct.is_finite() {
                        format!("{bat_pct:.0}%")
                    } else {
                        "—".into()
                    };
                    let has_bat_pwr = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER)
                        != 0
                        && latest.battery_watts.is_finite();
                    let pwr_state = if latest.battery_charging != 0 && has_bat_pwr {
                        format!("{pct_txt} · +{:.1}W Charging", latest.battery_watts.abs())
                    } else if latest.battery_charging != 0 {
                        format!("{pct_txt} · Charging")
                    } else if latest.battery_ac_online != 0 {
                        format!("{pct_txt} · AC Online")
                    } else if has_bat_pwr && latest.battery_watts.abs() > 0.1 {
                        format!("{pct_txt} · -{:.1}W", latest.battery_watts.abs())
                    } else {
                        format!("{pct_txt} · On Battery")
                    };
                    v.child(
                        v_flex()
                            .pt_1()
                            .gap_1()
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(
                                                Icon::new(IconName::BatteryCharging)
                                                    .small()
                                                    .text_color(cx.theme().green),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(cx.theme().foreground)
                                                    .child("Battery Charge"),
                                            ),
                                    )
                                    .child(meta_chip(&pwr_state, Some(cx.theme().green), cx)),
                            )
                            .when(has_health, |b| {
                                b.child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_1p5()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("Battery Health"),
                                        )
                                        .child(meta_chip(
                                            &format!(
                                                "{:.1}% · {:.1}/{:.1}Wh · {}",
                                                latest.battery_health_pct,
                                                latest.battery_full_mwh as f32 / 1000.0,
                                                latest.battery_design_mwh as f32 / 1000.0,
                                                format::battery_cycles(latest.battery_cycles)
                                            ),
                                            Some(health_col),
                                            cx,
                                        )),
                                )
                            }),
                    )
                },
            );

        let specs = &self.snap.specs;
        let has_bat = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0;
        let has_health = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
        let health_col = if latest.battery_health_pct >= 80.0 {
            cx.theme().green
        } else if latest.battery_health_pct >= 60.0 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };
        let sys_uptime = {
            let s = specs.uptime_secs;
            let days = s / 86_400;
            let hrs = (s % 86_400) / 3600;
            let mins = (s % 3600) / 60;
            if days > 0 {
                format!("{days}d {hrs}h")
            } else if hrs > 0 {
                format!("{hrs}h {mins}m")
            } else {
                format!("{mins}m")
            }
        };
        let short_cpu = specs
            .cpu_brand
            .replace("(TM)", "")
            .replace("(R)", "")
            .replace("with Radeon Graphics", "")
            .replace("Processor", "")
            .trim()
            .to_string();
        let short_model = specs
            .system_model
            .replace("VivoBook_ASUSLaptop ", "")
            .replace("ASUSLaptop ", "")
            .trim()
            .to_string();
        let chassis_tag = if !specs.chassis_label.is_empty() {
            specs.chassis_label.as_str()
        } else {
            &self.host_chassis.1
        };
        let summary_tag = [
            short_model.as_str(),
            chassis_tag,
            short_cpu.as_str(),
            specs.power_plan.as_str(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

        let screen_active = self.snap.is_fresh() && !self.snap.screen.fg_app_name.is_empty();
        let focus_active = self.snap.is_fresh() && self.snap.screen.focus_active;
        let focus_mins = self.cfg.wellbeing.focus_minutes.clamp(1, 240);
        let wellbeing_strip = hairline_panel(cx).w_full().px_4().py_2p5().child(
            h_flex()
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap_2p5()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(cx.theme().foreground)
                                .child("Digital Wellbeing"),
                        )
                        .child(meta_chip(
                            &format!(
                                "Today {}",
                                format::duration_secs(self.snap.screen.today_secs)
                            ),
                            Some(cx.theme().primary),
                            cx,
                        ))
                        .when(screen_active, |r| {
                            let label = if !self.snap.screen.fg_context.is_empty() {
                                format!(
                                    "{} · {}",
                                    self.snap.screen.fg_app_name, self.snap.screen.fg_context
                                )
                            } else {
                                self.snap.screen.fg_app_name.clone()
                            };
                            r.child(meta_chip(&label, Some(cx.theme().chart_2), cx))
                        })
                        .when(focus_active, |r| {
                            r.child(meta_chip(
                                &format!(
                                    "Focus {}",
                                    format::countdown_secs(self.snap.screen.focus_remaining_secs)
                                ),
                                Some(cx.theme().green),
                                cx,
                            ))
                        }),
                )
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .flex_wrap()
                        .when(!focus_active, |r| {
                            r.child(
                                Button::new("ov-focus-start")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Play)
                                    .label(format!("Focus {focus_mins}m"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send_wellbeing_control(
                                            ControlCommand::StartFocus {
                                                minutes: focus_mins,
                                            },
                                            format!("Started {focus_mins}m Focus session"),
                                            cx,
                                        );
                                    })),
                            )
                        })
                        .when(focus_active, |r| {
                            r.child(
                                Button::new("ov-focus-stop")
                                    .xsmall()
                                    .danger()
                                    .icon(IconName::Square)
                                    .label("Stop Focus")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_wellbeing_control(
                                            ControlCommand::StopFocus,
                                            "Focus session stopped".into(),
                                            cx,
                                        );
                                    })),
                            )
                        })
                        .child(
                            Button::new("ov-open-st")
                                .xsmall()
                                .outline()
                                .icon(IconName::Monitor)
                                .label("Screen Time")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.push_nav_return("Live Monitor", cx);
                                    this.navigate_to_page(StudioPage::ScreenTime, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        );

        let health_report = evaluate_system_health(
            &self.snap,
            self.cfg.alerts.cpu_temp_c,
            self.cfg.alerts.gpu_temp_c,
        );
        let health_badge_col = match health_report.overall {
            HealthSeverity::Optimal => cx.theme().green,
            HealthSeverity::Advisory => cx.theme().primary,
            HealthSeverity::Warning => cx.theme().yellow,
            HealthSeverity::Critical => cx.theme().red,
        };
        let health_badge_lbl = if health_report.overall == HealthSeverity::Optimal {
            format!("Health {}% · Healthy", health_report.score_pct)
        } else {
            format!("{}% · {}", health_report.score_pct, health_report.headline)
        };
        let health_strip = hairline_panel(cx).w_full().px_4().py_2p5().child(
            h_flex()
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap_2p5()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(cx.theme().foreground)
                                .child("System & Health"),
                        )
                        .child(meta_chip(&health_badge_lbl, Some(health_badge_col), cx))
                        .when(latest.cpu_temp_c > 0.0 || latest.cpu_power_w > 0.0, |r| {
                            let (text, col) = if latest.cpu_temp_c > 0.0 {
                                let label = if latest.cpu_power_w > 0.0 {
                                    format!(
                                        "CPU {:.0}°C · {:.0}W",
                                        latest.cpu_temp_c, latest.cpu_power_w
                                    )
                                } else {
                                    format!("CPU {:.0}°C", latest.cpu_temp_c)
                                };
                                (
                                    label,
                                    Some(crate::brand::temp_accent(
                                        latest.cpu_temp_c,
                                        self.cfg.alerts.cpu_temp_c,
                                        cx,
                                    )),
                                )
                            } else {
                                (format!("CPU {:.1}W", latest.cpu_power_w), None)
                            };
                            r.child(meta_chip(&text, col, cx))
                        })
                        .when(
                            !self.cfg.studio_basic_mode
                                && (latest.soc_temp_c > 0.0 || latest.board_temp_c > 0.0),
                            |r| {
                                let t = if latest.soc_temp_c > 0.0 {
                                    latest.soc_temp_c
                                } else {
                                    latest.board_temp_c
                                };
                                let lbl = if latest.soc_temp_c > 0.0 {
                                    "SoC"
                                } else {
                                    "ACPI"
                                };
                                r.child(meta_chip(
                                    &format!("{lbl} {:.0}°C", t),
                                    Some(crate::brand::temp_accent(
                                        t,
                                        self.cfg.alerts.cpu_temp_c,
                                        cx,
                                    )),
                                    cx,
                                ))
                            },
                        )
                        .when(gpu_temp_val > 0.0, |r| {
                            r.child(meta_chip(
                                &format!("GPU {:.0}°C", gpu_temp_val),
                                Some(crate::brand::temp_accent(
                                    gpu_temp_val,
                                    self.cfg.alerts.gpu_temp_c,
                                    cx,
                                )),
                                cx,
                            ))
                        })
                        .when(has_health, |r| {
                            r.child(meta_chip(
                                &format!(
                                    "Bat Health {:.1}% · {}",
                                    latest.battery_health_pct,
                                    format::battery_cycles(latest.battery_cycles)
                                ),
                                Some(health_col),
                                cx,
                            ))
                        })
                        .when(
                            !self.cfg.studio_basic_mode
                                && has_bat
                                && latest.battery_voltage_v > 0.1,
                            |r| r.child(meta_chip(&latest.battery_electrical_text(), None, cx)),
                        )
                        .when(!self.cfg.studio_basic_mode && specs.uptime_secs > 0, |r| {
                            r.child(meta_chip(&format!("Up {sys_uptime}"), None, cx))
                        }),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_shrink_0()
                        .when(
                            !self.cfg.studio_basic_mode && !summary_tag.is_empty() && vw >= 920.0,
                            |r| {
                                r.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .max_w(px(340.))
                                        .child(summary_tag),
                                )
                            },
                        )
                        .child(
                            Button::new("ov-to-hardware")
                                .ghost()
                                .xsmall()
                                .icon(IconName::ChevronRight)
                                .label("Details")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.push_nav_return("Live Monitor", cx);
                                    this.navigate_to_page(StudioPage::Hardware, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        );

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            // Clean Editorial Header Strip (no box wrapper)
            .child(page_header_for(
                vw,
                "Throughput, latency and system load",
                IconName::Activity,
                "Live Monitor",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .when(!self.cfg.studio_basic_mode, |bar| {
                        bar.child(
                            Button::new("ov-customize-btn")
                                .small()
                                .when(self.overview_customizing, |b| b.primary())
                                .when(!self.overview_customizing, |b| b.outline())
                                .icon(IconName::LayoutGrid)
                                .label(if self.overview_customizing { "Done" } else { "Customize" })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.overview_customizing = !this.overview_customizing;
                                    cx.notify();
                                })),
                        )
                        .child({
                            let view = cx.entity().downgrade();
                            let cur_mode = self.cfg.operating_mode;
                            Button::new("ov-op-mode")
                                .small()
                                .outline()
                                .icon(IconName::SlidersHorizontal)
                                .label(format!("Mode: {}", cur_mode.label()))
                                .tooltip(cur_mode.description())
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                                    menu = menu.label("Operating & Sampling Mode");
                                    for mode in OperatingMode::ALL {
                                        let v = view.clone();
                                        let label = if mode == cur_mode {
                                            format!("✓ {}", mode.label())
                                        } else {
                                            mode.label().to_string()
                                        };
                                        menu = menu.item(
                                            PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                                let _ = v.update(cx, |this, cx| {
                                                    this.cfg.operating_mode = mode;
                                                    this.save_and_apply(window, cx);
                                                });
                                            }),
                                        );
                                    }
                                    menu
                                })
                        })
                    })
                    .child(
                        Button::new("ov-pause")
                            .small()
                            .when(self.live_paused, |b| b.primary().icon(IconName::Play).label("Resume"))
                            .when(!self.live_paused, |b| b.outline().icon(IconName::Pause).label("Pause"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_live_pause(cx);
                            })),
                    )
                    .child(segmented_tabs(
                        "live-range",
                        range_ix,
                        SegSize::Small,
                        ["1m", "5m", "15m", "1h"],
                        cx.listener(move |this, ix: &usize, _, cx| {
                            if let Some(&(sec, _)) = ranges.get(*ix) {
                                this.live_paused = false;
                                this.set_live_window(sec, cx);
                            }
                        }),
                        cx,
                    ))
                    .into_any_element(),
                cx,
            ))
            .when_some(self.quota_banner(cx), |col, banner| col.child(banner))
            .when(self.overview_customizing, |col| {
                let mut ordered_all = self.cfg.overview_widget_order.clone();
                for w in omnimeter_core::config::OverviewWidget::DEFAULT_ORDER {
                    if !ordered_all.contains(&w) {
                        ordered_all.push(w);
                    }
                }
                let total_w = ordered_all.len();
                let visible_count = ordered_all
                    .iter()
                    .filter(|w| !self.cfg.overview_hidden_widgets.contains(w))
                    .count();
                col.child(
                    hairline_panel(cx)
                        .p_3()
                        .gap_2()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child("Customize Overview Layout"))
                                        .child(meta_chip(&format!("{visible_count}/{total_w} widgets visible"), None, cx)),
                                )
                                .child(
                                    Button::new("ov-layout-reset")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::RotateCcw)
                                        .label("Reset layout")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cfg.overview_widget_order =
                                                omnimeter_core::config::OverviewWidget::DEFAULT_ORDER.to_vec();
                                            this.cfg.overview_hidden_widgets.clear();
                                            this.save_and_apply(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(ordered_all.iter().enumerate().map(|(idx, &w)| {
                                    let hidden = self.cfg.overview_hidden_widgets.contains(&w);
                                    let order_for_up = ordered_all.clone();
                                    let order_for_dn = ordered_all.clone();
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(if hidden { hairline.opacity(0.45) } else { cx.theme().primary.opacity(0.45) })
                                        .bg(cx.theme().secondary.opacity(if hidden { 0.25 } else { 0.5 }))
                                        .child(
                                            Button::new(("ov-w-vis", idx))
                                                .xsmall()
                                                .when(!hidden, |b| b.primary())
                                                .when(hidden, |b| b.outline())
                                                .disabled(!hidden && visible_count <= 1)
                                                .label(w.label())
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if this.cfg.overview_hidden_widgets.contains(&w) {
                                                        this.cfg.overview_hidden_widgets.retain(|&x| x != w);
                                                    } else if this.cfg.visible_overview_widgets().len() > 1 {
                                                        this.cfg.overview_hidden_widgets.push(w);
                                                    }
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new(("ov-w-up", idx))
                                                .xsmall()
                                                .ghost()
                                                .disabled(idx == 0)
                                                .label("↑")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let mut next = order_for_up.clone();
                                                    if idx > 0 && idx < next.len() {
                                                        next.swap(idx - 1, idx);
                                                        this.cfg.overview_widget_order = next;
                                                        this.save_and_apply(window, cx);
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new(("ov-w-dn", idx))
                                                .xsmall()
                                                .ghost()
                                                .disabled(idx + 1 >= total_w)
                                                .label("↓")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let mut next = order_for_dn.clone();
                                                    if idx + 1 < next.len() {
                                                        next.swap(idx, idx + 1);
                                                        this.cfg.overview_widget_order = next;
                                                        this.save_and_apply(window, cx);
                                                    }
                                                })),
                                        )
                                })),
                        ),
                )
            })
            .children({
                let mut w_net = Some(network_panel.into_any_element());
                let mut w_kpi = Some(kpi_band.into_any_element());
                let mut w_wb = Some(wellbeing_strip.into_any_element());
                let mut w_cmp = Some(compute_panel.into_any_element());
                let mut w_hlth = Some(health_strip.into_any_element());
                let mut w_core_stor = Some(if self.cfg.studio_basic_mode {
                    storage_section.into_any_element()
                } else if eff_vw >= 920.0 {
                    h_flex()
                        .gap(px(28.))
                        .pt_2()
                        .items_start()
                        .child(core_section)
                        .child(storage_section)
                        .into_any_element()
                } else {
                    v_flex().gap(gap).pt_2().child(core_section).child(storage_section).into_any_element()
                });
                self.cfg
                    .visible_overview_widgets()
                    .into_iter()
                    .filter_map(|w| match w {
                        omnimeter_core::config::OverviewWidget::NetworkChart => w_net.take(),
                        omnimeter_core::config::OverviewWidget::ComputeKpis => w_kpi.take(),
                        omnimeter_core::config::OverviewWidget::WellbeingStrip => w_wb.take(),
                        omnimeter_core::config::OverviewWidget::ComputeChart => w_cmp.take(),
                        omnimeter_core::config::OverviewWidget::HealthStrip => w_hlth.take(),
                        omnimeter_core::config::OverviewWidget::CoresAndStorage => w_core_stor.take(),
                    })
                    .collect::<Vec<_>>()
            })
    }
}
