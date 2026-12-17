//! System-wide thermal telemetry aggregator:
//! * CPU Package temperature & power from AMD ADL2 APU telemetry (or LibreHardwareMonitor WMI).
//! * Unprivileged ACPI Thermal Zone high-precision temperatures via Windows PDH
//!   (`\Thermal Zone Information(*)\High Precision Temperature`, 0.1 K -> °C).
//! * NVMe / SSD peak temperature from `storage::DiskSampler`.

use crate::gpu::AdlAuxSensors;
use omnimeter_ipc::shm::LiveDisk;
use windows::core::w;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};

#[derive(Clone, Copy, Debug)]
pub struct ThermalReading {
    pub cpu_temp_c: f32,
    pub cpu_power_w: f32,
    pub cpu_core_power_w: f32,
    pub soc_temp_c: f32,
    pub board_temp_c: f32,
    pub nvme_max_temp_c: f32,
    pub cpu_temp_source: u32,
    pub cpu_power_source: u32,
    pub cpu_temp_diag: u32,
    pub cpu_throttle_flags: u32,
}

impl Default for ThermalReading {
    fn default() -> Self {
        Self {
            cpu_temp_c: f32::NAN,
            cpu_power_w: f32::NAN,
            cpu_core_power_w: f32::NAN,
            soc_temp_c: f32::NAN,
            board_temp_c: f32::NAN,
            nvme_max_temp_c: f32::NAN,
            cpu_temp_source: 0,
            cpu_power_source: 0,
            cpu_temp_diag: 0,
            cpu_throttle_flags: 0,
        }
    }
}

pub struct ThermalSampler {
    query: isize,
    hi_counter: isize,
    std_counter: isize,
    last_zone: std::sync::Mutex<Option<String>>,
    cpu_power: crate::cpu_power::CpuPowerSampler,
    cpu_telemetry: crate::cpu_telemetry::CpuTelemetryReader,
}

impl Default for ThermalSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ThermalSampler {
    pub fn new() -> Self {
        let mut query = 0isize;
        let mut hi_counter = 0isize;
        let mut std_counter = 0isize;
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) == 0 {
                let _ = PdhAddEnglishCounterW(
                    query,
                    w!(r"\Thermal Zone Information(*)\High Precision Temperature"),
                    0,
                    &mut hi_counter,
                );
                let _ = PdhAddEnglishCounterW(
                    query,
                    w!(r"\Thermal Zone Information(*)\Temperature"),
                    0,
                    &mut std_counter,
                );
                let _ = PdhCollectQueryData(query);
            }
        }
        Self {
            query,
            hi_counter,
            std_counter,
            last_zone: std::sync::Mutex::new(None),
            cpu_power: crate::cpu_power::CpuPowerSampler::new(),
            cpu_telemetry: crate::cpu_telemetry::CpuTelemetryReader::new(),
        }
    }

    pub fn acpi_zone_name(&self) -> Option<String> {
        self.last_zone.lock().ok().and_then(|g| g.clone())
    }

    pub fn sample(&mut self, adl: &AdlAuxSensors, disks: &[LiveDisk]) -> ThermalReading {
        let (acpi_tz, acpi_zone) = self.sample_acpi_tz_c();
        if let Ok(mut g) = self.last_zone.lock() {
            *g = acpi_zone;
        }
        let rapl = self.cpu_power.sample();
        // Only spend a syscall/IOCTL reading CPU MSRs if we still lack either
        // a CPU package temperature or an OS RAPL package power reading.
        let need_direct_temp = adl.cpu_temp_c.is_none();
        let need_direct_power = rapl.package_watts.is_none() && adl.package_power_w.is_none();
        let direct = if need_direct_temp || need_direct_power {
            self.cpu_telemetry.sample()
        } else {
            crate::cpu_telemetry::CpuTelemetrySample::default()
        };
        combine_reading(acpi_tz, adl, rapl, direct, disks)
    }

    fn sample_acpi_tz_c(&self) -> (Option<f32>, Option<String>) {
        if self.query == 0 {
            return (None, None);
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (None, None);
            }
        }
        if let Some((v, name)) = read_tz_counter(self.hi_counter, true) {
            return (Some(v), name);
        }
        match read_tz_counter(self.std_counter, false) {
            Some((v, name)) => (Some(v), name),
            None => (None, None),
        }
    }
}

impl Drop for ThermalSampler {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

fn read_tz_counter(counter: isize, tenths_kelvin: bool) -> Option<(f32, Option<String>)> {
    if counter == 0 {
        return None;
    }
    unsafe {
        let mut buf_sz = 0u32;
        let mut count = 0u32;
        let _ =
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut buf_sz, &mut count, None);
        if buf_sz == 0 {
            return None;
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
                let mut max_c = 0.0_f32;
                let mut max_name: Option<String> = None;
                for item in std::slice::from_raw_parts(ptr, count as usize) {
                    if item.FmtValue.CStatus > 1 {
                        continue;
                    }
                    let raw_k = item.FmtValue.Anonymous.doubleValue as f32;
                    let c = if tenths_kelvin && raw_k > 1000.0 {
                        (raw_k / 10.0) - 273.15
                    } else {
                        raw_k - 273.15
                    };
                    if (5.0..=125.0).contains(&c) && c > max_c {
                        max_c = c;
                        let z = item
                            .szName
                            .to_string()
                            .unwrap_or_default()
                            .trim()
                            .trim_start_matches('\\')
                            .to_string();
                        max_name = (!z.is_empty()).then_some(z);
                    }
                }
                return (max_c > 0.0).then_some((max_c, max_name));
            }
            if status == 0x8000_07D2 || sz > raw.len() as u32 {
                raw.resize((sz as usize).max(raw.len() * 2), 0);
                continue;
            }
            return None;
        }
        None
    }
}

