# OmniMeter

Next-generation, all-in-one Windows 11 system & network telemetry utility built in Rust.

## Laptop hardware support

OmniMeter detects hardware when the agent starts on Windows 11 x64-compatible systems. The same installer serves different laptop brands.

| Reading | Provider selection |
| --- | --- |
| Graphics | Windows enumerates hardware adapters. Each driver's WDDM interface can supply temperature, memory clock and fan speed. Radeon ADL and NVIDIA NVML supply additional readings when the adapter can be identified. Windows GPU engine counters provide utilization when vendor utilization is unavailable. |
| CPU temperature & power | CPU package power reads Windows Energy Meter RAPL counters natively on Intel and AMD when exposed, falling back to AMD driver, optional PawnIO RAPL MSR, Intel Power Gadget, or LibreHardwareMonitor WMI. CPU package temperature uses AMD driver sensors, optional PawnIO (`IntelMSR`/`AMDFamily17`/`RyzenSMU`) or Intel Power Gadget runtimes, or an already-running LibreHardwareMonitor/OpenHardwareMonitor WMI provider. Studio names each source and reports Windows driver diagnostics when blocked. Firmware ACPI zones appear separately. |
| Battery | Windows supplies system charge and runtime. Full capacity, wear, voltage and cycles require a single identifiable battery endpoint with driver support. Battery changes trigger a refresh of the displayed pack information. |
| Memory and storage | Windows and SMBIOS supply capacities and memory configuration. Drive temperature depends on the drive and controller exposing the reading. |

## Workspace Crates
- `omnimeter-ipc`: Pure `#[repr(C)]` POD shared memory (`Local\OmniMeter.Bus.v1`, `Global\OmniMeter.Service.v1`) + Named Pipe control (`\\.\pipe\OmniMeter.Control.v1`), including incremental tail reads (`read_tail_if_changed`) and single-instance Studio navigation routing (`StudioNavRequest`).
- `omnimeter-core`: Configuration (`%LOCALAPPDATA%\OmniMeter\config.json`), formatting (`GB`/`GiB` decimal & binary units), heat ramps, quotas, Pill Profile JSON import/export, hot-reloadable i18n, and Windows Registry/AUMID identity.
- `omnimeter-sensors`: Network (`IF_TYPE_TUNNEL`, dual IPv4/IPv6 routes, ICMP Ping/Jitter + Traceroute, timed DNS resolution, Wi-Fi PHY/band/channel telemetry), CPU (`NtQuerySystemInformation`), Memory (Commit, Standby, SMBIOS), GPU (DXGI, WDDM, NVML, ADL, 3D/Copy/Encode/Decode engines), storage (temperature, active %, latency, wear %, bus type), power, battery longevity analyzer, and Windows Startup Run-key control.
- `omnimeter-storage`: Indexed SQLite TSDB v2 (`telemetry.db`) with transactional journaling, alert timeline storage (`alert_events`), per-hour and 30-day per-app analytics, scoped CSV exports.
- `omnimeter-service`: Least-privilege `LocalService` (`OmniMeterTelemetry`) decoupled lock-free ETW collector (`OmniMeter-KernelTelemetry`) tracking per-PID network, disk, and DXGI Present frame timing.
- `omnimeter-agent`: Always-running Win32/Direct2D multi-monitor taskbar & floating pill agent + click-through Gaming OSD v2 + WinRT Toast notifier + configurable global Command Palette & Gaming OSD shortcuts.
- `omnimeter-studio`: Modular GPUI Kit (`gpui-kit v0.11.0`) Command Center (`Live Monitor`, `Apps & Processes`, `System & Health`, `Usage History`, `Network & Ping`, `Pill Studio`, `Preferences`) & Raycast-style HUD with async shell icons (`512`-entry LRU).

## Version 1.1

Live Monitor shows download, upload and round-trip time above a full-width network chart. Choose a chart window from one minute to one hour. Gaps mark missing observations. Byte rates use KiB/s and MiB/s. Bit rates use decimal Kbps and Mbps. Internet-only traffic requires an active telemetry service.

The agent collects hardware readings on a worker thread and commits machine and application counters together. New minute records store sample counts and individual successful IPv4 ICMP replies. The one-hour view uses persisted minute volumes for older intervals. Earlier databases keep their recorded history. Internet-only charts leave older minutes blank when collection coverage is unknown.

In Preferences, **Back up history** creates a standalone SQLite snapshot. **Import missing days** reads an OmniMeter backup and retains days already present locally. New profiles keep the agent running after Studio closes.

