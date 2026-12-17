# Changelog

All notable changes to **OmniMeter** are documented in this file.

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
