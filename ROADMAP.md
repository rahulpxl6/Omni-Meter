# OmniMeter Roadmap

## Shipped Milestones (`v2.2.0` – `v2.8.1`)

- **`v2.8.1` — Virtual Display / Multi-GPU Sensor Resilience, LHM GPU/Board Fallback & Dual-Module AMD PawnIO (`2026-12-18`):**
  - Preserved AMD ADL2 CPU package temperature, SoC temp, ASIC power, and GPU clocks when Virtual Display Drivers duplicate DXGI adapter LUIDs; broadened LHM/OHM WMI fallback to cover motherboard/chipset temps, `CCD1`/`Core Max` CPU fallbacks, and Intel/NVIDIA/AMD GPU metrics; and separated AMD PawnIO SMN (`RyzenSMU.bin`) and MSR (`AMDFamily17.bin`) handles across expanded trusted `Program Files` paths.
- **`v2.8.0` — Direct In-Taskbar Free-Space Pill Dragging (`2026-12-18`):**
  - Enabled default press-and-drag horizontal repositioning for docked unified and separate micro-pill groups across collision-free empty taskbar intervals (`TaskbarInfo::free_slots`), skipping centered taskbar icons and tray bounds cleanly while preserving live telemetry counters, plus an optional **Lock taskbar pill position** toggle in Pill Studio and the tray menu.
- **`v2.7.1` — MSVC Windows SDK Manifest & Resource Embedding Hotfix (`2026-12-18`):**
  - Fixed `build.rs` across `omnimeter-agent`, `omnimeter-studio`, and `omnimeter-service` so MSVC CI builds locate Windows SDK `rc.exe` cleanly, embed the stamped **Common-Controls v6** (`6.0.0.0`) + `PerMonitorV2` application manifest, `app.ico`, and `VERSIONINFO` (`LoadIconMetric` / `TaskDialogIndirect` startup crash fix), and enforce automated manifest checks in `ci.yml` and `installer/build.ps1`.
- **`v2.7.0` — Instant Usage History Navigation, Non-Blocking Studio UI & Indexed Storage (`2026-12-18`):**
  - **Zero-Freeze History & Screen Time Switching (`534 ms` Cold Studio):** Removed all synchronous Win32 `GetFileVersionInfoW` PE metadata reads and NT device-path lookups from GPUI render paths, added a 4,096-entry bounded FIFO `PeNameCache` + chunked off-thread `warm_unseen_app_names_async` pre-warming, cached `HistoryViewCache` aggregates per revision, paginated large historical app/context tables (`50` initial rows + `+100` / `All`), and throttled system theme polling.
  - **Indexed SQLite Queries & Poll Stability:** Added `idx_minute_samples_day`, bounded `try_days_of_month` minute scans to the active month, replaced correlated `months_of_year` / `years_summary` subqueries with single grouped joins, moved heavy `tsdb::db_stats` scans out of the 2s history poll loop, and isolated test/sandbox writer diagnostics from live logs.
- **`v2.6.0` — Deep Audit Hardening, Sensor NaN Purity & Studio Async Polish (`2026-12-17`):**
  - **IPC & Service Resilience:** Monotonic `sensor_age`, `FLAG_ETW_INCOMPLETE` per-interval event-drop tracking + `AppTracker::reset_baselines()`, expanded `9`-instance control pipe server, and transactional `QUERY_SERVICE_CONFIGW` + `SERVICE_DESCRIPTIONW` rollback during `OmniMeterTelemetry` upgrades.
  - **Sensor & Driver Correctness:** Pure `NaN` representation for unavailable `ThermalReading`, `PowerReading`, `LiveGpu`, and `LiveDisk` metrics, distinct `PawnIoDeviceState::ModulesLoadedNoReading` diagnostics, mixed-DIMM lowest-clock SMBIOS fallback, `saturating_mul` display sort guards, and SCManager post-timeout verification for elevated service controls.
  - **Studio Startup (`641 ms`) & Accessibility:** Non-blocking startup adapter/SMBIOS probes and async Visual Guide preview decoding, persisted `Apps & Processes` column masks/widths, off-page buffer trimming, last-cached System & Health fallback when the agent is paused, Bedtime `-1h` steppers, quota caps, per-IP rDNS pending states, restore modal focus/`Tab` trapping, and keyboard/ARIA accessibility on charts and tour controls.
