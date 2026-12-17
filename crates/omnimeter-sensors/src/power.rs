//! System battery, hardware health (Full/Design capacity), cycle count,
//! voltage, live charge/discharge power (W), and pack temperature telemetry.

use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Power::{
    BatteryDeviceName, BatteryInformation, BatteryTemperature, GetSystemPowerStatus,
    BATTERY_CHARGING, BATTERY_DISCHARGING, BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION,
    BATTERY_STATUS, BATTERY_WAIT_STATUS, IOCTL_BATTERY_QUERY_INFORMATION,
    IOCTL_BATTERY_QUERY_STATUS, IOCTL_BATTERY_QUERY_TAG, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::IO::DeviceIoControl;

const GUID_DEVINTERFACE_BATTERY: GUID = GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);

#[derive(Clone, Debug)]
pub struct PowerReading {
    pub has_battery: bool,
    pub ac_online: bool,
    pub charging: bool,
    pub discharging: bool,
    pub percent: f32,
    pub life_secs: Option<u32>,
    pub design_mwh: u32,
    pub full_mwh: u32,
    pub remaining_mwh: u32,
    pub remaining_valid: bool,
    pub health_pct: f32,
    pub wear_pct: f32,
    pub cycle_count: u32,
    pub voltage_v: f32,
    pub watts: f32,
    pub watts_valid: bool,
    pub temp_c: f32,
    pub device_name: String,
    pub chemistry: String,
}

impl Default for PowerReading {
    fn default() -> Self {
        Self {
            has_battery: false,
            ac_online: false,
            charging: false,
            discharging: false,
            percent: 0.0,
            life_secs: None,
            design_mwh: 0,
            full_mwh: 0,
            remaining_mwh: 0,
            remaining_valid: false,
            health_pct: 0.0,
            wear_pct: 0.0,
            cycle_count: 0,
            voltage_v: f32::NAN,
            watts: f32::NAN,
            watts_valid: false,
            temp_c: f32::NAN,
            device_name: String::new(),
            chemistry: String::new(),
        }
    }
}

#[derive(Default)]
struct CachedBatteryStatic {
    dev_path: String,
    tag: u32,
    absolute_units: bool,
    device_name: String,
    chemistry: String,
    design_mwh: u32,
    full_mwh: u32,
    cycle_count: u32,
    last_static_at: Option<Instant>,
}

impl CachedBatteryStatic {
    fn reset_metadata(&mut self, tag: u32) {
        let path = std::mem::take(&mut self.dev_path);
        *self = Self {
            dev_path: path,
            tag,
            ..Default::default()
        };
    }
    fn accept_tag(&mut self, tag: u32) {
        if self.tag != tag {
            self.reset_metadata(tag);
        }
    }
}

/// Stateful battery telemetry sampler combining `GetSystemPowerStatus` with
/// native Win32 `IOCTL_BATTERY_QUERY_INFORMATION` / `IOCTL_BATTERY_QUERY_STATUS`.
pub struct PowerSampler {
    cache: CachedBatteryStatic,
    inventory_at: Option<Instant>,
}

impl Default for PowerSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerSampler {
    pub fn new() -> Self {
        Self {
            cache: CachedBatteryStatic::default(),
            inventory_at: None,
        }
    }

