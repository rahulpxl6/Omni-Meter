<div align="center">

<img src="assets/app.ico" width="84" height="84" alt="OmniMeter Icon" />

# OmniMeter

**Next-generation, GPU-accelerated system telemetry, network analytics, Digital Wellbeing, and taskbar HUD suite for Windows 11 — built in pure Rust.**

[![Version](https://img.shields.io/badge/version-2.0.4-e11d48?style=for-the-badge)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021%20Workspace%20(7%20Crates)-ea580c?style=for-the-badge&logo=rust&logoColor=white)](crates/)
[![UI Framework](https://img.shields.io/badge/UI-GPUI%20Kit%200.12%20%2B%20Direct2D-7c3aed?style=for-the-badge)](crates/omnimeter-studio/)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0284c7?style=for-the-badge&logo=windows11&logoColor=white)](#-build-from-source)
[![License](https://img.shields.io/badge/License-MIT-16a34a?style=for-the-badge)](LICENSE)

[Highlights](#-highlights) • [Visual Tour](#-visual-tour) • [Architecture](#-architecture) • [Hardware Matrix](#-hardware--sensor-providers) • [Shortcuts & CLI](#-keyboard-shortcuts--cli) • [Build from Source](#-build-from-source)

<br />

<img src="assets/screenshots/live-monitor.png" alt="OmniMeter Studio Live Monitor in Obsidian Dither theme" width="960" />

</div>

---

## ✨ Highlights

| Telemetry & Diagnostics | Desktop Pill & Gaming HUD | Screen Time & Wellbeing | Storage & Precision |
| :--- | :--- | :--- | :--- |
| Live **1 Hz** Network, CPU, Standby RAM, GPU engines, Disk I/O, and gateway/WAN latency | **Direct2D Taskbar Dock & Floating Pill** with smooth easing, curves, and multi-DPI scaling | Desktop-aware **Focused / Visible Split / Background Work / Minimized** time states | **16-table transactional SQLite TSDB** (`telemetry.db`) with crash-safe WAL journaling |
| Kernel **ETW per-PID** attribution via least-privilege `LocalService` (`OmniMeterTelemetry`) | Click-through **Gaming OSD v2** (`WS_EX_TRANSPARENT`) with corner anchoring & `Present/s` | **12 app categories**, custom app/site rules, category budgets, Focus timer & 20-20-20 breaks | Uniform decimal **`KB / MB / GB`** or binary **`KiB / MiB / GiB`** & `12h / 24h` formatting |
| Native **Windows Energy Meter RAPL**, WDDM/NVML/ADL2 GPUs, NVMe temps, and Wi-Fi PHY | **Raycast-style Command Palette** (`Ctrl+K` / `--hud`) with instant app/service inspection | Optional privacy-first browser site & editor workspace grouping + 30-day trend drill-down | Scheduled SQLite backups, scoped **CSV / JSON** exports, and GitHub release checker |

---

## 📸 Visual Tour

<table>
  <tr>
    <td width="50%">
      <strong>Screen Time &amp; Digital Wellbeing</strong><br />
      <img src="assets/screenshots/screen-time.png" alt="Screen Time & Digital Wellbeing" />
    </td>
    <td width="50%">
      <strong>Usage History &amp; 30-Day Trends</strong><br />
      <img src="assets/screenshots/usage-history.png" alt="Usage History" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>System &amp; Hardware Health</strong><br />
      <img src="assets/screenshots/system-health.png" alt="System & Health" />
    </td>
    <td width="50%">
      <strong>Apps, Processes &amp; Startup Manager</strong><br />
      <img src="assets/screenshots/apps-processes.png" alt="Apps & Processes" />
    </td>
  </tr>
</table>

<details>
<summary><strong>🖼️ Explore Network Diagnostics, Pill Studio, Command HUD &amp; Gaming OSD (5 more captures)</strong></summary>
<br />

<table>
  <tr>
    <td width="50%">
      <strong>Network &amp; Ping Diagnostics</strong><br />
      Dual WAN + Gateway RTT, Wi-Fi PHY/channel/RSSI, interactive Traceroute &amp; DNS timing, and live IPv4/IPv6 socket inspector.<br /><br />
      <img src="assets/screenshots/network-ping.png" alt="Network & Ping" />
    </td>
    <td width="50%">
      <strong>Pill Studio (1:1 Live Preview &amp; Presets)</strong><br />
      Configure floating/docked layout, custom colors, typography, 12 curated themes, Gaming OSD corner/opacity, and JSON presets.<br /><br />
      <img src="assets/screenshots/pill-studio.png" alt="Pill Studio" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>Command Palette HUD (<code>Ctrl+K</code> / <code>--hud</code>)</strong><br />
      Keyboard-first launcher for pages, quick toggles, live process search, standby RAM trimming, and inline process actions.<br /><br />
      <img src="assets/screenshots/command-hud.png" alt="Command Palette HUD" />
    </td>
    <td width="50%" align="center">
      <strong>Click-Through Gaming OSD v2</strong><br />
      Borderless Direct2D overlay pinned to any screen corner with optional DXGI <code>Present/s</code> frame rate and input pass-through.<br /><br />
      <img src="assets/screenshots/gaming-osd.png" alt="Gaming OSD v2" />
    </td>
  </tr>
</table>

</details>

---

## 🏗️ Architecture

OmniMeter separates privileged kernel collection, low-overhead Always-On rendering, transactional storage, and GPU-accelerated desktop analytics across **7 Rust crates** communicating over lock-free shared memory (`#[repr(C)]` POD rings) and named pipes.

```mermaid
flowchart LR
    ETW["Windows Kernel ETW (TcpIp / DiskIo / DXGI)"] --> SVC["omnimeter-service (LocalService ETW)"]
    SVC -->|"Shared Memory · Service.v1"| AGT["omnimeter-agent (1 Hz Sampler, Pill & OSD)"]
    HW["WDDM · NVML · ADL2 · RAPL · PDH · Wi-Fi · BMS"] --> AGT
    AGT -->|"Transactional WAL"| DB[("SQLite TSDB v2 (16 Tables)")]
    AGT -->|"Shared Memory · Bus.v1 (3,600s Ring)"| STU["omnimeter-studio (GPUI Kit 0.12 + --hud)"]
    STU <-->|"Control Named Pipe"| AGT
```

<details>
<summary><strong>📦 Workspace Crates (7 Modules)</strong></summary>

| Crate | Role | Key Internals |
| :--- | :--- | :--- |
| [`omnimeter-ipc`](crates/omnimeter-ipc/) | Cross-process transport | `Local\OmniMeter.Bus.v1` ring, `Global\OmniMeter.Service.v1`, named pipe commands & single-instance Studio routing |
| [`omnimeter-core`](crates/omnimeter-core/) | Shared domain & config | Atomic `config.json`, 12-category classifier, `GB`/`GiB` & `12h`/`24h` formatters, `TextScaleFactor`, WinHTTP GitHub updater |
| [`omnimeter-sensors`](crates/omnimeter-sensors/) | Zero-dependency probes | Direct Windows WDDM/DXGI/RAPL Energy Meter, ACPI/NVMe thermals, BMS battery health, ICMP/DNS/Wi-Fi, UIA window states |
| [`omnimeter-storage`](crates/omnimeter-storage/) | Historical persistence | 16-table SQLite TSDB, `.pending/` crash-recovery receipts, hourly DST-safe rollups, CSV/JSON/SQLite backup scheduler |
| [`omnimeter-service`](crates/omnimeter-service/) | Telemetry background service | `LocalService` (`OmniMeterTelemetry`) kernel ETW session tracking per-PID network, disk I/O, and DXGI presents |
| [`omnimeter-agent`](crates/omnimeter-agent/) | Always-running desktop host | Multi-monitor `Shell_TrayWnd` auto-docked pill, floating pill, Gaming OSD v2, WinRT toast cards, global hotkeys |
| [`omnimeter-studio`](crates/omnimeter-studio/) | Interactive command center | GPUI Kit (`0.12.0`) workbench across 8 routes + standalone `--hud`, interactive zoomed charts, 12 WCAG-checked themes |

</details>

---

## 🧩 Deep-Dive Capabilities

<details>
<summary><strong>⏱️ Desktop-Aware Screen Time &amp; Digital Wellbeing</strong></summary>

- **4 Concurrent PC Window States**: Tracks `Focused` time alongside `Visible Split` (side-by-side visible windows), `Background Work` (active audio / network / high-CPU background apps), and `Minimized` windows without losing context.
- **Sites & Workspaces (Opt-In Privacy)**: Optionally extracts normalized site domains from browser tabs and active repository names from code editors (`Top List`, `By Category`, `By App`). Can be toggled on/off anytime with custom retention windows.
- **Rules, Budgets & Wellness**: Configure Focus sessions (`15m / 25m / 50m`), 20-20-20 eye-rest alerts, bedtime wind-down windows, per-app or per-category daily limits, and soft toast nudges / auto-minimize actions logged to the **Alert Event Timeline**.

</details>

<details>
<summary><strong>🩺 Hardware &amp; Sensor Providers</strong></summary>

| Domain | Primary Providers & Fallbacks |
| :--- | :--- |
| **Graphics** | DXGI enumeration + WDDM (`D3DKMTQueryAdapterInfo`) for 3D/Copy/Encode/Decode engines, VRAM, temperature & clocks; NVIDIA NVML & AMD ADL2 where supported |
| **CPU Temp & Power** | Native Windows Energy Meter RAPL package/core counters; AMD driver telemetry; optional LibreHardwareMonitor/OpenHardwareMonitor WMI fallback; ACPI thermal zones shown distinctly |
| **Memory & Storage** | Physical RAM, Commit, PDH Standby Cache counters, SMBIOS speed/slots; NVMe/SATA SSD temperature, bus type, latency, active %, and wear % |
| **Battery & Power** | Windows BMS full-charge vs design capacity, cycle count, charge/discharge rate, voltage, time-to-empty / time-to-80%, and OEM charge-cap detection |
| **Network & Ping** | Dual IPv4/IPv6 primary interface auto-follow or multi-adapter aggregation, WAN vs LAN filtering, gateway + WAN ICMP latency & jitter, Traceroute, DNS timing, Wi-Fi PHY, and TCPv4/v6/UDP sockets |

</details>

<details>
<summary><strong>🎨 Accessibility, Scaling &amp; Customization</strong></summary>

- **Themes & Pill Presets**: 12 built-in dark/light/obsidian presets plus **Custom Theme Studio** (WCAG luminance contrast clamping) and curated Pill presets (`Minimal Net`, `Dev Workstation`, `Gamer HUD`, `Battery Saver`) with one-click JSON sharing.
- **Windows Text Scaling & UIA**: Automatically adapts to Windows Accessibility `TextScaleFactor` (`100%–225%`) — converting segmented control strips into wrapping semantic tab lists and reflowing multi-column KPI bands to prevent clipping.

</details>

---

## ⌨️ Keyboard Shortcuts & CLI

<details>
<summary><strong>View Global Hotkeys, Studio Shortcuts &amp; CLI Flags</strong></summary>

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + K` | Studio | Open / close in-window Command Palette |
| `Ctrl + Alt + Space` | Global *(configurable)* | Toggle standalone floating Command HUD (`--hud`) |
| `Ctrl + Alt + O` | Global *(configurable)* | Toggle Gaming OSD overlay |
| `Ctrl + 1` … `Ctrl + 8` | Studio | Switch directly between `Live Monitor` (`1`), `Apps` (`2`), `System & Health` (`3`), `Usage History` (`4`), `Network & Ping` (`5`), `Pill Studio` (`6`), `Preferences` (`7`), and `Screen Time` (`8`) |
| `←` / `→` / `Enter` / `Esc` | Studio Charts | Scrub & inspect buckets, drill into an hour/day, or clear selection |

```powershell
# Launch Studio straight to a specific page or section
omnimeter-studio.exe --page screentime
omnimeter-studio.exe --page settings --section maintenance

# Launch the standalone floating Command HUD
omnimeter-studio.exe --hud

# Run an isolated sandbox profile without touching your live telemetry DB
$env:OMNIMETER_DATA_DIR = "$env:TEMP\omnimeter-sandbox"
omnimeter.exe --background
omnimeter-studio.exe
```

</details>

---

## 🛠️ Build from Source

### Prerequisites (Windows 11 x64)
- **Rust toolchain** (`1.80+`, GNU or MSVC target with `fxc.exe` shader compiler via Windows SDK or `GPUI_FXC_PATH`)
- **Inno Setup 6** *(optional, for building the single-EXE installer)*

### Commands

```powershell
# Run strict Clippy lints and the full workspace test suite
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace

# Optional: run hardware-backed Windows Energy Meter, GPU, and network tests
cargo test --locked -p omnimeter-sensors -- --ignored

# Build release binaries + Inno Setup installer (installer\Output\OmniMeter-Setup-2.0.4.exe)
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1

# Build with Authenticode signing (certificate thumbprint or PFX + RFC 3161 timestamp)
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -SignThumbprint "<CERT_SHA1>"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -PfxPath "path\to\cert.pfx" -PfxPassword "<PASS>"
```

<details>
<summary><strong>📁 Clean Repository Layout</strong></summary>

```text
Omni-Meter/
├── assets/                 # Application icon, manifest, Win32 resources & README screenshots
├── crates/
│   ├── omnimeter-agent/    # Background telemetry sampler, Direct2D pills, Gaming OSD & toasts
│   ├── omnimeter-core/     # Config, wellbeing rules/categories, formatting & GitHub updater
│   ├── omnimeter-ipc/      # Shared-memory telemetry ring & named-pipe IPC
│   ├── omnimeter-sensors/  # Windows hardware, GPU, RAPL, storage, battery, network & window probes
│   ├── omnimeter-service/  # Least-privilege LocalService kernel ETW collector
│   ├── omnimeter-storage/  # Transactional SQLite TSDB, backups, exports & baseline fixture generator
│   └── omnimeter-studio/   # GPUI Kit Command Center & standalone Command Palette HUD
├── installer/              # Release build & signing automation + Inno Setup script
├── Cargo.toml
├── Cargo.lock
├── LICENSE
└── README.md
```

</details>

---

<div align="center">
<sub>Built in Rust for Windows 11 • <a href="LICENSE">MIT License</a></sub>
</div>
