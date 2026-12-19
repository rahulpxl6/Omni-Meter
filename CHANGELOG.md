# Changelog

All notable changes to **OmniMeter** are documented in this file.

## [v2.8.4] — Schema v5 → v6 Migration Hotfix for Pending History Writes (`2026-12-19`)

- Installer: `OmniMeter-Setup-2.8.4.exe` (`18,628,629 bytes`, SHA-256 `E909164FCF25B05A915BB50E91DE83B785AEBFD977B5ACE661CB0E5E20BD0932`)
- Portable ZIP: `OmniMeter-2.8.4-portable-x64.zip` (`24,205,545 bytes`, SHA-256 `9CE163492D3B43699454D06AD3BBA787C571934C68C9A1DF9988F5E237ED5A3E`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **SQLite Upgrade Hotfix (`omnimeter-storage`):**
  - Bumped `CURRENT_SCHEMA_VERSION` from `5` to `6` so existing `v2.8.2` (and earlier) databases upgrading to `v2.8.3+` automatically run `ALTER TABLE battery_day ADD COLUMN discharge_samples INTEGER NOT NULL DEFAULT 0` instead of returning early and queuing writes in `telemetry.pending`.
  - Added one-time `battery_discharge_samples_v6` backfill (`CASE WHEN avg_discharge_w > 0 THEN samples ELSE 0 END`) so legacy non-zero discharge averages retain their weight when new AC/discharging samples arrive.
  - Added regression test `upgrades_schema_v5_battery_day_and_preserves_discharge_average`. Pending `.pending` journal records created under `v2.8.3` automatically drain on first launch with zero data loss.

---

## [v2.8.3] — Full Data-Accuracy & Rollup Integrity Audit (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.8.3.exe` (`18,630,800 bytes`, SHA-256 `D82BC0DC4614A8D72D681BFB34265A8734B9ECD2D2CEB02A76D9EB8494F55BDB`)
- Portable ZIP: `OmniMeter-2.8.3-portable-x64.zip` (`24,197,334 bytes`, SHA-256 `36CBEB0482CA4F06AF338A70092EBBB927822D30F4A27AA51FBA261208657435`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **Zero-Masking, Validity Bitmasks & Sensor Honesty (`omnimeter-core`, `omnimeter-ipc`, `omnimeter-sensors`, `omnimeter-agent`):**
  - Strictly gated `cpu_power_metric`, `gpu_temp_metric`, `gpu_power_metric`, and `cpu_temperature_diagnostic` on `valid_mask` (never inferring validity from `> 0.0` or substituting `SensorSource::Dxgi` for GPU temp/power).
  - Removed hardcoded fallbacks across specs/sensors: `DisplayConfig` bpc returns `0` when unknown (shown as `— bit`), `active_power_plan` returns `"Unknown"` on failure, OEM charge limits only confirm explicit registry percentages (no hardcoded `80%`), missing ATA wear defaults to `NaN` (removed `0xE9`), `cpu_power.rs` no longer substitutes PP0 core power for missing package power, `cpu.rs` emits `NaN` for invalid per-core load/clock, `gpu.rs` preserves valid `core_mhz` and returns `u64::MAX` on DXGI shared-VRAM query failure, `network.rs` supports virtual adapters in `Connection::All` when no physical NIC is up, and `processes.rs` queries real OS page size via `GetPerformanceInfo`.
  - Fixed `srum.rs` timestamp column matching (exact header match avoids `"FaceTime"`), mJ-to-mWh conversion, and unparseable-timestamp row skipping; fixed `format.rs` rollover at `>= 999.5` and `"-0%"` suppression; fixed `pill_layout.rs` CPU clamping, RAM `"G"`/`"Gi"` units, and `"—"` invalid state; fixed `health.rs` finite guards, commit-limit omission when `0`, and `FLAG_ETW_INCOMPLETE` collector checks.
  - Fixed `telemetry.rs` outage tracking (`first_miss_ts`, `>= 3` miss gate, real `loss_pct`), `sampling.rs` LHM observation timestamp age (`pkg_at`), `hw.power_at` expiry clearing, `wan_opt` `NaN` propagation, `VALID_PING` gating for jitter/loss, `apps.rs` primary-swapchain stutter delta and finite disk I/O merge, `scene.rs` `NaN`-safe top-app ranking, and `render.rs` OSD/flyout `"—"` states.
- **ETW Flow & Process Sweep Integrity (`omnimeter-service`):**
  - Decoupled `sweep_checked` from `learn_names()` so `sweep_dead_procs()` is never starved; separated `Present` `flow_luid` (`swapchain | (1u64 << 63)`) from unresolved network `luid == 0`; retained `luid == 0` in `adapter_internet` even when non-zero adapters exist.
- **SQLite Rollup & Coverage Fixes (`omnimeter-storage`):**
  - Added `battery_day.discharge_samples` column and migration so `avg_discharge_w` averages only discharging samples instead of diluting with `0.0 W` AC samples.
  - Fixed `minute` legacy migration fallback (`coverage_secs = 0` instead of `60`), `write_minute_rows` weighted `loss_pct` and `dns_avg_ms` merges, `metered_secs` using actual `sample_count`, `months_of_year`/`years_summary` never mixing `active_days` into `coverage_minutes`, `hours_of_day` finite non-negative guards, `backup.rs` setting `longest_streak_secs = 0` instead of `MAX(active_secs)`, and `wellbeing.rs` avoiding double-counting when `key == file`.
- **Studio Display Honesty & `NaN` Safety (`omnimeter-studio`):**
  - Labeled Gaming OSD preview as `"sample preview"` when no game is emitting live FPS, stopped fabricating `Focus` `3h 42m` when disconnected, and kept live frametime sparkline clean when live FPS exists without samples.
  - Fixed `diagnostics.rs` unmeasured DNS/loss points (`f64::NAN` gaps instead of `0.0`), `charts.rs` `NaN` guards in `StackedTrafficChart` tooltip and `format_axis_bytes_with_unit`, `overview.rs` finite per-core/peak calculations and `VALID_DISK_IO`/`VALID_BATTERY_POWER` guards, `hardware.rs` `bpc == 0`, `MiB`/`KiB` cache units, `~` ETA prefix, `fresh` guards on paging/GPU power, and `bat_q` on desktop AC, `loaders.rs` `BEGIN`/`COMMIT` snapshot consistency and `logical_date` rollover in `today_app_focus_map`, `history.rs` `"Previous week"` and `"New"` delta phrasing, and `activity.rs` RAM KPI subtitle.

---

## [v2.8.2] — Active GPU Tie-Break, Stable AC Power KPI & Clean Ping Loss Baseline (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.8.2.exe` (`18,630,453 bytes`, SHA-256 `0B06F8A338283D671FEEE2829B30BC5AB6EEDFE6D70E059C868E5E100F41A6B2`)
- Portable ZIP: `OmniMeter-2.8.2-portable-x64.zip` (`24,188,075 bytes`, SHA-256 `AF9CA4C824DE10D4A270527E06FD4A8F0E3B07171FB33530C5F7AC248AB865B0`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **Active GPU VRAM Selection Tie-Break (`omnimeter-sensors`):**
  - Updated `select_gpu` to break total-VRAM and active-load ties using active `vram_used_bytes` and lowest adapter index so primary display GPUs (`402 MB`) are never displaced by Virtual Display Driver LUID clones (`~10 MB`).
- **Stable `PACKAGE POWER (AC)` Card (`omnimeter-studio`):**
  - Widened `is_ac_battery_idle` trickle tolerance from `< 0.05 W` to `< 0.8 W` on AC (`battery_charging == 0`), stopping minor EC trickle fluctuations (`-0.2 W` / `-0.3 W`) from flipping the 4th Hardware KPI card back and forth with `BATTERY POWER`.
- **Clean Ping Loss Warmup & Sleep Reset (`omnimeter-sensors`, `omnimeter-core`):**
  - Added `record_ping_attempt` so unsent DNS-pending ticks, `<4` probe warmup windows, and stale pre-sleep samples (`>30s` gap) do not trigger false `80%` startup packet-loss advisories, and guarded `check_network` against formatting `NaN` jitter values.

---

## [v2.8.1] — Multi-GPU / Virtual Display Sensor Resilience, LHM GPU/Board Fallback & Dual-Module AMD PawnIO (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.8.1.exe` (`18,626,239 bytes`, SHA-256 `09A904D6DACC49D9BF428838D39180C1CF188ADAABD6727E2DA312280534A8EF`)
- Portable ZIP: `OmniMeter-2.8.1-portable-x64.zip` (`24,185,566 bytes`, SHA-256 `62CA88C22A6637F4C492044404C010E860D5AB7976CC6E6BF333154EA0C643BB`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **AMD ADL Virtual Display Resilience (`omnimeter-sensors`):**
  - Fixed `AdlApi::query` (`match_adl_adapters`) dropping physical AMD APU/GPU telemetry whenever a Windows Virtual Display Driver (IddCx / Parsec / Sunshine / DeskBox) registers a second DXGI adapter sharing the same GPU name (`AMD Radeon(TM) Graphics`). Restores CPU package temperature, SoC temperature, ASIC power, and GPU VRAM/core clocks across all matching DXGI LUIDs.
- **Expanded LibreHardwareMonitor / OpenHardwareMonitor WMI Coverage (`omnimeter-sensors`, `omnimeter-agent`):**
  - Priority-ranked CPU package/die temperature discovery (`CPU Package` / `Core (Tctl/Tdie)` -> `CCD1 (Tdie)` / `CPU Die (average)` / `Core Max` fallbacks), motherboard/chipset/VRM fallback (`board_temp_c`) when Windows ACPI thermal zones are absent, and `LhmGpuReading` fallbacks for missing Intel Iris Xe / UHD / Arc, NVIDIA, and AMD GPU temperatures, clocks, power, and fan RPMs without waking sleeping hybrid dGPUs.
- **Dual-Module AMD PawnIO & Trusted Discovery (`omnimeter-sensors`):**
  - Decoupled verified `smn_handle` (`RyzenSMU.bin` / `AMDFamily17.bin`) from `msr_handle` (`AMDFamily17.bin` / `AMDFamily15.bin` / `AMDFamily10.bin`) so having both `.bin` files installed on AMD no longer masks SMN temperature reads, and expanded trusted `Program Files` PawnIO/HWiNFO/LHM/FanControl lookup paths.

---

## [v2.8.0] — Direct In-Taskbar Free-Space Pill Dragging (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.8.0.exe` (`18,606,704 bytes`, SHA-256 `828981838353624BBBA6E13E7DD376B2D73FD51B88F8722670BB6D33C49A551C`)
- Portable ZIP: `OmniMeter-2.8.0-portable-x64.zip` (`24,157,048 bytes`, SHA-256 `71A38A067DF6ABFD947F7B8EF4313B3F16B2164A2B4B0D5F55EF5A880D25BA7E`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **In-Taskbar Horizontal Free-Space Drag (`omnimeter-agent`, `omnimeter-core`, `omnimeter-studio`):**
  - Enabled direct **press-and-drag horizontal repositioning** for docked taskbar pills by default (no modifier keys or drag handles; normal single-click, double-click, and hover flyout remain untouched).
  - Dragging slides unified pills or contiguous Separate Micro-Pill groups horizontally inside valid empty taskbar intervals (`TaskbarInfo::free_slots` + `nearest_free_x`), locking vertical position to the taskbar band and cleanly hopping across centered taskbar app icons without overlapping any icons or the system tray.
  - Persists edge-anchored `(Placement::TaskbarLeft | TaskbarRight, offset)` automatically into `config.json` with live telemetry continuity (zero counter or sampler baseline resets) and widens Pill Studio offset controls (`-400..=2400 px` + quick `Reset`).
  - Added optional **Lock taskbar pill position** (`Config::taskbar_lock_position`, default `false`) in Pill Studio and the right-click taskbar/tray menu.

---

## [v2.7.1] — Fix GitHub CI MSVC Common-Controls v6 Manifest & Resource Embedding (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.7.1.exe` (`18,617,651 bytes`, SHA-256 `BF10750C05B0229A76968C338EAF9F1291391929F862CCBABC75D65C05DB34BB`)
- Portable ZIP: `OmniMeter-2.7.1-portable-x64.zip` (`24,154,617 bytes`, SHA-256 `8920D675DA36D57A682788F6D8E3FAA524A984580DB15723A2137E224570CF93`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **Windows Release Packaging & MSVC Build Fix (`omnimeter-agent`, `omnimeter-studio`, `omnimeter-service`, `.github/workflows`):**
  - Fixed `build.rs` across all three executables (`omnimeter.exe`, `omnimeter-studio.exe`, `omnimeter-service.exe`) so `x86_64-pc-windows-msvc` CI builds locate the Windows SDK `rc.exe` reliably (fixing the `--version` probe bug and scanning `Windows Kits\10\bin\*\x64\rc.exe`), pass `/MANIFEST:NO` to avoid MSVC default manifest collisions, embed the stamped **Common-Controls v6** (`6.0.0.0`) + PerMonitorV2 application manifest + `app.ico` + `VERSIONINFO`, and fail fast instead of silently shipping unmanifested binaries.
  - Resolves startup `Entry Point Not Found` errors (`LoadIconMetric` in `omnimeter.exe` and `TaskDialogIndirect` in `omnimeter-studio.exe`) on GitHub-built installer and portable releases.
  - Added automated PE manifest + `VERSIONINFO` binary verification gates to both `installer/build.ps1` and `.github/workflows/ci.yml` (plus adding Windows SDK tools to `GITHUB_PATH` in `ci.yml` and `release.yml`).

---

## [v2.7.0] — Instant Usage History Navigation, Non-Blocking Studio UI & Indexed Storage (`2026-12-18`)

- Installer: `OmniMeter-Setup-2.7.0.exe` (`18,532,176 bytes`, SHA-256 `9F9B98D7A1956D24C4DEBC40492A7F7BD6CC306B483DC2705990587A7F9EDC96`)
- Portable ZIP: `OmniMeter-2.7.0-portable-x64.zip` (`24,030,822 bytes`, SHA-256 `80162CD05943AC7B2090A86663549D3326A4C26BEE5A35563748153CE7B65FE2`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **Non-Blocking Studio UI & Instant Usage History Navigation (`omnimeter-core`, `omnimeter-studio`):**
  - Eliminated the first-switch UI freeze when opening Usage History, Screen Time, or Hardware by removing synchronous Win32 `GetFileVersionInfoW` PE metadata reads and NT device-path lookups from GPUI render paths.
  - Added a bounded 4,096-entry FIFO `PeNameCache`, non-blocking render lookups (`try_cached_pe_friendly_app_name`, `friendly_app_name_nonblocking`, `app_history_identity_nonblocking`), and off-thread batch pre-warming (`warm_pe_friendly_app_names`, `warm_unseen_app_names_async`) inside async database loaders.
  - Cached merged Usage History app and category aggregates via `HistoryViewCache`, pre-resolved app history identities off the hot render path, moved loaded-icon drain checks to once per render (`set_running_paths` change detection), and added bounded 50-row list pagination (`+100` / `All`) across Usage History and Screen Time Apps/Contexts lists.
  - Throttled `ThemePreset::System` registry polling, removed a duplicate `restore_modal` Tab keydown handler in `shell.rs`, and moved `tsdb::db_stats` out of the 2-second live poll loop into Settings maintenance refresh (`refresh_maintenance_meta_async`) and diagnostics exports.
- **Indexed Historical Queries & Log Isolation (`omnimeter-storage`):**
  - Added the `idx_minute_samples_day` SQLite index, bounded `try_days_of_month` minute/sample scans to the active month range, and replaced correlated subqueries in `months_of_year` and `years_summary` with single grouped joins.
  - Reused the existing read-only SQLite connection for today's focus-delta lookup (`today_app_focus_map_from_conn`) and isolated storage writer diagnostics so automated tests never pollute `%LOCALAPPDATA%\OmniMeter\omnimeter.log`.

---

## [v2.6.0] — Deep Codebase Audit Hardening, Studio Async Polish & Accessibility (`2026-12-17`)

- Installer: `OmniMeter-Setup-2.6.0.exe` (`18,478,060 bytes`, SHA-256 `7939ABA975132DBA17B709FDBD22D44AF8C5EAAB3FFA9B1BD9608534AF2491E8`)
- Portable ZIP: `OmniMeter-2.6.0-portable-x64.zip` (`23,979,107 bytes`, SHA-256 `C7EEEDB1C5D44EFB820CB2237C98758FC3C447E03DA351FF484BC6BBC397C411`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **IPC, Service & Kernel Telemetry Accuracy (`omnimeter-ipc`, `omnimeter-service`, `omnimeter-agent`):**
  - Anchored `TelemetrySample::sensor_age` to monotonic clock deltas (`monotonic_ms`) so NTP wall-clock shifts no longer skew sensor age displays.
  - Added `FLAG_ETW_INCOMPLETE` (`valid_mask`) + interval drop delta tracking (`AppTracker::reset_baselines`, `prev_events_lost`) so kernel ETW ring drops are surfaced explicitly per interval in Apps & Processes and System & Health.
  - Expanded named pipe control listener headroom (`9` max instances across `8` concurrent workers) and added full `QUERY_SERVICE_CONFIGW` + `SERVICE_DESCRIPTIONW` transactional config snapshot & restore on `OmniMeterTelemetry` upgrade failures (`scm.rs`).
- **Sensor Purity & Hardware Compatibility (`omnimeter-sensors`):**
  - Standardized unavailable/stale `ThermalReading`, `PowerReading`, `LiveGpu`, and `LiveDisk` floats (`soc_temp_c`, `board_temp_c`, `nvme_max_temp_c`, `voltage_v`, `gpu.temp_c`, `gpu.hotspot_c`, `gpu.power_w`, `disk.active_pct`, `disk.latency_ms`, `disk.wear_pct`) to `NaN` with `.is_finite()` comparisons instead of `0.0`.
  - Distinguished `PawnIoDeviceState::ModulesLoadedNoReading` (`DIAG_NONE`) from missing PawnIO driver modules, picked the lowest populated DIMM clock on mixed SMBIOS Type 17 configurations, guarded display pixel sorting with `saturating_mul`, and verified SCManager post-timeout state on elevated service actions.
- **Studio Responsiveness, Memory & Accessibility (`omnimeter-studio`):**
  - Shaved cold startup down to **`641 ms`** (`23.43 MB` agent private RAM / `0.16%` idle CPU) by moving adapter/SMBIOS discovery and Visual Guide PNG decoding off the UI thread, moving HUD config polling & Settings folder creation to background workers, gating offscreen frame scheduling on `is_ui_visible()`, and honoring `effective_animations()` (Reduce Motion / Eco) everywhere.
  - Persisted `Apps & Processes` column visibility masks and custom column widths in `Config`, trimmed off-page transient buffers on navigation, preserved last-cached hardware readings when the agent is stopped behind an explicit stale banner, added Bedtime `-1h` steppers & traffic quota caps, enabled per-IP rDNS pending states with partial LRU eviction, fixed `open_activity_sorted` search resets, modal `Tab` trapping + `Escape` cleanup, and ARIA/keyboard focus support on tour dots, Screen Time bars, and Battery Health charts.

---

## [v2.5.0] — Live Tray Meters, Day-1 SRUM Onboarding, Portable x64 & Drill-Down Polish (`2026-12-17`)

- Installer: `OmniMeter-Setup-2.5.0.exe` (`17,964,632 bytes`, SHA-256 `85428D716C68A01BAF092862B55C66078F1D9ACF47C12B776E8A4D56A104A9AA`)
- Portable ZIP: `OmniMeter-2.5.0-portable-x64.zip` (`23,406,389 bytes`, SHA-256 `BE5061FC54311B0ACC2EEDFD4EB9EEAABF3F63D606DE3B27ADB72D1C82EDB721`) *(published alongside `.sha256` sidecars and CycloneDX `sbom-rust.cdx.json`)*
- **Zero-Install Portable x64 Build & Optional Sibling Data Mode:** Added `OmniMeter-2.5.0-portable-x64.zip` with optional `portable.mode` marker (`<exe_dir>\OmniMeterData`) alongside the Inno Setup installer, Scoop portable manifest, Winget manifests, `.sha256` sidecar updater fallback, and Authenticode/SignPath CI hooks.
- **Live System Tray Meter Icon (`TrayIconMode`):** Switch the notification-area tray icon between **Static Brand**, **CPU Load Meter**, and **Network Bars** from Preferences -> General or the tray context menu, with quantized GDI bitmap updates that eliminate idle handle churn.
- **Day-1 OS SRUM Onboarding & Simple Mode Decluttering:** Surfaced a calm **Windows Pre-Install History (OS SRUM)** import card right on empty Day views in `Simple` mode (`Usage History` & `Screen Time`) while preserving explicit separate-estimate badging, and streamlined `Simple` KPI chrome in `Apps & Processes` and `Usage History`.
- **Hour Drill-Downs, Process I/O Discoverability & Category Overrides:** Eliminated empty-hour flash states during Usage History & Screen Time hour drill-downs, added one-click **View Process I/O apps** guidance when network attribution is 0, rendered Screen Time custom category pills in Usage History, and unified app category override helpers (`WellbeingConfig`) to prevent conflicting exe/path rules.
- **Pipeline Stability & Bounded Diagnostics (`omnimeter-agent`, `omnimeter-storage`, `omnimeter-core`):** Added end-to-end `Counters -> ServiceReader -> AppTracker -> SQLite` integration and WAL soak tests, rotating `omnimeter.log` caps, resilient sleep/wake counter clamping, and shell navigation memory improvements.

---

## [v2.4.2] — ETW Generation Tracking Fix & Usage History Day Filtering (`2026-12-17`)

- Installer: `OmniMeter-Setup-2.4.2.exe` (`17,907,140 bytes`, SHA-256 `0D8B412DF1E502305D6ED33AF2996E88B88B070DA14E1AA3C4F30B99C4B7FEE2`, published alongside `sbom-rust.cdx.json`)
- **Fixed `Service.v5` Publisher Generation Tracking (`omnimeter-service`):** Kept `Publisher.generation` constant across consecutive `450 ms` publishes for each service lifetime instead of incrementing every tick. Previously (`v2.4.0`–`v2.4.1`), `AppTracker` treated every publish as a service restart and reset baselines every second, zeroing out **Usage History -> Day** `Top Apps` traffic, per-app WAN attribution, live per-app network speeds, and Gaming OSD DXGI FPS / 1% Low metrics.
- **Usage History Top Apps & Categories Polish:** Moved the `[Total network | Download | Upload | Process I/O]` filter bar directly under the card header above empty states and filtered `Categories` counts to match the active metric instead of listing `0 B` categories.

---

## [v2.4.1] — Simple & Pro UX, Diagnostic Timelines, OSD Recorder & Storage Transparency (`2026-12-17`)

- Installer: `OmniMeter-Setup-2.4.1.exe` (`17,917,872 bytes`, SHA-256 `9002255952D0D67BF1F8A08B85EE20A9A573A84A648B2983FB01F829F383A943`, published alongside `sbom-rust.cdx.json`)

### Simple & Pro Usability Refinement
- **Simple vs. Pro Density Mode:** Redesigned onboarding and day-to-day density around **Simple** (clean, uncluttered cards, opt-in *"Show Advanced Settings"* expander, and collapsed OSD sub-options when disabled) vs. **Pro** (full diagnostic controls, WCAG contrast reports, metric thresholds, coverage banners, and tiered DB retention).
- **Compact Sidebar & Table Column Auto-Fit:** Responsive sidebar rail spacing cleanly keeps `Visual Guide` unclipped above `Live telemetry` on `920×620` compact windows, and `Apps & Processes -> By App` reclaims excess primary column width so all 9 columns (including `Screen time`) render unclipped at `1280px`.

### Hardware, Diagnostics & Pill Studio Additions
- **IPC `Bus.v15` / `Service.v5` & NVMe Smart Hours:** Added NVMe SMART Power-On Hours (`PoH`) and Pro unsafe-shutdown counters to shared memory (`Local\OmniMeter.Bus.v15`, `Global\OmniMeter.Service.v5.S<sid>`), **Kernel Paged / Non-Paged Pools** in `System & Health`, and chronological **30-day Battery Health** trends. Reconciled Runtime Health vs. Longevity battery thresholds and unified memory health strings with default `GB` formatting.
- **Network & Ping Diagnostics & Speed Checks:** Added chronological **Packet Loss % & DNS Latency History** charts and explicit manual **Download Check (10 MB)** / **Upload Check (4 MB)** triggers with cancelable error reporting.
- **Pill Studio, WCAG Contrast & Gaming OSD v2 Studio:** Equalized `Metrics & layout` card heights, added WCAG AA theme contrast auditing with **Auto-Fix Contrast**, exposed custom **Metric Thresholds** (`metric_thresholds`), wired `0.1% Low FPS` & `Stutters` into OSD live preview, and added a **1 Hz Benchmark Session Recorder** (`Peak ms` + CSV/JSON export) alongside Per-Game OSD rules.
- **Database Breakdown, Verified Self-Update & Visual Guide:** Added live **SQLite DB Table Size Breakdown** visual bars, **Export Support Bundle (Redacted JSON)** in Preferences, interactive `"Download & Verify Installer"` SHA-256 progress, `"Import missing days"` SRUM modal shortcut, and clarified `Running · Tracking` / `Running · Awaiting Traffic` ETW service readiness badges.

---

## [v2.4.0] — Security Hardening, Gaming OSD v2, Encrypted Backups & Analytics Overhaul (`2026-12-17`)

- Installer: `OmniMeter-Setup-2.4.0.exe` (`17,722,408 bytes`, SHA-256 `117115D2FFE2FC4A9509AC8BF5EC11B6FCB1E5E4F4C07FDC1F0FF797306929F9`, published alongside `sbom-rust.cdx.json`)

### Security, IPC & System Service
- **Session-Isolated Shared Memory (`Bus.v14` & `Service.v4`):** Upgraded shared-memory transport to `Local\OmniMeter.Bus.v14` and `Global\OmniMeter.Service.v4.S<sid>` with strict per-session SID DACLs (`LocalSystem`, `LocalService`, and owning logon session user), plus `4,096`-flow capacity truncation counters.
- **Bounded Overlapped Named-Pipe I/O:** Replaced synchronous blocking `FlushFileBuffers` calls on `\\.\pipe\OmniMeter.Control.v1` with bounded overlapped I/O timeouts and cancellation guards so stalled clients cannot freeze agent or service handlers.
- **Service Upgrade & Integrity Verification:** Added PE header validation, optional `WinVerifyTrust` signature verification hooks, ACL enforcement, and transactional upgrade stop/rollback handling in `omnimeter-service` and `installer/omnimeter.iss`.
- **Route-Aware CGNAT & Custom LAN Subnet Separation:** Configurable local subnet CIDRs (`100.64.0.0/10` CGNAT, VPN/Tailscale ranges) and clear **Process I/O** labeling separated from physical disk bandwidth.

### Gaming OSD v2 & Taskbar Pill
- **Gaming OSD v2 Frame Pacing:** Live rolling **1% Low** and **0.1% Low FPS**, live frame-time sparkline, CPU/GPU bottleneck badge, DXGI Present distinction, and fullscreen auto-show trigger without game DLL injection.
- **Taskbar Pill Hover Flyout & Auto-Switching:** Hovering over docked or floating pills reveals a detailed telemetry flyout card; **Per-App Pill Profile Switching** automatically applies tailored layouts when launching games, IDEs, or media apps.
- **Desktop vs. Laptop & Clean States:** Distinguishes missing/unavailable hardware sensors explicitly (`Unavailable` / `Stale` data-quality states) instead of displaying zero, alongside automatic SMBIOS Type 3 Desktop AC vs. Laptop BMS adaptation.

### Storage, Privacy & Studio UX
- **SQLite Schema v5 (21 Tables) & Encrypted `.ombak` Backups:** Export/restore password-protected **AES-256-GCM + PBKDF2-HMAC-SHA256** or local-user **Windows DPAPI** `.ombak` snapshots with automatic pre-restore safety backups, **cancellable formula-safe CSV/JSON exports**, and **custom database folder migration** (`db_location.txt`).
- **Usage History Range A vs B, Zoom & Coverage Gaps:** Side-by-side Range A vs Range B period comparison cards, chart interval zoom slices, interactive hover crosshair, and hatched `"No Agent Data / Offline"` spans so offline periods are never confused with zero usage.
- **Global Privacy Pause, Exclusions & Searchable Preferences:** One-click Global Privacy Pause for Screen Time, exe/domain exclusion rules, InPrivate redaction, live `Ctrl+F` Searchable Preferences across all 5 settings tabs, and customizable Overview widget ordering/visibility.
- **Repo Documentation, CI & Showcase Website:** Added `ARCHITECTURE.md`, `PRIVACY.md`, `COMPATIBILITY.md`, `ROADMAP.md`, `CHANGELOG.md`, Dependabot, CI RustSec/CycloneDX SBOM checks, Release workflow, and interactive Simple / Technical density toggle on `omni-meter.vercel.app`.

---

## [v2.3.0] — Desktop/Laptop Chassis Intelligence & Pill Continuity (`2026-12-10`)
- SMBIOS Type 3 Chassis & ACPI Battery detection adapting System & Health, Screen Time, Pill Studio & context menus cleanly between Desktop AC PCs and Laptops (while keeping USB HID UPS telemetry intact).
- Live Pill Continuity across drags, Docked/Floating/Separate mode swaps, chip toggles, and ping target renames without resetting network baselines.
- Finite NaN/negative guards for calm idle/offline heat chips, plus Studio Sidebar Z-layering fixes.
- Installer: `OmniMeter-Setup-2.3.0.exe` (`17,260,058 bytes`, SHA-256 `78309C0F102CFBCFA3861AB4647CDC7DA13BFC60DF055467312419691721EBC0`).

## [v2.2.0] — Core Stability, Accuracy & Lifecycle Release (`2026-12-10`)
- Hardened updater SemVer pre-release ordering, HTTPS host allowlist & sanitized AlertRules bounds.
- Monotonic sensor freshness, PDH u32 counter checks, separate storage read/write wrap deltas & zero-sample DB fidelity.
- Non-blocking agent SQLite write queue, midnight Screen Time rollover cleanup & sleep/wake timer reset.
- Installer: `OmniMeter-Setup-2.2.0.exe` (`17,052,905 bytes`, SHA-256 `5FAB31566C6A7039F1F052C518DA8208009BEAFA5532395CCD415CC00DF2ECFF`).

## [v2.0.5] — Web Connected & Visual Guide (`2026-12-10`)
- Removed redundant top titlebar header chrome icon; added dual-source update checker querying `omni-meter.vercel.app` and GitHub Releases.
- Added in-app `F1 / Ctrl+9` Visual Guide & Docs plus replayable 9-step Interactive Tour.
- Installer: `OmniMeter-Setup-2.0.5.exe` (`17,006,054 bytes`, SHA-256 `7118BBC56B378A8E54EC213F0269FC6771E47F9979041DAE1B88B0B3EF46D51A`).

## [v2.0.4] — Visual Guide, Unified Calendars & Modern Setup (`2026-12-10`)
- Added unified Month Calendar heatmaps across Usage History & Screen Time, quiet-by-default background notifications, and Inno Setup 6.7+ Windows 11 styling.
- Installer: `OmniMeter-Setup-2.0.4.exe` (`17,009,384 bytes`, SHA-256 `CC84C72ECF284B721060EF93DA6B7606E8E25B46EE18F632EE53C1FE0DD53695`).
