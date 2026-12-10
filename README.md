<div align="center">

<img src="assets/logo.png" width="96" height="96" alt="OmniMeter" />

# OmniMeter

**Live Windows 11 system telemetry, desktop micro-pill, click-through Gaming OSD, and PC-aware Screen Time — crafted for zero clutter.**

[![Latest Release](https://img.shields.io/badge/v2.3.0-Release-e11d48?style=flat-square)](https://omni-meter.vercel.app/changelog)
[![Website](https://img.shields.io/badge/Website-omni--meter.vercel.app-09090b?style=flat-square)](https://omni-meter.vercel.app)
[![CI](https://github.com/rahulpxl6/Omni-Meter/actions/workflows/ci.yml/badge.svg)](https://github.com/rahulpxl6/Omni-Meter/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Windows_11-x64-18181b?style=flat-square&logo=windows11&logoColor=white)](#install)
[![License](https://img.shields.io/badge/License-MIT-18181b?style=flat-square)](LICENSE)

[**Live Website**](https://omni-meter.vercel.app) &nbsp;·&nbsp; [**Download Installer**](https://omni-meter.vercel.app/changelog#download) &nbsp;·&nbsp; [**Visual Docs**](https://omni-meter.vercel.app/docs) &nbsp;·&nbsp; [Desktop Pill](#the-desktop-pill) &nbsp;·&nbsp; [Desktop vs Laptop](#adaptive-hardware-intelligence) &nbsp;·&nbsp; [Pill Studio](#pill-studio--themes) &nbsp;·&nbsp; [Workbench](#command-hud--telemetry-workbench) &nbsp;·&nbsp; [Build](#build-from-source)

<br />

<img src="assets/screenshots/live-monitor.png" alt="OmniMeter Studio — Live Monitor" width="920" />

</div>

<br />

<table>
  <tr>
    <td width="25%" valign="top">
      <strong>Glanceable Anywhere</strong><br />
      <sub>Docks seamlessly into open taskbar space, floats across multi-monitor setups, or splits into corner micro-pills.</sub>
    </td>
    <td width="25%" valign="top">
      <strong>Hardware &amp; Chassis-Aware</strong><br />
      <sub>Reads SMBIOS Type 3 chassis, package watts, GPU engines, VRAM, SSD thermals &amp; adapts seamlessly between Desktop AC PCs and Laptops.</sub>
    </td>
    <td width="25%" valign="top">
      <strong>PC-Aware Screen Time</strong><br />
      <sub>Distinguishes <em>Focused</em>, <em>Visible Split</em>, <em>Background Work</em>, and <em>Minimized</em> apps — plus sites and focus streaks.</sub>
    </td>
    <td width="25%" valign="top">
      <strong>Instant Command HUD</strong><br />
      <sub>Summon telemetry, trim standby RAM, switch units, or jump to any app diagnostic in keystrokes with <code>Ctrl+Alt+Space</code>.</sub>
    </td>
  </tr>
</table>

---

## The Desktop Pill

OmniMeter's signature surface is a crisp, native **Direct2D micro-telemetry Pill** built to stay visible while staying out of your way — whether you are writing code, editing media, or playing full-screen games.

### Adapt It to Every Workspace

| Placement Mode | Best For | How It Behaves |
| :--- | :--- | :--- |
| **Taskbar Docked** *(Left / Right)* | Clean everyday desktops without floating widgets | Probes unused Windows taskbar space via UI Automation so open app icons are never covered, matches OS Light/Dark taskbar polarity, spans **Primary** or **All Monitors**, and respects taskbar auto-hide reveals. |
| **Floating Overlay** | Ultrawide displays, dual-monitor setups, or window headers | Drag anywhere with per-monitor coordinate memory, adjustable opacity, hairline borders, elevation shadows (`Off` / `Subtle` / `Medium`), **Always-on-Top** toggle, and fullscreen auto-hide. |
| **Separate Metric Pills** | Spreading readouts cleanly across corners | Switches from `Unified` to `Separate` so any enabled metric (`NET`, `RTT`, `CPU`, `RAM`, `GPU`, `DISK`, `BAT`, `FOCUS`) becomes its own movable widget while preserving live counter baselines during drags and layout swaps. |
| **Click-Through Gaming OSD** | Borderless & fullscreen games (`Ctrl+Alt+O`) | Pins to any screen corner with `WS_EX_TRANSPARENT` click pass-through, live DXGI `Present/s` frame rate & frame-time (`ms`), GPU thermal/load readouts, and instant hotkey toggle. |

### Layouts, Groupings & Live Captures

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Obsidian Dither · Stacked Unified Pill</strong><br />
      <sub>Dual-line upload/download throughput, sparkline graph &amp; CPU° / RAM / GPU° / Disk I/O</sub><br /><br />
      <img src="assets/screenshots/pill-stacked.png" alt="Stacked Unified Obsidian Dither Pill" width="380" />
    </td>
    <td width="50%" align="center">
      <strong>CyberHUD · Stacked Network &amp; Ping</strong><br />
      <sub>High-contrast route RTT latency (<code>9ms</code>), network sparkline, CPU &amp; GPU thermals</sub><br /><br />
      <img src="assets/screenshots/pill-cyberhud.png" alt="CyberHUD Stacked Pill" width="380" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Aurora Teal · Active Focus Countdown</strong><br />
      <sub>Live Pomodoro countdown (<code>23:45</code>) inline alongside live upload/download curves &amp; RAM</sub><br /><br />
      <img src="assets/screenshots/pill-aurora-teal.png" alt="Aurora Teal Focus Timer Pill" width="380" />
    </td>
    <td width="50%" align="center">
      <strong>Crimson Noir · Adaptive Heat Bars</strong><br />
      <sub>Dynamic thermal warning color ramps &amp; fill gauges under heavy CPU/GPU/Disk stress</sub><br /><br />
      <img src="assets/screenshots/pill-crimson-noir.png" alt="Crimson Noir Thermal Load Pill" width="380" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Solar Amber · Laptop &amp; Screen Time Mode</strong><br />
      <sub>Tracks network throughput, CPU temperature, battery charge % &amp; active session time</sub><br /><br />
      <img src="assets/screenshots/pill-amber-focus.png" alt="Solar Amber Pill with Battery and Screen Time" width="380" />
    </td>
    <td width="50%" align="center">
      <strong>Fluent Light · Adaptive Daylight Polarity</strong><br />
      <sub>Automatically shifts surface &amp; ink tokens alongside Windows 11 Light/Dark taskbar settings</sub><br /><br />
      <img src="assets/screenshots/pill-fluent-light.png" alt="Fluent Light Capsule Pill" width="380" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Inline Capsule · Ultra-Slim Single Row</strong><br />
      <sub>Minimal single-line taskbar footprint with WAN RTT latency, sparkline, CPU &amp; memory</sub><br /><br />
      <img src="assets/screenshots/pill-capsule-inline.png" alt="Capsule Inline Pill" width="380" />
    </td>
    <td width="50%" align="center">
      <strong>Separate Micro-Pills · Detachable Islands</strong><br />
      <sub>Split individual metrics into standalone draggable pills across ultrawide or multi-monitor setups</sub><br /><br />
      <img src="assets/screenshots/pill-separate.png" alt="Separate Floating Micro-Pills" width="380" />
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <strong>Click-Through Gaming OSD v2 (<code>Ctrl+Alt+O</code>) · <code>WS_EX_TRANSPARENT</code> Overlay</strong><br />
      <sub>Live DXGI <code>Present/s</code> frame pacing (<code>142 · 7.0ms</code>), GPU package wattage (<code>185W</code>), VRAM, CPU thermals, ping &amp; net without DLL injection</sub><br /><br />
      <img src="assets/screenshots/gaming-osd-v2.png" alt="Click-Through Gaming OSD v2 with Present/s FPS" width="760" />
    </td>
  </tr>
</table>

<details>
<summary><strong>Pill Customization Matrix — Metrics, Geometry, Typography &amp; Click Actions</strong></summary>

- **8 Reorderable Metric Chips:** `Network (↓ / ↑)` · `Ping Latency (RTT)` · `CPU (% & °C)` · `Memory (RAM)` · `GPU (% & °C)` · `Disk I/O` · `Battery (%)` · `Focus / Screen Time`
- **Geometry & Rhythm:** `Rounded Rectangle` (`2–16 px` radius), `Capsule`, or `Custom` corner radius · `Compact`, `Balanced`, or `Spacious` padding
- **Typography & Curves:** `Inter` UI + `JetBrains Mono` tabular figures (`8.5 pt` – `14 pt`) · live mini sparkline graph, directional arrows, upload-first ordering, inline temperatures, and adaptive heat ramps
- **Click & Double-Click Behaviors:** Configure single-click and double-click separately (open Command HUD, launch Studio, or cycle metrics directly on the pill)

</details>

---

## Adaptive Hardware Intelligence

OmniMeter automatically reads **SMBIOS Type 3 System Enclosure** firmware tables alongside live ACPI power status so Desktop PCs never display dead laptop battery widgets, while laptops keep full BMS wear diagnostics:

| Machine Form Factor | System &amp; Health (`Ctrl+3`) | Screen Time (`Ctrl+8`) | Pill Studio &amp; Tray Menu |
| :--- | :--- | :--- | :--- |
| **Desktop / Tower / Mini PC** *(No Battery)* | Shows **Power &amp; Chassis (`Direct AC`)**, **Package / GPU Board Watts**, Commit/Standby pool &amp; Uptime; hides empty BMS wear &amp; Longevity Analyzer | Adapts Wellness KPI to **Focus / Direct AC &amp; Breaks**; hides irrelevant **AC vs. Battery** chart tab *(unless historical battery data exists)* | Omits redundant `Battery` chip picker &amp; `80%/20%` alerts by default while preserving imported configs |
| **Laptop / Notebook / 2-in-1** | Shows **Battery Health (%)**, Full vs. Design Wh, cycle count, live pack voltage/watts &amp; **Battery Longevity Analyzer** *(with OEM 80% cap checks)* | Tracks **On-Battery Screen Time share** + full **AC vs. Battery** chart breakdown | Full `Battery` chip &amp; `80% AC / 20% Low` notification threshold controls |
| **Desktop PC + USB HID UPS** | Detects `VALID_BATTERY` automatically and keeps live backup charge &amp; power draw visible | Preserves battery-mode Screen Time accounting during outages | Retains optional Battery/Power chip |

### Native Footprint vs. WebView Utilities

| Metric | OmniMeter Agent (`omnimeter.exe`) | OmniMeter Studio (`omnimeter-studio.exe`) | Typical Electron / WebView Monitor |
| :--- | :--- | :--- | :--- |
| **Working Set RAM** | **~18 MB** *(always-on tray &amp; pill)* | **~68 MB** *(DX11 GPU-accelerated)* | 320–580 MB |
| **Idle CPU Usage** | **&lt; 0.2%** *(Direct2D dirty-rect loop)* | **0% background** *(closes to tray)* | 2–5% background Chromium |
| **One-Click Cache Trim** | Reclaim idle Windows **Standby RAM** via `Ctrl+K` without stopping open apps | Live Working Set vs. Standby Cache split | Rarely exposed |

---

## Pill Studio & Themes

Preview and tune every pixel of the Desktop Pill and Gaming OSD **live inside Pill Studio (`Ctrl+6`)**. Every change syncs immediately across your taskbar pill, floating pills, and Gaming OSD — and profiles can be exported or imported as compact JSON.

<div align="center">
  <img src="assets/screenshots/pill-studio.png" alt="OmniMeter Pill Studio" width="880" />
</div>

<br />

- **Curated Presets:** `Minimal Net` *(inline net + ping)* · `Dev Workstation` *(stacked Network, CPU, RAM & Disk)* · `Gamer HUD` *(high-contrast CyberHud + Gaming OSD + `Present/s`)* · `Battery Saver` *(low-overhead eco telemetry)*
- **12 Built-In Themes + Custom Theme Studio:** `Obsidian Dither` · `CyberHud` · `Aurora Teal` · `Cobalt Dusk` · `Fluent Dark` · `Solar Amber` · `Crimson Noir` · `Forest Moss` · `Fluent Light` · `Glacier Mist` · `System (Auto OS Sync)` · `Custom Theme Studio` *(automatic WCAG AA legibility guardrails)*

---

## Command HUD & Telemetry Workbench

Hit `Ctrl+Alt+Space` globally from **any full-screen app or editor** for a Raycast-style Command HUD, or explore the complete Studio workbench:

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Command Palette HUD (<code>Ctrl+Alt+Space</code> / <code>Ctrl+K</code>)</strong><br />
      <sub>Instant telemetry strip, fuzzy jump to any page, quick toggles, Standby RAM trimming, process actions, and speed/unit switching.</sub><br /><br />
      <img src="assets/screenshots/command-hud.png" alt="OmniMeter Command Palette HUD" />
    </td>
    <td width="50%" valign="top">
      <strong>Screen Time &amp; Digital Wellbeing (<code>Ctrl+8</code>)</strong><br />
      <sub>PC-aware <em>Focused</em>, <em>Visible Split</em>, <em>Background Work</em> &amp; <em>Minimized</em> state breakdown, sites &amp; workspaces, Focus timer (<code>15m / 25m / 50m</code>), 20-20-20 breaks, and category budgets.</sub><br /><br />
      <img src="assets/screenshots/screen-time.png" alt="Screen Time & Digital Wellbeing" />
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Usage History &amp; 30-Day Calendar (<code>Ctrl+4</code>)</strong><br />
      <sub>DST-safe hourly drill-downs across network volume, peak speeds, compute utilization &amp; thermals, top apps, categories, and CSV/JSON/SQLite backups.</sub><br /><br />
      <img src="assets/screenshots/usage-history.png" alt="Usage History & 30-Day Trends" />
    </td>
    <td width="50%" valign="top">
      <strong>System &amp; Hardware Health (<code>Ctrl+3</code>)</strong><br />
      <sub>Detects Desktop AC vs. Laptop chassis automatically via SMBIOS Type 3: displays package watts, multi-zone thermals (CPU, SoC, GPU, ACPI, SSD), VRAM &amp; Standby bounds, plus Battery Longevity Advisor on laptops or USB UPS setups.</sub><br /><br />
      <img src="assets/screenshots/system-health.png" alt="System & Hardware Health" />
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Apps, Processes &amp; Services (<code>Ctrl+2</code>)</strong><br />
      <sub>Per-process ETW network &amp; disk attribution, grouped <strong>By App</strong> rollups across store/versioned apps, live Services control, and HKCU/HKLM Startup manager.</sub><br /><br />
      <img src="assets/screenshots/apps-processes.png" alt="Apps, Processes & Services" />
    </td>
    <td width="50%" valign="top">
      <strong>Network &amp; Ping Diagnostics (<code>Ctrl+5</code>)</strong><br />
      <sub>Dual IPv4/IPv6 monitoring, WAN vs LAN isolation, Gateway + WAN ICMP jitter, Wi-Fi PHY/RSSI/channel, interactive Traceroute &amp; timed DNS lookup, and active TCP/UDP sockets.</sub><br /><br />
      <img src="assets/screenshots/network-ping.png" alt="Network & Ping Diagnostics" />
    </td>
  </tr>
</table>

---

## Live Website & Interactive Sandbox

Explore the companion web experience at [**omni-meter.vercel.app**](https://omni-meter.vercel.app):

- **Interactive Shader & Scroll Horizons** — Live Bayer 8×8 ordered dither, ASCII glyph matrix, and thermal contour canvas (`dithercn` + `asciicn` + `scrollshaders` inspired) reacting to pointer and scroll.
- **Interactive Taskbar Pill Sandbox** — Test Stacked, Inline Capsule, and Separate Pill geometries, Docked vs. Floating placement, 6 Direct2D themes, **Desktop AC vs. Laptop BMS** hardware switching, and click-to-preview real captures directly in your browser.
- **9-View Studio Atlas, Bento & Command HUD** — Inspect locked-height full-resolution screenshots across every Studio view, test simulated `Trim Standby RAM` / `ETW WAN vs LAN` bento cards, and try interactive `Ctrl+K` HUD commands.
- **Visual Docs, Changelog & Release API** — Browse [**`omni-meter.vercel.app/docs`**](https://omni-meter.vercel.app/docs), [**`omni-meter.vercel.app/changelog`**](https://omni-meter.vercel.app/changelog), or query JSON metadata at [`/api/release/latest`](https://omni-meter.vercel.app/api/release/latest) and direct installer redirects at [`/api/download/latest`](https://omni-meter.vercel.app/api/download/latest).

## Install

Download **`OmniMeter-Setup-2.3.0.exe`** (`17,062,343 bytes`) from [**omni-meter.vercel.app/changelog**](https://omni-meter.vercel.app/changelog#download) or [**GitHub Releases (`v2.3.0`)**](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.3.0) (`Windows 11 x64`).

```text
SHA-256: 643A9666A646AF005D85B6012AC69F532D204B2308150184688E7B49B93E55F9
```

- Installs the background telemetry agent (`omnimeter.exe`), GPU-accelerated desktop workbench (`omnimeter-studio.exe`), and optional Windows `LocalService` (`OmniMeterTelemetry`) for kernel-level per-app network, disk I/O, and DXGI `Present/s` capture.
- Adapts cleanly to **both Desktop PCs and Laptops**: battery-less desktop systems automatically replace BMS battery health panels and chip pickers with Direct AC platform power metrics while preserving USB HID UPS detection.
- Includes **clean top titlebar chrome**, **quiet-by-default alerts** (wellbeing, network, and update notifications start off for clean installs and stay configurable in Preferences), and an in-app **`F1` / `Ctrl+9` Visual Guide** with a **9-step Interactive Product Tour**.
- Built-in update checks query `https://omni-meter.vercel.app/api/release/latest` first (with automatic GitHub Releases fallback), alongside global unit preferences for `KB/s` vs `Mbps`, `GB` vs `GiB`, and `12h` vs `24h` time across the entire UI.

---

## Shortcuts, CLI & Telemetry Sources

<details>
<summary><strong>Keyboard Shortcuts &amp; CLI Flags</strong></summary>

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + Alt + Space` | Global *(configurable)* | Toggle standalone floating **Command HUD** (`--hud`) |
| `Ctrl + Alt + O` | Global *(configurable)* | Toggle click-through **Gaming OSD v2** |
| `Ctrl + K` | Studio | Toggle in-window **Command Palette** |
| `F1` / `Ctrl + 9` | Studio | Open built-in **Visual Guide** & **Interactive Product Tour** |
| `Ctrl + 1` … `Ctrl + 9` | Studio | Switch directly between `Live Monitor` (`1`), `Apps` (`2`), `System & Health` (`3`), `Usage History` (`4`), `Network & Ping` (`5`), `Pill Studio` (`6`), `Preferences` (`7`), `Screen Time` (`8`), and `Visual Guide` (`9`) |
| `←` / `→` / `Enter` / `Esc` | Studio Charts | Scrub chart buckets, drill into an hour/day, or clear pinned selection |

```powershell
# Launch Studio directly to a view or settings section
omnimeter-studio.exe --page screentime
omnimeter-studio.exe --page designer
omnimeter-studio.exe --page settings --section maintenance

# Launch the standalone global Command HUD
omnimeter-studio.exe --hud

# Run an isolated sandbox profile (leaves your live database untouched)
$env:OMNIMETER_DATA_DIR = "$env:TEMP\omnimeter-sandbox"
omnimeter.exe --background
omnimeter-studio.exe
```

</details>

<details>
<summary><strong>Hardware Telemetry Providers (Zero Kernel Driver Required)</strong></summary>

| Domain | Telemetry Sources |
| :--- | :--- |
| **Graphics** | Native DXGI enumeration + WDDM (`D3DKMTQueryAdapterInfo`) for 3D/Copy/Encode/Decode engines, VRAM, temps & clocks; vendor extensions via NVIDIA NVML and AMD ADL2 |
| **CPU Power & Thermals** | Native Windows Energy Meter RAPL package/core counters; AMD driver telemetry; optional LibreHardwareMonitor / OpenHardwareMonitor WMI fallback; ACPI zones isolated separately |
| **Memory & Storage** | Physical RAM, Commit, PDH Standby Cache counters, SMBIOS speed/slots (`MT/s`); NVMe/SATA SSD temperature, bus type, active %, latency & wear health |
| **Battery & BMS** | Windows BMS capacity, wear %, cycle count, live wattage, voltage, time-to-empty / 80%, and OEM charge-cap recognition *(e.g. MyASUS / Lenovo Vantage)* |
| **Network & Wi-Fi** | Primary route-following IPv4/IPv6 or multi-adapter aggregation, WAN vs LAN subnet separation, Gateway + WAN ICMP RTT jitter, Wi-Fi PHY/RSSI, Traceroute, DNS timing & TCP/UDP sockets |

</details>

<details>
<summary><strong>Architecture &amp; Workspace Layout</strong></summary>

OmniMeter isolates privileged kernel ETW trace collection, native Direct2D overlays, transactional SQLite persistence, and GPU-accelerated UI across 7 modular Rust crates communicating over `#[repr(C)]` shared memory and named pipes:

```mermaid
flowchart LR
    ETW["Kernel ETW (TcpIp · DiskIo · DXGI)"] --> SVC["omnimeter-service (LocalService ETW)"]
    SVC -->|"Shared Memory · Service.v1"| AGT["omnimeter-agent (1 Hz Sampler · Direct2D Overlays)"]
    HW["WDDM · NVML · ADL2 · RAPL · PDH · Wi-Fi · BMS"] --> AGT
    AGT -->|"WAL + .pending Journal"| DB[("SQLite TSDB v2 (16 Tables)")]
    AGT -->|"Shared Memory · Bus.v9"| STU["omnimeter-studio (GPUI Desktop UI + --hud)"]
    STU <-->|"Named Pipe Commands"| AGT
```

| Crate | Responsibility |
| :--- | :--- |
| [`omnimeter-ipc`](crates/omnimeter-ipc/) | Lock-free shared-memory snapshots/rings (`Local\OmniMeter.Bus.v9`, `Global\OmniMeter.Service.v1`), named-pipe control & single-instance navigation |
| [`omnimeter-core`](crates/omnimeter-core/) | Atomic `config.json` management, 12-category app/site taxonomy, unit/clock formatters, OS DPI text-scale sync, and WinHTTP GitHub updater |
| [`omnimeter-sensors`](crates/omnimeter-sensors/) | Direct Windows WDDM/DXGI/RAPL Energy Meter, NVMe/ACPI thermals, BMS battery advisor, ICMP/DNS/Wi-Fi probes & UIA window occlusion |
| [`omnimeter-storage`](crates/omnimeter-storage/) | Crash-safe 16-table SQLite TSDB, `.pending/` journal replay, scheduled rotating backups & CSV/JSON exports |
| [`omnimeter-service`](crates/omnimeter-service/) | Least-privilege `LocalService` (`OmniMeterTelemetry`) kernel ETW session for per-PID traffic, disk I/O & DXGI `Present` timing |
| [`omnimeter-agent`](crates/omnimeter-agent/) | Always-running 1 Hz collector, multi-monitor `Shell_TrayWnd` taskbar pill, floating pills, Gaming OSD v2, WinRT toast cards & global hotkeys |
| [`omnimeter-studio`](crates/omnimeter-studio/) | Interactive desktop workbench across 9 routes (including `F1` Visual Guide & 9-step Product Tour) + standalone `--hud`, scrubbable timelines, adaptive scaling (`100%–225%`) & theme engine |
| [`web`](web/) | Next.js 16 showcase website deployed on Vercel with live Pill Sandbox, shader backdrop, 9-view Studio Atlas, `/docs`, `/changelog` & `/api/release/latest` |

```text
Omni-Meter/
├── .github/         # GitHub Actions CI, issue templates & PR checklist
├── assets/          # Brand mark, multi-res app.ico, social preview & showcase captures
├── crates/          # 7-crate Rust workspace (ipc, core, sensors, storage, service, agent, studio)
├── installer/       # Release build script, optional Authenticode hooks & Inno Setup spec
├── packaging/       # Winget & Scoop package manifests
├── web/             # Next.js 16 website, interactive Pill Sandbox, /docs, /changelog & OpenGraph banner
├── CODE_OF_CONDUCT.md
├── CONTRIBUTING.md
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── README.md
└── SECURITY.md
```

</details>

---

## Build from Source

> **Requirements (Windows 11 x64):** Rust `1.80+`, Windows SDK `fxc.exe` (via `PATH` or `$env:GPUI_FXC_PATH`), and **Inno Setup 6** *(optional, for installer packaging)*.

```powershell
# 1. Verify Clippy lints and run workspace unit tests
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace

# 2. Optional: run live hardware sensor integration checks (RAPL, DXGI/WDDM, network)
cargo test --locked -p omnimeter-sensors -- --ignored

# 3. Build optimized release binaries and Inno Setup installer
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1

# 4. Optional: build & sign with Authenticode
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -SignThumbprint "<CERT_SHA1>"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -PfxPath "path\to\cert.pfx" -PfxPassword "<PASS>"
```

<div align="center">
  <br />
  <sub>MIT License · Crafted in Rust for Windows 11 · <a href="https://omni-meter.vercel.app">Website</a> · <a href="https://omni-meter.vercel.app/docs">Visual Docs</a> · <a href="https://omni-meter.vercel.app/changelog">Changelog</a> · <a href="https://github.com/rahulpxl6/Omni-Meter/releases">GitHub Releases</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="SECURITY.md">Security</a></sub>
</div>