pub(crate) fn combine_reading(
    acpi_tz: Option<f32>,
    adl: &AdlAuxSensors,
    rapl: crate::cpu_power::CpuPowerReading,
    direct: crate::cpu_telemetry::CpuTelemetrySample,
    disks: &[LiveDisk],
) -> ThermalReading {
    let (cpu_temp_c, cpu_temp_source, cpu_temp_diag) = if let Some(t) = adl.cpu_temp_c {
        (t, 1, 0)
    } else if let Some(t) = direct.temp_c {
        (t, direct.temp_source, 0)
    } else {
        (f32::NAN, 0, direct.diag_code)
    };

    let (cpu_power_w, cpu_power_source) = if let Some(w) = rapl.package_watts {
        (w, 1)
    } else if let Some(w) = adl.package_power_w {
        (w, 2)
    } else if let Some(w) = direct.power_w {
        (w, direct.power_source)
    } else {
        (f32::NAN, 0)
    };

    let cpu_core_power_w = rapl.cores_watts.unwrap_or(f32::NAN);
    let soc_temp_c = adl.soc_temp_c.unwrap_or(f32::NAN);
    let board_temp_c = acpi_tz.unwrap_or(f32::NAN);
    let nvme_max_temp_c = disks
        .iter()
        .map(|d| d.temp_c)
        .filter(|t| t.is_finite() && (1.0..=130.0).contains(t))
        .fold(None::<f32>, |acc, t| Some(acc.map_or(t, |m| m.max(t))))
        .unwrap_or(f32::NAN);

    let mut cpu_throttle_flags = 0u32;
    if direct.thermal_throttle || cpu_temp_c >= 95.0 {
        cpu_throttle_flags |= omnimeter_ipc::shm::CPU_THROTTLE_THERMAL;
    }
    if direct.prochot_active {
        cpu_throttle_flags |= omnimeter_ipc::shm::CPU_THROTTLE_PROCHOT;
    }

    ThermalReading {
        cpu_temp_c,
        cpu_power_w,
        cpu_core_power_w,
        soc_temp_c,
        board_temp_c,
        nvme_max_temp_c,
        cpu_temp_source,
        cpu_power_source,
        cpu_temp_diag,
        cpu_throttle_flags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu_power::CpuPowerReading;
    use crate::cpu_telemetry::{
        CpuTelemetrySample, DIAG_DRIVER_MISSING, POWER_SRC_PAWNIO_RAPL, TEMP_SRC_PAWNIO_INTEL_MSR,
    };

    #[test]
    fn acpi_zone_is_never_a_cpu_fallback() {
        let isolated = combine_reading(
            Some(61.5),
            &AdlAuxSensors::default(),
            CpuPowerReading::default(),
            CpuTelemetrySample {
                diag_code: DIAG_DRIVER_MISSING,
                ..Default::default()
            },
            &[],
        );
        assert_eq!(isolated.board_temp_c, 61.5);
        assert!(isolated.cpu_temp_c.is_nan());
        assert_eq!(isolated.cpu_temp_source, 0);
        assert!(isolated.cpu_power_w.is_nan());
        assert_eq!(isolated.cpu_power_source, 0);
        assert_eq!(isolated.cpu_temp_diag, DIAG_DRIVER_MISSING);
        assert!(isolated.soc_temp_c.is_nan());
        assert!(isolated.nvme_max_temp_c.is_nan());

        let mut sampler = ThermalSampler::new();
        let reading = sampler.sample(&AdlAuxSensors::default(), &[]);
        if reading.cpu_temp_source == 0 {
            assert!(reading.cpu_temp_c.is_nan());
        }
    }

    #[test]
    fn prioritizes_self_contained_sensors_without_conflating_domains() {
        let reading = combine_reading(
            Some(54.0),
            &AdlAuxSensors {
                cpu_temp_c: Some(68.0),
                package_power_w: Some(25.0),
                soc_temp_c: Some(59.0),
            },
            CpuPowerReading {
                package_watts: Some(31.4),
                cores_watts: Some(19.2),
            },
            CpuTelemetrySample {
                temp_c: Some(71.0),
                temp_source: TEMP_SRC_PAWNIO_INTEL_MSR,
                power_w: Some(30.0),
                power_source: POWER_SRC_PAWNIO_RAPL,
                diag_code: 0,
                ..Default::default()
            },
            &[],
        );
        assert_eq!(reading.cpu_temp_c, 68.0);
        assert_eq!(reading.cpu_temp_source, 1);
        assert_eq!(reading.cpu_power_w, 31.4);
        assert_eq!(reading.cpu_power_source, 1);
        assert_eq!(reading.cpu_core_power_w, 19.2);
        assert_eq!(reading.board_temp_c, 54.0);
        assert_eq!(reading.soc_temp_c, 59.0);

        let fallback = combine_reading(
            None,
            &AdlAuxSensors::default(),
            CpuPowerReading {
                package_watts: None,
                cores_watts: Some(14.5),
            },
            CpuTelemetrySample {
                temp_c: Some(64.0),
                temp_source: TEMP_SRC_PAWNIO_INTEL_MSR,
                power_w: Some(28.0),
                power_source: POWER_SRC_PAWNIO_RAPL,
                diag_code: 0,
                ..Default::default()
            },
            &[],
        );
        assert_eq!(fallback.cpu_temp_c, 64.0);
        assert_eq!(fallback.cpu_temp_source, TEMP_SRC_PAWNIO_INTEL_MSR);
        assert_eq!(fallback.cpu_power_w, 28.0);
        assert_eq!(fallback.cpu_power_source, POWER_SRC_PAWNIO_RAPL);
        assert_eq!(fallback.cpu_core_power_w, 14.5);
    }
}
