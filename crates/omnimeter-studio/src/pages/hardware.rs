use crate::brand::{tabular_nums, temp_accent};
use crate::charts::{ChartSeries, TelemetryAreaChart};
use crate::pages::{info_popover, kv_row, section_heading, truncate_middle};
use crate::{
    hairline_panel, meta_chip, page_header_for, page_spacing, OmniStudio, STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, Context, IntoElement, KeyDownEvent, ParentElement, Role, Styled};
use omnimeter_core::config::{self, OperatingMode};
use omnimeter_core::format;
use omnimeter_core::health::{evaluate_system_health, HealthSeverity};
use omnimeter_sensors::battery_advisor::{
    analyze_battery_health, execute_battery_fix, BatteryFixAction, BatteryHealthSeverity,
    ChargeCapStatus,
};

impl OmniStudio {
    pub(crate) fn render_hardware(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let fresh = self.snap.is_fresh();
        let dec = self.cfg.limits.decimal_gb;
        let latest = self.snap.latest().unwrap_or_default();
        let specs = &self.snap.specs;
        let selected_gpu =
            omnimeter_sensors::gpu::select_gpu(&self.snap.gpus, &self.cfg.preferred_gpu);
        let gpu0 = selected_gpu
            .map(|(_, g)| g.clone())
            .or_else(|| self.snap.gpus.first().cloned())
            .unwrap_or_default();

        let uptime_fmt = {
            let s = specs.uptime_secs;
            let days = s / 86_400;
            let hrs = (s % 86_400) / 3600;
            let mins = (s % 3600) / 60;
            if days > 0 {
                format!("{days}d {hrs}h {mins}m")
            } else if hrs > 0 {
                format!("{hrs}h {mins}m")
            } else {
                format!("{mins}m")
            }
        };

        let has_bat = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY) != 0;
        let desktop_ac = self.is_desktop_ac_pc();
        let chassis_lbl = self.effective_chassis_label().to_string();
        let has_health = (latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_HEALTH) != 0;
        let bat_health_col = if latest.battery_health_pct >= 80.0 {
            cx.theme().green
        } else if latest.battery_health_pct >= 60.0 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };

        let cpu_temp_headline = if latest.cpu_temp_c > 0.0 {
            format::temp_c(latest.cpu_temp_c)
        } else {
            "—".into()
        };
        let cpu_temp_col = if latest.cpu_temp_c > 0.0 {
            temp_accent(latest.cpu_temp_c, self.cfg.alerts.cpu_temp_c, cx)
        } else {
            cx.theme().chart_3
        };

        let c_cpu = self.kpi_cell(
            "CPU TEMPERATURE",
            cpu_temp_headline,
            if latest.cpu_temp_c > 0.0 {
                if latest.cpu_power_w > 0.0 {
                    format!(
                        "{} · {:.1} W · {}",
                        latest.cpu_temperature_label(),
                        latest.cpu_power_w,
                        latest.sensor_age(latest.thermal_timestamp_ms)
                    )
                } else {
                    format!(
                        "{} · {}",
                        latest.cpu_temperature_label(),
                        latest.sensor_age(latest.thermal_timestamp_ms)
                    )
                }
            } else if latest.cpu_power_w > 0.0 {
                format!(
                    "{} · {:.1} W",
                    latest.cpu_temperature_diagnostic(),
                    latest.cpu_power_w
                )
            } else {
                format!(
                    "{} · {}",
                    latest.cpu_temperature_diagnostic(),
                    latest.sensor_age(latest.thermal_timestamp_ms)
                )
            },
            cpu_temp_col,
            IconName::Cpu,
            cx,
        );
        let gpu_kpi_temp = if gpu0.temp_c > 0.0 {
            gpu0.temp_c
        } else {
            latest.gpu_temp_c
        };
        let gpu_kpi_mhz = if gpu0.core_mhz > 0 {
            gpu0.core_mhz
        } else {
            latest.gpu_core_mhz
        };
        let gpu_kpi_vram = if gpu0.vram_used_bytes != u64::MAX {
            gpu0.vram_used_bytes
        } else {
            latest.vram_used_bytes
        };
        let gpu_asleep = self.snap.gpus.len() > 1
            && !(gpu0.util_3d_pct.is_finite() && gpu0.util_3d_pct >= 0.0)
            && !(gpu_kpi_temp.is_finite() && gpu_kpi_temp > 0.0)
            && gpu_kpi_mhz == 0;
        let gpu_temp_headline = if gpu_kpi_temp > 0.0 {
            format::temp_c(gpu_kpi_temp)
        } else if gpu_asleep {
            "Sleeping (RTD3)".into()
        } else {
            "Unavailable".into()
        };
        let gpu_temp_col = if gpu_kpi_temp > 0.0 {
            temp_accent(gpu_kpi_temp, self.cfg.alerts.gpu_temp_c, cx)
        } else {
            cx.theme().chart_4
        };
        let c_gpu = self.kpi_cell(
            "GPU THERMAL",
            gpu_temp_headline,
            if gpu_kpi_mhz > 0 {
                format!(
                    "{} MHz · VRAM {}",
                    gpu_kpi_mhz,
                    format::sensor_bytes_with_unit(gpu_kpi_vram, dec)
                )
            } else if gpu_asleep {
                "Discrete GPU powered down idle (RTD3 zero-watt state)".into()
            } else {
                format!(
                    "VRAM {} · {}",
                    format::sensor_bytes_with_unit(gpu_kpi_vram, dec),
                    latest.sensor_age(latest.gpu_timestamp_ms)
                )
            },
            gpu_temp_col,
            IconName::Flame,
            cx,
        );
        let compact_hw = |s: &str| -> String {
            s.replace("COMPUTER INC.", "")
                .replace("Single Language ", "")
                .replace("Windows 11 ", "Win 11 ")
                .replace("Windows 10 ", "Win 10 ")
                .replace("(TM)", "")
                .replace("(R)", "")
                .replace("  ", " ")
                .trim()
                .to_string()
        };

        let c_bat = if desktop_ac {
            self.kpi_cell(
                "POWER & CHASSIS",
                "Direct AC".into(),
                format!("{} · {}", specs.form_factor_label(false), specs.power_plan),
                cx.theme().green,
                IconName::Zap,
                cx,
            )
        } else {
            self.kpi_cell(
                "BATTERY HEALTH",
                if has_health {
                    format!("{:.1}%", latest.battery_health_pct)
                } else if has_bat {
                    format!("{:.0}%", latest.battery_pct)
                } else {
                    "AC".into()
                },
                if has_health {
                    format!(
                        "{:.1} / {:.1} Wh · {}",
                        latest.battery_full_mwh as f32 / 1000.0,
                        latest.battery_design_mwh as f32 / 1000.0,
                        if latest.battery_cycles > 0 {
                            format!("{} cycles", latest.battery_cycles)
                        } else {
                            "Cycles unavailable".into()
                        },
                    )
                } else if has_bat {
                    if latest.battery_ac_online != 0 {
                        "AC Connected".into()
                    } else {
                        "On Battery".into()
                    }
                } else {
                    "No active battery · Direct AC".into()
                },
                if has_health {
                    bat_health_col
                } else {
                    cx.theme().green
                },
                IconName::BatteryCharging,
                cx,
            )
        };
        let ac_bat_idle = is_ac_battery_idle(has_bat, &latest);
        let (eff_label, eff_title, eff_sub) = if desktop_ac {
            if latest.cpu_power_w > 0.0 {
                (
                    "PACKAGE POWER (AC)",
                    format!("{:.1} W", latest.cpu_power_w),
                    format!("{} · Up {uptime_fmt}", latest.cpu_temperature_label()),
                )
            } else if fresh && gpu0.power_w.is_finite() && gpu0.power_w > 0.0 {
                (
                    "GPU BOARD POWER",
                    format!("{:.1} W", gpu0.power_w),
                    format!("{} · Up {uptime_fmt}", compact_hw(&gpu0.name)),
                )
            } else if latest.memory_valid() && latest.ram_total_bytes > 0 {
                (
                    "SYSTEM MEMORY",
                    format!("{:.0}%", latest.memory_percent()),
                    format!(
                        "{} / {} · Up {uptime_fmt}",
                        format::sensor_bytes_with_unit(latest.ram_used_bytes, dec),
                        format::sensor_bytes_with_unit(latest.ram_total_bytes, dec),
                    ),
                )
            } else {
                (
                    "PLATFORM UPTIME",
                    uptime_fmt.clone(),
                    specs.power_plan.clone(),
                )
            }
        } else if ac_bat_idle {
            let volt_part = if latest.battery_voltage_v > 0.1 {
                format!("{:.2}V · ", latest.battery_voltage_v)
            } else {
                String::new()
            };
            if latest.cpu_power_w > 0.0 {
                (
                    "PACKAGE POWER (AC)",
                    format!("{:.1} W", latest.cpu_power_w),
                    format!(
                        "{} · {volt_part}{}",
                        latest.cpu_power_label(),
                        specs.power_plan
                    ),
                )
            } else {
                (
                    "BATTERY POWER",
                    "AC Idle".into(),
                    format!("0.0 W bat · {volt_part}{}", specs.power_plan),
                )
            }
        } else {
            let title = if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER != 0 {
                latest.battery_power_text()
            } else if latest.cpu_power_w > 0.0 {
                format!("{:.1} W", latest.cpu_power_w)
            } else {
                "Unavailable".into()
            };
            let sub = if has_bat && latest.battery_voltage_v > 0.1 {
                format!(
                    "{:.2}V · {} · {}",
                    latest.battery_voltage_v,
                    if latest.battery_ac_online != 0 {
                        "AC"
                    } else {
                        "Bat"
                    },
                    specs.power_plan
                )
            } else {
                specs.power_plan.clone()
            };
            let lbl = if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER == 0
                && latest.cpu_power_w > 0.0
            {
                "CPU POWER"
            } else {
                "BATTERY POWER"
            };
            let sub = if lbl == "CPU POWER" {
                format!("{} · {}", latest.cpu_power_label(), sub)
            } else {
                sub
            };
            (lbl, title, sub)
        };
        let c_eff = self.kpi_cell(
            eff_label,
            eff_title,
            eff_sub,
            cx.theme().primary,
            IconName::Zap,
            cx,
        );

        let eff_vw = super::eff_viewport_w(vw, cx);
        let kpi_band = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if eff_vw >= 910.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(c_cpu.border_r_1().border_color(hairline))
                    .child(c_gpu.border_r_1().border_color(hairline))
                    .child(c_bat.border_r_1().border_color(hairline))
                    .child(c_eff)
                    .into_any_element()
            } else if eff_vw >= 640.0 {
                v_flex()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .border_b_1()
                            .border_color(hairline)
                            .child(c_cpu.border_r_1().border_color(hairline))
                            .child(c_gpu),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .child(c_bat.border_r_1().border_color(hairline))
                            .child(c_eff),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(c_cpu.border_b_1().border_color(hairline))
                    .child(c_gpu.border_b_1().border_color(hairline))
                    .child(c_bat.border_b_1().border_color(hairline))
                    .child(c_eff)
                    .into_any_element()
            });

        // Compact Thermal sensor bars (with eased progress fill when animations are active)
        let mut thermal_rows: Vec<(String, String, f32, f32, gpui_kit::Hsla)> = Vec::new();
        if latest.cpu_temp_c > 0.0 {
            let disp = if self.cfg.effective_animations() && self.display_cpu_temp > 0.0 {
                self.display_cpu_temp
            } else {
                latest.cpu_temp_c
            };
            thermal_rows.push((
                "CPU sensor".into(),
                latest.cpu_temperature_label().into(),
                latest.cpu_temp_c,
                disp,
                temp_accent(latest.cpu_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        if latest.soc_temp_c > 0.0 {
            let disp = if self.cfg.effective_animations() && self.display_soc_temp > 0.0 {
                self.display_soc_temp
            } else {
                latest.soc_temp_c
            };
            thermal_rows.push((
                "SoC Fabric".into(),
                "Uncore".into(),
                latest.soc_temp_c,
                disp,
                temp_accent(latest.soc_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        if gpu_kpi_temp > 0.0 {
            let disp = if selected_gpu.is_none_or(|(idx, _)| idx == 0)
                && self.cfg.effective_animations()
                && self.display_gpu_temp > 0.0
            {
                self.display_gpu_temp
            } else {
                gpu_kpi_temp
            };
            thermal_rows.push((
                "GPU temperature".into(),
                compact_hw(&gpu0.name),
                gpu_kpi_temp,
                disp,
                temp_accent(gpu_kpi_temp, self.cfg.alerts.gpu_temp_c, cx),
            ));
        }
        let gpu_hotspot_val = if gpu0.hotspot_c > 0.0 {
            gpu0.hotspot_c
        } else if selected_gpu.is_none_or(|(idx, _)| idx == 0) {
            latest.gpu_hotspot_c
        } else {
            0.0
        };
        if gpu_hotspot_val > 0.0 {
            thermal_rows.push((
                "GPU Hotspot".into(),
                "Junction".into(),
                gpu_hotspot_val,
                gpu_hotspot_val,
                temp_accent(gpu_hotspot_val, self.cfg.alerts.gpu_temp_c + 10.0, cx),
            ));
        }
        if latest.board_temp_c > 0.0 {
            let disp = if self.cfg.effective_animations() && self.display_board_temp > 0.0 {
                self.display_board_temp
            } else {
                latest.board_temp_c
            };
            let acpi_sub = if specs.acpi_zone.is_empty() {
                "Hottest reported zone".to_string()
            } else {
                specs.acpi_zone.clone()
            };
            thermal_rows.push((
                "ACPI thermal zone".into(),
                acpi_sub,
                latest.board_temp_c,
                disp,
                temp_accent(latest.board_temp_c, self.cfg.alerts.cpu_temp_c, cx),
            ));
        }
        for d in group_disk_thermals(&self.snap.disks) {
            thermal_rows.push((
                d.label,
                d.model,
                d.temp_c,
                d.temp_c,
                temp_accent(d.temp_c, self.cfg.alerts.nvme_temp_c, cx),
            ));
        }
        if latest.battery_temp_c > 0.0 {
            let disp = if self.cfg.effective_animations() && self.display_bat_temp > 0.0 {
                self.display_bat_temp
            } else {
                latest.battery_temp_c
            };
            thermal_rows.push((
                "Battery".into(),
                specs.battery_name.clone(),
                latest.battery_temp_c,
                disp,
                temp_accent(latest.battery_temp_c, 45.0, cx),
            ));
        }

        let thermal_section = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(section_heading(None, "Thermals", cx))
                            .child(info_popover(
                                "hw-tip-thermals",
                                "Sensor scope",
                                "Explain hardware thermal telemetry",
                                "CPU package power uses Windows Energy Meter when exposed. CPU temperature prefers native AMD driver sensors, optional PawnIO or Intel Power Gadget readers, or an already-running LibreHardwareMonitor WMI provider. Firmware ACPI zones stay separate and are never relabeled as CPU readings. Shared physical drives report one combined sensor.".into(),
                                cx,
                            )),
                    )
                    .child(meta_chip(&format!("{} readings", thermal_rows.len()), None, cx)),
            )
            .when(thermal_rows.is_empty(), |col| {
                col.child(div().py_3().text_xs().text_color(cx.theme().muted_foreground).child("No thermal sensors exposed."))
            })
            .when(
                !(latest.cpu_temp_c.is_finite() && latest.cpu_temp_c > 0.0)
                    && latest.cpu_temp_diag != 0,
                |col| {
                col.child(
                    div()
                        .pt_1()
                        .text_size(px(10.5))
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("CPU temperature: {}", latest.cpu_temperature_diagnostic())),
                )
            })
            .children(thermal_rows.into_iter().enumerate().map(|(i, (label, sub, temp_c, disp_c, col))| {
                let norm = ((disp_c - 20.0) / 80.0 * 100.0).clamp(0.0, 100.0);
                let sensor_tip = |label: &str, temp_c: f32| -> String {
                    match label {
                        "CPU sensor" => format!("{} reports {temp_c:.0}°C. Sensor scope and thermal limits depend on the processor and firmware.", latest.cpu_temperature_label()),
                        "SoC Fabric" => format!("AMD driver-reported SoC temperature ({temp_c:.0}°C)."),
                        "GPU temperature" => format!("Graphics temperature reported by the driver ({temp_c:.0}°C)."),
                        "GPU Hotspot" => format!("Peak junction temperature inside the GPU silicon ({temp_c:.0}°C). Can run 10–15°C warmer than Edge under load."),
                        "ACPI thermal zone" => {
                            if specs.acpi_zone.is_empty() {
                                format!("Hottest ACPI thermal zone reported by firmware ({temp_c:.0}°C). Firmware has not identified its physical location.")
                            } else {
                                format!("Firmware ACPI zone {} reported {temp_c:.0}°C.", specs.acpi_zone)
                            }
                        }
                        "Battery" => format!("Internal battery BMS thermistor ({temp_c:.0}°C). Li-Ion longevity degrades fastest above 35°C, especially while at 100% SoC."),
                        _ => format!("Drive temperature reported by the storage controller ({temp_c:.0}°C). Volumes on the same physical device share this sensor."),
                    }
                };
                let tip_body = sensor_tip(&label, temp_c);
                let tip_title = label.clone();
                v_flex()
                    .id(format!("hw-therm-row-{i}"))
                    .gap_1()
                    .py_0p5()
                    .rounded_sm()
                    .tooltip(move |window, cx| {
                        let t_title = tip_title.clone();
                        let t_body = tip_body.clone();
                        Tooltip::element(move |_, cx| {
                            v_flex()
                                .max_w(px(280.))
                                .py_1()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(t_title.clone()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t_body.clone()))
                        })
                        .build(window, cx)
                    })
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .gap_1p5()
                                    .items_center()
                                    .min_w_0()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).flex_shrink_0().child(label))
                                    .when(!sub.is_empty(), |r| {
                                        r.child(div().text_size(px(10.5)).text_color(cx.theme().muted_foreground).truncate().child(format!("· {sub}")))
                                    }),
                            )
                            .child(meta_chip(&format::temp_c(temp_c), Some(col), cx)),
                    )
                    .child(Progress::new(format!("hw-temp-{i}")).xsmall().color(col).value(norm))
            }));

        let avg_bat_w: Option<f32> = if !self.bat_rate_samples.is_empty() {
            let sum: f32 = self.bat_rate_samples.iter().copied().sum();
            Some(sum / self.bat_rate_samples.len() as f32)
        } else if latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER != 0
            && latest.battery_watts.is_finite()
            && latest.battery_watts.abs() > 0.15
        {
            Some(latest.battery_watts)
        } else {
            None
        };
        let bat_eta =
            if has_bat && latest.battery_life_secs < 86_400 * 4 && latest.battery_life_secs > 0 {
                let h = latest.battery_life_secs / 3600;
                let m = (latest.battery_life_secs % 3600) / 60;
                format!("~{h}h {m}m left")
            } else if has_bat && latest.battery_ac_online == 0 {
                if let Some(w) = avg_bat_w.filter(|&w| w < -0.4 && latest.battery_remaining_mwh > 0)
                {
                    let hrs = (latest.battery_remaining_mwh as f32 / 1000.0) / w.abs();
                    let mins = (hrs * 60.0).round() as u32;
                    format!("~{}h {}m left ({:.1}W)", mins / 60, mins % 60, w.abs())
                } else {
                    "On battery".into()
                }
            } else if latest.battery_charging != 0 {
                if let Some(w) = avg_bat_w.filter(|&w| {
                    w > 0.4 && latest.battery_full_mwh > 0 && latest.battery_pct < 80.0
                }) {
                    let wh_to_80 = ((latest.battery_full_mwh as f32 * 0.80)
                        - latest.battery_remaining_mwh as f32)
                        .max(0.0)
                        / 1000.0;
                    let mins = ((wh_to_80 / w) * 60.0).round() as u32;
                    format!("Charging · ~{}m to 80%", mins.max(1))
                } else {
                    "Charging".into()
                }
            } else if latest.battery_ac_online != 0 {
                "Plugged in · Not charging".into()
            } else {
                "—".into()
            };

        let wear_pct_val = (100.0 - latest.battery_health_pct).max(0.0);
        let lost_wh_val = ((latest
            .battery_design_mwh
            .saturating_sub(latest.battery_full_mwh)) as f32)
            / 1000.0;

        let battery_section = v_flex()
            .flex_1()
            .min_w_0()
            .p_3p5()
            .gap_2()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(section_heading(None, if desktop_ac { "Power & Platform" } else { "Battery Health" }, cx))
                            .child(info_popover(
                                "hw-tip-bat",
                                if desktop_ac { "Desktop AC Platform" } else { "Measured BMS" },
                                if desktop_ac {
                                    "Explain Desktop power & platform metrics"
                                } else {
                                    "Explain ACPI Battery Management System readings"
                                },
                                if desktop_ac {
                                    "Detected a desktop or workstation chassis without an internal battery. Windows supplies power directly via AC mains without BMS cell wear telemetry.".into()
                                } else {
                                    "Measured directly from the ACPI Battery Management System via IOCTL_BATTERY_QUERY_INFORMATION. Hover metrics below for capacity retention and cycle details.".into()
                                },
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(meta_chip(
                                if desktop_ac { "Direct AC" } else { "Measured (ACPI BMS)" },
                                None,
                                cx,
                            ))
                            .child(meta_chip(
                                if has_bat {
                                    &specs.battery_name
                                } else if !chassis_lbl.is_empty() {
                                    &chassis_lbl
                                } else if desktop_ac {
                                    "Desktop PC"
                                } else {
                                    "No battery"
                                },
                                Some(if has_health { bat_health_col } else { cx.theme().green }),
                                cx,
                            )),
                    ),
            )
            .when(!has_bat && desktop_ac, |col| {
                let pkg_power = if latest.cpu_power_w > 0.0 {
                    format!("{:.1} W ({})", latest.cpu_power_w, latest.cpu_power_label())
                } else if fresh && gpu0.power_w.is_finite() && gpu0.power_w > 0.0 {
                    format!("{:.1} W ({})", gpu0.power_w, compact_hw(&gpu0.name))
                } else {
                    "AC Mains".into()
                };
                let mem_commit = format!(
                    "{} commit · {} standby",
                    format::bytes_with_unit(self.snap.ram_commit_bytes, dec),
                    format::bytes_with_unit(self.snap.ram_standby_bytes, dec),
                );
                col.child(kv_row("Power source", "Direct AC Mains (No battery)", false, None, cx))
                    .child(kv_row("Form factor", specs.form_factor_label(false), false, None, cx))
                    .child(kv_row("Power plan", specs.power_plan.clone(), false, Some(cx.theme().green), cx))
                    .child(kv_row("Measured draw", pkg_power, false, None, cx))
                    .child(kv_row("Memory pool", mem_commit, false, None, cx))
                    .child(kv_row("Uptime", uptime_fmt.clone(), false, None, cx))
            })
            .when(!has_bat && !desktop_ac, |col| {
                col.child(div().py_3().text_xs().text_color(cx.theme().muted_foreground).child("No active battery detected · Running on Direct AC power."))
            })
            .when(has_bat, |col| {
                let row = |id: &'static str, k: &'static str, v: String, tip_title: &'static str, tip_body: String| {
                    h_flex()
                        .id(id)
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(hairline.opacity(0.5))
                        .tooltip(move |window, cx| {
                            let body = tip_body.clone();
                            Tooltip::element(move |_, cx| {
                                v_flex()
                                    .max_w(px(280.))
                                    .py_1()
                                    .gap_1()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(tip_title))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(body.clone()))
                            })
                            .build(window, cx)
                        })
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child(k))
                        .child(div().text_xs().font_features(tabular_nums()).font_medium().text_color(cx.theme().foreground).truncate().child(v))
                };
                col.when(has_health, |b| {
                    let ret_tip = format!(
                        "FullChargedCapacity ({:.2} Wh) ÷ DesignedCapacity ({:.2} Wh) = {:.1}%.\nReported shortfall from design: {:.2} Wh ({:.1}%).",
                        latest.battery_full_mwh as f32 / 1000.0,
                        latest.battery_design_mwh as f32 / 1000.0,
                        latest.battery_health_pct,
                        lost_wh_val,
                        wear_pct_val,
                    );
                    b.child(
                        v_flex()
                            .id("hw-bat-ret-row")
                            .gap_1()
                            .pb_1()
                            .tooltip(move |window, cx| {
                                let body = ret_tip.clone();
                                Tooltip::element(move |_, cx| {
                                    v_flex()
                                        .max_w(px(290.))
                                        .py_1()
                                        .gap_1()
                                        .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child("Capacity Retention Formula"))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(body.clone()))
                                })
                                .build(window, cx)
                            })
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .justify_between()
                                    .items_center()
                                    .child(div().text_xs().font_medium().text_color(cx.theme().foreground).child("Retention"))
                                    .child(meta_chip(
                                        &format!("{:.1}% · {:.1}% wear", latest.battery_health_pct, wear_pct_val),
                                        Some(bat_health_col),
                                        cx,
                                    )),
                            )
                            .child(Progress::new("hw-bat-health").xsmall().color(bat_health_col).value(
                                (if self.cfg.effective_animations() && self.display_bat_health > 0.0 { self.display_bat_health } else { latest.battery_health_pct }).clamp(0.0, 100.0)
                            )),
                    )
                })
                .child(row(
                    "hw-bat-chg",
                    "Charge",
                    format!("{:.0}% · {}", latest.battery_pct, bat_eta),
                    "State of Charge (SoC)",
                    "Current charge and charging state reported by Windows.".into(),
                ))
                .child(row(
                    "hw-bat-cap",
                    "Capacity",
                    if has_health {
                        format!(
                            "{:.1} / {:.1} Wh",
                            latest.battery_full_mwh as f32 / 1000.0,
                            latest.battery_design_mwh as f32 / 1000.0
                        )
                    } else {
                        "Unavailable".into()
                    },
                    "Full vs Factory Design",
                    format!(
                        "Factory design: {:.2} Wh · Current full capacity: {:.2} Wh · Capacity lost: {:.2} Wh.",
                        latest.battery_design_mwh as f32 / 1000.0,
                        latest.battery_full_mwh as f32 / 1000.0,
                        lost_wh_val,
                    ),
                ))
                .child(row(
                    "hw-bat-rem",
                    "Remaining",
                    if latest.battery_remaining_mwh > 0 || latest.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_REMAINING != 0 {
                        format!("{:.2} Wh ({} mWh)", latest.battery_remaining_mwh as f32 / 1000.0, latest.battery_remaining_mwh)
                    } else {
                        "Unavailable".into()
                    },
                    "Live Stored Energy",
                    "Instantaneous remaining watt-hours reported by the Embedded Controller fuel gauge.".into(),
                ))
                .child(
                    h_flex()
                        .id("hw-bat-cyc-row")
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(hairline.opacity(0.5))
                        .tooltip(move |window, cx| {
                            let msg = if latest.battery_cycles > 0 && has_health {
                                let per100 = (wear_pct_val / latest.battery_cycles as f32) * 100.0;
                                format!(
                                    "{} reported cycles. The capacity difference from design averages {:.1}% per 100 reported cycles. This single reading does not establish a cause or a trend.",
                                    latest.battery_cycles, per100
                                )
                            } else {
                                "Full charge-equivalent cycles tracked by the laptop battery Embedded Controller.".into()
                            };
                            Tooltip::element(move |_, cx| {
                                v_flex()
                                    .max_w(px(290.))
                                    .py_1()
                                    .gap_1()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child("Cycle Count & Wear Rate"))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(msg.clone()))
                            })
                            .build(window, cx)
                        })
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).flex_shrink_0().child("Cycles"))
                        .child(meta_chip(
                            &if latest.battery_cycles > 0 { format!("{} cycles", latest.battery_cycles) } else { "Unavailable".into() },
                            Some(cx.theme().primary),
                            cx,
                        )),
                )
                .child(row(
                    "hw-bat-elec",
                    "Electrical",
                    latest.battery_electrical_text(),
                    "Pack voltage and power",
                    "Windows reports voltage and charge or discharge power separately.".into(),
                ))
            });

        let dual_health = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if eff_vw >= 880.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(thermal_section.border_r_1().border_color(hairline))
                    .child(battery_section)
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(thermal_section.border_b_1().border_color(hairline))
                    .child(battery_section)
                    .into_any_element()
            });

        let focus_ring = cx.theme().ring;
        let spec_row =
            |id: &'static str, k: &'static str, v: String, _highlight: bool, last: bool| {
                let full = if v.is_empty() { "—".to_string() } else { v };
                let disp = truncate_middle(&full, 44);
                let copy_val = full.clone();
                let copy_key_val = full.clone();
                let tip_v = full;
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(format!("Copy {k}: {tip_v}"))
                    .focusable()
                    .tab_stop(true)
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |s| s.border_color(focus_ring))
                    .cursor_pointer()
                    .when(!last, |r| {
                        r.border_b_1().border_color(hairline.opacity(0.5))
                    })
                    .tooltip(move |window, cx| {
                        Tooltip::new(format!("{tip_v} (click to copy)")).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            copy_val.clone(),
                        ));
                        this.status_is_err = false;
                        this.status_toast = Some(format!("Copied {k}: {copy_val}"));
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                        if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                copy_key_val.clone(),
                            ));
                            this.status_is_err = false;
                            this.status_toast = Some(format!("Copied {k}: {copy_key_val}"));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(kv_row(k, disp, false, None, cx))
            };

        let fmt_cache = |kb: u32| -> String {
            if kb >= 1024 {
                format!("{:.0} MiB", kb as f32 / 1024.0)
            } else if kb > 0 {
                format!("{kb} KiB")
            } else {
                "—".into()
            }
        };

        let vendor_short = compact_hw(&specs.system_manufacturer);
        let os_short = compact_hw(&specs.os_version)
            .replace("(Build ", "· ")
            .replace(')', "");
        let dev_specs = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_1()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(section_heading(None, "Device & OS", cx))
                    .when(!vendor_short.is_empty(), |r| {
                        r.child(meta_chip(&vendor_short, Some(cx.theme().primary), cx))
                    }),
            )
            .child(spec_row(
                "hw-spec-model",
                "Model",
                compact_hw(&specs.system_model),
                true,
                false,
            ))
            .child(spec_row(
                "hw-spec-board",
                "Board",
                specs.baseboard.clone(),
                false,
                false,
            ))
            .child(spec_row(
                "hw-spec-bios",
                "BIOS",
                specs.bios_version.clone(),
                false,
                false,
            ))
            .child(spec_row("hw-spec-os", "OS", os_short, true, false))
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .py_1p5()
                    .child(
                        div()
                            .w(px(74.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .flex_shrink_0()
                            .child("Plan · Up"),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1p5()
                            .items_center()
                            .justify_end()
                            .min_w_0()
                            .child(meta_chip(&specs.power_plan, Some(cx.theme().green), cx))
                            .child(meta_chip(&uptime_fmt, None, cx)),
                    ),
            );

        let topo_str = if specs.cpu_e_cores > 0 {
            format!(
                "{}C ({}P/{}E) · {}T",
                specs.cpu_phys_cores, specs.cpu_p_cores, specs.cpu_e_cores, specs.cpu_threads
            )
        } else {
            match (specs.cpu_phys_cores, specs.cpu_threads) {
                (0, 0) => "Topology unavailable".into(),
                (0, threads) => format!("{threads} threads"),
                (cores, threads) => format!("{cores}C / {threads}T"),
            }
        };
        let cache_str = format!(
            "L1 {} · L2 {} · L3 {}",
            fmt_cache(specs.l1_cache_kb),
            fmt_cache(specs.l2_cache_kb),
            fmt_cache(specs.l3_cache_kb)
        );
        let clocks_str = if fresh && latest.cpu_mhz > 0.0 {
            let thr = latest.cpu_throttle_summary();
            if let Some(t) = thr {
                format!(
                    "{} base · {} live · Throttle: {t}",
                    format::ghz(specs.cpu_base_mhz as f32),
                    format::ghz(latest.cpu_mhz)
                )
            } else {
                format!(
                    "{} base · {} live",
                    format::ghz(specs.cpu_base_mhz as f32),
                    format::ghz(latest.cpu_mhz)
                )
            }
        } else {
            format!("{} base", format::ghz(specs.cpu_base_mhz as f32))
        };
        let ram_str = format::ram_summary_with_unit(&compact_hw(&specs.ram_summary), dec);
        let paging_str = if fresh {
            format!(
                "{:.0} pages/s · {:.1} hard faults/s",
                self.snap.ram_pages_per_sec, self.snap.ram_page_reads_per_sec
            )
        } else {
            "—".into()
        };

        let cpu_specs = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_1()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(section_heading(None, "Compute & Memory", cx))
                    .child(meta_chip(&topo_str, Some(cx.theme().chart_3), cx)),
            )
            .child(spec_row(
                "hw-spec-cpu",
                "Processor",
                compact_hw(&specs.cpu_brand),
                true,
                false,
            ))
            .child(spec_row("hw-spec-cache", "Cache", cache_str, false, false))
            .child(spec_row(
                "hw-spec-clocks",
                "Clocks",
                clocks_str,
                true,
                false,
            ))
            .child(spec_row("hw-spec-ram", "Memory", ram_str, true, false))
            .child({
                let has_pools = fresh
                    && (self.snap.ram_kernel_paged_bytes > 0
                        || self.snap.ram_kernel_nonpaged_bytes > 0);
                spec_row(
                    "hw-spec-paging",
                    "Paging",
                    paging_str,
                    false,
                    !has_pools && self.snap.system_fan_rpm == 0,
                )
            })
            .when(
                fresh
                    && (self.snap.ram_kernel_paged_bytes > 0
                        || self.snap.ram_kernel_nonpaged_bytes > 0),
                |c| {
                    let pools_txt = format!(
                        "Paged {} · Non-Paged {}",
                        format::bytes_with_unit(self.snap.ram_kernel_paged_bytes, dec),
                        format::bytes_with_unit(self.snap.ram_kernel_nonpaged_bytes, dec),
                    );
                    c.child(spec_row(
                        "hw-spec-pools",
                        "Kernel Pools",
                        pools_txt,
                        false,
                        self.snap.system_fan_rpm == 0,
                    ))
                },
            )
            .when(self.snap.system_fan_rpm > 0, |c| {
                let fan_txt = if self.snap.system_fan_label.is_empty() {
                    format!("{} RPM", self.snap.system_fan_rpm)
                } else {
                    format!(
                        "{} RPM ({})",
                        self.snap.system_fan_rpm, self.snap.system_fan_label
                    )
                };
                c.child(spec_row("hw-spec-fan", "Cooling Fan", fan_txt, false, true))
            });

        let gpu_col = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_1p5()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(section_heading(None, "Graphics Adapters", cx))
                    .child(meta_chip(
                        &format!("{} GPU", self.snap.gpus.len()),
                        Some(cx.theme().chart_4),
                        cx,
                    )),
            )
            .children(self.snap.gpus.iter().enumerate().map(|(i, g)| {
                let is_active = selected_gpu.is_some_and(|(idx, _)| idx == i);
                let multi_gpu = self.snap.gpus.len() > 1;
                let g_name = g.name.clone();
                let vram_txt = if g.vram_used_bytes != u64::MAX && g.vram_total_bytes > 0 {
                    let base = format!(
                        "{} / {}",
                        format::sensor_bytes_with_unit(g.vram_used_bytes, dec),
                        format::bytes_with_unit(g.vram_total_bytes, dec)
                    );
                    if g.shared_used_bytes > 0 && g.shared_used_bytes != u64::MAX {
                        format!(
                            "{base} · {} shared",
                            format::bytes_with_unit(g.shared_used_bytes, dec)
                        )
                    } else {
                        base
                    }
                } else if g.vram_total_bytes > 0 {
                    format!(
                        "{} capacity",
                        format::bytes_with_unit(g.vram_total_bytes, dec)
                    )
                } else {
                    "Unavailable".into()
                };
                let mut clock_parts: Vec<String> = Vec::new();
                if fresh && g.core_mhz > 0 {
                    clock_parts.push(format!("{} MHz core", g.core_mhz));
                }
                if fresh && g.mem_mhz > 0 {
                    clock_parts.push(format!("{} MHz mem", g.mem_mhz));
                }
                if fresh && g.power_w > 0.0 {
                    clock_parts.push(format!("{:.1} W", g.power_w));
                }
                if fresh && g.fan_rpm > 0 {
                    clock_parts.push(format!("{} RPM", g.fan_rpm));
                }
                let clocks_txt = if clock_parts.is_empty() {
                    "—".to_string()
                } else {
                    clock_parts.join(" · ")
                };
                let mut engine_parts: Vec<String> = Vec::new();
                if fresh && g.util_3d_pct >= 0.0 {
                    engine_parts.push(format!("3D {:.0}%", g.util_3d_pct));
                }
                if fresh && g.util_copy_pct >= 0.5 {
                    engine_parts.push(format!("Copy {:.0}%", g.util_copy_pct));
                }
                if fresh && g.util_encode_pct >= 0.5 {
                    engine_parts.push(format!("Encode {:.0}%", g.util_encode_pct));
                }
                if fresh && g.util_decode_pct >= 0.5 {
                    engine_parts.push(format!("Decode {:.0}%", g.util_decode_pct));
                }
                if fresh && g.hotspot_c > 0.0 {
                    engine_parts.push(format!("Hotspot {}", format::temp_c(g.hotspot_c)));
                }
                let engines_txt = if engine_parts.is_empty() {
                    "—".to_string()
                } else {
                    engine_parts.join(" · ")
                };
                let gpu_kv = |k: &'static str, val: String, highlight: bool, last: bool| {
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_3()
                        .py_1()
                        .when(!last, |r| {
                            r.border_b_1().border_color(hairline.opacity(0.45))
                        })
                        .child(
                            div()
                                .w(px(64.))
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .flex_shrink_0()
                                .child(k),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_right()
                                .text_xs()
                                .font_features(tabular_nums())
                                .truncate()
                                .map(|d| {
                                    if highlight {
                                        d.font_semibold().text_color(cx.theme().foreground)
                                    } else {
                                        d.font_medium()
                                            .text_color(cx.theme().foreground.opacity(0.9))
                                    }
                                })
                                .child(val),
                        )
                };
                v_flex()
                    .gap_0p5()
                    .py_1p5()
                    .when(i + 1 < self.snap.gpus.len(), |r| {
                        r.border_b_1().border_color(hairline.opacity(0.6))
                    })
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .pb_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .truncate()
                                    .child(compact_hw(&g.name)),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_shrink_0()
                                    .when(is_active, |row| {
                                        row.child(meta_chip(
                                            "Primary · Active",
                                            Some(cx.theme().green),
                                            cx,
                                        ))
                                    })
                                    .when(multi_gpu && !is_active, |row| {
                                        row.child(
                                            Button::new(format!("gpu-pin-{i}"))
                                                .xsmall()
                                                .outline()
                                                .label("Use in Monitor")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.cfg.preferred_gpu = g_name.clone();
                                                        this.save_and_apply(window, cx);
                                                    },
                                                )),
                                        )
                                    }),
                            ),
                    )
                    .child(gpu_kv("VRAM", vram_txt, true, false))
                    .child(gpu_kv("Clocks", clocks_txt, false, false))
                    .child(gpu_kv("Engines", engines_txt, false, true))
            }));

        let unit_speed = self.cfg.unit;
        let dec_speed = self.cfg.decimals;
        let disk_count = self.snap.disks.len();
        let disk_col = v_flex()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_1p5()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(section_heading(None, "Storage Volumes", cx))
                    .child(meta_chip(
                        &format!("{disk_count} volumes"),
                        Some(cx.theme().primary),
                        cx,
                    )),
            )
            .children(self.snap.disks.iter().enumerate().map(|(i, d)| {
                let bus_label = d.bus_type.trim();
                let raw_model = compact_hw(d.model.trim());
                let model_clean = if !bus_label.is_empty()
                    && raw_model
                        .to_ascii_lowercase()
                        .starts_with(&bus_label.to_ascii_lowercase())
                {
                    raw_model[bus_label.len()..]
                        .trim_start_matches([' ', '-', '·', ':'])
                        .trim()
                        .to_string()
                } else {
                    raw_model
                };
                let (cap_label, low_space, used_pct) =
                    if d.total_bytes > 0 && d.free_bytes <= d.total_bytes {
                        let free_pct = (d.free_bytes as f64 / d.total_bytes as f64) * 100.0;
                        let used = (100.0 - free_pct as f32).clamp(0.0, 100.0);
                        (
                            format!(
                                "{} free of {} ({:.0}% used)",
                                format::bytes_with_unit(d.free_bytes, dec),
                                format::bytes_with_unit(d.total_bytes, dec),
                                used
                            ),
                            free_pct < 10.0,
                            used,
                        )
                    } else {
                        (format::bytes_with_unit(d.total_bytes, dec), false, 0.0)
                    };
                let bar_col = if used_pct >= 90.0 {
                    cx.theme().red
                } else if used_pct >= 80.0 {
                    cx.theme().yellow
                } else {
                    cx.theme().primary
                };
                let rw_total = d.read_bps.max(0.0) + d.write_bps.max(0.0);
                let mut health_parts: Vec<String> = Vec::new();
                if fresh && rw_total > 1024.0 {
                    health_parts.push(format!(
                        "R {} · W {}",
                        format::speed_with_base(
                            d.read_bps.max(0.0) as f64,
                            unit_speed,
                            dec_speed,
                            dec
                        ),
                        format::speed_with_base(
                            d.write_bps.max(0.0) as f64,
                            unit_speed,
                            dec_speed,
                            dec
                        )
                    ));
                }
                if fresh && d.active_pct.is_finite() && d.active_pct >= 0.5 {
                    health_parts.push(format!("Active {:.0}%", d.active_pct));
                }
                if fresh && d.latency_ms.is_finite() && d.latency_ms >= 0.1 {
                    health_parts.push(format!("{:.1} ms", d.latency_ms));
                }
                if fresh && d.wear_pct.is_finite() && d.wear_pct > 0.0 {
                    health_parts.push(format!("Wear {:.0}%", d.wear_pct));
                }
                if fresh && d.smart_valid && d.smart_written_bytes > 0 {
                    health_parts.push(format!(
                        "TBW {}",
                        format::bytes_with_unit(d.smart_written_bytes, dec)
                    ));
                }
                if fresh {
                    if let Some(poh) = d.smart_power_on_hours {
                        health_parts.push(format!("{poh}h PoH"));
                    }
                }
                if fresh
                    && d.smart_valid
                    && d.smart_unsafe_shutdowns > 0
                    && !self.cfg.studio_basic_mode
                {
                    health_parts.push(format!("{} unsafe", d.smart_unsafe_shutdowns));
                }
                if fresh
                    && d.smart_valid
                    && (d.smart_media_errors > 0 || d.smart_critical_warning != 0)
                {
                    health_parts.push(format!("{} SMART err", d.smart_media_errors));
                }
                let health_txt = health_parts.join(" · ");
                let model_tip = if model_clean.is_empty() {
                    d.mount.clone()
                } else {
                    format!("{} · {}", d.mount, model_clean)
                };
                v_flex()
                    .id(format!("hw-disk-row-{i}"))
                    .gap_1p5()
                    .py_2()
                    .when(i + 1 < disk_count, |r| {
                        r.border_b_1().border_color(hairline.opacity(0.5))
                    })
                    .tooltip(move |w, cx| Tooltip::new(model_tip.clone()).build(w, cx))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .flex_shrink_0()
                                            .child(d.mount.clone()),
                                    )
                                    .when(!bus_label.is_empty(), |r| {
                                        r.child(meta_chip(bus_label, None, cx))
                                    })
                                    .when(!model_clean.is_empty(), |r| {
                                        r.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(model_clean),
                                        )
                                    }),
                            )
                            .when(fresh && d.temp_c > 0.0, |r| {
                                let shared_n = if d.physical_index != u32::MAX {
                                    self.snap
                                        .disks
                                        .iter()
                                        .filter(|x| x.physical_index == d.physical_index)
                                        .count()
                                } else {
                                    1
                                };
                                let t_lbl = if shared_n > 1 {
                                    format!(
                                        "{} · Disk #{} shared",
                                        format::temp_c(d.temp_c),
                                        d.physical_index
                                    )
                                } else {
                                    format::temp_c(d.temp_c)
                                };
                                r.child(meta_chip(
                                    &t_lbl,
                                    Some(temp_accent(d.temp_c, self.cfg.alerts.nvme_temp_c, cx)),
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .font_features(tabular_nums())
                            .child(
                                div()
                                    .text_color(if low_space {
                                        cx.theme().yellow
                                    } else {
                                        cx.theme().foreground.opacity(0.88)
                                    })
                                    .font_medium()
                                    .child(cap_label),
                            )
                            .when(!health_txt.is_empty(), |r| {
                                let health_col = if d.smart_media_errors > 0
                                    || d.smart_critical_warning != 0
                                    || d.wear_pct >= 80.0
                                {
                                    cx.theme().red
                                } else if d.wear_pct >= 50.0 {
                                    cx.theme().yellow
                                } else {
                                    cx.theme().muted_foreground
                                };
                                r.child(div().text_color(health_col).child(health_txt))
                            }),
                    )
                    .when(d.total_bytes > 0, |r| {
                        r.child(
                            Progress::new(format!("hw-disk-use-{i}"))
                                .xsmall()
                                .color(bar_col)
                                .value(used_pct),
                        )
                    })
            }));

        let specs_pair = hairline_panel(cx)
            .w_full()
            .overflow_hidden()
            .child(if eff_vw >= 880.0 {
                h_flex()
                    .w_full()
                    .items_stretch()
                    .child(dev_specs.border_r_1().border_color(hairline))
                    .child(cpu_specs)
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .child(dev_specs.border_b_1().border_color(hairline))
                    .child(cpu_specs)
                    .into_any_element()
            });

        let displays_panel = (!self.snap.displays.is_empty()).then(|| {
            hairline_panel(cx)
                .w_full()
                .p_4()
                .gap_2p5()
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .pb_2()
                        .border_b_1()
                        .border_color(hairline)
                        .child(section_heading(
                            Some(IconName::Monitor),
                            "Displays & HDR Capabilities",
                            cx,
                        ))
                        .child(meta_chip(
                            &format!("{} active", self.snap.displays.len()),
                            Some(cx.theme().primary),
                            cx,
                        )),
                )
                .child(
                    v_flex().children(self.snap.displays.iter().enumerate().map(|(i, disp)| {
                        let hdr_col = if disp.hdr_enabled {
                            cx.theme().green
                        } else if disp.hdr_supported {
                            cx.theme().chart_2
                        } else {
                            cx.theme().muted_foreground
                        };
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .py_1p5()
                            .when(i > 0, |r| {
                                r.border_t_1().border_color(hairline.opacity(0.45))
                            })
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child(disp.name.clone()),
                                    )
                                    .when(disp.is_primary, |r| {
                                        r.child(meta_chip("Primary", Some(cx.theme().primary), cx))
                                    }),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(if disp.bpc > 0 {
                                                format!(
                                                    "{}x{} · {} · {}-bit",
                                                    disp.width_px,
                                                    disp.height_px,
                                                    disp.refresh_hz_label(),
                                                    disp.bpc
                                                )
                                            } else {
                                                format!(
                                                    "{}x{} · {} · — bit",
                                                    disp.width_px,
                                                    disp.height_px,
                                                    disp.refresh_hz_label()
                                                )
                                            }),
                                    )
                                    .child(meta_chip(disp.hdr_label(), Some(hdr_col), cx)),
                            )
                    })),
                )
        });

        let io_specs_panel =
            hairline_panel(cx)
                .w_full()
                .overflow_hidden()
                .child(if eff_vw >= 880.0 {
                    h_flex()
                        .w_full()
                        .items_stretch()
                        .child(gpu_col.border_r_1().border_color(hairline))
                        .child(disk_col)
                        .into_any_element()
                } else {
                    v_flex()
                        .w_full()
                        .child(gpu_col.border_b_1().border_color(hairline))
                        .child(disk_col)
                        .into_any_element()
                });

        let scan = analyze_battery_health(&latest, specs, &self.battery_env);
        let score_col = if !has_health {
            cx.theme().muted_foreground
        } else if scan.score >= 85 {
            cx.theme().green
        } else if scan.score >= 70 {
            cx.theme().yellow
        } else {
            cx.theme().red
        };
        let cap_chip_lbl = match scan.cap_status {
            ChargeCapStatus::ConfirmedCap(cap) => {
                Some((format!("OEM {cap}% cap active"), cx.theme().green))
            }
            ChargeCapStatus::SuspectedCap80 => {
                Some(("Possible charge limit".into(), cx.theme().green))
            }
            ChargeCapStatus::UncappedFullOnAc => {
                Some(("100% charge on AC".into(), cx.theme().yellow))
            }
            ChargeCapStatus::NormalCycling | ChargeCapStatus::Unknown => None,
        };
        let cap_chip_lbl: Option<(String, gpui_kit::Hsla)> = cap_chip_lbl;
        let advisor_panel = hairline_panel(cx)
            .w_full()
            .p_3p5()
            .gap_2p5()
            .child(
                v_flex()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(hairline)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(section_heading(None, "Battery Longevity Analyzer", cx))
                                    .child(info_popover(
                                        "hw-tip-advisor",
                                        "Inferred estimate",
                                        "Explain Battery Longevity Analyzer estimate",
                                        "This heuristic score combines ACPI capacity, cycle count, temperature, and power plan settings. It reflects recorded telemetry only — not a remaining battery life prediction.".into(),
                                        cx,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        Button::new("bat-scan-btn")
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::RefreshCw)
                                            .label("Scan")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.scan_battery_env_async(true, cx);
                                            })),
                                    )
                                     .child(
                                        Button::new("bat-report-btn")
                                            .outline()
                                            .xsmall()
                                            .disabled(self.bat_fix_busy)
                                            .icon(IconName::FileText)
                                            .label("Battery Report")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.bat_fix_busy {
                                                    return;
                                                }
                                                this.bat_fix_busy = true;
                                                let dir = config::data_dir();
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx
                                                        .background_spawn(async move {
                                                            execute_battery_fix(&BatteryFixAction::GenerateBatteryReport, &dir)
                                                        })
                                                        .await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        this.bat_fix_busy = false;
                                                        match res {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.status_is_err = false;
                                                            }
                                                            Err(err) => {
                                                                this.status_toast = Some(err);
                                                                this.status_is_err = true;
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("bat-win-settings-btn")
                                            .outline()
                                            .xsmall()
                                            .disabled(self.bat_fix_busy)
                                            .icon(IconName::ExternalLink)
                                            .label("Power Settings")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.bat_fix_busy {
                                                    return;
                                                }
                                                this.bat_fix_busy = true;
                                                let dir = config::data_dir();
                                                cx.spawn(async move |view, cx| {
                                                    let res = cx
                                                        .background_spawn(async move {
                                                            execute_battery_fix(&BatteryFixAction::OpenWindowsBatterySettings, &dir)
                                                        })
                                                        .await;
                                                    let _ = view.update(cx, |this, cx| {
                                                        this.bat_fix_busy = false;
                                                        match res {
                                                            Ok(msg) => {
                                                                this.status_toast = Some(msg);
                                                                this.status_is_err = false;
                                                            }
                                                            Err(err) => {
                                                                this.status_toast = Some(err);
                                                                this.status_is_err = true;
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(meta_chip(&if has_health { format!("Longevity Habit {}/100 · {}", scan.score, scan.grade_label) } else { scan.grade_label.into() }, Some(score_col), cx))
                            .when_some(cap_chip_lbl, |row, (lbl, col)| row.child(meta_chip(&lbl, Some(col), cx)))
                            .when_some(scan.oem_app_name.clone(), |row, app| row.child(meta_chip(&format!("{app} Installed"), Some(cx.theme().primary), cx))),
                    ),
            )
            .children(scan.findings.into_iter().enumerate().map(|(i, finding)| {
                let (sev_icon, sev_col) = match finding.severity {
                    BatteryHealthSeverity::Optimal => (IconName::CircleCheck, cx.theme().green),
                    BatteryHealthSeverity::Advisory => (IconName::Info, cx.theme().primary),
                    BatteryHealthSeverity::Warning => (IconName::TriangleAlert, cx.theme().yellow),
                    BatteryHealthSeverity::Critical => (IconName::CircleAlert, cx.theme().red),
                };
                let tip_title = finding.title.clone();
                let tip_body = finding.tooltip.clone();
                let fix_action = finding.action.clone();
                let fix_label = finding.action_label;
                h_flex()
                    .id(format!("bat-finding-{i}"))
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(sev_col.opacity(0.28))
                    .bg(sev_col.opacity(0.06))
                    .tooltip(move |window, cx| {
                        let t = tip_title.clone();
                        let b = tip_body.clone();
                        Tooltip::element(move |_, cx| {
                            v_flex()
                                .max_w(px(310.))
                                .py_1()
                                .gap_1()
                                .child(div().text_xs().font_semibold().text_color(cx.theme().popover_foreground).child(t.clone()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(b.clone()))
                        })
                        .build(window, cx)
                    })
                    .child(
                        h_flex()
                            .gap_2p5()
                            .items_start()
                            .flex_1()
                            .min_w(px(180.))
                            .child(div().pt_0p5().flex_shrink_0().child(Icon::new(sev_icon).small().text_color(sev_col)))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(finding.title))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(finding.summary)),
                            ),
                    )
                    .when_some(fix_action.zip(fix_label), |row, (act, lbl)| {
                        row.child(
                            Button::new(format!("bat-fix-{i}"))
                                .primary()
                                .xsmall()
                                .disabled(self.bat_fix_busy)
                                .label(lbl)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.bat_fix_busy {
                                        return;
                                    }
                                    this.bat_fix_busy = true;
                                    let act = act.clone();
                                    let dir = config::data_dir();
                                    cx.spawn(async move |view, cx| {
                                        let res = cx
                                            .background_spawn(async move { execute_battery_fix(&act, &dir) })
                                            .await;
                                        let _ = view.update(cx, |this, cx| {
                                            this.bat_fix_busy = false;
                                            match res {
                                                Ok(msg) => {
                                                    this.status_toast = Some(msg);
                                                    this.status_is_err = false;
                                                    this.scan_battery_env_async(false, cx);
                                                }
                                                Err(err) => {
                                                    this.status_toast = Some(err);
                                                    this.status_is_err = true;
                                                }
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                    cx.notify();
                                })),
                        )
                    })
            }));

        let health_report = evaluate_system_health(
            &self.snap,
            self.cfg.alerts.cpu_temp_c,
            self.cfg.alerts.gpu_temp_c,
        );
        let bottleneck_panel = {
            let overall_col = match health_report.overall {
                HealthSeverity::Optimal => cx.theme().green,
                HealthSeverity::Advisory => cx.theme().primary,
                HealthSeverity::Warning => cx.theme().yellow,
                HealthSeverity::Critical => cx.theme().red,
            };
            hairline_panel(cx)
                .w_full()
                .p_4()
                .gap_3()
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
                                .child(section_heading(Some(IconName::Shield), "Deterministic System Health & Bottleneck Advisor", cx))
                                .child(meta_chip(&format!("Runtime Health {}/100 · {}", health_report.score_pct, health_report.overall.label()), Some(overall_col), cx)),
                        )
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(health_report.headline.clone())),
                )
                .when(health_report.findings.is_empty(), |p| {
                    p.child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(cx.theme().green.opacity(0.28))
                            .bg(cx.theme().green.opacity(0.06))
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child("All checked subsystems (CPU, Memory & Commit, Thermals, Storage, Battery, Network, and Collectors) are operating cleanly with no bottlenecks detected."),
                    )
                })
                .children(health_report.findings.into_iter().map(|finding| {
                    let (ic, col) = match finding.severity {
                        HealthSeverity::Optimal => (IconName::CircleCheck, cx.theme().green),
                        HealthSeverity::Advisory => (IconName::Info, cx.theme().primary),
                        HealthSeverity::Warning => (IconName::TriangleAlert, cx.theme().yellow),
                        HealthSeverity::Critical => (IconName::CircleAlert, cx.theme().red),
                    };
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .items_start()
                        .gap_2p5()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(col.opacity(0.28))
                        .bg(col.opacity(0.06))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_start()
                                .flex_1()
                                .min_w(px(200.))
                                .child(div().pt_0p5().flex_shrink_0().child(Icon::new(ic).small().text_color(col)))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .flex_wrap()
                                                .child(meta_chip(finding.subsystem, Some(col), cx))
                                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(finding.headline)),
                                        )
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} — {}", finding.evidence, finding.recommendation))),
                                ),
                        )
                }))
        };

        let coverage_panel = {
            use omnimeter_core::metric::{
                cpu_power_metric, cpu_temp_metric, cpu_usage_metric, disk_io_active_metric,
                gpu_usage_metric, memory_used_pct_metric, nvme_temp_metric, ping_metric,
                DataQuality,
            };
            use omnimeter_ipc::shm::{AppsServiceState, VALID_BATTERY};
            let op_mode = OperatingMode::from_u8(self.snap.operating_mode);
            let quality_badge = |q: DataQuality, asleep: bool| -> (&'static str, gpui_kit::Hsla) {
                if asleep {
                    ("Asleep (RTD3)", cx.theme().muted_foreground)
                } else {
                    match q {
                        DataQuality::Measured => ("Measured", cx.theme().green),
                        DataQuality::Estimated => ("Estimated", cx.theme().chart_2),
                        DataQuality::Stale => ("Stale", cx.theme().yellow),
                        DataQuality::Unavailable => ("Unavailable", cx.theme().muted_foreground),
                        DataQuality::Error => ("Error", cx.theme().red),
                    }
                }
            };
            let m_cpu = cpu_usage_metric(&self.snap, &latest);
            let m_ctemp = cpu_temp_metric(&self.snap, &latest);
            let m_cpwr = cpu_power_metric(&self.snap, &latest);
            let m_gpu = gpu_usage_metric(&self.snap, &latest);
            let m_mem = memory_used_pct_metric(&self.snap, &latest);
            let m_disk = disk_io_active_metric(&self.snap, &latest);
            let m_nvme = nvme_temp_metric(&self.snap, &latest);
            let m_ping = ping_metric(&self.snap, &latest);
            let bat_q = if (latest.valid_mask & VALID_BATTERY) != 0 {
                if fresh {
                    DataQuality::Measured
                } else {
                    DataQuality::Stale
                }
            } else {
                DataQuality::Unavailable
            };
            let coverage_rows: [(&str, &str, DataQuality, String, bool); 9] = [
                (
                    "CPU Utilization",
                    "Windows PDH / Kernel counters",
                    m_cpu.quality,
                    latest.sensor_age(latest.cpu_timestamp_ms),
                    false,
                ),
                (
                    "CPU Package Temp",
                    latest.cpu_temperature_diagnostic(),
                    m_ctemp.quality,
                    latest.sensor_age(latest.thermal_timestamp_ms),
                    false,
                ),
                (
                    "CPU Package Power",
                    latest.cpu_power_label(),
                    m_cpwr.quality,
                    latest.sensor_age(latest.thermal_timestamp_ms),
                    false,
                ),
                (
                    "GPU Engine",
                    gpu0.name.as_str(),
                    m_gpu.quality,
                    latest.sensor_age(latest.gpu_timestamp_ms),
                    gpu_asleep,
                ),
                (
                    "Physical Memory",
                    "GlobalMemoryStatusEx + PerformanceInfo",
                    m_mem.quality,
                    latest.sensor_age(latest.memory_timestamp_ms),
                    false,
                ),
                (
                    "Storage Volumes",
                    "Drive capacity + volume performance counters",
                    m_disk.quality,
                    latest.sensor_age(latest.disk_timestamp_ms),
                    false,
                ),
                (
                    "NVMe Thermals",
                    "STORAGE_TEMPERATURE_DATA_DESCRIPTOR",
                    m_nvme.quality,
                    latest.sensor_age(latest.disk_temperature_timestamp_ms),
                    false,
                ),
                (
                    "ICMP Network Probe",
                    self.cfg.ping_target.as_str(),
                    m_ping.quality,
                    latest.sensor_age(latest.probe_timestamp_ms),
                    false,
                ),
                (
                    "Battery BMS",
                    if desktop_ac {
                        "Desktop AC (not applicable)"
                    } else {
                        "ACPI IOCTL_BATTERY_QUERY_INFORMATION"
                    },
                    bat_q,
                    latest.sensor_age(latest.timestamp_ms),
                    false,
                ),
            ];
            let interval_incomplete =
                (latest.valid_mask & omnimeter_ipc::shm::FLAG_ETW_INCOMPLETE) != 0;
            let etw_badge = match self.snap.apps_state {
                AppsServiceState::Counting if interval_incomplete => {
                    format!("ETW Incomplete ({} lost)", self.snap.etw_events_lost)
                }
                AppsServiceState::Counting if self.snap.etw_events_lost > 0 => {
                    format!("ETW Active · {} lost", self.snap.etw_events_lost)
                }
                AppsServiceState::Counting => "ETW Active · 0 lost".into(),
                AppsServiceState::Off => "ETW Service Off".into(),
                AppsServiceState::Error => "ETW Unavailable".into(),
            };
            let trunc_total = self.snap.truncated_apps
                + self.snap.truncated_windows
                + self.snap.truncated_gpus
                + self.snap.truncated_disks
                + self.snap.truncated_cores;
            hairline_panel(cx)
                .w_full()
                .p_4()
                .gap_2p5()
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(section_heading(
                            Some(IconName::Activity),
                            "Telemetry Pipeline & Sensor Coverage",
                            cx,
                        ))
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_1p5()
                                .items_center()
                                .child(meta_chip(
                                    &format!("Mode: {}", op_mode.label()),
                                    Some(cx.theme().primary),
                                    cx,
                                ))
                                .child(meta_chip(
                                    &etw_badge,
                                    Some(if interval_incomplete || self.snap.etw_events_lost > 0 {
                                        cx.theme().yellow
                                    } else {
                                        cx.theme().green
                                    }),
                                    cx,
                                ))
                                .when(trunc_total > 0, |r| {
                                    r.child(meta_chip(
                                        &format!(
                                            "IPC Truncated · {} apps / {} win",
                                            self.snap.truncated_apps, self.snap.truncated_windows
                                        ),
                                        Some(cx.theme().yellow),
                                        cx,
                                    ))
                                }),
                        ),
                )
                .child(v_flex().children(coverage_rows.into_iter().enumerate().map(
                    |(i, (name, provider, q, age, asleep))| {
                        let (q_lbl, q_col) = quality_badge(q, asleep);
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .py_1p5()
                            .when(i > 0, |r| {
                                r.border_t_1().border_color(hairline.opacity(0.45))
                            })
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(cx.theme().foreground)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .truncate()
                                            .child(provider.to_string()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .flex_shrink_0()
                                    .child(meta_chip(q_lbl, Some(q_col), cx))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(age),
                                    ),
                            )
                    },
                )))
        };

        let battery_history_panel = (!desktop_ac && !self.battery_history.is_empty()).then(|| {
            let chart_pts: Vec<_> =
                self.battery_history[self.battery_history.len().saturating_sub(30)..].to_vec();
            let recent: Vec<_> = self.battery_history.iter().rev().take(14).collect();
            let min_pct = chart_pts
                .iter()
                .map(|b| f64::from(b.min_health_pct))
                .fold(100.0_f64, f64::min);
            let floor_pct = ((min_pct - 5.0).max(0.0) / 5.0).floor() * 5.0;
            hairline_panel(cx)
                .w_full()
                .p_4()
                .gap_2p5()
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(section_heading(
                            Some(IconName::BatteryCharging),
                            "Battery Wear & Discharge History",
                            cx,
                        ))
                        .child(meta_chip(
                            &format!("{} recorded days", self.battery_history.len()),
                            None,
                            cx,
                        )),
                )
                .when(chart_pts.len() >= 2, |p| {
                    let chart_pts_len = chart_pts.len();
                    let green = cx.theme().green;
                    let amber = cx.theme().chart_4;
                    let ring = cx.theme().ring;
                    p.child(
                        div()
                            .id("hw-bat-health-wrap")
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |s| s.border_1().border_color(ring).rounded_md())
                            .aria_label(format!(
                                "Battery wear and health trend chart across {chart_pts_len} days"
                            ))
                            .w_full()
                            .h(px(120.))
                            .child(
                                TelemetryAreaChart::new(
                                    "hw-bat-health-chart",
                                    chart_pts,
                                    |b: &omnimeter_storage::BatteryDayRow| {
                                        let short: String = b.day.chars().skip(5).take(5).collect();
                                        if short.len() == 5 {
                                            short.into()
                                        } else {
                                            b.day.clone().into()
                                        }
                                    },
                                )
                                .series(
                                    ChartSeries::new(
                                        "Min Health %",
                                        green,
                                        2.0,
                                        |b: &omnimeter_storage::BatteryDayRow| {
                                            f64::from(b.min_health_pct)
                                        },
                                    )
                                    .fill_alpha(0.24, 0.02),
                                )
                                .series(
                                    ChartSeries::new(
                                        "Avg Health %",
                                        amber,
                                        1.5,
                                        |b: &omnimeter_storage::BatteryDayRow| {
                                            f64::from(b.avg_health_pct)
                                        },
                                    )
                                    .fill_alpha(0.0, 0.0),
                                )
                                .y_domain(floor_pct.min(90.0), 100.0)
                                .y_tick_count(4)
                                .x_tick_count(if chart_pts_len >= 10 {
                                    5
                                } else {
                                    chart_pts_len
                                })
                                .y_tick_format(|v| format!("{v:.0}%"))
                                .tooltip_value(
                                    |b: &omnimeter_storage::BatteryDayRow,
                                     _,
                                     _|
                                     -> gpui_kit::SharedString {
                                        format!(
                                            "{:.1}% min ({} cyc · {:.1}W drain)",
                                            b.min_health_pct,
                                            b.cycles,
                                            b.avg_discharge_w.abs()
                                        )
                                        .into()
                                    },
                                ),
                            ),
                    )
                })
                .child(
                    v_flex().children(recent.into_iter().enumerate().map(|(i, b)| {
                        let hcol = if b.min_health_pct >= 80.0 {
                            cx.theme().green
                        } else if b.min_health_pct >= 65.0 {
                            cx.theme().yellow
                        } else {
                            cx.theme().red
                        };
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .py_1p5()
                            .when(i > 0, |r| {
                                r.border_t_1().border_color(hairline.opacity(0.45))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tabular_nums())
                                    .font_medium()
                                    .text_color(cx.theme().foreground)
                                    .child(b.day.clone()),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(meta_chip(
                                        &format!("{:.1}% health", b.min_health_pct),
                                        Some(hcol),
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{:.1}/{:.1} Wh · {} cyc · {:.1}W avg drain",
                                                b.full_mwh as f32 / 1000.0,
                                                b.design_mwh as f32 / 1000.0,
                                                b.cycles,
                                                b.avg_discharge_w.abs(),
                                            )),
                                    ),
                            )
                    })),
                )
        });

        let sleep_drain_panel = (!desktop_ac).then(|| {
            let recent_sleeps: Vec<_> = self.battery_sleep_sessions.iter().take(10).collect();
            let use_24h = self.cfg.use_24h_clock();
            hairline_panel(cx)
                .w_full()
                .p_4()
                .gap_2p5()
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(section_heading(Some(IconName::Moon), "Sleep & Standby Drain Sessions", cx))
                        .child(meta_chip(&format!("{} sessions", recent_sleeps.len()), None, cx)),
                )
                .when(recent_sleeps.is_empty(), |p| {
                    p.child(div().text_xs().text_color(cx.theme().muted_foreground).child("No suspend-to-wake sessions (>= 5m on battery) recorded yet. Standby battery loss is logged automatically across sleep/wake cycles."))
                })
                .child(
                    v_flex().children(recent_sleeps.into_iter().enumerate().map(|(i, s)| {
                        let start_lbl = chrono::DateTime::from_timestamp(s.sleep_ts, 0)
                            .map(|t| {
                                let l = t.with_timezone(&chrono::Local);
                                format!("{} {}", l.format("%b %d"), format::clock_hm(l, use_24h))
                            })
                            .unwrap_or_else(|| "Sleep".into());
                        let wcol = if s.avg_drain_w > 1.5 {
                            cx.theme().yellow
                        } else {
                            cx.theme().green
                        };
                        let mwh_lost = s.start_mwh.saturating_sub(s.end_mwh);
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .py_1p5()
                            .when(i > 0, |r| r.border_t_1().border_color(hairline.opacity(0.45)))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().font_features(tabular_nums()).font_medium().text_color(cx.theme().foreground).child(start_lbl))
                                    .child(meta_chip(&format::duration_compact(s.duration_secs), None, cx)),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(meta_chip(&format!("{:.2} W standby", s.avg_drain_w), Some(wcol), cx))
                                    .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!(
                                        "{:.0}% → {:.0}% (-{:.2} Wh)",
                                        s.start_pct,
                                        s.end_pct,
                                        mwh_lost as f32 / 1000.0,
                                    ))),
                            )
                    })),
                )
        });

        let app_energy_panel = (!desktop_ac
            && latest.battery_ac_online == 0
            && latest.battery_watts < -0.5)
            .then(|| {
                let mut rows: Vec<_> = self
                    .snap
                    .apps
                    .iter()
                    .filter(|a| a.est_battery_mw >= 25.0)
                    .collect();
                rows.sort_by(|a, b| b.est_battery_mw.total_cmp(&a.est_battery_mw));
                rows.truncate(6);
                (!rows.is_empty()).then(|| {
                    let max_mw = rows.first().map_or(1.0, |r| r.est_battery_mw.max(1.0));
                    hairline_panel(cx)
                        .w_full()
                        .p_4()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(section_heading(Some(IconName::Zap), "Estimated App Energy Share (Activity Model)", cx))
                                .child(meta_chip("Heuristic · CPU/GPU/IO Weight", Some(cx.theme().chart_4), cx)),
                        )
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Relative software attribution modeled from live CPU, GPU, and I/O load while discharging — not direct hardware rail power."))
                        .child(
                            v_flex().children(rows.into_iter().enumerate().map(|(i, a)| {
                                let name = a.key.rsplit(['\\', '/']).next().unwrap_or(&a.key);
                                let friendly = config::friendly_app_name_nonblocking(&a.key, name);
                                let share = (a.est_battery_mw / max_mw * 100.0).clamp(4.0, 100.0);
                                v_flex()
                                    .py_1()
                                    .gap_1()
                                    .when(i > 0, |r| r.border_t_1().border_color(hairline.opacity(0.45)))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(div().text_xs().font_medium().text_color(cx.theme().foreground).truncate().child(friendly))
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().chart_4).child(format!(
                                                "~{:.2} W est. · CPU {:.0}% · GPU {:.0}%",
                                                a.est_battery_mw / 1000.0,
                                                a.cpu_pct.max(0.0),
                                                a.gpu_pct.max(0.0),
                                            ))),
                                    )
                                    .child(div().w_full().h(px(3.5)).rounded_full().bg(cx.theme().muted).child(div().h_full().rounded_full().w(gpui_kit::relative(share / 100.0)).bg(cx.theme().chart_4)))
                            })),
                        )
                })
            })
            .flatten();

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
                if desktop_ac {
                    "Temperatures, platform power and device details"
                } else {
                    "Temperatures, battery and device details"
                },
                IconName::Cpu,
                "System & Health",
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .when(!chassis_lbl.is_empty(), |b| b.child(meta_chip(&chassis_lbl, Some(cx.theme().primary), cx)))
                    .when(fresh, |b| b.child(meta_chip(&format!("Up {uptime_fmt}"), Some(cx.theme().green), cx)))
                    .when(!fresh && self.snap.latest().is_some(), |b| {
                        b.child(meta_chip(
                            &format!("Stale · {}", latest.sensor_age(latest.timestamp_ms)),
                            Some(cx.theme().yellow),
                            cx,
                        ))
                    })
                    .when(fresh && latest.nvme_max_temp_c > 0.0, |b| b.child(meta_chip(&format!("Disk temperature · {}", latest.sensor_age(latest.disk_temperature_timestamp_ms)), None, cx)))
                    .when(!specs.power_plan.is_empty(), |b| b.child(meta_chip(&specs.power_plan, None, cx)))
                    .into_any_element(),
                cx,
            ))
            .map(|page| {
                let has_cached_sample = self.snap.latest().is_some();
                if fresh {
                    page.child(kpi_band)
                        .child(bottleneck_panel)
                        .child(dual_health)
                        .when(!desktop_ac, |p| p.child(advisor_panel))
                        .when_some(battery_history_panel, |p, bh| p.child(bh))
                        .when_some(sleep_drain_panel, |p, sd| p.child(sd))
                        .when_some(app_energy_panel, |p, ae| p.child(ae))
                        .when(!self.cfg.studio_basic_mode, |p| p.child(coverage_panel))
                        .child(specs_pair)
                        .when_some(displays_panel, |p, dp| p.child(dp))
                        .child(io_specs_panel)
                } else {
                    let banner = hairline_panel(cx)
                        .p_4()
                        .gap_3()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .child(div().text_sm().font_semibold().text_color(cx.theme().foreground).child(if has_cached_sample {
                                            "Agent offline · showing last cached hardware readings"
                                        } else {
                                            "Waiting for hardware readings"
                                        }))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                                            if has_cached_sample {
                                                format!(
                                                    "Last captured {}. Start the background agent to resume live thermal, power, and clock updates.",
                                                    latest.sensor_age(latest.timestamp_ms)
                                                )
                                            } else if desktop_ac {
                                                "Live thermals, package power, and clocks resume automatically when the background agent is running.".to_string()
                                            } else {
                                                "Live thermals, battery draw, and clocks resume automatically when the background agent is running.".to_string()
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("hw-start-agent")
                                        .primary()
                                        .small()
                                        .label("Start agent")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.launch_agent();
                                            cx.notify();
                                        })),
                                ),
                        );
                    let with_banner = page.child(banner);
                    if has_cached_sample {
                        with_banner
                            .child(kpi_band)
                            .child(bottleneck_panel)
                            .child(dual_health)
                            .when(!desktop_ac, |p| p.child(advisor_panel))
                            .when_some(battery_history_panel, |p, bh| p.child(bh))
                            .when_some(sleep_drain_panel, |p, sd| p.child(sd))
                            .when_some(app_energy_panel, |p, ae| p.child(ae))
                            .when(!self.cfg.studio_basic_mode, |p| p.child(coverage_panel))
                            .child(specs_pair)
                            .when_some(displays_panel, |p, dp| p.child(dp))
                            .child(io_specs_panel)
                    } else {
                        with_banner.when(!specs.cpu_brand.is_empty(), |p| {
                            p.child(specs_pair).child(io_specs_panel)
                        })
                    }
                }
            })
    }
}

