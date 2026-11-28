# OmniMeter

Next-generation, all-in-one Windows 11 system & network telemetry utility built in Rust.

## Workspace Crates
- `omnimeter-ipc`: Pure `#[repr(C)]` POD shared memory (`Local\OmniMeter.Bus.v1`, `Global\OmniMeter.Service.v1`) + Named Pipe control (`\\.\pipe\OmniMeter.Control.v1`).
- `omnimeter-core`: Configuration (`%LOCALAPPDATA%\OmniMeter\config.json`), formatting, heat ramps, quotas, hot-reloadable i18n, and Windows Registry/AUMID identity.
- `omnimeter-sensors`: Network (`IF_TYPE_TUNNEL`, dual IPv4/IPv6 routes, ICMP Ping/Jitter, Wi-Fi), CPU (`NtQuerySystemInformation`), Memory (Commit, SMBIOS, Trimmer), GPU (DXGI + dynamic NVML), Storage (Drive space & NVMe/SSD temps), Power/Battery, and optional PawnIO bridge.
- `omnimeter-storage`: Indexed SQLite TSDB v2 (`telemetry.db`) with automatic non-destructive import from `%LOCALAPPDATA%\SpeedMeter\history.db`.
- `omnimeter-service`: Least-privilege `LocalService` (`OmniMeterTelemetry`) decoupled lock-free ETW collector (`OmniMeter-KernelTelemetry`).
- `omnimeter-agent`: Always-running Win32/Direct2D multi-monitor taskbar pill agent + click-through Gaming OSD + WinRT Toast notifier + `Alt+Space` global hotkey.
- `omnimeter-studio`: On-demand 120 FPS **GPUI Kit (`gpui-kit v0.11.0`)** Dashboard & **Raycast-style Command HUD** with Ordered Bayer 8×8 Dither textures and reactive spotlight effects.

## Version 1.1

Live Monitor shows download, upload and round-trip time above a full-width network chart. Choose a chart window from one minute to one hour. Gaps mark missing observations. Byte rates use KiB/s and MiB/s. Bit rates use decimal Kbps and Mbps. Internet-only traffic requires an active telemetry service.

The agent collects hardware readings on a worker thread and commits machine and application counters together. New minute records store sample counts and individual successful IPv4 ICMP replies. The one-hour view uses persisted minute volumes for older intervals. Earlier databases keep their recorded history. Internet-only charts leave older minutes blank when collection coverage is unknown.

In Preferences, **Back up history** creates a standalone SQLite snapshot. **Import missing days** reads an OmniMeter or SpeedMeter backup and retains days already present locally. New profiles keep the agent running after Studio closes.

On Windows, run `cargo test --locked --workspace` for the regression suite. Run `installer/build.ps1` with the Rust toolchain, Windows shader compiler and Inno Setup 6 available to build the release binaries and installer.
