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

#[derive(Clone, Copy, Debug, Default)]
pub struct ThermalReading {
    pub cpu_temp_c: f32,
    pub cpu_power_w: f32,
    pub soc_temp_c: f32,
    pub board_temp_c: f32,
    pub nvme_max_temp_c: f32,
}

pub struct ThermalSampler {
    query: isize,
    hi_counter: isize,
    std_counter: isize,
    last_zone: std::sync::Mutex<Option<String>>,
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
        }
    }

    pub fn acpi_zone_name(&self) -> Option<String> {
        self.last_zone.lock().ok().and_then(|g| g.clone())
    }

    pub fn sample(
        &self,
        adl: &AdlAuxSensors,
        disks: &[LiveDisk],
    ) -> ThermalReading {
        let (acpi_tz, acpi_zone) = self.sample_acpi_tz_c();
        if let Ok(mut g) = self.last_zone.lock() {
            *g = acpi_zone;
        }
        let cpu_temp_c = adl.cpu_temp_c.unwrap_or(0.0);
        let cpu_power_w = adl.package_power_w.unwrap_or(0.0);
        let soc_temp_c = adl.soc_temp_c.unwrap_or(0.0);
        let board_temp_c = acpi_tz.unwrap_or(0.0);
        let nvme_max_temp_c = disks
            .iter()
            .map(|d| d.temp_c)
            .filter(|&t| (1.0..=130.0).contains(&t))
            .fold(0.0_f32, f32::max);

        ThermalReading {
            cpu_temp_c,
            cpu_power_w,
            soc_temp_c,
            board_temp_c,
            nvme_max_temp_c,
        }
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
        let _ = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_sz,
            &mut count,
            None,
        );
        if buf_sz == 0 || count == 0 {
            return None;
        }
        let mut raw = vec![0u8; buf_sz as usize];
        let ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_sz,
            &mut count,
            Some(ptr),
        ) != 0
        {
            return None;
        }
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
        (max_c > 0.0).then_some((max_c, max_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acpi_zone_is_never_a_cpu_fallback() {
        let sampler = ThermalSampler::new();
        let reading = sampler.sample(&AdlAuxSensors::default(), &[]);
        assert_eq!(reading.cpu_temp_c, 0.0);
        assert_eq!(reading.cpu_power_w, 0.0);
    }
}