On Windows, run `cargo test --locked --workspace` for the regression suite. Run `installer/build.ps1` with the Rust toolchain, Windows shader compiler and Inno Setup 6 available to build the release binaries and installer.

## Version 1.2

Shared-memory payloads use OS mutexes and versioned mappings. Upgrade the agent, Studio and telemetry service together. A reader commits its snapshot only after a complete successful copy.

CPU and GPU temperature labels identify the actual sensor scope. ACPI readings are shown as thermal zones. The hardware page shows collection ages for CPU/GPU and disk temperatures. Failed CPU, RAM and disk reads are unavailable. The current CPU provider supports AMD driver telemetry on an unambiguously matched adapter. The unfinished PawnIO switch has been removed from Preferences. Additional CPU sensor providers remain unavailable.

Live charts preserve missing observations. ICMP statistics count each distinct probe attempt for the selected target. Process CPU and path caches use PID plus process creation time.

History writes are staged in the database-adjacent .pending directory and replayed transactionally with receipts. Keep that directory alongside the database when recovering interrupted writes. The writer retries failures and reports pending writes in Studio. If the filesystem itself cannot accept a journal, RAM buffering is bounded and collection applies backpressure. An unavailable disk cannot provide durable persistence until access or free space is restored.

## Version 1.3

A malformed pending-history record is preserved with an .invalid extension. Studio shows a persistent recovery message while valid records continue to save. Previously committed records are identified by their transaction receipt before decoding, and receipt retention follows minute-history retention after pending replay.

Battery metadata is tied to the Windows battery tag and device path. Removing, replacing or failing to read a battery invalidates cached capacities and cycle counts.

Network diagnostics shows the number of matching TCPv4 connections and can load additional batches of 64. App and process entries in the command HUD use the speed units selected in Preferences, including inspector views.

## Version 1.4

Studio, floating HUD, tray commands and pill dragging merge their edited fields with the latest settings under a per-profile OS lock. Changing one surface preserves unrelated edits from another surface. Writes use distinct temporary files.

Unit changes update the process table immediately. Live and history scope changes refresh their own dependent views. The floating HUD applies theme changes made in Studio. Palette actions show agent errors, preserve save failures, and can open Studio directly when the agent is unavailable. OSD command replies acknowledge the persisted setting. Repeated pill and floating-HUD navigation requests reuse the existing Studio window for that profile.

The integration checks cover units, inline/stacked layout, unified/separate pills, chip order, font and size, arrows, sparklines, temperature visibility, floating/taskbar placement, offsets, positions, theme, animation, tray visibility, background lifecycle, WAN scope, quotas, alerts and retention at their configuration/consumer boundaries. Multi-monitor placement, global-shortcut conflicts, privileged service management and hardware-dependent sensors require their corresponding Windows environment.

## Version 1.5 – 1.8

- **Taskbar pill & Pill Studio:** Docked mode measures the full pill group against free taskbar intervals and temporarily hides when crowded. Added Pill Appearance (Rounded rectangle, Capsule, Custom radius, Spacing presets, Floating opacity/border/shadow, Preview backdrop toggle), Always-on-top controls across Pill Studio and tray/pill menus, and smooth rate animations (`anim::Track`).
- **Telemetry accuracy & local history:** Fixed ETW per-app rates to use service capture intervals, aligned hourly app buckets to local midnight, matched Ping graph/loss/jitter to one consistent attempt window, and updated Usage History **Top apps** (up to 20 apps) to measure share against total captured application traffic.
- **Cross-hardware detection (1.8.0):** Added Windows WDDM (`D3DKMTQueryAdapterInfo`) GPU fallback, per-adapter multi-GPU AMD/NVIDIA/Intel matching, battery replacement/tag invalidation, and optional `LibreHardwareMonitor` WMI CPU package temperature fallback.
- **Studio UX & reliability:** Smoothly animated collapsible sidebar with locked tab positions and collapsed icon backgrounds, unified `1100px` page max-width, 12-hour X-axis timestamps with 1 Hz timer phase-drift continuity, offline static hardware specs banner, and one-click Install/Start ETW service recovery in **Apps & Processes** and **Usage History**. `installer/build.ps1` runs strict `cargo clippy` (`-D warnings`) and workspace tests before packaging.

## Version 2.0.0 – 2.0.4