struct GroupedDiskThermal {
    label: String,
    model: String,
    temp_c: f32,
}

fn group_disk_thermals(disks: &[omnimeter_ipc::shm::LiveDisk]) -> Vec<GroupedDiskThermal> {
    struct DiskGroupAcc {
        key: Result<u32, String>,
        mounts: Vec<String>,
        model: String,
        temp_c: f32,
    }
    let mut groups: Vec<DiskGroupAcc> = Vec::new();
    for d in disks {
        if !d.temp_c.is_finite() || d.temp_c <= 0.0 {
            continue;
        }
        let model = d.model.trim().to_string();
        let key = if d.physical_index != u32::MAX {
            Ok(d.physical_index)
        } else {
            Err(model.to_ascii_lowercase())
        };
        if let Some(g) = groups.iter_mut().find(|g| g.key == key) {
            if !d.mount.is_empty() && !g.mounts.contains(&d.mount) {
                g.mounts.push(d.mount.clone());
            }
            if g.model.is_empty() && !model.is_empty() {
                g.model = model;
            }
            g.temp_c = g.temp_c.max(d.temp_c);
        } else {
            let mounts = if d.mount.is_empty() {
                Vec::new()
            } else {
                vec![d.mount.clone()]
            };
            groups.push(DiskGroupAcc {
                key,
                mounts,
                model,
                temp_c: d.temp_c,
            });
        }
    }
    groups
        .into_iter()
        .map(|g| {
            let label = match g.mounts.as_slice() {
                [] => "SSD".into(),
                [single] => format!("Drive {single}"),
                many => format!("SSD ({})", many.join(", ")),
            };
            GroupedDiskThermal {
                label,
                model: g.model,
                temp_c: g.temp_c,
            }
        })
        .collect()
}

