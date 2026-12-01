# OmniMeter

Next-generation, all-in-one Windows 11 system & network telemetry utility built in Rust.

## Laptop hardware support

OmniMeter detects hardware when the agent starts on Windows 11 x64-compatible systems. The same installer serves different laptop brands.

| Reading | Provider selection |
| --- | --- |
| Graphics | Windows enumerates hardware adapters. Each driver's WDDM interface can supply temperature, memory clock and fan speed. Radeon ADL and NVIDIA NVML supply additional readings when the adapter can be identified. Windows GPU engine counters provide utilization when vendor utilization is unavailable. |
| CPU temperature | An AMD driver CPU sensor takes priority. An already-running LibreHardwareMonitor WMI provider can supply an Intel package or AMD Tctl/Tdie reading. Studio names the source. Firmware thermal zones appear separately. |
| Battery | Windows supplies system charge and runtime. Full capacity, wear, voltage and cycles require a single identifiable battery endpoint with driver support. Battery changes trigger a refresh of the displayed pack information. |
| Memory and storage | Windows and SMBIOS supply capacities and memory configuration. Drive temperature depends on the drive and controller exposing the reading. |

## Workspace Crates
- `omnimeter-ipc`: Pure `#[repr(C)]` POD shared memory (`Local\OmniMeter.Bus.v1`, `Global\OmniMeter.Service.v1`) + Named Pipe control (`\\.\pipe\OmniMeter.Control.v1`).
- `omnimeter-core`: Configuration (`%LOCALAPPDATA%\OmniMeter\config.json`), formatting, heat ramps, quotas, hot-reloadable i18n, and Windows Registry/AUMID identity.
- `omnimeter-sensors`: Network (`IF_TYPE_TUNNEL`, dual IPv4/IPv6 routes, ICMP Ping/Jitter, Wi-Fi), CPU (`NtQuerySystemInformation`), Memory (Commit, SMBIOS, Trimmer), GPU (DXGI, WDDM, NVML and ADL), storage, power, battery and optional CPU package monitoring.
- `omnimeter-storage`: Indexed SQLite TSDB v2 (`telemetry.db`) with automatic non-destructive import from `%LOCALAPPDATA%\SpeedMeter\history.db`.
- `omnimeter-service`: Least-privilege `LocalService` (`OmniMeterTelemetry`) decoupled lock-free ETW collector (`OmniMeter-KernelTelemetry`).
- `omnimeter-agent`: Always-running Win32/Direct2D multi-monitor taskbar pill agent + click-through Gaming OSD + WinRT Toast notifier + configurable global palette shortcut (default `Ctrl+Alt+Space`).
- `omnimeter-studio`: On-demand 120 FPS **GPUI Kit (`gpui-kit v0.11.0`)** Dashboard & **Raycast-style Command HUD** with Ordered Bayer 8×8 Dither textures and reactive spotlight effects.

## Version 1.1

Live Monitor shows download, upload and round-trip time above a full-width network chart. Choose a chart window from one minute to one hour. Gaps mark missing observations. Byte rates use KiB/s and MiB/s. Bit rates use decimal Kbps and Mbps. Internet-only traffic requires an active telemetry service.

The agent collects hardware readings on a worker thread and commits machine and application counters together. New minute records store sample counts and individual successful IPv4 ICMP replies. The one-hour view uses persisted minute volumes for older intervals. Earlier databases keep their recorded history. Internet-only charts leave older minutes blank when collection coverage is unknown.

In Preferences, **Back up history** creates a standalone SQLite snapshot. **Import missing days** reads an OmniMeter or SpeedMeter backup and retains days already present locally. New profiles keep the agent running after Studio closes.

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
