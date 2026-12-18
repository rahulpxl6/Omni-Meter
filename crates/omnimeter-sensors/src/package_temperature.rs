//! Optional hardware telemetry published by an already running LibreHardwareMonitor / OpenHardwareMonitor WMI provider.
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LhmGpuVendor {
    Intel,
    Nvidia,
    Amd,
}

#[derive(Clone, Debug, Default)]
pub struct LhmGpuReading {
    pub vendor: Option<LhmGpuVendor>,
    pub temp_c: Option<f32>,
    pub hotspot_c: Option<f32>,
    pub power_w: Option<f32>,
    pub core_mhz: u32,
    pub mem_mhz: u32,
    pub fan_rpm: u32,
    pub util_3d_pct: Option<f32>,
}

#[derive(Clone, Debug, Default)]
struct LhmReading {
    temp_c: Option<f32>,
    temp_rank: u8,
    power_w: Option<f32>,
    board_temp_c: Option<f32>,
    board_rank: u8,
    fan_rpm: u32,
    fan_label: String,
    gpus: Vec<LhmGpuReading>,
}

pub struct CpuPackageReader {
    value: Arc<Mutex<Option<(Instant, LhmReading, u32)>>>,
    _stop: mpsc::Sender<()>,
}

impl CpuPackageReader {
    pub fn new() -> Self {
        let value = Arc::new(Mutex::new(None));
        let output = Arc::clone(&value);
        let (stop, stopped) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("omnimeter-package-sensor".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let mut service: Option<(IWbemServices, u32)> = None;
                loop {
                    if service.is_none() {
                        service = connect();
                    }
                    let reading = service
                        .as_ref()
                        .and_then(|(svc, src)| read(svc).map(|r| (r, *src)));
                    let observed = Instant::now();
                    let empty = reading.is_none();
                    if let Ok(mut slot) = output.lock() {
                        *slot = reading.map(|(r, src)| (observed, r, src));
                    }
                    if empty {
                        service = None;
                    }
                    let delay = if !empty { 2 } else { 60 };
                    if stopped.recv_timeout(Duration::from_secs(delay))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
                drop(service);
                unsafe {
                    CoUninitialize();
                }
            });
        Self { value, _stop: stop }
    }

    pub fn latest(&self) -> Option<(f32, i64)> {
        let (temp, ts, _) = self.latest_with_source()?;
        Some((temp, ts))
    }

    pub fn latest_with_source(&self) -> Option<(f32, i64, u32)> {
        let (at, temp, src) = {
            let guard = self.value.lock().ok()?;
            let (at, r, src) = guard.as_ref()?;
            (*at, r.temp_c?, *src)
        };
        let age = at.elapsed();
        (age < Duration::from_secs(9)).then(|| {
            (
                temp,
                chrono::Utc::now().timestamp_millis() - age.as_millis() as i64,
                src,
            )
        })
    }

    pub fn latest_power_with_source(&self) -> Option<(f32, i64, u32)> {
        let (at, power, wmi_src) = {
            let guard = self.value.lock().ok()?;
            let (at, r, src) = guard.as_ref()?;
            (*at, r.power_w?, *src)
        };
        let age = at.elapsed();
        let power_src = if wmi_src == 2 { 5 } else { 6 };
        (age < Duration::from_secs(9)).then(|| {
            (
                power,
                chrono::Utc::now().timestamp_millis() - age.as_millis() as i64,
                power_src,
            )
        })
    }

    pub fn latest_fan_with_label(&self) -> Option<(u32, String)> {
        let (at, r, _) = self.value.lock().ok()?.as_ref()?.clone();
        (at.elapsed() < Duration::from_secs(9) && r.fan_rpm > 0).then_some((r.fan_rpm, r.fan_label))
    }

    pub fn latest_board_temp_c(&self) -> Option<f32> {
        let guard = self.value.lock().ok()?;
        let (at, r, _) = guard.as_ref()?;
        (at.elapsed() < Duration::from_secs(9))
            .then_some(r.board_temp_c)
            .flatten()
    }