- **`v2.5.0` — Portable x64, Tray Meter Modes, Day-1 SRUM & End-to-End Hardening (`2026-12-17`):**
  - **Distribution & Packaging:** Zero-install `OmniMeter-2.5.0-portable-x64.zip` with optional `portable.mode` sibling `./OmniMeterData` storage, `.sha256` sidecar updater fallback, updated Scoop (portable) + Winget v1.9 manifests, and ready-to-enable Authenticode / SignPath CI workflow hooks.
  - **Live System Tray Meter Icon (`TrayIconMode`):** Switch the notification-area tray icon between **Static Brand**, **CPU Load Meter**, and dual **Network Bars** from Preferences or the tray menu using quantized bitmap caching.
  - **Day-1 Onboarding & Analytics Polish:** Clean **Windows Pre-Install History (OS SRUM)** import card on empty Day views in `Simple` mode (kept strictly separate from live ETW data), zero-flicker Usage History / Screen Time hour drill-downs, one-click `View Process I/O apps` recovery, custom category pills in History, and unified category override helpers.
  - **Pipeline & Host Stability:** End-to-end `Counters -> ServiceReader -> AppTracker -> SQLite` multi-tick + WAL soak tests, rotating `omnimeter.log` bounds, sleep/wake monotonic counter clamping, `#[cfg(test)]` log directory isolation, updated screenshots, demo walkthrough, and `BENCHMARKS.md` comparisons.
- **`v2.4.1` – `v2.4.2` — Simple vs. Pro UX, IPC `Bus.v15` / `Service.v5` & Telemetry Depth:**
  - Fixed `Service.v5` publisher generation continuity for accurate per-app Usage History Day rollups, WAN rates, and Gaming OSD FPS.
  - Introduced **Simple** vs **Pro** Studio density, WCAG AA contrast auditing (`Auto-Fix Contrast`), NVMe Power-On Hours (`PoH`), Kernel Paged/Non-Paged pools, Packet Loss % + DNS Latency History charts, manual TLS 10 MB / 4 MB throughput verification, 1 Hz Gaming OSD recorder, DB table footprint breakdown, and redacted Support Bundle export.
- **`v2.4.0` — Security Hardening, Gaming OSD v2, Encrypted `.ombak` Backups & Range Compare:**
  - Session-isolated shared-memory DACLs, bounded overlapped named pipes, PE/`WinVerifyTrust` service checks, CGNAT/custom CIDR LAN separation, Gaming OSD v2 (`1%` & `0.1%` Low FPS + frame-time sparkline + bottleneck badge), Pill hover summary flyout, per-app Pill profile switching, AES-256-GCM / DPAPI encrypted `.ombak` backups with pre-restore snapshots, Usage History Range A vs B comparison & Zoom slices, hatched offline gap bands, Global Privacy Pause, and Searchable Preferences (`Ctrl+F`).
- **`v2.2.0` – `v2.3.0` — SMBIOS Chassis Adaptation & Core Reliability:**
  - SMBIOS Type 3 Desktop AC vs. Laptop BMS adaptation, continuous Pill baselines across drags & placement switches, finite sensor quality guards, `F1`/`Ctrl+9` Visual Guide + 9-step Interactive Tour, and hardened SemVer/HTTPS updater.

---

## Upcoming Priorities (`Phase 6` — Multi-Hardware Validation & Upstream Registries)

- **Multi-Hardware Matrix Validation:** Verify **Intel + NVIDIA Optimus** (RTD3 zero-watt dGPU sleep preservation + NVML readings), **Intel Arc** discrete GPUs, Core Ultra hybrid P/E/LP-E CPU topologies, and battery-less **Desktop AC + mixed-DPI multi-monitor** setups across extended runs.
- **Gaming OSD & Standard-Account QA:** Validate `Present/s`, `1% Low`, and `0.1% Low` side-by-side against **PresentMon** on DX11/DX12 titles, alongside non-admin standard Windows accounts and Fast User Switching isolation tests.
- **SignPath Foundation Enrollment & Upstream Package Registries:** Enroll for free open-source Authenticode signing (`SIGNPATH_API_TOKEN` / `SIGNPATH_ORGANIZATION_ID`) to remove SmartScreen unknown-publisher prompts, and submit verified `v2.5.0+` manifests upstream to **`microsoft/winget-pkgs`** and community Scoop buckets.
- **ARM64 Native Support Evaluation:** Investigate Windows on ARM64 sensor compatibility and clean GPUI target builds once multi-x64 verification is complete.
