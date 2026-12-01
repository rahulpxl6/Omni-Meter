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

pub struct CpuPackageReader {
    value: Arc<Mutex<Option<(Instant, f32, u32)>>>,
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
                    let started = Instant::now();
                    if service.is_none() {
                        service = connect();
                    }
                    let reading = service
                        .as_ref()
                        .and_then(|(svc, src)| read(svc).map(|c| (c, *src)));
                    if let Ok(mut slot) = output.lock() {
                        *slot = reading.map(|(c, src)| (started, c, src));
                    }
                    if reading.is_none() {
                        service = None;
                    }
                    let delay = if reading.is_some() { 2 } else { 60 };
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
        let (at, temp, src) = (*self.value.lock().ok()?)?;
        let age = at.elapsed();
        (age < Duration::from_secs(5)).then(|| {
            (
                temp,
                chrono::Utc::now().timestamp_millis() - age.as_millis() as i64,
                src,
            )
        })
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
            if let Ok(svc) = locator.ConnectServer(
                &BSTR::from(ns),
                None,
                None,
                None,
                0,
                None,
                None,
            ) {
                return Some((svc, code));
            }
        }
        None
    }
}

fn read(service: &IWbemServices) -> Option<f32> {
    let query = "SELECT Parent,Name,Value FROM Sensor WHERE SensorType='Temperature' AND (Name='CPU Package' OR Name='CPU Package (PECI)' OR Name='Core (Tctl/Tdie)')";
    unsafe {
        let rows = service
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )
            .ok()?;
        let mut result = None;
        loop {
            let mut row = [None];
            let mut count = 0;
            let status = rows.Next(500, &mut row, &mut count);
            if count == 0 {
                return if status.0 == 1 { result } else { None };
            }
            status.ok().ok()?;
            let row = row[0].as_ref()?;
            let mut parent = VARIANT::default();
            let mut name = VARIANT::default();
            let mut value = VARIANT::default();
            row.Get(w!("Parent"), 0, &mut parent, None, None).ok()?;
            row.Get(w!("Name"), 0, &mut name, None, None).ok()?;
            row.Get(w!("Value"), 0, &mut value, None, None).ok()?;
            let parent = BSTR::try_from(&parent).ok()?.to_string();
            let name = BSTR::try_from(&name).ok()?.to_string();
            if is_package(&parent, &name) {
                let c = f64::try_from(&value).ok()? as f32;
                if !(1.0..=150.0).contains(&c) || result.is_some() {
                    return None;
                }
                result = Some(c);
            }
        }
    }
}

fn is_package(parent: &str, name: &str) -> bool {
    matches!(
        (parent, name),
        ("/intelcpu/0", "CPU Package" | "CPU Package (PECI)") | ("/amdcpu/0", "Core (Tctl/Tdie)")
    )
}

#[cfg(test)]
#[test]
fn recognizes_only_package_sensors_on_the_primary_cpu() {
    assert!(is_package("/intelcpu/0", "CPU Package"));
    assert!(is_package("/intelcpu/0", "CPU Package (PECI)"));
    assert!(is_package("/amdcpu/0", "Core (Tctl/Tdie)"));
    assert!(!is_package("/intelcpu/0", "Core Max"));
    assert!(!is_package("/gpu-nvidia/0", "CPU Package"));
    assert!(!is_package("/intelcpu/1", "CPU Package"));
}
