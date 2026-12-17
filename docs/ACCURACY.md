# OmniMeter Telemetry Methodology & Accuracy Contract

This document defines what each metric in **OmniMeter** actually measures on Windows 11 & Windows 10 (1809+ x64), where data originates, and how unavailable or asleep hardware sensors are represented.

---

## 1. Measurement Provenance & Quality Model

OmniMeter distinguishes between **directly measured telemetry**, **OS-derived estimates**, and **unavailable/asleep sensors**. Missing hardware sensors are preserved as `NaN` / unavailable validity flags (`valid_mask`) and are never clamped or rendered as `0%` or `0°C`.

| Domain | Primary Source | Semantics & Limitations |
| :--- | :--- | :--- |
| **Interface Network Throughput** | Windows IP Helper (`GetIfTable2`) | Counts all L2 adapter octets (internet + local LAN + virtual switches) at `GetTickCount64()` monotonic intervals. |
| **Internet (WAN) vs LAN** | `OmniMeterTelemetry` Kernel ETW (`TcpIp`) | Separates external IPv4/IPv6 internet bytes from RFC 1918 / link-local / loopback / configurable CGNAT (`100.64.0.0/10`) and user-defined LAN CIDRs. ETW `Recv` direction matches external remote peer IP. Overflow/lost ETW events and truncated IPC counts (`>4,096` flows / `>64` apps) are explicitly surfaced in Studio Diagnostics. |
| **Process I/O vs Physical Disk** | `GetProcessIoCounters` vs Storage Performance Counters | Per-app `Process I/O` reads/writes measure **OS file + pipe + IPC I/O** via Windows Process I/O counters (explicitly labeled **Process I/O**, not hardware NVMe flash writes). Volume/physical drive read/write rates come from Windows disk counters. |
| **GPU Utilization & RTD3 Sleep** | DXGI + `D3DKMTQueryAdapterInfo` / NVML / ADL2 | Queries engine/VRAM/thermal counters. When a hybrid laptop discrete GPU enters **Runtime D3 (RTD3 zero-watt sleep)**, Eco/Balanced modes avoid waking it needlessly and Studio renders **`Sleeping (RTD3)` / `—`**, not `0%`. |
| **DXGI Present Rate (Gaming OSD)** | ETW DXGI `Present` events | Reports **DXGI `Present()` call cadence (`Present/s`) and frame intervals (`ms`)** without game DLL injection or frame-generation hooking. Labelled explicitly as DXGI `Present/s` rather than universal game-engine render FPS across frame-gen pipelines. |
| **CPU Power & Thermals** | Windows Energy Meter (RAPL) / AMD driver / PawnIO / LHM / OHM | Uses first-party Energy Meter or vendor telemetry where exposed, falling back cleanly when kernel drivers or MSR access are blocked. CPU vs. SoC vs. ACPI Board vs. NVMe temperatures retain independent validity flags (`VALID_CPU_TEMP`, `VALID_BOARD_TEMP`, `VALID_NVME_TEMP`). |
| **Memory Composition & Trim** | `GlobalMemoryStatusEx` + `GetPerformanceInfo` + PDH | Distinguishes Active Working Set, Standby Cache, Hardware Reserved, and Commit Charge. User-triggered **"Trim process working sets"** invokes Windows `EmptyWorkingSet` safely per process without terminating apps or clearing OS standby pages. |
| **Battery Health & Discharge** | ACPI `IOCTL_BATTERY_QUERY_INFORMATION` + SMBIOS Type 3 | Reads design vs. full-charge mWh, cycle count, pack voltage, and charge/discharge watts on laptops & USB HID UPS systems. Battery-less desktop PCs adapt UI to Direct AC platform metrics. |
| **Screen Time & Multitasking** | Foreground hook + UIA/HWND state + WASAPI `EnumAudioEndpoints` | Separates **Focused**, **Visible Split**, **Background Work**, and **Minimized** windows simultaneously. Requires unlocked human activity (`LASTINPUTINFO`) to credit `BgAudio`/`BgWorking` unless fullscreen video/audio media-while-idle is opted in. Private/Incognito titles are suppressed before suffix stripping. |
| **OS SRUM Baseline Import** | Windows `powercfg /srumutil /csv` | Stored in an isolated SQLite `srum_app_day` table and always labelled **`OS SRUM Baseline`**. Never mixed directly into OmniMeter live ETW history rows. |

---

## 2. Historical Integrity & Missing Data Rules

- **Missing vs Zero Intervals:** Historical charts track real sample counts in `minute_samples` / coverage flags so missing outages or PC sleep intervals never fabricate zero-CPU or zero-temp continuity.
- **CSV Formula Neutralization:** Exports sanitize leading `=`, `+`, `-`, `@`, `\t`, and `\r` characters so untrusted process names or browser titles cannot act as Excel formulas.
- **WAL Durability & Quarantine:** Crash recovery journals (`.pending/*.json`) execute a WAL checkpoint (`PRAGMA wal_checkpoint(TRUNCATE)`) before deletion and uniquely quarantine malformed files (`.invalid.<ts>`) so valid batches are never blocked.

---

## 3. Adaptive Sampling Operating Modes

Users can switch operating modes from **Live Monitor** or **Preferences → General**:

- **`Eco`**: Minimizes wakes and battery draw; stretches secondary GPU/thermal/ping polling on DC/idle and honors hybrid RTD3 dGPU sleep.
- **`Balanced`** *(Default)*: Full 1 Hz core metrics with adaptive secondary hardware/Wi-Fi cadence on battery or extended idle.
- **`Performance`**: Continuous responsive 1 Hz telemetry on both AC and battery.
- **`Diagnostic`**: High-frequency probing across all enabled collectors for troubleshooting.
