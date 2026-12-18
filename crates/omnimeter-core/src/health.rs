//! Deterministic System Health & Bottleneck Analyzer.
//! Evaluates CPU saturation, thermal headroom, memory & commit pressure, storage health/space,
//! battery degradation, and telemetry collector status using transparent explainable rules.

use omnimeter_ipc::shm::{
    AppsServiceState, BusSnapshot, TelemetrySample, VALID_BATTERY, VALID_BATTERY_HEALTH,
    VALID_BATTERY_POWER, VALID_BOARD_TEMP, VALID_CPU, VALID_CPU_TEMP, VALID_GPU, VALID_MEMORY,
    VALID_NVME_TEMP, VALID_PING, VALID_THERMAL,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HealthSeverity {
    Optimal,
    Advisory,
    Warning,
    Critical,
}

impl HealthSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Optimal => "Healthy",
            Self::Advisory => "Watch",
            Self::Warning => "Pressure",
            Self::Critical => "Bottleneck",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BottleneckFinding {
    pub subsystem: &'static str,
    pub severity: HealthSeverity,
    pub headline: String,
    pub evidence: String,
    pub recommendation: String,
}

#[derive(Clone, Debug)]
pub struct HealthReport {
    pub overall: HealthSeverity,
    pub score_pct: u8,
    pub headline: String,
    pub findings: Vec<BottleneckFinding>,
}

/// Evaluates deterministic system bottlenecks from the current `BusSnapshot`.
pub fn evaluate_system_health(
    snap: &BusSnapshot,
    cpu_warn_c: f32,
    gpu_warn_c: f32,
) -> HealthReport {
    let mut findings: Vec<BottleneckFinding> = Vec::new();
    let Some(s) = snap.latest() else {
        return HealthReport {
            overall: HealthSeverity::Advisory,
            score_pct: 50,
            headline: "Waiting for live agent telemetry".into(),
            findings,
        };
    };

    check_cpu(&s, snap, &mut findings);
    check_memory(&s, snap, &mut findings);
    check_thermals(&s, cpu_warn_c, gpu_warn_c, &mut findings);
    check_storage(snap, &mut findings);
    check_battery(&s, snap, &mut findings);
    check_network(&s, snap, &mut findings);
    check_collectors(&s, snap, &mut findings);

    let penalty: u16 = findings
        .iter()
        .map(|f| match f.severity {
            HealthSeverity::Critical => 26,
            HealthSeverity::Warning => 14,
            HealthSeverity::Advisory => 6,
            HealthSeverity::Optimal => 0,
        })
        .sum();
    let score_pct = 100u16.saturating_sub(penalty.min(90)) as u8;
    let overall = findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(HealthSeverity::Optimal);

    let headline = if let Some(top) = findings
        .iter()
        .filter(|f| f.severity >= HealthSeverity::Warning)
        .max_by_key(|f| f.severity)
    {
        format!("{}: {}", top.subsystem, top.headline)
    } else if findings
        .iter()
        .any(|f| f.severity == HealthSeverity::Advisory)
    {
        "System balanced with minor advisories".into()
    } else {
        "All monitored subsystems healthy".into()
    };

    HealthReport {
        overall,
        score_pct,
        headline,
        findings,
    }
}

fn check_cpu(s: &TelemetrySample, snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    if (s.valid_mask & VALID_CPU) == 0 || !s.cpu_pct.is_finite() {
        return;
    }
    let clk_ev = if s.cpu_mhz.is_finite() && s.cpu_mhz > 0.0 {
        format!(
            "Effective package clock {:.2} GHz at {:.0}% load.",
            s.cpu_mhz / 1000.0,
            s.cpu_pct
        )
    } else {
        format!("At {:.0}% CPU load.", s.cpu_pct)
    };
    if let Some(thr) = s.cpu_throttle_summary() {
        out.push(BottleneckFinding {
            subsystem: "CPU Throttling",
            severity: HealthSeverity::Warning,
            headline: format!("Active CPU frequency/thermal limit ({thr})"),
            evidence: clk_ev,
            recommendation: "Check power plan limits, plugged-in AC adapter, or cooling headroom."
                .into(),
        });
    }
    let sustained = snap
        .samples
        .iter()
        .rev()
        .take(15)
        .filter(|x| (x.valid_mask & VALID_CPU) != 0 && x.cpu_pct.is_finite() && x.cpu_pct >= 88.0)
        .count();
    if sustained >= 12 {
        out.push(BottleneckFinding {
            subsystem: "CPU",
            severity: HealthSeverity::Critical,
            headline: format!("Sustained CPU saturation ({:.0}%)", s.cpu_pct),
            evidence: format!(
                "{sustained} of the last 15s at ≥88% CPU usage across {} threads.",
                snap.specs.cpu_threads.max(1)
            ),
            recommendation: "Inspect top CPU consumers in Apps & Processes.".into(),
        });
    } else if s.cpu_pct >= 80.0 {
        let elev_ev = if s.cpu_mhz.is_finite() && s.cpu_mhz > 0.0 {
            format!("Package clock at {:.2} GHz.", s.cpu_mhz / 1000.0)
        } else {
            "Elevated CPU demand detected.".into()
        };
        out.push(BottleneckFinding {
            subsystem: "CPU",
            severity: HealthSeverity::Advisory,
            headline: format!("Elevated CPU load ({:.0}%)", s.cpu_pct),
            evidence: elev_ev,
            recommendation: "Expected during heavy compiles or media exports.".into(),
        });
    }
}

fn check_memory(s: &TelemetrySample, snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    if (s.valid_mask & VALID_MEMORY) == 0 || s.ram_total_bytes == 0 {
        return;
    }
    let phys_pct = 100.0 * s.ram_used_bytes as f64 / s.ram_total_bytes as f64;
    let commit_pct = (snap.ram_commit_limit_bytes > 0)
        .then(|| 100.0 * snap.ram_commit_bytes as f64 / snap.ram_commit_limit_bytes as f64);
    let avail_str =
        crate::format::bytes_with_unit(s.ram_total_bytes.saturating_sub(s.ram_used_bytes), true);

    if phys_pct >= 92.0 || commit_pct.is_some_and(|c| c >= 90.0) {
        let headline = match commit_pct {
            Some(c) => format!("Severe memory pressure ({phys_pct:.0}% RAM · {c:.0}% commit)"),
            None => format!("Severe memory pressure ({phys_pct:.0}% RAM)"),
        };
        out.push(BottleneckFinding {
            subsystem: "Memory",
            severity: HealthSeverity::Critical,
            headline,
            evidence: format!("Only {avail_str} physical free before pagefile thrashing occurs."),
            recommendation:
                "Close heavy background tabs/containers or review Apps & Processes by RAM.".into(),
        });
    } else if snap.ram_page_reads_per_sec >= 80.0 && phys_pct >= 75.0 {
        out.push(BottleneckFinding {
            subsystem: "Memory Paging",
            severity: HealthSeverity::Warning,
            headline: format!(
                "Active hard-fault pagefile thrashing ({:.0} reads/s)",
                snap.ram_page_reads_per_sec
            ),
            evidence: format!(
                "{phys_pct:.0}% physical RAM · {:.1} pages/s across Windows paging.",
                snap.ram_pages_per_sec
            ),
            recommendation:
                "Inspect Apps & Processes with high hard-fault activity or high commit usage."
                    .into(),
        });
    } else if phys_pct >= 82.0 || commit_pct.is_some_and(|c| c >= 78.0) {
        let ev = match commit_pct {
            Some(c) => format!("{avail_str} free · {c:.1}% commit limit used."),
            None => format!("{avail_str} free."),
        };
        out.push(BottleneckFinding {
            subsystem: "Memory",
            severity: HealthSeverity::Warning,
            headline: format!("Elevated memory pressure ({phys_pct:.0}% RAM)"),
            evidence: ev,
            recommendation: "Monitor memory-heavy apps if responsiveness drops.".into(),
        });
    }
}

fn check_thermals(
    s: &TelemetrySample,
    cpu_warn_c: f32,
    gpu_warn_c: f32,
    out: &mut Vec<BottleneckFinding>,
) {
    let cpu_ok = (s.valid_mask & (VALID_CPU_TEMP | VALID_THERMAL)) != 0
        && s.cpu_temp_c.is_finite()
        && s.cpu_temp_c > 0.0;
    if cpu_ok && s.cpu_temp_c >= cpu_warn_c {
        out.push(BottleneckFinding {
            subsystem: "Thermals",
            severity: HealthSeverity::Critical,
            headline: format!("CPU thermal threshold exceeded ({:.0}°C)", s.cpu_temp_c),
            evidence: format!(
                "Configured threshold: {:.0}°C ({}).",
                cpu_warn_c,
                s.cpu_temperature_diagnostic()
            ),
            recommendation: "Check laptop fan curve, airflow, or background CPU load.".into(),
        });
    } else if cpu_ok && s.cpu_temp_c >= cpu_warn_c - 6.0 {
        out.push(BottleneckFinding {
            subsystem: "Thermals",
            severity: HealthSeverity::Advisory,
            headline: format!("CPU running warm ({:.0}°C)", s.cpu_temp_c),
            evidence: format!("Within 6°C of configured {:.0}°C alert limit.", cpu_warn_c),
            recommendation: "Monitor sustained loads if throttling begins.".into(),
        });
    }

    if (s.valid_mask & VALID_GPU) != 0 && s.gpu_temp_c.is_finite() && s.gpu_temp_c >= gpu_warn_c {
        out.push(BottleneckFinding {
            subsystem: "GPU Thermals",
            severity: HealthSeverity::Warning,
            headline: format!("GPU temperature high ({:.0}°C)", s.gpu_temp_c),
            evidence: format!("Threshold {:.0}°C reached under load.", gpu_warn_c),
            recommendation: "Verify GPU cooling / frame-rate cap.".into(),
        });
    }

    if (s.valid_mask & VALID_BOARD_TEMP) != 0
        && s.board_temp_c.is_finite()
        && s.board_temp_c >= 85.0
    {
        out.push(BottleneckFinding {
            subsystem: "ACPI Zone",
            severity: HealthSeverity::Warning,
            headline: format!("High chassis ACPI zone ({:.0}°C)", s.board_temp_c),
            evidence: "System board ACPI thermal zone exceeded 85°C.".into(),
            recommendation: "Ensure intake/exhaust vents remain unobstructed.".into(),
        });
    }

    if (s.valid_mask & VALID_NVME_TEMP) != 0
        && s.nvme_max_temp_c.is_finite()
        && s.nvme_max_temp_c >= 70.0
    {
        out.push(BottleneckFinding {
            subsystem: "NVMe Thermal",
            severity: HealthSeverity::Warning,
            headline: format!("SSD running hot ({:.0}°C)", s.nvme_max_temp_c),
            evidence:
                "Peak drive temperature is at or above typical controller throttle point (70°C)."
                    .into(),
            recommendation: "Sustained transfers may throttle until drive cools.".into(),
        });
    }
}

fn check_storage(snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    for disk in &snap.disks {
        if disk.total_bytes > 0 {
            let free_pct = 100.0 * disk.free_bytes as f64 / disk.total_bytes as f64;
            if free_pct < 6.0 {
                out.push(BottleneckFinding {
                    subsystem: "Storage",
                    severity: HealthSeverity::Warning,
                    headline: format!("Low free space on {} ({free_pct:.1}% free)", disk.mount),
                    evidence:
                        "SSDs suffer write-amplification and slowdown below ~10% free capacity."
                            .into(),
                    recommendation: "Free space on the volume to protect SSD write performance."
                        .into(),
                });
            }
        }
        if disk.smart_valid && (disk.smart_media_errors > 0 || disk.smart_critical_warning != 0) {
            out.push(BottleneckFinding {
                subsystem: "NVMe SMART",
                severity: HealthSeverity::Critical,
                headline: format!("SSD SMART integrity alert on {} ({} media err)", disk.mount, disk.smart_media_errors),
                evidence: format!("Critical warning bits 0x{:02x} · {:.0}% rated endurance used.", disk.smart_critical_warning, disk.wear_pct),
                recommendation: "Back up important data from this drive immediately and check OEM SSD diagnostics.".into(),
            });
        }
        if disk.latency_ms.is_finite()
            && disk.active_pct.is_finite()
            && disk.latency_ms >= 35.0
            && disk.active_pct >= 60.0
        {
            out.push(BottleneckFinding {
                subsystem: "Storage I/O",
                severity: HealthSeverity::Warning,
                headline: format!(
                    "High disk queue latency on {} ({:.0} ms)",
                    disk.mount, disk.latency_ms
                ),
                evidence: format!(
                    "{:.0}% active time under concurrent read/write load.",
                    disk.active_pct
                ),
                recommendation: "Check heavy I/O processes in Apps & Processes.".into(),
            });
        }
    }
}

fn check_battery(s: &TelemetrySample, snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    if !snap.has_battery() || (s.valid_mask & VALID_BATTERY) == 0 {
        return;
    }
    if (s.valid_mask & VALID_BATTERY_HEALTH) != 0
        && s.battery_health_pct.is_finite()
        && s.battery_health_pct > 0.0
    {
        if s.battery_health_pct < 65.0 {
            out.push(BottleneckFinding {
                subsystem: "Battery Wear",
                severity: HealthSeverity::Warning,
                headline: format!(
                    "Battery capacity degraded ({:.0}% health)",
                    s.battery_health_pct
                ),
                evidence: format!(
                    "Full charge {} mWh vs design {} mWh ({} cycles).",
                    s.battery_full_mwh, s.battery_design_mwh, s.battery_cycles
                ),
                recommendation: "Runtime on battery will be noticeably shorter than factory spec."
                    .into(),
            });
        } else if s.battery_health_pct < 82.0 || s.battery_cycles >= 350 {
            out.push(BottleneckFinding {
                subsystem: "Battery Wear",
                severity: HealthSeverity::Advisory,
                headline: format!(
                    "Battery aging ({:.0}% capacity, {} cycles)",
                    s.battery_health_pct, s.battery_cycles
                ),
                evidence: format!(
                    "Full charge {} mWh vs design {} mWh ({} cycles).",
                    s.battery_full_mwh, s.battery_design_mwh, s.battery_cycles
                ),
                recommendation:
                    "Keep an OEM 80% AC charge limit enabled to reduce ongoing wear; see Battery Longevity Analyzer below."
                        .into(),
            });
        }
    }
    if s.battery_ac_online == 0
        && (s.valid_mask & VALID_BATTERY_POWER) != 0
        && s.battery_watts.is_finite()
        && s.battery_watts <= -32.0
    {
        let charge_s = if s.battery_pct.is_finite() {
            format!("At {:.0}% charge", s.battery_pct)
        } else {
            "Charge unavailable".into()
        };
        out.push(BottleneckFinding {
            subsystem: "Battery Drain",
            severity: HealthSeverity::Advisory,
            headline: format!("Heavy battery discharge ({:.1} W)", s.battery_watts.abs()),
            evidence: format!(
                "{charge_s}; estimated {} remaining.",
                if s.battery_life_secs > 0 {
                    format!("{}m", s.battery_life_secs / 60)
                } else {
                    "calculating".into()
                }
            ),
            recommendation: "Switch OmniMeter to Eco mode or check active GPU/CPU workloads."
                .into(),
        });
    }
}

fn check_network(s: &TelemetrySample, snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    let _ = snap;
    if (s.valid_mask & VALID_PING) != 0 && s.packet_loss_pct.is_finite() && s.packet_loss_pct >= 5.0
    {
        let rtt_str = if s.ping_ms.is_finite() {
            format!("Target RTT {:.0} ms", s.ping_ms)
        } else {
            "Target RTT unavailable".into()
        };
        let jitter_str = if s.jitter_ms.is_finite() {
            format!("jitter {:.0} ms", s.jitter_ms)
        } else {
            "jitter —".into()
        };
        out.push(BottleneckFinding {
            subsystem: "Network",
            severity: HealthSeverity::Warning,
            headline: format!("Packet loss detected ({:.1}%)", s.packet_loss_pct),
            evidence: format!("{rtt_str} · {jitter_str}."),
            recommendation: "Inspect Wi-Fi signal strength or gateway hops in Network & Ping."
                .into(),
        });
    }
}

fn check_collectors(s: &TelemetrySample, snap: &BusSnapshot, out: &mut Vec<BottleneckFinding>) {
    if snap.apps_state == AppsServiceState::Counting
        && (s.valid_mask & omnimeter_ipc::shm::FLAG_ETW_INCOMPLETE) != 0
    {
        out.push(BottleneckFinding {
            subsystem: "Telemetry Integrity",
            severity: HealthSeverity::Advisory,
            headline: format!(
                "Kernel ETW burst dropped ({} lifetime)",
                snap.etw_events_lost
            ),
            evidence: "Recent packet burst exceeded kernel ETW ring buffer momentarily.".into(),
            recommendation:
                "Totals remain safe at adapter L2; per-app split may undercount bursts.".into(),
        });
    }
    if snap.truncated_apps > 0 {
        out.push(BottleneckFinding {
            subsystem: "Capacity Limit",
            severity: HealthSeverity::Advisory,
            headline: format!("{} apps beyond live 64-app window", snap.truncated_apps),
            evidence:
                "Top 64 most active processes are streamed; excess low-activity rows were trimmed."
                    .into(),
            recommendation: "Search or inspect historical DB for complete daily totals.".into(),
        });
    }
    if snap.truncated_windows > 0 {
        out.push(BottleneckFinding {
            subsystem: "Capacity Limit",
            severity: HealthSeverity::Advisory,
            headline: format!(
                "{} windows beyond live 12-window cap",
                snap.truncated_windows
            ),
            evidence: "Screen Time streams up to 12 simultaneous desktop windows per tick.".into(),
            recommendation:
                "Background activity remains tracked in aggregate Screen Time counters.".into(),
        });
    }
    if snap.truncated_cores > 0 || snap.truncated_gpus > 0 || snap.truncated_disks > 0 {
        out.push(BottleneckFinding {
            subsystem: "Hardware Capacity",
            severity: HealthSeverity::Advisory,
            headline: format!(
                "SHM hardware limit hit (cores +{}, GPUs +{}, disks +{})",
                snap.truncated_cores, snap.truncated_gpus, snap.truncated_disks
            ),
            evidence: "Live shared-memory bus caps are 128 cores, 4 GPUs, and 8 physical drives."
                .into(),
            recommendation: "Consider grouping virtual drives or ignoring unused virtual adapters."
                .into(),
        });
    }
    if snap.truncated_flows > 0 || snap.truncated_adapters > 0 {
        out.push(BottleneckFinding {
            subsystem: "Service Capacity",
            severity: HealthSeverity::Advisory,
            headline: format!(
                "Service table saturated ({} flows, {} adapters trimmed)",
                snap.truncated_flows, snap.truncated_adapters
            ),
            evidence: "Shared service table holds up to 4,096 session flows and 128 adapters."
                .into(),
            recommendation:
                "Close excessive short-lived socket churn to keep per-app ETW attribution complete."
                    .into(),
        });
    }
    let _ = s;
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnimeter_ipc::shm::LiveDisk;

    #[test]
    fn diagnoses_memory_pressure_and_healthy_state() {
        let mut snap = BusSnapshot {
            ram_commit_bytes: 29 * 1024 * 1024 * 1024,
            ram_commit_limit_bytes: 30 * 1024 * 1024 * 1024,
            ..Default::default()
        };
        snap.samples.push(TelemetrySample {
            valid_mask: VALID_CPU | VALID_MEMORY,
            cpu_pct: 15.0,
            ram_used_bytes: 15 * 1024 * 1024 * 1024,
            ram_total_bytes: 16 * 1024 * 1024 * 1024,
            ..Default::default()
        });
        let r = evaluate_system_health(&snap, 90.0, 85.0);
        assert_eq!(r.overall, HealthSeverity::Critical);
        assert!(r.score_pct < 85);
        assert!(r.findings.iter().any(|f| f.subsystem == "Memory"));

        snap.ram_commit_bytes = 8 * 1024 * 1024 * 1024;
        snap.samples[0].ram_used_bytes = 6 * 1024 * 1024 * 1024;
        snap.disks.push(LiveDisk {
            mount: "C:".into(),
            free_bytes: 200 * 1024 * 1024 * 1024,
            total_bytes: 500 * 1024 * 1024 * 1024,
            ..Default::default()
        });
        let healthy = evaluate_system_health(&snap, 90.0, 85.0);
        assert_eq!(healthy.overall, HealthSeverity::Optimal);
        assert_eq!(healthy.score_pct, 100);

        snap.truncated_flows = 12;
        snap.truncated_gpus = 1;
        let trunc = evaluate_system_health(&snap, 90.0, 85.0);
        assert_eq!(trunc.overall, HealthSeverity::Advisory);
        assert!(trunc
            .findings
            .iter()
            .any(|f| f.subsystem == "Service Capacity"));
        assert!(trunc
            .findings
            .iter()
            .any(|f| f.subsystem == "Hardware Capacity"));
    }
}
