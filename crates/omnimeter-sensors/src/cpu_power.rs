//! Native driverless Windows CPU package & core power collector (`\Energy Meter(*)`).
//!
//! Reads Windows 10/11 Energy Metering Interface (EMI / RAPL) performance counters:
//! * `\Energy Meter(*)\Energy` — cumulative picowatt-hours (`1 pWh = 3.6e-9 J`),
//!   differenced across wall-clock samples for exact interval average Watts.
//! * `\Energy Meter(*)\Power` — OS instantaneous interval power in milliwatts (`mW`),
//!   used as an immediate first-sample fallback before an energy delta is available.

use std::collections::HashMap;
use std::time::Instant;
use windows::core::w;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};

const PWH_TO_JOULES: f64 = 3.6e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaplDomain {
    Package,
    Cores,
    SingleCore,
    Ignored,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CpuPowerReading {
    pub package_watts: Option<f32>,
    pub cores_watts: Option<f32>,
}

pub struct CpuPowerSampler {
    query: isize,
    energy_counter: isize,
    power_counter: isize,
    prev_energy: HashMap<String, f64>,
    prev_at: Option<Instant>,
}

impl Default for CpuPowerSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuPowerSampler {
    pub fn new() -> Self {
        let mut query = 0isize;
        let mut energy_counter = 0isize;
        let mut power_counter = 0isize;
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) == 0 {
                let _ = PdhAddEnglishCounterW(
                    query,
                    w!(r"\Energy Meter(*)\Energy"),
                    0,
                    &mut energy_counter,
                );
                let _ = PdhAddEnglishCounterW(
                    query,
                    w!(r"\Energy Meter(*)\Power"),
                    0,
                    &mut power_counter,
                );
                let _ = PdhCollectQueryData(query);
            }
        }
        let mut s = Self {
            query,
            energy_counter,
            power_counter,
            prev_energy: HashMap::new(),
            prev_at: None,
        };
        let (e_map, _) = s.collect_raw();
        if !e_map.is_empty() {
            s.prev_energy = e_map;
            s.prev_at = Some(Instant::now());
        }
        s
    }

    pub fn sample(&mut self) -> CpuPowerReading {
        let (energy_map, power_map) = self.collect_raw();
        let now = Instant::now();
        let dt_secs = self
            .prev_at
            .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
            .filter(|&dt| (0.2..=30.0).contains(&dt));

        let reading =
            compute_reading_from_maps(&energy_map, &power_map, &self.prev_energy, dt_secs);

        if !energy_map.is_empty() {
            self.prev_energy = energy_map;
            self.prev_at = Some(now);
        }
        reading
    }

    fn collect_raw(&self) -> (HashMap<String, f64>, HashMap<String, f64>) {
        if self.query == 0 {
            return (HashMap::new(), HashMap::new());
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (HashMap::new(), HashMap::new());
            }
        }
        (
            read_counter_array(self.energy_counter),
            read_counter_array(self.power_counter),
        )
    }
}

impl Drop for CpuPowerSampler {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

fn read_counter_array(counter: isize) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    if counter == 0 {
        return out;
    }
    unsafe {
        let mut buf_sz = 0u32;
        let mut count = 0u32;
        let _ =
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut buf_sz, &mut count, None);
        if buf_sz == 0 {
            return out;
        }
        let mut raw = vec![0u8; buf_sz as usize];
        for _ in 0..3 {
            let mut sz = raw.len() as u32;
            count = 0;
            let ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let status = PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut sz,
                &mut count,
                Some(ptr),
            );
            if status == 0 {
                for item in std::slice::from_raw_parts(ptr, count as usize) {
                    if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                        continue;
                    }
                    let val = item.FmtValue.Anonymous.doubleValue;
                    if !val.is_finite() {
                        continue;
                    }
                    let inst = item
                        .szName
                        .to_string()
                        .unwrap_or_default()
                        .trim()
                        .to_ascii_lowercase();
                    if !inst.is_empty() {
                        out.insert(inst, val);
                    }
                }
                break;
            }
            if status == 0x8000_07D2 || sz > raw.len() as u32 {
                raw.resize((sz as usize).max(raw.len() * 2), 0);
                continue;
            }
            break;
        }
    }
    out
}

pub(crate) fn classify_energy_instance(instance_name: &str) -> RaplDomain {
    let s = instance_name.trim().to_ascii_lowercase();
    if s.is_empty() || s == "_total" || s == "total" {
        return RaplDomain::Ignored;
    }
    if s.contains("dram")
        || s.contains("_pp1")
        || s.ends_with("pp1")
        || s.contains("_gt")
        || s.contains("psys")
        || s.contains("uncore")
    {
        return RaplDomain::Ignored;
    }
    if has_numbered_core_segment(&s) {
        return RaplDomain::SingleCore;
    }
    if s.ends_with("_cores")
        || s.ends_with("_core")
        || s.ends_with("_pp0")
        || s == "cores"
        || s == "core"
        || s == "pp0"
    {
        return RaplDomain::Cores;
    }
    if s.ends_with("_pkg") || s.ends_with("_package") || s.contains("package") {
        return RaplDomain::Package;
    }
    RaplDomain::Ignored
}