    pub fn latest_gpu_sensors(&self) -> Vec<LhmGpuReading> {
        let Ok(guard) = self.value.lock() else {
            return Vec::new();
        };
        let Some((at, r, _)) = guard.as_ref() else {
            return Vec::new();
        };
        if at.elapsed() >= Duration::from_secs(9) {
            return Vec::new();
        }
        r.gpus.clone()
    }
}

impl Default for CpuPackageReader {
    fn default() -> Self {
        Self::new()
    }
}

fn connect() -> Option<(IWbemServices, u32)> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        for (ns, code) in [
            (r"ROOT\LibreHardwareMonitor", 2u32),
            (r"ROOT\OpenHardwareMonitor", 3u32),
        ] {
            if let Ok(svc) = locator.ConnectServer(&BSTR::from(ns), None, None, None, 0, None, None)
            {
                return Some((svc, code));
            }
        }
        None
    }
}

fn read(service: &IWbemServices) -> Option<LhmReading> {
    let query = "SELECT SensorType,Parent,Name,Value FROM Sensor WHERE SensorType='Temperature' OR SensorType='Power' OR SensorType='Fan' OR SensorType='Clock' OR SensorType='Load'";
    unsafe {
        let rows = service
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )
            .ok()?;
        let mut reading = LhmReading::default();
        let mut gpu_map: std::collections::BTreeMap<String, LhmGpuReading> =
            std::collections::BTreeMap::new();
        loop {
            let mut row = [None];
            let mut count = 0;
            let status = rows.Next(500, &mut row, &mut count);
            if count == 0 {
                reading.gpus = gpu_map
                    .into_values()
                    .filter(|g| {
                        g.temp_c.is_some()
                            || g.hotspot_c.is_some()
                            || g.power_w.is_some()
                            || g.core_mhz > 0
                            || g.mem_mhz > 0
                            || g.fan_rpm > 0
                            || g.util_3d_pct.is_some()
                    })
                    .collect();
                let has_any = reading.temp_c.is_some()
                    || reading.power_w.is_some()
                    || reading.board_temp_c.is_some()
                    || reading.fan_rpm > 0
                    || !reading.gpus.is_empty();
                return if status.0 == 1 && has_any {
                    Some(reading)
                } else {
                    None
                };
            }
            status.ok().ok()?;
            let row = row[0].as_ref()?;
            let mut sensor_type = VARIANT::default();
            let mut parent = VARIANT::default();
            let mut name = VARIANT::default();
            let mut value = VARIANT::default();
            row.Get(w!("SensorType"), 0, &mut sensor_type, None, None)
                .ok()?;
            row.Get(w!("Parent"), 0, &mut parent, None, None).ok()?;
            row.Get(w!("Name"), 0, &mut name, None, None).ok()?;
            row.Get(w!("Value"), 0, &mut value, None, None).ok()?;
            let sensor_type = BSTR::try_from(&sensor_type).ok()?.to_string();
            let parent = BSTR::try_from(&parent).ok()?.to_string();
            let name = BSTR::try_from(&name).ok()?.to_string();
            let val = f64::try_from(&value).ok()? as f32;
            if !val.is_finite() {
                continue;
            }

            if sensor_type == "Temperature" {
                if let Some(rank) = package_temp_rank(&parent, &name) {
                    if (1.0..=150.0).contains(&val)
                        && (reading.temp_c.is_none() || rank < reading.temp_rank)
                    {
                        reading.temp_c = Some(val);
                        reading.temp_rank = rank;
                    }
                } else if let Some(rank) = board_temp_rank(&parent, &name) {
                    if (10.0..=115.0).contains(&val)
                        && (reading.board_temp_c.is_none() || rank < reading.board_rank)
                    {
                        reading.board_temp_c = Some(val);
                        reading.board_rank = rank;
                    }
                } else if let Some((gpu_key, vendor)) = gpu_parent_key(&parent) {
                    if (1.0..=150.0).contains(&val) {
                        let entry = gpu_map.entry(gpu_key).or_insert_with(|| LhmGpuReading {
                            vendor: Some(vendor),
                            ..Default::default()
                        });
                        let low = name.to_ascii_lowercase();
                        if low.contains("hot spot") || low.contains("hotspot") {
                            if entry.hotspot_c.is_none() {
                                entry.hotspot_c = Some(val);
                            }
                        } else {
                            let is_core =
                                low.contains("gpu core") || low == "gpu" || low.contains("edge");
                            if is_core || (entry.temp_c.is_none() && !low.contains("memory")) {
                                entry.temp_c = Some(val);
                            }
                        }
                    }
                }
            } else if sensor_type == "Power" {
                if is_package_power(&parent, &name)
                    && (0.05..=1000.0).contains(&val)
                    && reading.power_w.is_none()
                {
                    reading.power_w = Some(val);
                } else if let Some((gpu_key, vendor)) = gpu_parent_key(&parent) {
                    let low = name.to_ascii_lowercase();
                    if (0.05..=1000.0).contains(&val)
                        && (low.contains("package") || low.contains("power") || low == "gpu core")
                    {
                        let entry = gpu_map.entry(gpu_key).or_insert_with(|| LhmGpuReading {
                            vendor: Some(vendor),
                            ..Default::default()
                        });
                        if entry.power_w.is_none() || low.contains("package") {
                            entry.power_w = Some(val);
                        }
                    }
                }
            } else if sensor_type == "Clock" {
                if let Some((gpu_key, vendor)) = gpu_parent_key(&parent) {
                    if (10.0..=8000.0).contains(&val) {
                        let mhz = val.round() as u32;
                        let low = name.to_ascii_lowercase();
                        let entry = gpu_map.entry(gpu_key).or_insert_with(|| LhmGpuReading {
                            vendor: Some(vendor),
                            ..Default::default()
                        });
                        if low.contains("core") || low == "gpu" {
                            if entry.core_mhz == 0 {
                                entry.core_mhz = mhz;
                            }
                        } else if low.contains("memory") && entry.mem_mhz == 0 {
                            entry.mem_mhz = mhz;
                        }
                    }
                }
            } else if sensor_type == "Load" {
                if let Some((gpu_key, vendor)) = gpu_parent_key(&parent) {
                    let low = name.to_ascii_lowercase();
                    if (0.0..=100.0).contains(&val) && (low == "gpu core" || low == "d3d 3d") {
                        let entry = gpu_map.entry(gpu_key).or_insert_with(|| LhmGpuReading {
                            vendor: Some(vendor),
                            ..Default::default()
                        });
                        if entry.util_3d_pct.is_none() || low == "gpu core" {
                            entry.util_3d_pct = Some(val);
                        }
                    }
                }
            } else if sensor_type == "Fan" && (100.0..=15000.0).contains(&val) {
                let rpm = val.round() as u32;
                if let Some((gpu_key, vendor)) = gpu_parent_key(&parent) {
                    let entry = gpu_map.entry(gpu_key).or_insert_with(|| LhmGpuReading {
                        vendor: Some(vendor),
                        ..Default::default()
                    });
                    if entry.fan_rpm == 0 {
                        entry.fan_rpm = rpm;
                    }
                } else if !parent.starts_with("/gpu")
                    && (reading.fan_rpm == 0
                        || (name.to_ascii_lowercase().contains("cpu")
                            && !reading.fan_label.to_ascii_lowercase().contains("cpu")))
                {
                    reading.fan_rpm = rpm;
                    reading.fan_label = name;
                }
            }
        }
    }
}