fn is_ac_battery_idle(has_bat: bool, sample: &omnimeter_ipc::shm::TelemetrySample) -> bool {
    has_bat
        && (sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER) != 0
        && sample.battery_ac_online != 0
        && sample.battery_charging == 0
        && sample.battery_watts.is_finite()
        && sample.battery_watts.abs() < 0.8
}

#[cfg(test)]
mod tests {
    use super::{group_disk_thermals, is_ac_battery_idle};
    use omnimeter_ipc::shm::{LiveDisk, TelemetrySample, VALID_BATTERY_POWER};

    #[test]
    fn ac_battery_idle_absorbs_small_ec_trickle_jitter() {
        let mut s = TelemetrySample {
            valid_mask: VALID_BATTERY_POWER,
            battery_ac_online: 1,
            battery_charging: 0,
            battery_watts: -0.3,
            ..Default::default()
        };
        assert!(is_ac_battery_idle(true, &s));
        s.battery_watts = -12.0;
        s.battery_ac_online = 0;
        assert!(!is_ac_battery_idle(true, &s));
        s.battery_ac_online = 1;
        s.battery_charging = 1;
        s.battery_watts = 0.2;
        assert!(!is_ac_battery_idle(true, &s));
    }

    #[test]
    fn deduplicates_partitions_sharing_a_physical_ssd() {
        let disks = [
            LiveDisk {
                model: "Samsung NVMe".into(),
                mount: "C:".into(),
                temp_c: 31.0,
                physical_index: 0,
                ..Default::default()
            },
            LiveDisk {
                model: "Samsung NVMe".into(),
                mount: "D:".into(),
                temp_c: 32.0,
                physical_index: 0,
                ..Default::default()
            },
            LiveDisk {
                model: "WD Data".into(),
                mount: "E:".into(),
                temp_c: 28.0,
                physical_index: 1,
                ..Default::default()
            },
        ];
        let grouped = group_disk_thermals(&disks);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].label, "SSD (C:, D:)");
        assert_eq!(grouped[0].temp_c, 32.0);
        assert_eq!(grouped[1].label, "Drive E:");
    }
}