fn has_numbered_core_segment(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 4 < bytes.len() {
        if &bytes[i..i + 4] == b"core" {
            let prefixed_ok = i == 0 || bytes[i - 1] == b'_';
            let rest = &bytes[i + 4..];
            let digit_len = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            if prefixed_ok && digit_len > 0 {
                let after = rest.get(digit_len).copied();
                if matches!(after, None | Some(b'_')) {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

pub(crate) fn compute_reading_from_maps(
    energy_pwh: &HashMap<String, f64>,
    power_mw: &HashMap<String, f64>,
    prev_energy_pwh: &HashMap<String, f64>,
    dt_secs: Option<f64>,
) -> CpuPowerReading {
    let mut pkg_w = 0.0_f64;
    let mut pkg_count = 0usize;
    let mut cores_w = 0.0_f64;
    let mut cores_count = 0usize;
    let mut single_cores_w = 0.0_f64;
    let mut single_cores_count = 0usize;

    let mut seen_names: Vec<&String> = energy_pwh.keys().collect();
    for k in power_mw.keys() {
        if !energy_pwh.contains_key(k) {
            seen_names.push(k);
        }
    }

    for inst in seen_names {
        let domain = classify_energy_instance(inst);
        if domain == RaplDomain::Ignored {
            continue;
        }
        let watts_from_e = dt_secs.and_then(|dt| {
            let cur = energy_pwh.get(inst).copied()?;
            let prev = prev_energy_pwh.get(inst).copied()?;
            let delta = cur - prev;
            (delta > 0.0).then(|| (delta * PWH_TO_JOULES) / dt)
        });
        let watts_from_p = power_mw.get(inst).copied().map(|mw| mw / 1000.0);
        let watts = watts_from_e
            .filter(|w| w.is_finite() && (0.005..=1000.0).contains(w))
            .or_else(|| watts_from_p.filter(|w| w.is_finite() && (0.005..=1000.0).contains(w)));
        let Some(w) = watts else {
            continue;
        };
        match domain {
            RaplDomain::Package => {
                pkg_w += w;
                pkg_count += 1;
            }
            RaplDomain::Cores => {
                cores_w += w;
                cores_count += 1;
            }
            RaplDomain::SingleCore => {
                single_cores_w += w;
                single_cores_count += 1;
            }
            RaplDomain::Ignored => {}
        }
    }

    let cores_total = if cores_count > 0 {
        Some(cores_w as f32)
    } else if single_cores_count > 0 {
        Some(single_cores_w as f32)
    } else {
        None
    }
    .filter(|&w| (0.05..=1000.0).contains(&w));

    let pkg_total = if pkg_count > 0 {
        Some(pkg_w as f32)
    } else {
        cores_total
    }
    .filter(|&w| (0.05..=1000.0).contains(&w));

    CpuPowerReading {
        package_watts: pkg_total,
        cores_watts: cores_total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_intel_and_amd_rapl_instances_without_double_counting() {
        assert_eq!(
            classify_energy_instance("rapl_package0_pkg"),
            RaplDomain::Package
        );
        assert_eq!(
            classify_energy_instance("RAPL_Package0_PKG"),
            RaplDomain::Package
        );
        assert_eq!(classify_energy_instance("Package_0"), RaplDomain::Package);
        assert_eq!(
            classify_energy_instance("RAPL_Package0_CORES"),
            RaplDomain::Cores
        );
        assert_eq!(
            classify_energy_instance("RAPL_Package0_PP0"),
            RaplDomain::Cores
        );
        assert_eq!(
            classify_energy_instance("rapl_package0_core0_core"),
            RaplDomain::SingleCore
        );
        assert_eq!(
            classify_energy_instance("rapl_package0_core5_core"),
            RaplDomain::SingleCore
        );
        assert_eq!(
            classify_energy_instance("RAPL_Package0_PP1"),
            RaplDomain::Ignored
        );
        assert_eq!(
            classify_energy_instance("RAPL_Package0_DRAM"),
            RaplDomain::Ignored
        );
        assert_eq!(classify_energy_instance("_Total"), RaplDomain::Ignored);
    }

    #[test]
    fn computes_package_watts_from_picowatt_hour_deltas_and_falls_back_to_mw() {
        let prev = HashMap::from([
            ("rapl_package0_pkg".into(), 100_000_000_000.0),
            ("rapl_package0_core0_core".into(), 50_000_000_000.0),
            ("_total".into(), 999_000_000_000.0),
        ]);
        // Delta of 25_000_000_000 pWh over 2.0s => 25e9 * 3.6e-9 / 2.0 = 45.0 W
        let cur = HashMap::from([
            ("rapl_package0_pkg".into(), 125_000_000_000.0),
            ("rapl_package0_core0_core".into(), 60_000_000_000.0),
            ("_total".into(), 1_999_000_000_000.0),
        ]);
        let mw = HashMap::from([("rapl_package0_pkg".into(), 44_200.0)]);
        let reading = compute_reading_from_maps(&cur, &mw, &prev, Some(2.0));
        assert!((reading.package_watts.unwrap() - 45.0).abs() < 0.01);
        assert!((reading.cores_watts.unwrap() - 18.0).abs() < 0.01);

        // Initial sample with no prior energy falls back cleanly to mW cooked counter.
        let initial = compute_reading_from_maps(&cur, &mw, &HashMap::new(), None);
        assert!((initial.package_watts.unwrap() - 44.2).abs() < 0.01);
    }

    #[test]
    #[ignore = "samples live Windows Energy Meter counters"]
    fn live_windows_energy_meter_sample_if_supported() {
        let mut sampler = CpuPowerSampler::new();
        std::thread::sleep(std::time::Duration::from_millis(450));
        let reading = sampler.sample();
        println!("Live Windows Energy Meter reading: {:?}", reading);
        assert!(reading.package_watts.is_some());
    }
}