fn package_temp_rank(parent: &str, name: &str) -> Option<u8> {
    match (parent, name) {
        ("/intelcpu/0", "CPU Package" | "CPU Package (PECI)") => Some(1),
        ("/amdcpu/0", "Core (Tctl/Tdie)" | "CPU (Tctl/Tdie)" | "Tctl/Tdie" | "CPU Package") => {
            Some(1)
        }
        ("/amdcpu/0", "CPU Die (average)" | "CCDs Max (Tdie)" | "CCD1 (Tdie)" | "CCD 1 (Tdie)") => {
            Some(2)
        }
        ("/intelcpu/0", "Core Max" | "Core Average") => Some(2),
        _ => None,
    }
}

#[cfg(test)]
fn is_package(parent: &str, name: &str) -> bool {
    package_temp_rank(parent, name).is_some()
}

fn board_temp_rank(parent: &str, name: &str) -> Option<u8> {
    let p = parent.to_ascii_lowercase();
    if !(p.starts_with("/lpc/") || p.starts_with("/motherboard") || p.starts_with("/acpi/")) {
        return None;
    }
    let low = name.to_ascii_lowercase();
    if low.contains("motherboard") || low.contains("system") {
        Some(1)
    } else if low.contains("vrm") || low.contains("chipset") || low.contains("pch") {
        Some(2)
    } else if low.starts_with("temperature #") || low.contains("thermal zone") {
        Some(3)
    } else {
        None
    }
}

