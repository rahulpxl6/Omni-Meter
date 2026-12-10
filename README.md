<div align="center">

<img src="assets/app.ico" width="88" height="88" alt="OmniMeter Icon" />

# OmniMeter

**The Living Windows 11 Taskbar Pill, Click-Through Gaming HUD, Screen Time Analyzer & GPU-Accelerated Telemetry Command Center — built in pure Rust.**

[![Version](https://img.shields.io/badge/version-2.0.4-e11d48?style=for-the-badge)](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.0.4)
[![Rust](https://img.shields.io/badge/Rust-7_Crate_Workspace-ea580c?style=for-the-badge&logo=rust&logoColor=white)](crates/)
[![Renderer](https://img.shields.io/badge/UI-Direct2D_%2B_GPUI_Kit_0.12-7c3aed?style=for-the-badge)](crates/omnimeter-studio/)
[![Windows 11](https://img.shields.io/badge/Windows_11-x64-0284c7?style=for-the-badge&logo=windows11&logoColor=white)](#-build-from-source)
[![License](https://img.shields.io/badge/License-MIT-16a34a?style=for-the-badge)](LICENSE)

[**Download v2.0.4 Installer**](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.0.4) • [The Living Pill](#-the-living-desktop-pill) • [Themes & Presets](#-themes--pill-studio) • [Command Center](#-gpu-accelerated-command-center) • [Architecture](#-architecture) • [Shortcuts & CLI](#-keyboard-shortcuts--cli)

<br />

<img src="assets/screenshots/live-monitor.png" alt="OmniMeter Studio Live Monitor" width="960" />

</div>

---

## 🪶 The Living Desktop Pill

OmniMeter isn't just another heavy dashboard window you open and forget — its signature feature is a **featherweight Direct2D micro-telemetry Pill** designed to live unobtrusively wherever you work, code, stream, or game.

### Where & How You Can Use It

| Placement Mode | Best For | Smart Behavior |
| :--- | :--- | :--- |
| **Taskbar Docked (`Left` / `Right`)** | Clean everyday desktop with zero floating clutter | Dynamically probes `Shell_TrayWnd` free intervals via Windows UIA so it never overlaps open app icons, blends with OS taskbar colors, supports **Primary** or **All Monitors**, and gracefully waits out taskbar auto-hide reveals. |
| **Floating Anywhere** | Dual/ultrawide setups, sidebars, or custom corner layouts | Drag anywhere with pixel-exact multi-monitor position memory, adjustable **opacity**, **border**, **shadow depth** (`Off` / `Subtle` / `Medium`), **Toggle Always-on-Top**, and **fullscreen auto-hide**. |
| **Separate Metric Pills** | Spread individual metrics across corners (`GPU` top-left, `NET` bottom-right) | Splits every enabled metric into its own independent mini-pill with saved per-metric coordinates (`Unified` ↔ `Separate`). |
| **Click-Through Gaming OSD v2** | Borderless/fullscreen games & 3D benchmarks | Pin to any screen corner with `WS_EX_TRANSPARENT` mouse pass-through, live DXGI `Present/s` frame pacing, GPU power/temps, and instant hotkey toggle (`Ctrl+Alt+O`). |

### Real Live Captures Across Layouts, Groupings & Themes

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Obsidian Dither · Stacked Unified Pill</strong><br />
      <sub>Up/Down rates + live sparkline curve + CPU° / RAM / GPU° / Disk I/O</sub><br /><br />
      <img src="assets/screenshots/pill-stacked.png" alt="Stacked Obsidian Dither Pill" />
    </td>
    <td width="50%" align="center">
      <strong>CyberHUD · Capsule Inline Pill</strong><br />
      <sub>Single-line taskbar bar with WAN RTT ping (<code>302ms</code>), curve &amp; CPU/RAM</sub><br /><br />
      <img src="assets/screenshots/pill-capsule-inline.png" alt="Capsule Inline CyberHUD Pill" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Solar Amber · Laptop &amp; Screen Time Pill</strong><br />
      <sub>Throughput, CPU temp, Battery charge %, and live Focus/Screen timer</sub><br /><br />
      <img src="assets/screenshots/pill-amber-focus.png" alt="Solar Amber Pill with Battery and Screen Time" />
    </td>
    <td width="50%" align="center">
      <strong>Fluent Light · Adaptive Daylight Mode</strong><br />
      <sub>Switches polarity automatically with Windows Light/Dark taskbar settings</sub><br /><br />
      <img src="assets/screenshots/pill-fluent-light.png" alt="Fluent Light Capsule Pill" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Aurora Teal · Separate Floating Pills</strong><br />
      <sub>Each chip becomes an independent movable widget on your desktop</sub><br /><br />
      <img src="assets/screenshots/pill-separate.png" alt="Separate Floating Micro-Pills" />
    </td>
    <td width="50%" align="center">
      <strong>Click-Through Gaming OSD v2</strong><br />
      <sub>Corner-anchored borderless overlay with live <code>Present/s</code> frame pacing</sub><br /><br />
      <img src="assets/screenshots/gaming-osd.png" alt="Click-Through Gaming OSD v2" />
    </td>
  </tr>
</table>

<details>
<summary><strong>🎛️ Pill Customization Matrix — 8 Metrics, Actions, Curves &amp; Click Behaviors</strong></summary>

- **8 Reorderable Metric Chips:** `Network (↓/↑)` · `Latency (RTT)` · `CPU (% & °C)` · `RAM (Used)` · `GPU (% & °C)` · `Disk I/O` · `Battery (%)` · `Screen Time / Focus`
- **3 Shapes + Custom Corner Radius:** `Rounded Rectangle` (`2–16 px` radius), `Capsule`, or `Custom`
- **3 Rhythm Spacings:** `Compact`, `Balanced`, `Spacious` with `Inter` & `JetBrains Mono` typography (`8.5 pt` – `14 pt`)
- **Live Curves & Heat Indicators:** Toggle mini sparkline graphs, inline temperature readouts, directional traffic arrows, upload-first ordering, and heat color ramps
- **Configurable Click Behavior:** Single-click for Command HUD / Double-click for Studio · Instant HUD · Instant Studio · Cycle Metric inline

</details>

---

## 🎨 Themes & Pill Studio

Design and preview every pixel in **1:1 real-time inside Pill Studio** (`Ctrl+6`) — changes propagate instantly over shared memory to the Taskbar Pill, Floating Pill, Gaming OSD, and Command HUD, and can be copied/shared as compact JSON profiles.

<div align="center">
<img src="assets/screenshots/pill-studio.png" alt="OmniMeter Pill Studio" width="900" />
</div>

<br />

- **4 One-Click Profile Presets:** `Minimal Net` *(inline net + ping)* · `Dev Workstation` *(stacked Net/CPU/RAM/Disk in Obsidian)* · `Gamer HUD` *(CyberHud + Gaming OSD + `Present/s`)* · `Battery Saver` *(low-overhead eco polling)*
- **12 Shipped Themes + Custom Theme Studio:** `Obsidian Dither` · `CyberHud` · `Aurora Teal` · `Cobalt Dusk` · `Fluent Dark` · `Solar Amber` · `Crimson Noir` · `Forest Moss` · `Fluent Light` · `Glacier Mist` · `System (Auto OS Sync)` · `Custom Theme Studio` *(with automatic WCAG contrast luminance clamping)*

---

## 🖥️ GPU-Accelerated Command Center

Press `Ctrl+K` inside Studio or `Ctrl+Alt+Space` globally from **any Windows app** for a Raycast-style keyboard Command HUD — or open the full 8-page GPUI workbench:

<table>
  <tr>
    <td width="50%">
      <strong>⏱️ Screen Time &amp; Digital Wellbeing (<code>Ctrl+8</code>)</strong><br />
      <sub>Tracks PC-aware <b>Focused</b>, <b>Visible Split</b>, <b>Background Work</b> &amp; <b>Minimized</b> states, Focus timer (<code>15m/25m/50m</code>), 20-20-20 breaks, Sites &amp; Workspaces, and category budgets.</sub><br /><br />
      <img src="assets/screenshots/screen-time.png" alt="Screen Time & Digital Wellbeing" />
    </td>
    <td width="50%">
      <strong>⚡ Command Palette HUD (<code>Ctrl+Alt+Space</code> / <code>Ctrl+K</code>)</strong><br />
      <sub>Instant global telemetry strip + fuzzy search across pages, quick toggles, standby RAM trimming, live process kill/inspect, and unit switching.</sub><br /><br />
      <img src="assets/screenshots/command-hud.png" alt="Command Palette HUD" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>📊 Usage History &amp; 30-Day Trends (<code>Ctrl+4</code>)</strong><br />
      <sub>16-table crash-safe SQLite TSDB with DST-safe hourly drill-downs, Compute/Temp/Peak-Speed modes, Top Apps &amp; Categories, calendar heatmap, and CSV/JSON/SQLite backups.</sub><br /><br />
      <img src="assets/screenshots/usage-history.png" alt="Usage History & 30-Day Trends" />
    </td>
    <td width="50%">
      <strong>🩺 System &amp; Hardware Health (<code>Ctrl+3</code>)</strong><br />
      <sub>Native Windows Energy Meter RAPL watts, CPU/GPU/SoC/ACPI/NVMe thermals, VRAM &amp; GPU engines, Standby RAM counters, and Battery Longevity + OEM 80% cap checks.</sub><br /><br />
      <img src="assets/screenshots/system-health.png" alt="System & Health" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>⚙️ Apps, Services &amp; Startup (<code>Ctrl+2</code>)</strong><br />
      <sub>Kernel ETW per-PID network &amp; disk attribution across all processes, grouped By App rollups, Windows Services control, and HKCU/HKLM Startup manager.</sub><br /><br />
      <img src="assets/screenshots/apps-processes.png" alt="Apps & Processes" />
    </td>
    <td width="50%">
      <strong>🌐 Network &amp; Ping Diagnostics (<code>Ctrl+5</code>)</strong><br />
      <sub>Dual WAN + Gateway RTT jitter telemetry, Wi-Fi PHY/channel/RSSI, interactive Path Traceroute &amp; timed DNS lookup, plus live IPv4/IPv6/UDP socket inspector.</sub><br /><br />
      <img src="assets/screenshots/network-ping.png" alt="Network & Ping" />
    </td>
  </tr>
</table>

---

## 🏗️ Architecture

OmniMeter splits privileged kernel collection, always-running native Direct2D overlays, transactional storage, and GPU-accelerated Studio UI across **7 specialized Rust crates** communicating over lock-free `#[repr(C)]` shared-memory rings and named pipes:

```mermaid
flowchart LR
    ETW["Windows Kernel ETW (TcpIp · DiskIo · DXGI)"] --> SVC["omnimeter-service (LocalService ETW)"]
    SVC -->|"Shared Memory · Service.v1"| AGT["omnimeter-agent (1 Hz Sampler · Direct2D Pill & OSD)"]
    HW["WDDM · NVML · ADL2 · RAPL · PDH · Wi-Fi · BMS"] --> AGT
    AGT -->|"Transactional WAL + .pending"| DB[("SQLite TSDB v2 (16 Tables)")]
    AGT -->|"Shared Memory · Bus.v1 (3,600s Ring)"| STU["omnimeter-studio (GPUI Kit 0.12 · 8 Views + --hud)"]
    STU <-->|"Control Named Pipe"| AGT
```

<details>
<summary><strong>📦 Workspace Crates &amp; Responsibilities (7 Crates)</strong></summary>

| Crate | Purpose | Key Highlights |
| :--- | :--- | :--- |
| [`omnimeter-ipc`](crates/omnimeter-ipc/) | Cross-process transport | `Local\OmniMeter.Bus.v1` ring, `Global\OmniMeter.Service.v1`, named-pipe commands & single-instance navigation |
| [`omnimeter-core`](crates/omnimeter-core/) | Domain logic & config | Atomic `config.json`, 12-category app/site taxonomy, `GB`/`GiB` & `12h`/`24h` formatters, Windows `TextScaleFactor`, WinHTTP GitHub updater |
| [`omnimeter-sensors`](crates/omnimeter-sensors/) | Zero-dependency Windows probes | Direct WDDM/DXGI/RAPL Energy Meter, ACPI/NVMe thermals, BMS battery wear/cap advisor, ICMP/DNS/Wi-Fi, UIA occlusion |
| [`omnimeter-storage`](crates/omnimeter-storage/) | Transactional history & backups | 16-table SQLite TSDB, `.pending/` receipt replay, scheduled rotating backups & CSV/JSON exports |
| [`omnimeter-service`](crates/omnimeter-service/) | Least-privilege telemetry service | `LocalService` (`OmniMeterTelemetry`) kernel ETW session tracking per-PID traffic, disk I/O & DXGI `Present` timing |
| [`omnimeter-agent`](crates/omnimeter-agent/) | Always-running desktop engine | Multi-monitor `Shell_TrayWnd` auto-docked pill, floating unified/separate pills, Gaming OSD v2, WinRT toast cards & global hotkeys |
| [`omnimeter-studio`](crates/omnimeter-studio/) | Interactive command center | GPUI Kit (`0.12.0`) workbench across 8 routes + standalone `--hud`, scrubbable charts, adaptive scaling (`100%–225%`) & themes |

</details>

<details>
<summary><strong>🩺 Hardware &amp; Sensor Provider Matrix</strong></summary>

| Reading | Primary &amp; Fallback Providers |
| :--- | :--- |
| **Graphics** | DXGI enumeration + WDDM (`D3DKMTQueryAdapterInfo`) for 3D/Copy/Encode/Decode engines, VRAM, temps & clocks; NVIDIA NVML & AMD ADL2 when identified |
| **CPU Temp &amp; Power** | Native Windows Energy Meter RAPL package/core counters; AMD driver telemetry; optional LibreHardwareMonitor/OpenHardwareMonitor WMI fallback; ACPI zones isolated separately |
| **Memory &amp; Storage** | Physical RAM, Commit, PDH Standby Cache counters, SMBIOS MT/s/slots; NVMe/SATA SSD temperature, bus type, active %, latency & wear % |
| **Battery &amp; Power** | Windows BMS capacity/wear/cycle tracking, voltage, charge/discharge wattage, time-to-empty/80%, and OEM charge-cap recognition (e.g. MyASUS / Vantage) |
| **Network &amp; Wi-Fi** | Dual IPv4/IPv6 primary route follow or multi-adapter aggregation, WAN vs LAN filtering, Gateway + WAN ICMP RTT & jitter, Traceroute, DNS timing, Wi-Fi PHY & TCPv4/v6/UDP sockets |

</details>

<details>
<summary><strong>⌨️ Keyboard Shortcuts, CLI Flags &amp; Folder Structure</strong></summary>

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + K` | Studio | Toggle in-window Command Palette |
| `Ctrl + Alt + Space` | Global *(configurable)* | Toggle floating Command HUD (`--hud`) |
| `Ctrl + Alt + O` | Global *(configurable)* | Toggle Gaming OSD overlay |
| `Ctrl + 1` … `Ctrl + 8` | Studio | `Live Monitor` (`1`), `Apps` (`2`), `System & Health` (`3`), `Usage History` (`4`), `Network & Ping` (`5`), `Pill Studio` (`6`), `Preferences` (`7`), `Screen Time` (`8`) |
| `←` / `→` / `Enter` / `Esc` | Studio Charts | Focus/scrub chart buckets, drill into an hour/day, or clear selection |

```powershell
# Launch Studio straight to a page or section
omnimeter-studio.exe --page screentime
omnimeter-studio.exe --page designer
omnimeter-studio.exe --page settings --section maintenance

# Launch the standalone global Command HUD
omnimeter-studio.exe --hud

# Run a completely isolated profile (keeps live telemetry DB untouched)
$env:OMNIMETER_DATA_DIR = "$env:TEMP\omnimeter-sandbox"
omnimeter.exe --background
omnimeter-studio.exe
```

```text
Omni-Meter/
├── assets/          # App icon, Win32 manifest/resources & showcase screenshots
├── crates/          # 7 modular Rust crates (ipc, core, sensors, storage, service, agent, studio)
├── installer/       # Release build + Authenticode signing script & Inno Setup spec
├── Cargo.toml
├── Cargo.lock
├── LICENSE
└── README.md
```

</details>

---

## 🛠️ Build from Source

> **Prerequisites (Windows 11 x64):** Rust `1.80+` (GNU or MSVC toolchain), Windows shader compiler (`fxc.exe` via Windows SDK or `GPUI_FXC_PATH`), and optionally **Inno Setup 6** for building [`OmniMeter-Setup-2.0.4.exe`](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.0.4).

```powershell
# 1. Verify strict Clippy lints and run the workspace test suite
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace

# 2. Optional: run live hardware-backed sensor checks (GPU, Windows Energy Meter RAPL, network counters)
cargo test --locked -p omnimeter-sensors -- --ignored

# 3. Build optimized release binaries & Inno Setup installer
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1

# 4. Optional: package with Authenticode code signing
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -SignThumbprint "<CERT_SHA1>"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -PfxPath "path\to\cert.pfx" -PfxPassword "<PASS>"
```

---

<div align="center">
<sub>Crafted in Rust for Windows 11 • <a href="LICENSE">MIT License</a> • <a href="https://github.com/rahulpxl6/Omni-Meter/releases">Releases</a></sub>
</div>
