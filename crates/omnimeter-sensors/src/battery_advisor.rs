//! Hardware-grounded Windows Battery Health & Longevity Analyzer.
//!
//! Evaluates live BMS telemetry (`FullChargedCapacity`, `DesignedCapacity`, cycles,
//! voltage, charge rate, State of Charge, chassis/pack temperature), active Windows
//! power scheme, and installed OEM power utilities (ASUS, Lenovo, Dell, HP) to
//! produce actionable explanations and safe, documented fixes.

use omnimeter_ipc::shm::{SystemSpecs, TelemetrySample, VALID_BATTERY, VALID_BATTERY_HEALTH};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::core::{w, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Balanced: `381b4222-f694-41f0-9685-ff5bb260df2e`
const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
/// Power Saver: `a1841308-3541-4fab-bc81-f71556f20b4a`
const GUID_POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OemBrand {
    Asus,
    Lenovo,
    Dell,
    Hp,
    Generic,
}

impl OemBrand {
    pub fn detect(manufacturer: &str) -> Self {
        let up = manufacturer.to_ascii_uppercase();
        if up.contains("ASUS") {
            Self::Asus
        } else if up.contains("LENOVO") {
            Self::Lenovo
        } else if up.contains("DELL") {
            Self::Dell
        } else if up.contains("HP") || up.contains("HEWLETT") {
            Self::Hp
        } else {
            Self::Generic
        }
    }

    pub fn utility_guidance(self) -> (&'static str, &'static str) {
        match self {
            Self::Asus => (
                "MyASUS · Battery Care Mode",
                "Open MyASUS → Device Settings → Power & Battery and turn on Battery Care Mode (80% limit) whenever using AC power.",
            ),
            Self::Lenovo => (
                "Lenovo Vantage · Conservation Mode",
                "Open Lenovo Vantage → Device → Power and turn on Conservation Mode (~60–80% AC charge cap).",
            ),
            Self::Dell => (
                "Dell Power Manager · Primary AC",
                "Open Dell Power Manager / Optimizer → Battery Settings → Primarily AC Use or Custom (80% stop charge).",
            ),
            Self::Hp => (
                "HP Battery Health Manager",
                "Open HP Power Manager or UEFI BIOS (F10) → Battery Health Manager → Maximize My Battery Health (80% limit).",
            ),
            Self::Generic => (
                "OEM Battery Charge Threshold",
                "Check your laptop OEM power utility or UEFI/BIOS for an 80% battery charge limit while docked on AC.",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeCapStatus {
    Unknown,
    UncappedFullOnAc,
    ConfirmedCap(u8),
    SuspectedCap80,
    NormalCycling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryHealthSeverity {
    Optimal,
    Advisory,
    Warning,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatteryFixAction {
    SwitchBalancedPlan,
    SwitchPowerSaverPlan,
    OpenOemUtility {
        brand: OemBrand,
        app_aumid: Option<String>,
    },
    OpenWindowsBatterySettings,
    GenerateBatteryReport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatteryFinding {
    pub id: &'static str,
    pub severity: BatteryHealthSeverity,
    pub title: String,
    pub summary: String,
    pub tooltip: String,
    pub action_label: Option<&'static str>,
    pub action: Option<BatteryFixAction>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryEnvProbe {
    pub oem_brand: Option<OemBrand>,
    pub oem_app_name: Option<String>,
    pub oem_aumid: Option<String>,
    pub oem_charge_limit_pct: Option<u8>,
    pub active_plan_guid: Option<GUID>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryScanReport {
    pub has_battery: bool,
    pub score: u8,
    pub grade_label: &'static str,
    pub wear_per_100_cycles: Option<f32>,
    pub oem_brand: OemBrand,
    pub oem_app_name: Option<String>,
    pub cap_status: ChargeCapStatus,
    pub findings: Vec<BatteryFinding>,
}

impl Default for BatteryScanReport {
    fn default() -> Self {
        Self {
            has_battery: false,
            score: 100,
            grade_label: "AC Power",
            wear_per_100_cycles: None,
            oem_brand: OemBrand::Generic,
            oem_app_name: None,
            cap_status: ChargeCapStatus::Unknown,
            findings: Vec::new(),
        }
    }
}

/// Performs fast read-only Win32 + AppModel registry probe for OEM battery tools and active scheme.
pub fn probe_battery_environment(specs: &SystemSpecs) -> BatteryEnvProbe {
    let brand = OemBrand::detect(&specs.system_manufacturer);
    let (oem_app_name, oem_aumid) = detect_oem_package(brand);
    let oem_charge_limit_pct = detect_oem_charge_limit(brand);
    let active_plan_guid = unsafe {
        let mut ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut ptr).is_ok() && !ptr.is_null() {
            let g = *ptr;
            let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(
                ptr as *mut _,
            ));
            Some(g)
        } else {
            None
        }
    };
    BatteryEnvProbe {
        oem_brand: Some(brand),
        oem_app_name,
        oem_aumid,
        oem_charge_limit_pct,
        active_plan_guid,
    }
}

/// Runs hardware & electrochemical analysis over live BMS telemetry and environment state.
pub fn analyze_battery_health(
    sample: &TelemetrySample,
    specs: &SystemSpecs,
    env: &BatteryEnvProbe,
) -> BatteryScanReport {
    let has_bat = (sample.valid_mask & VALID_BATTERY) != 0;
    let brand = env
        .oem_brand
        .unwrap_or_else(|| OemBrand::detect(&specs.system_manufacturer));
    if !has_bat {
        return BatteryScanReport {
            has_battery: false,
            score: 100,
            grade_label: "AC Workstation",
            wear_per_100_cycles: None,
            oem_brand: brand,
            oem_app_name: env.oem_app_name.clone(),
            cap_status: ChargeCapStatus::Unknown,
            findings: vec![BatteryFinding {
                id: "ac-only",
                severity: BatteryHealthSeverity::Optimal,
                title: "Desktop / Direct AC Power".into(),
                summary: "No internal Li-Ion pack detected on this system.".into(),
                tooltip: "OmniMeter monitors battery health via Win32 SetupAPI IOCTLs whenever an ACPI Smart Battery is present.".into(),
                action_label: None,
                action: None,
            }],
        };
    }

    let has_health = (sample.valid_mask & VALID_BATTERY_HEALTH) != 0;
    if !has_health {
        return BatteryScanReport {
            has_battery: true,
            score: 0,
            grade_label: "Capacity unavailable",
            wear_per_100_cycles: None,
            oem_brand: brand,
            oem_app_name: env.oem_app_name.clone(),
            cap_status: ChargeCapStatus::Unknown,
            findings: vec![BatteryFinding {
                id: "capacity-unavailable",
                severity: BatteryHealthSeverity::Advisory,
                title: "Capacity readings unavailable".into(),
                summary: "The battery has not reported both design and full-charge capacity."
                    .into(),
                tooltip: "OmniMeter uses those two measurements to estimate capacity retention."
                    .into(),
                action_label: None,
                action: None,
            }],
        };
    }
    let health_pct = sample.battery_health_pct;
    let wear_pct = (100.0 - health_pct).max(0.0);
    let ac_online = sample.battery_ac_online != 0;
    let charging = sample.battery_charging != 0;
    let soc = sample.battery_pct;
    let cycles = sample.battery_cycles;

    let wear_per_100 = (has_health && cycles >= 10).then(|| (wear_pct / cycles as f32) * 100.0);

    let cap_status = if let Some(cap) = env.oem_charge_limit_pct.filter(|&c| (50..=95).contains(&c))
    {
        ChargeCapStatus::ConfirmedCap(cap)
    } else if ac_online
        && (58.0..=83.0).contains(&soc)
        && !charging
        && (sample.valid_mask & omnimeter_ipc::shm::VALID_BATTERY_POWER) != 0
        && sample.battery_watts.is_finite()
        && sample.battery_watts.abs() < 0.6
    {
        ChargeCapStatus::SuspectedCap80
    } else if ac_online && soc >= 94.0 {
        ChargeCapStatus::UncappedFullOnAc
    } else {
        ChargeCapStatus::NormalCycling
    };

    let mut score: f32 = if has_health && health_pct.is_finite() {
        health_pct.clamp(25.0, 100.0)
    } else {
        90.0
    };
    if cap_status == ChargeCapStatus::UncappedFullOnAc {
        score -= 10.0;
    } else if matches!(
        cap_status,
        ChargeCapStatus::SuspectedCap80 | ChargeCapStatus::ConfirmedCap(_)
    ) {
        score = (score + 4.0).min(100.0);
    }
    if sample.board_temp_c >= 55.0 || sample.battery_temp_c >= 36.0 {
        score -= 7.0;
    }
    if let Some(rate) = wear_per_100 {
        if rate >= 14.0 {
            score -= 6.0;
        }
    }
    if !ac_online && soc <= 18.0 {
        score -= 5.0;
    }
    let score_u8 = score.round().clamp(10.0, 100.0) as u8;
    let grade_label = match score_u8 {
        85..=100 => "Optimal",
        72..=84 => "Fair",
        55..=71 => "Attention",
        _ => "Degraded",
    };

    let mut findings = Vec::new();
    let (oem_tool_title, oem_steps) = brand.utility_guidance();

    // 1. Charge limit analysis (most impactful daily longevity lever on AC)
    match cap_status {
        ChargeCapStatus::UncappedFullOnAc => {
            findings.push(BatteryFinding {
                id: "ac-100-uncapped",
                severity: BatteryHealthSeverity::Warning,
                title: format!("Plugged in at {soc:.0}% · Enable 80% Charge Limit"),
                summary: format!("Full-voltage AC holding accelerates calendar aging. Use {oem_tool_title}."),
                tooltip: format!(
                    "Holding Li-Ion cells near 100% SoC (~4.2–4.35V/cell) accelerates cathode oxidation and SEI growth even with 0 charge cycles.\n\nFix: {oem_steps}"
                ),
                action_label: Some(if env.oem_aumid.is_some() {
                    match brand {
                        OemBrand::Asus => "Open MyASUS",
                        OemBrand::Lenovo => "Open Vantage",
                        OemBrand::Dell => "Open Dell Power",
                        OemBrand::Hp => "Open HP Support",
                        OemBrand::Generic => "Battery Settings",
                    }
                } else {
                    "Battery Settings"
                }),
                action: Some(if env.oem_aumid.is_some() {
                    BatteryFixAction::OpenOemUtility {
                        brand,
                        app_aumid: env.oem_aumid.clone(),
                    }
                } else {
                    BatteryFixAction::OpenWindowsBatterySettings
                }),
            });
        }
        ChargeCapStatus::ConfirmedCap(cap) => {
            findings.push(BatteryFinding {
                id: "cap-oem-confirmed",
                severity: BatteryHealthSeverity::Optimal,
                title: format!("OEM {cap}% Charge Limit Active (Now {soc:.0}%)"),
                summary: format!("Verified via {oem_tool_title} configuration."),
                tooltip: format!(
                    "Stopping full-time AC float at ~{cap}% substantially lowers Li-Ion cathode voltage stress and calendar wear."
                ),
                action_label: None,
                action: None,
            });
        }
        ChargeCapStatus::SuspectedCap80 => {
            findings.push(BatteryFinding {
                id: "cap-80-active",
                severity: BatteryHealthSeverity::Optimal,
                title: format!("Charge paused at {soc:.0}% on AC"),
                summary: "A charge limit may be active. Check the manufacturer’s battery settings."
                    .into(),
                tooltip: "A single reading cannot identify a firmware charge limit.".into(),
                action_label: None,
                action: None,
            });
        }
        _ => {}
    }

    // 2. Wear-rate vs cycle diagnosis (calendar/heat vs heavy cycling)
    if let Some(rate) = wear_per_100 {
        if rate >= 14.0 && wear_pct >= 12.0 {
            findings.push(BatteryFinding {
                id: "accelerated-wear",
                severity: if health_pct < 75.0 { BatteryHealthSeverity::Warning } else { BatteryHealthSeverity::Advisory },
                title: format!("Reported wear per 100 cycles: {rate:.1}%"),
                summary: format!(
                    "Capacity is {wear_pct:.1}% below design after {cycles} reported cycles."
                ),
                tooltip: format!(
                    "Design: {:.2} Wh → Full: {:.2} Wh ({wear_pct:.1}% loss over {cycles} EC cycles).\nThis ratio combines the reported lifetime cycle count and current capacity estimate.",
                    sample.battery_design_mwh as f32 / 1000.0,
                    sample.battery_full_mwh as f32 / 1000.0,
                ),
                action_label: Some("Battery Report"),
                action: Some(BatteryFixAction::GenerateBatteryReport),
            });
        }
    }

    // 3. Thermal stress check (Heat + SoC multiplier)
    if sample.battery_temp_c >= 36.0 {
        let hot_label = format!("Pack {:.0}°C", sample.battery_temp_c);
        let is_balanced = specs.power_plan.eq_ignore_ascii_case("Balanced")
            || env.active_plan_guid == Some(GUID_BALANCED);
        findings.push(BatteryFinding {
            id: "thermal-aging",
            severity: BatteryHealthSeverity::Warning,
            title: format!("Thermal Stress ({hot_label}) Compounds Li-Ion Aging"),
            summary: "Heat >35°C at the pack doubles SEI film growth. Elevate rear vents or cap charge at 80%.".into(),
            tooltip: "Li-Ion degradation follows the Arrhenius curve: every +10°C above 30°C roughly doubles electrolyte side reactions when combined with high state of charge.".into(),
            action_label: if !is_balanced { Some("Use Balanced Plan") } else { None },
            action: (!is_balanced).then_some(BatteryFixAction::SwitchBalancedPlan),
        });
    }

    // 4. Power plan mismatch on battery OR deep discharge protection
    let high_perf_plan = specs.power_plan.to_ascii_lowercase().contains("high")
        || specs.power_plan.to_ascii_lowercase().contains("ultimate");
    if !ac_online && high_perf_plan {
        findings.push(BatteryFinding {
            id: "high-perf-on-bat",
            severity: BatteryHealthSeverity::Advisory,
            title: format!("'{}' Active on Battery", specs.power_plan),
            summary: "Switch to Balanced or Power Saver to cut idle clock voltage and boost runtime.".into(),
            tooltip: "High/Ultimate Performance disables core parking and boosts sustained clocks unnecessarily on battery, increasing C-rate draw and cell heat.".into(),
            action_label: Some("Power Saver"),
            action: Some(BatteryFixAction::SwitchPowerSaverPlan),
        });
    } else if !ac_online && soc <= 20.0 {
        findings.push(BatteryFinding {
            id: "low-soc-strain",
            severity: BatteryHealthSeverity::Advisory,
            title: format!("Low Charge ({soc:.0}%) · Avoid Sub-15% Deep Discharge"),
            summary: "Plug in soon — frequent deep 0–15% cycles raise anode impedance.".into(),
            tooltip: "Keeping daily cycles in the 20%–80% band gives substantially higher total Ah throughput than repeated 100%→0% full swings.".into(),
            action_label: None,
            action: None,
        });
    }

    // 5. Fallback baseline + quick calibration & report tooltip if pack is healthy
    if findings.is_empty() {
        findings.push(BatteryFinding {
            id: "pack-healthy",
            severity: BatteryHealthSeverity::Optimal,
            title: format!("Pack Health Optimal ({health_pct:.1}% Retention)"),
            summary: format!("{} · Keep daily AC use near 80% and recalibrate 20%→100% every 2–3 months.", specs.power_plan),
            tooltip: format!(
                "Design: {:.2} Wh · Full: {:.2} Wh · {cycles} cycles.\nTooltip: Avoid leaving at 100% on hot surfaces; generate a Windows Battery Report anytime to inspect long-term capacity trend.",
                sample.battery_design_mwh as f32 / 1000.0,
                sample.battery_full_mwh as f32 / 1000.0,
            ),
            action_label: Some("Battery Report"),
            action: Some(BatteryFixAction::GenerateBatteryReport),
        });
    }

    BatteryScanReport {
        has_battery: true,
        score: score_u8,
        grade_label,
        wear_per_100_cycles: wear_per_100,
        oem_brand: brand,
        oem_app_name: env.oem_app_name.clone(),
        cap_status,
        findings,
    }
}

/// Switches the active Windows power scheme without elevation (`Balanced` or `Power Saver`).
pub fn apply_power_plan(power_saver: bool) -> Result<&'static str, String> {
    let guid = if power_saver {
        &GUID_POWER_SAVER
    } else {
        &GUID_BALANCED
    };
    let status = unsafe { PowerSetActiveScheme(None, Some(guid)) };
    if status.0 == 0 {
        Ok(if power_saver {
            "Switched Windows Power Plan to Power Saver"
        } else {
            "Switched Windows Power Plan to Balanced"
        })
    } else {
        Err(format!("PowerSetActiveScheme returned error {}", status.0))
    }
}

/// Executes a battery advisor remediation cleanly (OEM app, Windows Settings, Power Plan, or HTML report).
pub fn execute_battery_fix(action: &BatteryFixAction, report_dir: &Path) -> Result<String, String> {
    match action {
        BatteryFixAction::SwitchBalancedPlan => apply_power_plan(false).map(|s| s.to_string()),
        BatteryFixAction::SwitchPowerSaverPlan => apply_power_plan(true).map(|s| s.to_string()),
        BatteryFixAction::OpenWindowsBatterySettings => {
            shell_open(w!("ms-settings:powersleep"))?;
            Ok("Opened Windows Power & Battery Settings".into())
        }
        BatteryFixAction::OpenOemUtility { brand, app_aumid } => {
            if let Some(aumid) = app_aumid {
                let uri = format!(r"shell:AppsFolder\{aumid}");
                let wide = HSTRING::from(uri);
                if shell_open(PCWSTR(wide.as_ptr())).is_ok() {
                    let (name, _) = brand.utility_guidance();
                    return Ok(format!("Launched {name}"));
                }
            }
            shell_open(w!("ms-settings:powersleep"))?;
            Ok("Opened Windows Power & Battery Settings".into())
        }
        BatteryFixAction::GenerateBatteryReport => {
            let _ = std::fs::create_dir_all(report_dir);
            let out_html = report_dir.join("battery-report.html");
            let out_str = out_html.to_string_lossy().into_owned();
            let status = Command::new("powercfg")
                .args(["/batteryreport", "/output", &out_str])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Failed to run powercfg: {e}"))?;
            if !status.success() || !out_html.exists() {
                return Err("Windows powercfg /batteryreport returned no report".into());
            }
            let wide = HSTRING::from(out_str.as_str());
            shell_open(PCWSTR(wide.as_ptr()))?;
            Ok(format!("Generated & opened {}", out_html.display()))
        }
    }
}

fn shell_open(target: PCWSTR) -> Result<(), String> {
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed ({})", res.0 as isize))
    }
}

fn detect_oem_package(brand: OemBrand) -> (Option<String>, Option<String>) {
    let prefix = match brand {
        OemBrand::Asus => "B9ECED6F.ASUSPCAssistant",
        OemBrand::Lenovo => "E046963F.LenovoCompanion",
        OemBrand::Dell => "DellInc.DellPowerManager",
        OemBrand::Hp => "AD2F1837.HP",
        OemBrand::Generic => return (None, None),
    };
    let label = match brand {
        OemBrand::Asus => "MyASUS",
        OemBrand::Lenovo => "Lenovo Vantage",
        OemBrand::Dell => "Dell Power Manager",
        OemBrand::Hp => "HP Support / Power",
        OemBrand::Generic => "",
    };

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(pkg) = find_pkg_subkey(
            root,
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
            prefix,
        ) {
            // Package family + App entry
            if let Some(family) = pkg_family_from_full_name(&pkg) {
                return (Some(label.into()), Some(format!("{family}!App")));
            }
            return (Some(label.into()), None);
        }
    }
    (None, None)
}

fn pkg_family_from_full_name(full: &str) -> Option<String> {
    // Full name format: <Name>_<Version>_<Arch>_<ResourceId>_<PublisherId>
    let mut parts = full.split('_');
    let name = parts.next()?;
    let pub_id = parts.next_back()?;
    (!name.is_empty() && !pub_id.is_empty()).then(|| format!("{name}_{pub_id}"))
}

fn find_pkg_subkey(root: HKEY, subkey: &str, prefix: &str) -> Option<String> {
    unsafe {
        let sub_w = HSTRING::from(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, &sub_w, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut found = None;
        let mut idx = 0u32;
        let mut buf = [0u16; 256];
        loop {
            let mut len = buf.len() as u32;
            let err = RegEnumKeyExW(
                hkey,
                idx,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if err.0 == 234 {
                // ERROR_MORE_DATA: skip keys longer than 255 chars and keep enumerating.
                idx += 1;
                continue;
            }
            if err.0 != 0 || len == 0 {
                break;
            }
            let name = String::from_utf16_lossy(&buf[..len as usize]);
            if name.starts_with(prefix) {
                found = Some(name);
                break;
            }
            idx += 1;
        }
        let _ = RegCloseKey(hkey);
        found
    }
}

fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> Option<u32> {
    unsafe {
        let sub_w = HSTRING::from(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, &sub_w, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let val_w = HSTRING::from(value_name);
        let mut reg_type = Default::default();
        let mut data = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            &val_w,
            None,
            Some(&mut reg_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        (ok && reg_type == REG_DWORD && size == 4).then_some(data)
    }
}

/// Probes read-only OEM battery charge-threshold settings (ASUS / Lenovo / Dell) where published in registry.
pub fn detect_oem_charge_limit(brand: OemBrand) -> Option<u8> {
    match brand {
        OemBrand::Asus => {
            let care = read_reg_dword(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\ASUS\ASUS System Control Interface\AsusOptimization\ScreenXpert",
                "BatteryCare",
            );
            let smart = read_reg_dword(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\ASUS\ASUS System Control Interface\AsusOptimization\ASUS Keyboard Hotkeys",
                "ChargingSmart",
            );
            let rate = read_reg_dword(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\ASUS\ASUS System Control Interface\AsusOptimization\ASUS Keyboard Hotkeys",
                "ChargingRate",
            );
            if care == Some(1) || smart == Some(1) {
                let pct = rate.filter(|&r| (50..=95).contains(&r)).unwrap_or(80) as u8;
                return Some(pct);
            }
            if care == Some(0) && smart == Some(0) {
                return Some(100);
            }
            None
        }
        OemBrand::Lenovo => {
            for sub in [
                r"SOFTWARE\Lenovo\BatteryGauge",
                r"SOFTWARE\Lenovo\ImController\PluginData\IdeaNotebookPlugin",
            ] {
                if read_reg_dword(HKEY_LOCAL_MACHINE, sub, "ConservationMode") == Some(1) {
                    return Some(80);
                }
            }
            if let Some(stop) = read_reg_dword(
                HKEY_CURRENT_USER,
                r"Software\Lenovo\Vantage",
                "ChargeStopThreshold",
            ) {
                if (50..=95).contains(&stop) {
                    return Some(stop as u8);
                }
            }
            None
        }
        OemBrand::Dell => {
            for sub in [
                r"SOFTWARE\Dell\PowerManager",
                r"SOFTWARE\WOW6432Node\Dell\CommandPowerManager",
            ] {
                if let Some(stop) = read_reg_dword(HKEY_LOCAL_MACHINE, sub, "CustomChargeStop") {
                    if (50..=95).contains(&stop) {
                        return Some(stop as u8);
                    }
                }
            }
            None
        }
        OemBrand::Hp | OemBrand::Generic => None,
    }
}

/// Fast registry-cached OEM battery charge limit check (refreshed every 60s, zero subprocess calls).
pub fn cached_oem_charge_limit_pct(manufacturer: &str) -> u32 {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static CACHE: OnceLock<Mutex<(Instant, String, u32)>> = OnceLock::new();
    let lock = CACHE
        .get_or_init(|| Mutex::new((Instant::now() - Duration::from_secs(120), String::new(), 0)));
    let Ok(mut g) = lock.lock() else {
        return 0;
    };
    if g.1 == manufacturer && g.0.elapsed() < Duration::from_secs(60) {
        return g.2;
    }
    let pct = detect_oem_charge_limit(OemBrand::detect(manufacturer))
        .filter(|&p| (50..=95).contains(&p))
        .map(u32::from)
        .unwrap_or(0);
    *g = (Instant::now(), manufacturer.to_string(), pct);
    pct
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnoses_ac_100_and_accelerated_wear_accurately() {
        let sample = TelemetrySample {
            valid_mask: VALID_BATTERY | VALID_BATTERY_HEALTH,
            battery_pct: 100.0,
            battery_ac_online: 1,
            battery_charging: 0,
            battery_health_pct: 69.4,
            battery_design_mwh: 50_010,
            battery_full_mwh: 34_710,
            battery_cycles: 132,
            battery_voltage_v: 11.88,
            board_temp_c: 63.0,
            ..Default::default()
        };
        let specs = SystemSpecs {
            system_manufacturer: "ASUSTeK COMPUTER INC.".into(),
            power_plan: "High performance".into(),
            ..Default::default()
        };
        let env = BatteryEnvProbe {
            oem_brand: Some(OemBrand::Asus),
            oem_app_name: Some("MyASUS".into()),
            oem_aumid: Some("B9ECED6F.ASUSPCAssistant_qmba6cd70vzyy!App".into()),
            oem_charge_limit_pct: None,
            active_plan_guid: None,
        };
        let report = analyze_battery_health(&sample, &specs, &env);
        assert_eq!(report.cap_status, ChargeCapStatus::UncappedFullOnAc);
        assert!(report.score < 60);
        assert!(report.findings.iter().any(|f| f.id == "ac-100-uncapped"));
        assert!(report.findings.iter().any(|f| f.id == "accelerated-wear"));
        assert!(!report.findings.iter().any(|f| f.id == "thermal-aging"));
    }

    #[test]
    fn recognizes_80_pct_capped_healthy_ac_pack() {
        let sample = TelemetrySample {
            valid_mask: VALID_BATTERY
                | VALID_BATTERY_HEALTH
                | omnimeter_ipc::shm::VALID_BATTERY_POWER,
            battery_pct: 80.0,
            battery_ac_online: 1,
            battery_charging: 0,
            battery_watts: 0.0,
            battery_health_pct: 94.0,
            battery_design_mwh: 60_000,
            battery_full_mwh: 56_400,
            battery_cycles: 65,
            board_temp_c: 42.0,
            ..Default::default()
        };
        let specs = SystemSpecs {
            system_manufacturer: "LENOVO".into(),
            power_plan: "Balanced".into(),
            ..Default::default()
        };
        let env = BatteryEnvProbe::default();
        let report = analyze_battery_health(&sample, &specs, &env);
        assert_eq!(report.cap_status, ChargeCapStatus::SuspectedCap80);
        assert!(report.score >= 95);
        assert!(report.findings.iter().any(|f| f.id == "cap-80-active"));

        let no_power = TelemetrySample {
            valid_mask: VALID_BATTERY | VALID_BATTERY_HEALTH,
            ..sample
        };
        let report_no_pwr = analyze_battery_health(&no_power, &specs, &env);
        assert_ne!(report_no_pwr.cap_status, ChargeCapStatus::SuspectedCap80);
    }

    #[test]
    fn confirms_explicit_oem_charge_limit() {
        let sample = TelemetrySample {
            valid_mask: VALID_BATTERY | VALID_BATTERY_HEALTH,
            battery_pct: 79.0,
            battery_ac_online: 1,
            battery_charging: 0,
            battery_health_pct: 90.0,
            battery_design_mwh: 50_000,
            battery_full_mwh: 45_000,
            battery_cycles: 40,
            ..Default::default()
        };
        let specs = SystemSpecs {
            system_manufacturer: "ASUSTeK COMPUTER INC.".into(),
            power_plan: "Balanced".into(),
            ..Default::default()
        };
        let env = BatteryEnvProbe {
            oem_brand: Some(OemBrand::Asus),
            oem_app_name: Some("MyASUS".into()),
            oem_aumid: None,
            oem_charge_limit_pct: Some(80),
            active_plan_guid: None,
        };
        let report = analyze_battery_health(&sample, &specs, &env);
        assert_eq!(report.cap_status, ChargeCapStatus::ConfirmedCap(80));
        assert!(report.findings.iter().any(|f| f.id == "cap-oem-confirmed"));
    }
}
