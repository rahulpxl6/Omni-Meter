//! Optional CPU package temperature published by an already running LibreHardwareMonitor.
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
};

#[derive(Clone, Debug, Default)]
struct LhmReading {
    temp_c: Option<f32>,
    power_w: Option<f32>,
    fan_rpm: u32,
    fan_label: String,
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
    let query = "SELECT SensorType,Parent,Name,Value FROM Sensor WHERE (SensorType='Temperature' AND (Name='CPU Package' OR Name='CPU Package (PECI)' OR Name='Core (Tctl/Tdie)' OR Name='CPU (Tctl/Tdie)' OR Name='Tctl/Tdie')) OR (SensorType='Power' AND (Name='CPU Package' OR Name='Package')) OR SensorType='Fan'";
    unsafe {
        let rows = service
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )
            .ok()?;
        let mut temp_c = None;
        let mut power_w = None;
        let mut fan_rpm = 0u32;
        let mut fan_label = String::new();
        loop {
            let mut row = [None];
            let mut count = 0;
            let status = rows.Next(500, &mut row, &mut count);
            if count == 0 {
                return if status.0 == 1 && (temp_c.is_some() || power_w.is_some() || fan_rpm > 0) {
                    Some(LhmReading {
                        temp_c,
                        power_w,
                        fan_rpm,
                        fan_label,
                    })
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
            if sensor_type == "Temperature" && is_package(&parent, &name) {
                if temp_c.is_none() && (1.0..=150.0).contains(&val) {
                    temp_c = Some(val);
                }
            } else if sensor_type == "Power"
                && is_package_power(&parent, &name)
                && (0.05..=1000.0).contains(&val)
                && power_w.is_none()
            {
                power_w = Some(val);
            } else if sensor_type == "Fan"
                && !parent.starts_with("/gpu")
                && (100.0..=15000.0).contains(&val)
            {
                let rpm = val.round() as u32;
                if fan_rpm == 0
                    || (name.to_ascii_lowercase().contains("cpu")
                        && !fan_label.to_ascii_lowercase().contains("cpu"))
                {
                    fan_rpm = rpm;
                    fan_label = name;
                }
            }
        }
    }
}

fn is_package(parent: &str, name: &str) -> bool {
    matches!(
        (parent, name),
        ("/intelcpu/0", "CPU Package" | "CPU Package (PECI)")
            | (
                "/amdcpu/0",
                "Core (Tctl/Tdie)" | "CPU (Tctl/Tdie)" | "Tctl/Tdie"
            )
    )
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
    assert!(is_package("/intelcpu/0", "CPU Package"));
    assert!(is_package("/intelcpu/0", "CPU Package (PECI)"));
    assert!(is_package("/amdcpu/0", "Core (Tctl/Tdie)"));
    assert!(is_package("/amdcpu/0", "CPU (Tctl/Tdie)"));
    assert!(!is_package("/intelcpu/0", "Core Max"));
    assert!(!is_package("/gpu-nvidia/0", "CPU Package"));
    assert!(!is_package("/intelcpu/1", "CPU Package"));

    assert!(is_package_power("/intelcpu/0", "CPU Package"));
    assert!(is_package_power("/amdcpu/0", "Package"));
    assert!(!is_package_power("/amdcpu/0", "Core #0"));
    assert!(!is_package_power("/gpu-nvidia/0", "CPU Package"));
}