fn gpu_parent_key(parent: &str) -> Option<(String, LhmGpuVendor)> {
    let low = parent.to_ascii_lowercase();
    if low.starts_with("/gpu-intel") {
        Some((low, LhmGpuVendor::Intel))
    } else if low.starts_with("/gpu-nvidia") {
        Some((low, LhmGpuVendor::Nvidia))
    } else if low.starts_with("/gpu-amd")
        || low.starts_with("/atigpu")
        || low.starts_with("/gpu-ati")
    {
        Some((low, LhmGpuVendor::Amd))
    } else {
        None
    }
}

fn is_package_power(parent: &str, name: &str) -> bool {
    matches!(
        (parent, name),
        ("/intelcpu/0" | "/amdcpu/0", "CPU Package" | "Package")
    )
}

#[cfg(test)]
#[test]
fn recognizes_only_package_sensors_on_the_primary_cpu() {
    assert_eq!(package_temp_rank("/intelcpu/0", "CPU Package"), Some(1));
    assert_eq!(
        package_temp_rank("/intelcpu/0", "CPU Package (PECI)"),
        Some(1)
    );
    assert_eq!(package_temp_rank("/intelcpu/0", "Core Max"), Some(2));
    assert_eq!(package_temp_rank("/amdcpu/0", "Core (Tctl/Tdie)"), Some(1));
    assert_eq!(package_temp_rank("/amdcpu/0", "CPU (Tctl/Tdie)"), Some(1));
    assert_eq!(package_temp_rank("/amdcpu/0", "CCD1 (Tdie)"), Some(2));
    assert!(is_package("/amdcpu/0", "CPU Die (average)"));
    assert!(!is_package("/gpu-nvidia/0", "CPU Package"));
    assert!(!is_package("/intelcpu/1", "CPU Package"));

    assert_eq!(
        gpu_parent_key("/gpu-intel-integrated/0"),
        Some(("/gpu-intel-integrated/0".into(), LhmGpuVendor::Intel))
    );
    assert_eq!(
        gpu_parent_key("/gpu-nvidia/0"),
        Some(("/gpu-nvidia/0".into(), LhmGpuVendor::Nvidia))
    );
    assert_eq!(board_temp_rank("/lpc/nct6798d/0", "Motherboard"), Some(1));
    assert_eq!(board_temp_rank("/amdcpu/0", "Motherboard"), None);

    assert!(is_package_power("/intelcpu/0", "CPU Package"));
    assert!(is_package_power("/amdcpu/0", "Package"));
    assert!(!is_package_power("/amdcpu/0", "Core #0"));
    assert!(!is_package_power("/gpu-nvidia/0", "CPU Package"));
}
