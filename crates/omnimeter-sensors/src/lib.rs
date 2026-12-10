//! High-precision Windows telemetry collectors for OmniMeter.
//!
//! Covers Network (IPv4/IPv6 + Tunnel + Wi-Fi + ICMP Ping/Jitter),
//! CPU (per-core via NtQuerySystemInformation + P/E topology),
//! Memory (Commit + Standby + SMBIOS speed + Working Set trimmer),
//! GPU (DXGI + NVML + AMD ADL2 + universal Windows PDH GPU Engine),
//! Storage (Drive space + real NVMe/SATA model + SMART temps),
//! Power/Battery Health (Win32 SetupAPI + IOCTL_BATTERY_QUERY_INFORMATION),
//! System Thermals (AMD ADL2 CPU/SoC + PDH ACPI Thermal Zones),
//! and Device/SMBIOS Specifications.

pub mod battery_advisor;
pub mod cpu;
pub mod cpu_power;
pub mod cpu_telemetry;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod package_temperature;
pub mod power;
pub mod probe;
pub mod processes;
pub mod sockets;
pub mod specs;
pub mod storage;
pub mod thermal;
pub mod wellbeing;
