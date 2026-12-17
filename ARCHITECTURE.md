# OmniMeter Architecture

OmniMeter separates background hardware collection, optional privileged kernel tracing, transactional SQLite persistence, and GPU-accelerated UI rendering across seven modular Rust crates.

## Crate Map

| Crate | Binary / Role | Key Responsibilities |
| :--- | :--- | :--- |
| [`crates/omnimeter-ipc`](crates/omnimeter-ipc/) | Library (`POD` IPC) | Shared memory structs (`Local\OmniMeter.Bus.v14`, `Global\OmniMeter.Service.v4.S<sid>`), synchronization, overlapped bounded named pipe (`\\.\pipe\OmniMeter.Control.v1`), single-instance navigation messages |
| [`crates/omnimeter-core`](crates/omnimeter-core/) | Library (Core Domain) | Atomic `config.json`, `db_location.txt` custom DB path resolver, CNG AES-256-GCM / PBKDF2 / DPAPI / PE / WinVerifyTrust security helpers (`security.rs`), unit/clock formatters, 12-category Screen Time taxonomy, Bottleneck Analyzer, SRUM CSV parser, HTTPS release updater |
| [`crates/omnimeter-sensors`](crates/omnimeter-sensors/) | Library (Sensors) | IP Helper (`GetIfTable2`), WDDM (`D3DKMTQueryAdapterInfo`) / DXGI / NVML / ADL2 GPU with hybrid RTD3 sleep guards, RAPL Energy Meter / AMD / LHM thermal & power telemetry, SMBIOS Type 3 chassis & ACPI BMS battery queries, PDH memory/disk counters, WASAPI audio endpoints, ICMP/DNS/Wi-Fi probes |
| [`crates/omnimeter-storage`](crates/omnimeter-storage/) | Library (TSDB) | 21-table SQLite TSDB (`CURRENT_SCHEMA_VERSION = 5`) with WAL mode, `.pending/*.json` crash journal recovery, tiered minute/hourly pruning, isolated `srum_app_day` baseline, verified pre-restore safety snapshots, plain `.db` + `.ombak` encrypted backups, cancellable CSV/JSON exporters (`csv_cell` formula-safe), Range A vs B comparisons |
| [`crates/omnimeter-service`](crates/omnimeter-service/) | `omnimeter-service.exe` | Optional `LocalService` (`OmniMeterTelemetry` in `%ProgramFiles%\OmniMeter`) running kernel ETW `TcpIp` & `DXGI Present` consumers, per-session SID-ACL shared memory publishing, CGNAT/custom LAN CIDR classification, PE header validation during install, and `EmptyWorkingSet` trims |
| [`crates/omnimeter-agent`](crates/omnimeter-agent/) | `omnimeter.exe` | Always-on tray host & adaptive collector (`Eco`/`Balanced`/`Performance`/`Diagnostic`), Direct2D Taskbar Pill (`Docked`/`Floating`/`Separate`), hover flyout card, Gaming OSD v2 (1% Low FPS, frame-time sparkline, bottleneck badge), multi-window Screen Time classifier, WinRT alerts & global hotkeys |
| [`crates/omnimeter-studio`](crates/omnimeter-studio/) | `omnimeter-studio.exe` | Hardware-accelerated GPUI (DirectX 11) multi-view desktop studio across 9 pages + standalone `--hud` Command Palette, Overview widget customizer, Usage History Range A vs B comparisons, missing-data chart bands & Searchable Preferences |

## Data & Privilege Plane

```mermaid
flowchart LR
    ETW["Kernel ETW (TcpIp · DXGI Present)"] --> SVC["omnimeter-service.exe (LocalService · Program Files)"]
    SVC -->|"Global\OmniMeter.Service.v4.S<sid> (SID ACL)"| AGT["omnimeter.exe (Agent · Direct2D Pill & OSD)"]
    SENSORS["WDDM · NVML · ADL2 · RAPL · PDH · WASAPI · BMS"] --> AGT
    AGT -->|"WAL + .pending/*.json"| DB[("telemetry.db (21 SQLite Tables · Schema v5)")]
    AGT -->|"Local\OmniMeter.Bus.v14 (3600-sample Ring)"| STU["omnimeter-studio.exe (GPUI DX11 + --hud)"]
    STU <-->|"\\.\pipe\OmniMeter.Control.v1 (Overlapped Bounded)"| AGT
```

## Capacities, Overflow & Data Quality

- Fixed-capacity IPC tables keep shared-memory footers compact (`4,096` flows, `64` live apps, `128` CPU cores, `12` Screen Time windows, `8` physical disks, `4` GPUs, `8` adapters).
- When host counts exceed IPC bounds, explicit truncation counters (`truncated_flows`, `truncated_adapters`, `truncated_apps`, `truncated_windows`, `truncated_gpus`, `truncated_disks`, `truncated_cores`) surface directly in **Studio Diagnostics** (`Preferences -> Maintenance`) and **System & Health**.
- Missing, stale, or RTD3-asleep sensors retain explicit validity bits (`valid_mask`) and `NaN` values — charts render `"No Agent Data / Offline"` hatched spans rather than zero-clamping gaps.
