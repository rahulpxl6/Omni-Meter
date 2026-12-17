# Windows Hardware & Environment Compatibility Matrix

Supported OS: **Windows 11 (`21H2+`) and Windows 10 (`1809+` / Build `17763+`) `x64`**.

## Hardware Telemetry Support

| Component | Supported Sources | Fallbacks & Edge-Case Behavior |
| :--- | :--- | :--- |
| **CPU Utilization & Topology** | Windows processor counters (`PDH` / performance info), logical & P/E/SMT layout | Works out-of-the-box on all Intel, AMD, and x64 VMs up to 128 threads (`truncated_cores` flag if higher). |
| **CPU Power & Package Temps** | Windows Energy Meter (`RAPL`), AMD driver telemetry, PawnIO MSR/SMU, LibreHardwareMonitor / OpenHardwareMonitor WMI | No mandatory kernel driver shipped. Unsupported virtual/locked sensors render `—` cleanly rather than `0°C` / `0W`. |
| **GPUs (Discrete & Integrated)** | DXGI + WDDM (`D3DKMTQueryAdapterInfo`), NVIDIA NVML, AMD ADL2 | Hybrid dual-GPU / dual-AMD laptops guard discrete adapters in **Runtime D3 (`RTD3`) sleep** during `Eco`/`Balanced` modes so polling does not needlessly wake the dGPU. |
| **Storage (NVMe / SATA)** | Storage performance counters + NVMe/SMART queries | Physical drive read/write rates remain distinct from OS `Process I/O` (`GetProcessIoCounters`). |
| **Battery & Chassis Detection** | SMBIOS Type 3 Enclosure + ACPI `IOCTL_BATTERY_QUERY_INFORMATION` + USB HID UPS | Desktop PCs without batteries switch UI & Pill metrics to **Direct AC Power** while preserving USB UPS monitoring when attached. |
| **Network & VPN / CGNAT** | Windows IP Helper (`GetIfTable2`) + optional `OmniMeterTelemetry` ETW service | CGNAT (`100.64.0.0/10`, Tailscale/overlay VPNs) and custom LAN CIDRs are configurable in **Preferences -> Monitoring** so internal tunnel traffic does not masquerade as WAN internet bytes. |
| **Gaming OSD v2 (`Ctrl+Alt+O`)** | ETW `DXGI Present` events via `OmniMeterTelemetry` service + `WS_EX_TRANSPARENT` Direct2D overlay | Works cleanly over borderless/windowed/DirectX titles without game DLL injection or hooking anticheat software. Reports DXGI `Present/s` + 1% Low cadence honestly. |

## Environment Coverage

- **Multi-monitor & mixed DPI:** Supported across `100%` to `225%` scaling; docked taskbar pills probe open tray space per monitor.
- **Standard non-admin users:** Full monitoring works unprivileged; installing the optional `OmniMeterTelemetry` LocalService once elevates to `%ProgramFiles%\OmniMeter` after PE signature/header verification.
- **Multi-user Windows sessions:** Shared memory service tables isolate flows by Windows Session ID (`S<sid>`) with session-scoped SID DACLs.
- **Windows on ARM:** Not currently targeted in release installer builds (`ArchitecturesAllowed=x64compatible`).