    pub fn sample(&mut self) -> PowerReading {
        let mut st = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut st) }.is_err() {
            self.cache = CachedBatteryStatic::default();
            self.inventory_at = None;
            return PowerReading::default();
        }
        let has_battery = st.BatteryFlag != 128 && st.BatteryLifePercent <= 100;
        let mut out = PowerReading {
            has_battery,
            ac_online: st.ACLineStatus == 1,
            charging: st.BatteryFlag != 255 && (st.BatteryFlag & 8) != 0,
            discharging: st.ACLineStatus == 0 && has_battery,
            percent: if has_battery {
                st.BatteryLifePercent as f32
            } else {
                0.0
            },
            life_secs: (st.BatteryLifeTime != u32::MAX).then_some(st.BatteryLifeTime),
            ..Default::default()
        };
        if !has_battery {
            self.cache = CachedBatteryStatic::default();
            self.inventory_at = None;
            return out;
        }

        let need_static = self
            .cache
            .last_static_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
        if self
            .inventory_at
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
        {
            self.inventory_at = Some(Instant::now());
            let path = single_battery_device_path().unwrap_or_default();
            if path != self.cache.dev_path {
                self.cache = CachedBatteryStatic {
                    dev_path: path,
                    ..Default::default()
                };
            }
        }

        if self.cache.dev_path.is_empty() {
            return out;
        }

        let path_w = HSTRING::from(&self.cache.dev_path);
        let h = unsafe {
            CreateFileW(
                &path_w,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        };
        let Ok(h) = h else {
            self.cache = CachedBatteryStatic::default();
            self.inventory_at = None;
            return out;
        };
        if h == INVALID_HANDLE_VALUE {
            return out;
        }

        let mut wait: u32 = 0;
        let mut tag: u32 = 0;
        let mut ret: u32 = 0;
        let tag_ok = unsafe {
            DeviceIoControl(
                h,
                IOCTL_BATTERY_QUERY_TAG,
                Some(&mut wait as *mut _ as *mut c_void),
                4,
                Some(&mut tag as *mut _ as *mut c_void),
                4,
                Some(&mut ret),
                None,
            )
            .is_ok()
        };

        if tag_ok && tag != 0 {
            self.cache.accept_tag(tag);
            if need_static {
                let bqi = BATTERY_QUERY_INFORMATION {
                    BatteryTag: tag,
                    InformationLevel: BatteryInformation,
                    AtRate: 0,
                };
                let mut bi = BATTERY_INFORMATION::default();
                let ok_bi = unsafe {
                    DeviceIoControl(
                        h,
                        IOCTL_BATTERY_QUERY_INFORMATION,
                        Some(&bqi as *const _ as *const c_void),
                        std::mem::size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                        Some(&mut bi as *mut _ as *mut c_void),
                        std::mem::size_of::<BATTERY_INFORMATION>() as u32,
                        Some(&mut ret),
                        None,
                    )
                    .is_ok()
                };
                if ok_bi {
                    self.cache.reset_metadata(tag);
                    self.cache.absolute_units = bi.Capabilities
                        & windows::Win32::System::Power::BATTERY_CAPACITY_RELATIVE
                        == 0;
                    self.cache.design_mwh = if bi.DesignedCapacity == u32::MAX {
                        0
                    } else {
                        bi.DesignedCapacity
                    };
                    self.cache.full_mwh = if bi.FullChargedCapacity == u32::MAX {
                        0
                    } else {
                        bi.FullChargedCapacity
                    };
                    self.cache.cycle_count = bi.CycleCount;
                    self.cache.chemistry = String::from_utf8_lossy(&bi.Chemistry)
                        .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                        .to_string();
                }

                let bqi_name = BATTERY_QUERY_INFORMATION {
                    BatteryTag: tag,
                    InformationLevel: BatteryDeviceName,
                    AtRate: 0,
                };
                let mut name_buf = [0u16; 128];
                let ok_name = unsafe {
                    DeviceIoControl(
                        h,
                        IOCTL_BATTERY_QUERY_INFORMATION,
                        Some(&bqi_name as *const _ as *const c_void),
                        std::mem::size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                        Some(name_buf.as_mut_ptr() as *mut c_void),
                        (name_buf.len() * 2) as u32,
                        Some(&mut ret),
                        None,
                    )
                    .is_ok()
                };
                if ok_name && ret >= 2 {
                    self.cache.device_name = omnimeter_core::sys::from_wide(&name_buf);
                }
                if ok_bi {
                    self.cache.last_static_at = Some(Instant::now());
                }
            }

            let bws = BATTERY_WAIT_STATUS {
                BatteryTag: tag,
                ..Default::default()
            };
            let mut bs = BATTERY_STATUS::default();
            let ok_bs = unsafe {
                DeviceIoControl(
                    h,
                    IOCTL_BATTERY_QUERY_STATUS,
                    Some(&bws as *const _ as *const c_void),
                    std::mem::size_of::<BATTERY_WAIT_STATUS>() as u32,
                    Some(&mut bs as *mut _ as *mut c_void),
                    std::mem::size_of::<BATTERY_STATUS>() as u32,
                    Some(&mut ret),
                    None,
                )
                .is_ok()
            };
            if ok_bs {
                if self.cache.absolute_units && bs.Capacity != u32::MAX {
                    out.remaining_mwh = bs.Capacity;
                    out.remaining_valid = true;
                }
                if bs.Voltage != u32::MAX && bs.Voltage > 0 {
                    out.voltage_v = bs.Voltage as f32 / 1000.0;
                }
                out.charging = (bs.PowerState & BATTERY_CHARGING) != 0;
                out.discharging = (bs.PowerState & BATTERY_DISCHARGING) != 0;
                if self.cache.absolute_units && bs.Rate != i32::MIN {
                    out.watts_valid = true;
                    let abs_w = (bs.Rate as f32).abs() / 1000.0;
                    out.watts = if out.discharging {
                        -abs_w
                    } else if out.charging {
                        abs_w
                    } else {
                        bs.Rate as f32 / 1000.0
                    };
                }
            }

            let bqi_temp = BATTERY_QUERY_INFORMATION {
                BatteryTag: tag,
                InformationLevel: BatteryTemperature,
                AtRate: 0,
            };
            let mut temp_k10: u32 = 0;
            let ok_temp = unsafe {
                DeviceIoControl(
                    h,
                    IOCTL_BATTERY_QUERY_INFORMATION,
                    Some(&bqi_temp as *const _ as *const c_void),
                    std::mem::size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                    Some(&mut temp_k10 as *mut _ as *mut c_void),
                    4,
                    Some(&mut ret),
                    None,
                )
                .is_ok()
            };
            if ok_temp && (2500..=3800).contains(&temp_k10) {
                out.temp_c = (temp_k10 as f32 / 10.0) - 273.15;
            }
        }

        if !tag_ok || tag == 0 {
            self.cache.reset_metadata(0);
        }
        unsafe {
            let _ = CloseHandle(h);
        }

        if self.cache.absolute_units {
            out.design_mwh = self.cache.design_mwh;
            out.full_mwh = self.cache.full_mwh;
        }
        out.cycle_count = self.cache.cycle_count;
        out.device_name = self.cache.device_name.clone();
        out.chemistry = self.cache.chemistry.clone();
        if out.design_mwh > 0 && out.full_mwh > 0 {
            out.health_pct = ((out.full_mwh as f64 / out.design_mwh as f64) * 100.0) as f32;
            out.wear_pct = (100.0 - out.health_pct).max(0.0);
        }
        out
    }
}