- **Consistent GB / GiB & Speed Units Everywhere:** Switching between decimal `GB` (`1000³` — `KB/s`, `MB/s`, `GB`) and binary `GiB` (`1024³` — `KiB/s`, `MiB/s`, `GiB`) or `Bits (Mbps)` applies uniformly across Studio charts, process tables, sidebar telemetry, floating/docked pills, Gaming OSD, and Command Palette (`Ctrl+K` / `--hud`).
- **Live Monitor Interactive Scrubbing & Telemetry:** Drag across either the Network or Compute chart to zoom into custom time windows, inspect samples via synchronized dual-chart crosshairs, view Standby RAM (PDH Standby Cache counters) alongside Available Memory, and inspect logical core & volume overflow summaries.
- **Apps, Services & Windows Startup Manager:** Multi-token search (`name path pid`), inline CPU/Net mini sparklines and multi-instance switchers for selected processes, async process termination & Windows service controls, DOS-device path normalization for **App today ↓ / ↑** totals, preserved resized column widths across tabs, and a dedicated **Startup** manager (`HKCU` / `HKLM` Run keys).
- **System & Health Deep Telemetry:** Live GPU Copy/Encode/Decode engines, VRAM/shared memory, core/memory clocks, power, fan RPM & hotspot temperature; storage drive bus type, throughput, active %, latency & SSD wear %; smoothed Battery drain & time-to-80% / time-to-empty estimates; aligned 2×2 device/compute/GPU/storage spec sheets.
- **Usage History Analytics & Scoped Exports:** Switch chart metrics (`Traffic`, `Compute`, `Temp`, `Peak Speed`) with independent non-stacked scales for CPU/GPU peak, thermal peak, and peak speeds; click Day hour bars (DST-safe) to filter **Top apps** to that specific hour; drill into 30-day per-app traffic & disk trends; and export period-scoped traffic or app CSV reports via native Windows Save dialogs.
- **Network & Ping Diagnostics:** Dual Gateway vs WAN RTT comparison (`ping_gateway`), Wi-Fi band/channel/PHY/TX link speed details, interactive **Path Traceroute** and timed **DNS Lookup**, IPv4/IPv6 + `UDPv6` socket filters, and `All Interfaces` adapter aggregation.
- **Pill Studio, Gaming OSD v2 & Studio Polish:** Curated Pill Profile Presets + JSON import/export, 1:1 pill (fixed shadow padding) & Gaming OSD v2 (`Present/s`) live previews, configurable Command Palette sizes (`Compact`, `Classic`, `Custom`), configurable Gaming OSD hotkey (`Ctrl+Alt+O`, `Ctrl+Shift+O`, `Off`), DXGI `Present/s` frame timing, animated toast/panel transitions, `Telemetry diagnostics` & `Version & service status` panel in **Preferences → Maintenance**, and an auditable Alert Event Timeline in **Preferences → Monitoring**.
- **Power, Multi-DPI & Installer Polish:** Adaptive background polling on Battery Saver, Condvar-driven auto-hide taskbar layout watcher (`WM_APP_TASKBAR_LAYOUT`), `WM_DPICHANGED` scaling, per-monitor fullscreen pill auto-hide, single-elevation Inno Setup service upgrades, and optional Authenticode signing flags + `signtool verify /pa` checks in [installer/build.ps1](installer/build.ps1) (`-SignThumbprint`, `-PfxPath`, `-TimestampUrl`).

## Version 2.1 (Digital Wellbeing Rules, Category Budgets & Automation)

- **Expanded Desktop Taxonomy & Rule Engine:** Built-in classification & friendly naming for additional Windows desktop tools (`UniGetUI`, `Wallpaper Engine`, `Lumo Sync Music Player`, `NectarLink`, `Helium`, `LocalSend`, `Anytype`, `Proton Pass`, `KMPlayer`, etc.) plus executable-basename and domain-pattern matching for custom overrides and limits.
- **In-Studio Rules & Category Budgets:** Interactive **Rules & Budgets** panel in **Screen Time** (`Screen Time → Rules & Budgets`) for adding, editing, and removing custom app/site category rules, setting per-category daily budgets with soft toast reminders (at 80% and 100%) and optional nudge/auto-minimize actions logged to the **Alert Event Timeline**, and viewing budget progress directly on **Category Mix** rows.
- **Scheduled Maintenance & GitHub Update Checker:** Configurable scheduled automatic SQLite backups (with rolling retention and SQLite integrity verification), scheduled CSV/JSON report bundles, and a WinHTTP GitHub Releases update checker (respecting `auto_update` and customizable `owner/repo` slug) in **Preferences → Maintenance**.

## Build & Code Signing

```powershell
# Run strict Clippy (-D warnings), workspace tests, release build, and Inno Setup packaging:
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1

# Package with Authenticode signing (certificate thumbprint or PFX + RFC 3161 timestamp):
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -SignThumbprint "<CERT_SHA1>"
# Or via PFX:
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -PfxPath "path\to\cert.pfx" -PfxPassword "<PASS>"
```
