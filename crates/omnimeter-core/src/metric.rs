//! Typed sensor provenance and data-quality model for telemetry consumers.
//!
//! Ensures missing, stale, or failed hardware readings never silently pose as
//! `0` / idle values when rendered in Studio, evaluated for system health, or persisted.

use omnimeter_ipc::shm::{
    BusSnapshot, TelemetrySample, VALID_CPU, VALID_CPU_POWER, VALID_CPU_TEMP, VALID_DISK_IO,
    VALID_GPU, VALID_GPU_POWER, VALID_MEMORY, VALID_NVME_TEMP, VALID_PING, VALID_THERMAL,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataQuality {
    Measured,
    Estimated,
    Stale,
    Unavailable,
    Error,
}

impl DataQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Measured => "Measured",
            Self::Estimated => "Estimated",
            Self::Stale => "Stale",
            Self::Unavailable => "Unavailable",
            Self::Error => "Error",
        }
    }

    pub fn is_usable(self) -> bool {
        matches!(self, Self::Measured | Self::Estimated)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorSource {
    Unspecified,
    WindowsKernel,
    Pdh,
    Wmi,
    Dxgi,
    Nvml,
    AmdAdl,
    PawnIo,
    IntelPowerGadget,
    Smbios,
    DisplayConfig,
    AcpiTz,
    NvmeSmart,
    Icmp,
    Etw,
}

impl SensorSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unspecified => "Unspecified",
            Self::WindowsKernel => "Windows Kernel",
            Self::Pdh => "Windows PDH",
            Self::Wmi => "Hardware WMI",
            Self::Dxgi => "DXGI",
            Self::Nvml => "NVIDIA NVML",
            Self::AmdAdl => "AMD ADL2",
            Self::PawnIo => "PawnIO MSR/SMU",
            Self::IntelPowerGadget => "Intel Power Gadget",
            Self::Smbios => "SMBIOS",
            Self::DisplayConfig => "DisplayConfig",
            Self::AcpiTz => "ACPI Thermal Zone",
            Self::NvmeSmart => "NVMe SMART",
            Self::Icmp => "ICMP Echo",
            Self::Etw => "Kernel ETW",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metric<T> {
    pub value: Option<T>,
    pub source: SensorSource,
    pub quality: DataQuality,
    pub sampled_at_ms: i64,
}

impl<T> Metric<T> {
    pub fn measured(value: T, source: SensorSource, sampled_at_ms: i64) -> Self {
        Self {
            value: Some(value),
            source,
            quality: DataQuality::Measured,
            sampled_at_ms,
        }
    }

    pub fn estimated(value: T, source: SensorSource, sampled_at_ms: i64) -> Self {
        Self {
            value: Some(value),
            source,
            quality: DataQuality::Estimated,
            sampled_at_ms,
        }
    }

    pub fn stale(value: Option<T>, source: SensorSource, sampled_at_ms: i64) -> Self {
        Self {
            value,
            source,
            quality: DataQuality::Stale,
            sampled_at_ms,
        }
    }

    pub fn unavailable(source: SensorSource) -> Self {
        Self {
            value: None,
            source,
            quality: DataQuality::Unavailable,
            sampled_at_ms: 0,
        }
    }

    pub fn error(source: SensorSource, sampled_at_ms: i64) -> Self {
        Self {
            value: None,
            source,
            quality: DataQuality::Error,
            sampled_at_ms,
        }
    }

    pub fn is_measured(&self) -> bool {
        self.quality == DataQuality::Measured && self.value.is_some()
    }
}

fn positive_f32(
    value: f32,
    valid: bool,
    source: SensorSource,
    sampled_at_ms: i64,
    bus_fresh: bool,
) -> Metric<f32> {
    if !valid || !value.is_finite() || value <= 0.0 {
        return Metric::unavailable(source);
    }
    if !bus_fresh {
        return Metric::stale(Some(value), source, sampled_at_ms);
    }
    Metric::measured(value, source, sampled_at_ms)
}

fn non_neg_f32(
    value: f32,
    valid: bool,
    source: SensorSource,
    sampled_at_ms: i64,
    bus_fresh: bool,
) -> Metric<f32> {
    if !valid || !value.is_finite() || value < 0.0 {
        return Metric::unavailable(source);
    }
    if !bus_fresh {
        return Metric::stale(Some(value), source, sampled_at_ms);
    }
    Metric::measured(value, source, sampled_at_ms)
}

pub fn cpu_usage_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    non_neg_f32(
        s.cpu_pct,
        (s.valid_mask & VALID_CPU) != 0,
        SensorSource::WindowsKernel,
        s.cpu_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn cpu_temp_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    let src = match s.cpu_temperature_source {
        1 => SensorSource::AmdAdl,
        2 | 3 => SensorSource::Wmi,
        4 | 5 => SensorSource::PawnIo,
        6 => SensorSource::IntelPowerGadget,
        _ => SensorSource::Unspecified,
    };
    if (s.cpu_temp_diag == 2 || s.cpu_temp_diag == 3)
        && ((s.valid_mask & VALID_CPU_TEMP) == 0
            || !s.cpu_temp_c.is_finite()
            || s.cpu_temp_c <= 0.0)
    {
        return Metric::error(src, s.thermal_timestamp_ms);
    }
    positive_f32(
        s.cpu_temp_c,
        (s.valid_mask & (VALID_CPU_TEMP | VALID_THERMAL)) != 0,
        src,
        s.thermal_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn cpu_power_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    let src = match s.cpu_power_source {
        1 => SensorSource::WindowsKernel,
        2 => SensorSource::AmdAdl,
        3 => SensorSource::PawnIo,
        4 => SensorSource::IntelPowerGadget,
        5 | 6 => SensorSource::Wmi,
        _ => SensorSource::Unspecified,
    };
    positive_f32(
        s.cpu_power_w,
        (s.valid_mask & VALID_CPU_POWER) != 0 || (s.cpu_power_w.is_finite() && s.cpu_power_w > 0.0),
        src,
        s.thermal_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn gpu_usage_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    non_neg_f32(
        s.gpu_pct,
        (s.valid_mask & VALID_GPU) != 0,
        SensorSource::Pdh,
        s.gpu_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn gpu_temp_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    positive_f32(
        s.gpu_temp_c,
        (s.valid_mask & VALID_GPU) != 0 || s.gpu_temp_c > 0.0,
        SensorSource::Dxgi,
        s.gpu_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn gpu_power_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    positive_f32(
        s.gpu_power_w,
        (s.valid_mask & VALID_GPU_POWER) != 0 || s.gpu_power_w > 0.0,
        SensorSource::Dxgi,
        s.gpu_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn nvme_temp_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    positive_f32(
        s.nvme_max_temp_c,
        (s.valid_mask & VALID_NVME_TEMP) != 0,
        SensorSource::NvmeSmart,
        s.disk_temperature_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn memory_used_pct_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    if (s.valid_mask & VALID_MEMORY) == 0 || s.ram_total_bytes == 0 {
        return Metric::unavailable(SensorSource::WindowsKernel);
    }
    let pct = s.memory_percent();
    if !snap.is_fresh() {
        return Metric::stale(
            Some(pct),
            SensorSource::WindowsKernel,
            s.memory_timestamp_ms,
        );
    }
    Metric::measured(pct, SensorSource::WindowsKernel, s.memory_timestamp_ms)
}

pub fn disk_io_active_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    let bps = s.disk_read_bps + s.disk_write_bps;
    non_neg_f32(
        bps,
        (s.valid_mask & VALID_DISK_IO) != 0,
        SensorSource::WindowsKernel,
        s.disk_timestamp_ms,
        snap.is_fresh(),
    )
}

pub fn ping_metric(snap: &BusSnapshot, s: &TelemetrySample) -> Metric<f32> {
    non_neg_f32(
        s.ping_ms,
        (s.valid_mask & VALID_PING) != 0,
        SensorSource::Icmp,
        s.probe_timestamp_ms,
        snap.is_fresh(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_sensor_never_reports_zero_measured() {
        let mut snap = BusSnapshot::default();
        let sample = TelemetrySample {
            monotonic_ms: omnimeter_ipc::monotonic_ms(),
            cpu_temp_c: 0.0,
            valid_mask: VALID_CPU,
            ..Default::default()
        };
        snap.samples.push(sample);
        let temp = cpu_temp_metric(&snap, &sample);
        assert_eq!(temp.value, None);
        assert_eq!(temp.quality, DataQuality::Unavailable);

        let err_sample = TelemetrySample {
            cpu_temp_diag: 2,
            ..sample
        };
        let err_temp = cpu_temp_metric(&snap, &err_sample);
        assert_eq!(err_temp.quality, DataQuality::Error);
    }

    #[test]
    fn stale_snapshot_preserves_last_value_with_stale_quality() {
        let mut snap = BusSnapshot::default();
        let sample = TelemetrySample {
            monotonic_ms: 1, // far older than 4.5s window
            cpu_pct: 42.0,
            valid_mask: VALID_CPU,
            ..Default::default()
        };
        snap.samples.push(sample);
        let cpu = cpu_usage_metric(&snap, &sample);
        assert_eq!(cpu.value, Some(42.0));
        assert_eq!(cpu.quality, DataQuality::Stale);
    }
}
