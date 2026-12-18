<div align="center">

<img src="assets/logo.png" width="96" height="96" alt="OmniMeter" />

# OmniMeter

**Live Windows 11 & Windows 10 (1809+) telemetry, desktop micro-pill, click-through Gaming OSD, and PC-aware Screen Time — crafted for zero clutter.**

[![Latest Release](https://img.shields.io/badge/v2.8.1-Release-e11d48?style=flat-square)](https://omni-meter.vercel.app/changelog)
[![Website](https://img.shields.io/badge/Website-omni--meter.vercel.app-09090b?style=flat-square)](https://omni-meter.vercel.app)
[![CI](https://github.com/rahulpxl6/Omni-Meter/actions/workflows/ci.yml/badge.svg)](https://github.com/rahulpxl6/Omni-Meter/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Windows_11%2F10-x64-18181b?style=flat-square&logo=windows11&logoColor=white)](#install)
[![License](https://img.shields.io/badge/License-MIT-18181b?style=flat-square)](LICENSE)

[**Live Website**](https://omni-meter.vercel.app) &nbsp;·&nbsp; [**Download Installer / Portable**](https://omni-meter.vercel.app/changelog#download) &nbsp;·&nbsp; [**Visual Docs**](https://omni-meter.vercel.app/docs) &nbsp;·&nbsp; [**Architecture**](ARCHITECTURE.md) &nbsp;·&nbsp; [**Privacy**](PRIVACY.md) &nbsp;·&nbsp; [**Compatibility**](COMPATIBILITY.md) &nbsp;·&nbsp; [**Benchmarks**](docs/BENCHMARKS.md) &nbsp;·&nbsp; [**Methodology**](docs/ACCURACY.md) &nbsp;·&nbsp; [**Roadmap**](ROADMAP.md) &nbsp;·&nbsp; [**Changelog**](CHANGELOG.md)

<br />

<img src="assets/screenshots/demo-walkthrough.gif" alt="OmniMeter v2.8.1 Interactive Walkthrough — Live Monitor, Taskbar Pill Morph, Hover Flyout, Ctrl+K HUD, Simple to Pro & Gaming OSD v2" width="820" />

<br /><br />

<details>
<summary><strong>Static Full-Resolution Studio Overview (<code>1242x821</code>)</strong></summary>
<br />
<img src="assets/screenshots/live-monitor.png" alt="OmniMeter Studio — Live Monitor" width="920" />
</details>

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
      <sub>Summon telemetry, trim idle process working sets, switch operating modes, or jump to any diagnostic in keystrokes with <code>Ctrl+Alt+Space</code>.</sub>
    </td>
  </tr>
</table>

---

## The Desktop Pill

OmniMeter's signature surface is a crisp, native **Direct2D micro-telemetry Pill** built to stay visible while staying out of your way — whether you are writing code, editing media, or playing full-screen games.

### Adapt It to Every Workspace

| Placement Mode | Best For | How It Behaves |
| :--- | :--- | :--- |
| **Taskbar Docked** *(Left / Right)* | Clean everyday desktops without floating widgets | Probes unused Windows taskbar space via UI Automation so open app icons are never covered, lets you **press-and-hold and drag directly across empty taskbar space** (no keys or handles, with optional position lock), matches OS Light/Dark taskbar polarity, spans **Primary** or **All Monitors**, includes an interactive **hover summary flyout**, supports **per-app profile auto-switching**, and respects taskbar auto-hide reveals. |
| **Floating Overlay** | Ultrawide displays, dual-monitor setups, or window headers | Drag anywhere with per-monitor coordinate memory, adjustable opacity, hairline borders, elevation shadows (`Off` / `Subtle` / `Medium`), **Always-on-Top** toggle, and fullscreen auto-hide. |
| **Separate Metric Pills** | Spreading readouts cleanly across corners | Switches from `Unified` to `Separate` so any enabled metric (`NET`, `RTT`, `CPU`, `RAM`, `GPU`, `DISK`, `BAT`, `FOCUS`) becomes its own movable widget while preserving live counter baselines during drags and layout swaps. |
| **Click-Through Gaming OSD v2** | Borderless & fullscreen games (`Ctrl+Alt+O`) | Pins to any screen corner with `WS_EX_TRANSPARENT` click pass-through, live DXGI `Present/s` FPS + **1% Low / 0.1% Low frame pacing**, sparkline graph, **CPU/GPU bottleneck badge**, fullscreen auto-show, and zero DLL injection. |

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
    <td width="50%" align="center">
      <strong>Hover Summary Flyout &amp; Tray Meter Icon</strong><br />
      <sub>Hover any Pill for active app, top WAN rate, CPU/GPU/RAM/DNS &amp; Focus status — or switch the tray icon to live CPU / Net bars</sub><br /><br />
      <img src="assets/screenshots/pill-hover-flyout.png" alt="OmniMeter Direct2D Hover Summary Flyout" width="380" />
    </td>
    <td width="50%" align="center">
      <strong>Click-Through Gaming OSD v2 (<code>Ctrl+Alt+O</code>)</strong><br />
      <sub>Live DXGI <code>Present/s</code> (<code>142 · 1% 118 · 0.1% 94 · 7.0ms</code>), frame-time sparkline, GPU <code>185W</code> &amp; bottleneck badge without DLL injection</sub><br /><br />
      <img src="assets/screenshots/gaming-osd-v2.png" alt="Click-Through Gaming OSD v2 with Present/s, 1% Low FPS & Sparkline" width="380" />
    </td>
  </tr>
</table>

<details>
<summary><strong>Pill Customization Matrix — Metrics, Geometry, Typography &amp; Click Actions</strong></summary>

- **8 Reorderable Metric Chips:** `Network (↓ / ↑)` · `Ping Latency (RTT)` · `CPU (% & °C)` · `Memory (RAM)` · `GPU (% & °C)` · `Disk I/O` · `Battery (%)` · `Focus / Screen Time`
- **Geometry & Rhythm:** `Rounded Rectangle` (`2–16 px` radius), `Capsule`, or `Custom` corner radius · `Compact`, `Balanced`, or `Spacious` padding
- **Typography & Curves:** `Inter` UI + `JetBrains Mono` tabular figures (`8.5 pt` – `14 pt`) · live mini sparkline graph, directional arrows, upload-first ordering, inline temperatures, and adaptive heat ramps
- **Click, Hover & Per-App Automation:** Configure single-click and double-click separately (open Command HUD, launch Studio, or cycle metrics), inspect detailed stats in a hover flyout, and auto-switch Pill profiles when launching games, IDEs, or media apps.

</details>

---

## Adaptive Hardware Intelligence

OmniMeter automatically reads **SMBIOS Type 3 System Enclosure** firmware tables alongside live ACPI power status so Desktop PCs never display dead laptop battery widgets, while laptops keep full BMS wear diagnostics:

| Machine Form Factor | System &amp; Health (`Ctrl+3`) | Screen Time (`Ctrl+8`) | Pill Studio &amp; Tray Menu |
| :--- | :--- | :--- | :--- |
| **Desktop / Tower / Mini PC** *(No Battery)* | Shows **Power &amp; Chassis (`Direct AC`)**, **Package / GPU Board Watts**, Commit/Standby pool &amp; Uptime; hides empty BMS wear &amp; Longevity Analyzer | Adapts Wellness KPI to **Focus / Direct AC &amp; Breaks**; hides irrelevant **AC vs. Battery** chart tab *(unless historical battery data exists)* | Omits redundant `Battery` chip picker &amp; `80%/20%` alerts by default while preserving imported configs |
| **Laptop / Notebook / 2-in-1** | Shows **Battery Health (%)**, Full vs. Design Wh, cycle count, live pack voltage/watts &amp; **Battery Longevity Analyzer** *(with OEM 80% cap checks)* | Tracks **On-Battery Screen Time share** + full **AC vs. Battery** chart breakdown | Full `Battery` chip &amp; `80% AC / 20% Low` notification threshold controls |
| **Desktop PC + USB HID UPS** | Detects `VALID_BATTERY` automatically and keeps live backup charge &amp; power draw visible | Preserves battery-mode Screen Time accounting during outages | Retains optional Battery/Power chip |

### Measured Footprint & How OmniMeter Compares

| Metric | OmniMeter Agent (`omnimeter.exe`) | OmniMeter Studio (`omnimeter-studio.exe`) | Typical Electron / WebView Monitor |
| :--- | :--- | :--- | :--- |
| **Private / Working Set RAM** | **23.79 MB private** *(56.26 MB WS · peak 26.74 MB · [benchmarks](docs/BENCHMARKS.md))* | **52.64 MB private** *(68.73 MB WS · DX11 · 534 ms cold open)* | 320–580 MB |
| **Idle CPU Usage** | **0.193%** *(measured across 12 threads · 12s steady run)* | **0% background** *(closes cleanly to tray)* | 2–5% background Chromium |
| **Working-Set Control** | Trim idle process pages via `EmptyWorkingSet` (`Ctrl+K` / `Ctrl+Alt+Space`) without touching OS standby | Indexed SQLite history & non-blocking PE cache (`10 ms` UI switch latency across 165 apps) | Rarely exposed |

<details>
<summary><strong>Capability Matrix — OmniMeter vs. TrafficMonitor, GlassWire &amp; Windows Task Manager</strong></summary>

| Capability | OmniMeter `v2.8.1` | TrafficMonitor | GlassWire | Task Manager |
| :--- | :---: | :---: | :---: | :---: |
| **Install / Package Size** | `17.76 MB` setup / `23.07 MB` ZIP | ~`1.4–2 MB` ZIP | ~`115–120 MB` setup | OS built-in |
| **Direct2D Taskbar Pill + Hover Flyout + Live Tray Icon** | Yes *(12 themes, Separate chips)* | Taskbar skin widget | Mini graph viewer | Tray tooltip only |
| **Kernel ETW Per-App WAN vs. LAN Attribution** | **Yes** *(CGNAT/CIDR aware)* | Adapter totals | WFP packet log *(24h Free)* | Live total only |
| **Hookless 1% / 0.1% Low Gaming OSD** | **Yes** *(zero DLL injection)* | No | No | Xbox Game Bar |
| **Multitasking Screen Time + Privacy Pause + SRUM Import** | **Yes** *(local 21-table SQLite)* | No | No | Store app CPU only |
| **License** | **MIT Open Source** | **MIT Open Source** | Proprietary Freemium | Windows Proprietary |

See [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) for host methodology and [`docs/LAUNCH_KIT.md`](docs/LAUNCH_KIT.md) for release notes.

</details>

---

## Pill Studio & Themes

Preview and tune every pixel of the Desktop Pill and Gaming OSD **live inside Pill Studio (`Ctrl+6`)**. Every change syncs immediately across your taskbar pill, floating pills, and Gaming OSD — and profiles can be exported or imported as compact JSON.

<div align="center">
  <img src="assets/screenshots/pill-studio.png" alt="OmniMeter Pill Studio" width="880" />
</div>

<br />

- **Curated Presets & Operating Modes:** `Minimal Net` · `Dev Workstation` · `Gamer HUD` · `Battery Saver` plus adaptive sampling **Operating Modes** (`Eco` / `Balanced` / `Performance` / `Diagnostic`) and **Basic / Advanced** workspace density.
- **12 Built-In Themes + Custom Theme Studio:** `Obsidian Dither` · `CyberHud` · `Aurora Teal` · `Cobalt Dusk` · `Fluent Dark` · `Solar Amber` · `Crimson Noir` · `Forest Moss` · `Fluent Light` · `Glacier Mist` · `System (Auto OS Sync)` · `Custom Theme Studio` *(automatic WCAG AA legibility guardrails)*

---

## Command HUD & Telemetry Workbench

Hit `Ctrl+Alt+Space` globally from **any full-screen app or editor** for a Raycast-style Command HUD, or explore the complete Studio workbench:

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Live Monitor &amp; Custom Overview (<code>Ctrl+1</code>)</strong><br />
      <sub>Real-time 1 Hz speed waves, CPU/GPU thermals, customizable Overview widget order &amp; visibility, and missing-data coverage bands.</sub><br /><br />
      <img src="assets/screenshots/live-monitor.png" alt="OmniMeter Studio Live Monitor" />
    </td>
    <td width="50%" valign="top">
      <strong>Screen Time &amp; Privacy Controls (<code>Ctrl+8</code>)</strong><br />
      <sub>PC-aware <em>Focused</em>, <em>Visible Split</em>, <em>Background Work</em> &amp; <em>Minimized</em> state breakdown, <strong>Global Privacy Pause</strong>, exclusions &amp; Domain-Only / Private suppression, Focus timer, and category budgets.</sub><br /><br />
      <img src="assets/screenshots/screen-time.png" alt="Screen Time & Digital Wellbeing" />
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Usage History &amp; Range A/B Compare (<code>Ctrl+4</code>)</strong><br />
      <sub>21-table SQLite WAL store (Schema v5) with Range A vs. B period comparisons, chart zoom slices, hatched offline gap bands, per-SSID budgets, isolated SRUM import, encrypted <code>.ombak</code> backups (AES-256-GCM / DPAPI), custom DB path relocation &amp; cancellable exports.</sub><br /><br />
      <img src="assets/screenshots/usage-history.png" alt="Usage History & 30-Day Trends" />
    </td>
    <td width="50%" valign="top">
      <strong>System &amp; Hardware Health (<code>Ctrl+3</code>)</strong><br />
      <sub>Deterministic Bottleneck Advisor, telemetry pipeline coverage &amp; sensor quality diagnostics, multi-zone thermals (with RTD3 sleep awareness), Battery Wear History, and Chassis AC/BMS adaptation.</sub><br /><br />
      <img src="assets/screenshots/system-health.png" alt="System & Hardware Health" />
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Apps, Processes &amp; Services (<code>Ctrl+2</code>)</strong><br />
      <sub>Per-process ETW network &amp; Windows Process I/O attribution, grouped <strong>By App</strong> rollups across store/versioned apps, live Services control, and HKCU/HKLM Startup manager.</sub><br /><br />
      <img src="assets/screenshots/apps-processes.png" alt="Apps, Processes & Services" />
    </td>
    <td width="50%" valign="top">
      <strong>Network &amp; Ping Diagnostics (<code>Ctrl+5</code>)</strong><br />
      <sub>Dual IPv4/IPv6 monitoring, WAN vs LAN isolation, Gateway + WAN ICMP jitter, Wi-Fi PHY/RSSI/channel, interactive Traceroute &amp; timed DNS lookup, and active TCP/UDP sockets.</sub><br /><br />
      <img src="assets/screenshots/network-ping.png" alt="Network & Ping Diagnostics" />
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Simple Mode Overview (Clean Out-of-the-Box Default)</strong><br />
      <sub>Calm first-run workspace hiding advanced diagnostics &amp; clutter until you flip the single-click <code>Simple / Pro</code> toggle.</sub><br /><br />
      <img src="assets/screenshots/simple-overview.png" alt="OmniMeter Studio Simple Mode Overview" />
    </td>
    <td width="50%" valign="top">
      <strong>Day-1 OS SRUM Pre-Install Onboarding</strong><br />
      <sub>New installs immediately invite importing Windows' local SRUM baseline (<code>powercfg /srumutil</code>) while tagging it strictly separate from live ETW counters.</sub><br /><br />
      <img src="assets/screenshots/simple-day1-srum.png" alt="Day-1 Windows OS SRUM Baseline Onboarding Card" />
    </td>
  </tr>
</table>

---

## Live Website & Interactive Sandbox

Explore the companion web experience at [**omni-meter.vercel.app**](https://omni-meter.vercel.app):

- **Interactive Shader & Scroll Horizons** — Live Bayer 8×8 ordered dither, ASCII glyph matrix, and thermal contour canvas (`dithercn` + `asciicn` + `scrollshaders` inspired) reacting to pointer and scroll.
- **Interactive Taskbar Pill Sandbox** — Test Stacked, Inline Capsule, and Separate Pill geometries, Docked vs. Floating placement, 6 Direct2D themes, **Desktop AC vs. Laptop BMS** hardware switching, and click-to-preview real captures directly in your browser.
- **9-View Studio Atlas, Bento & Command HUD** — Inspect locked-height full-resolution screenshots across every Studio view, test simulated `Trim Working Sets` / `ETW WAN vs LAN` bento cards, and try interactive `Ctrl+K` HUD commands.
- **Interactive Docs, Changelog & Searchable Guide** — Browse [**`omni-meter.vercel.app/docs`**](https://omni-meter.vercel.app/docs), [**`omni-meter.vercel.app/changelog`**](https://omni-meter.vercel.app/changelog), or toggle **Simple / Technical** density right in the header; query JSON metadata at [`/api/release/latest`](https://omni-meter.vercel.app/api/release/latest).

## Install

Download either the **Inno Setup Installer** (**`OmniMeter-Setup-2.8.1.exe`**, `18,626,239 bytes`) or the zero-install **Portable ZIP** (**`OmniMeter-2.8.1-portable-x64.zip`**, `24,185,566 bytes`, with optional `portable.mode` marker for sibling `./OmniMeterData` storage) for `Windows 11 / 10 1809+ x64` from [**omni-meter.vercel.app/changelog**](https://omni-meter.vercel.app/changelog#download) or [**GitHub Releases (`v2.8.1`)**](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.8.1) *(includes `.sha256` sidecars and CycloneDX SBOM `sbom-rust.cdx.json`)*.

```text
Installer SHA-256: 09A904D6DACC49D9BF428838D39180C1CF188ADAABD6727E2DA312280534A8EF
Portable  SHA-256: 62CA88C22A6637F4C492044404C010E860D5AB7976CC6E6BF333154EA0C643BB
```

- Installs (or runs portably) the background telemetry agent (`omnimeter.exe`, with optional live **CPU Load / Network Bars** notification-area tray meters), GPU-accelerated desktop workbench (`omnimeter-studio.exe`), and optional Windows `LocalService` (`OmniMeterTelemetry`, PE-verified under `%ProgramFiles%\OmniMeter`) for **session-isolated** ETW per-app internet capture (`Service.v5.S<sid>`) and `EmptyWorkingSet` trims (OS process I/O is tracked separately from physical disk I/O).
- Launches cleanly in **Simple** density by default with **Day-1 OS SRUM baseline** onboarding on empty Day views, uncluttered cards, and expandable Preferences — plus one-click **Pro** toggle for WCAG contrast tools, metric thresholds, Gaming OSD 1 Hz benchmark recording, and diagnostic depth.
- Adapts cleanly to **both Desktop PCs and Laptops**: battery-less desktop systems automatically replace BMS battery health panels and chip pickers with Direct AC platform power metrics while preserving USB HID UPS detection.
- Includes **clean top titlebar chrome**, **quiet-by-default alerts**, **Global Privacy Pause**, **encrypted `.ombak` backups** (AES-256-GCM / Windows DPAPI) with automatic pre-restore safety snapshots, **custom database folder migration**, live **Searchable Preferences (`Ctrl+F`)**, and an in-app **`F1` / `Ctrl+9` Visual Guide** with a **9-step Interactive Product Tour**.
- Built-in update checks query `https://omni-meter.vercel.app/api/release/latest` first (with automatic GitHub Releases + `.sha256` sidecar fallback), alongside global unit preferences for `KB/s` vs `Mbps`, `GB` vs `GiB`, and `12h` vs `24h` time across the entire UI. Also includes reproducible manifests in [`packaging/winget/`](packaging/winget) and [`packaging/scoop/`](packaging/scoop).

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
    ETW["Kernel ETW (TcpIp · DXGI)"] --> SVC["omnimeter-service (LocalService ETW)"]
    SVC -->|"Shared Memory · Service.v5.S<sid>"| AGT["omnimeter-agent (Adaptive Sampler · Direct2D Overlays)"]
    HW["WDDM · NVML · ADL2 · RAPL · PDH · Wi-Fi · BMS"] --> AGT
    AGT -->|"WAL + .pending Journal"| DB[("SQLite TSDB v5 (21 Tables)")]
    AGT -->|"Shared Memory · Bus.v15"| STU["omnimeter-studio (GPUI Desktop UI + --hud)"]
    STU <-->|"Bounded Overlapped Pipe"| AGT
```

| Crate | Responsibility |
| :--- | :--- |
| [`omnimeter-ipc`](crates/omnimeter-ipc/) | Seqlock snapshot/ring readers + writer mutex (`Local\OmniMeter.Bus.v15`, session-isolated `Global\OmniMeter.Service.v5.S<session>`), bounded non-blocking named-pipe control & single-instance navigation |
| [`omnimeter-core`](crates/omnimeter-core/) | Atomic `config.json`, Deterministic Bottleneck Analyzer, Windows SRUM CSV importer, 12-category app/site taxonomy, unit/clock formatters & HTTPS updater |
| [`omnimeter-sensors`](crates/omnimeter-sensors/) | Direct Windows WDDM/DXGI/RAPL Energy Meter (with RTD3 sleep guards), NVMe/ACPI thermals, BMS battery advisor, multi-endpoint WASAPI audio & ICMP/DNS/Wi-Fi probes |
| [`omnimeter-storage`](crates/omnimeter-storage/) | Crash-safe 21-table SQLite TSDB (Schema v5: coverage, SRUM baseline & battery wear tables), `.pending/` journal replay, AES-256-GCM / DPAPI encrypted `.ombak` backups, pre-restore snapshots, custom DB relocation & cancellable formula-safe CSV/JSON exports |
| [`omnimeter-service`](crates/omnimeter-service/) | Hardened `LocalService` (`OmniMeterTelemetry`) with PE/WinVerifyTrust checks in `%ProgramFiles%\OmniMeter`, SID-scoped ACLs, CGNAT/CIDR LAN policy & `EmptyWorkingSet` trimming |
| [`omnimeter-agent`](crates/omnimeter-agent/) | Adaptive collector (`Eco`/`Balanced`/`Performance`/`Diagnostic`), multi-monitor `Shell_TrayWnd` taskbar pill + hover flyout + per-app profile switching, floating pills, Gaming OSD v2 (`1% Low FPS` + bottleneck badge), WinRT toast cards & global hotkeys |
| [`omnimeter-studio`](crates/omnimeter-studio/) | Interactive desktop workbench across 9 routes (customizable Overview widgets, Range A vs B History comparisons & Zoom, Searchable Preferences `Ctrl+F`, Global Privacy Pause, `F1` Visual Guide & 9-step Tour) + standalone `--hud`, adaptive scaling (`100%–225%`) & theme engine |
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