pub fn sample() -> PowerReading {
    PowerSampler::new().sample()
}

fn single_battery_device_path() -> Option<String> {
    unsafe {
        let devs = SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_BATTERY),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
        .ok()?;

        let mut did = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        // Windows charge and runtime describe the system. Single-pack health and
        // voltage can only be attached to them when there is one battery endpoint.
        let mut second = did;
        let single =
            SetupDiEnumDeviceInterfaces(devs, None, &GUID_DEVINTERFACE_BATTERY, 1, &mut second)
                .is_err_and(|e| {
                    e.code() == windows::Win32::Foundation::ERROR_NO_MORE_ITEMS.to_hresult()
                });
        let res = if single
            && SetupDiEnumDeviceInterfaces(devs, None, &GUID_DEVINTERFACE_BATTERY, 0, &mut did)
                .is_ok()
        {
            let mut req_bytes: u32 = 0;
            let _ =
                SetupDiGetDeviceInterfaceDetailW(devs, &did, None, 0, Some(&mut req_bytes), None);
            if req_bytes >= std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                let mut buf = vec![0u8; req_bytes as usize];
                let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    devs,
                    &did,
                    Some(detail),
                    req_bytes,
                    Some(&mut req_bytes),
                    None,
                )
                .is_ok()
                {
                    let wide_ptr = (*detail).DevicePath.as_ptr();
                    let max_chars = (req_bytes as usize).saturating_sub(std::mem::offset_of!(
                        SP_DEVICE_INTERFACE_DETAIL_DATA_W,
                        DevicePath
                    )) / 2;
                    let slice = std::slice::from_raw_parts(wide_ptr, max_chars);
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    let s = String::from_utf16_lossy(&slice[..end]);
                    (!s.is_empty()).then_some(s)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let _ = SetupDiDestroyDeviceInfoList(devs);
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_sampler_returns_coherent_health_bounds() {
        let mut s = PowerSampler::new();
        let r = s.sample();
        assert!(r.percent >= 0.0 && r.percent <= 100.0);
        if r.design_mwh > 0 && r.full_mwh > 0 {
            assert!((r.health_pct - 100.0 * r.full_mwh as f32 / r.design_mwh as f32).abs() < 0.001);
        }
    }
    #[test]
    fn replacement_battery_tag_cannot_inherit_previous_capacity() {
        let mut cache = CachedBatteryStatic {
            dev_path: "battery-device".into(),
            tag: 1,
            design_mwh: 50000,
            full_mwh: 40000,
            absolute_units: true,
            cycle_count: 200,
            last_static_at: Some(Instant::now()),
            ..Default::default()
        };
        cache.accept_tag(1);
        assert_eq!(cache.full_mwh, 40000);
        cache.accept_tag(2);
        assert_eq!(cache.dev_path, "battery-device");
        assert_eq!(
            (cache.design_mwh, cache.full_mwh, cache.cycle_count),
            (0, 0, 0)
        );
        assert!(!cache.absolute_units);
        assert!(cache.last_static_at.is_none());
    }
}
