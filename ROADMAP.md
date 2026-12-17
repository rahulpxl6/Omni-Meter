# OmniMeter Roadmap

## Shipped Highlights (Up to v2.4.0)

- **v2.4.0 Architecture & Feature Pass:** Session-isolated IPC v14 / Service v4 DACLs, PE/WinVerifyTrust elevation verification, non-blocking overlapped named pipes, CGNAT/custom CIDR LAN separation, Gaming OSD v2 (rolling 1% Low FPS, live frame-time sparkline, bottleneck badge & fullscreen auto-show), hover taskbar flyout card, per-app Pill profile auto-switching, AES-256-GCM / DPAPI `.ombak` encrypted backups + pre-restore safety snapshots, cancellable CSV/JSON exports with formula neutralization, custom database folder relocation, Usage History Range A vs B comparison & Zoom slices, missing-data `"No Agent Data / Offline"` chart indicators, Global Privacy Pause, and live Searchable Preferences + customizable Overview layout.
- **v2.3.0:** SMBIOS Type 3 Desktop/Laptop chassis adaptation, continuous Pill counter baselines across drags & layout switches, NaN guards, and Studio sidebar z-layering.
- **v2.2.0:** Hardened SemVer/HTTPS updater, monotonic sensor freshness, PDH u32 checks, non-blocking SQLite write queues, DST rollover alignment.

## Upcoming Priorities

- **Authenticode Release Signing:** Wire EV / trusted code-signing certificate secrets in `.github/workflows/release.yml` so installers carry verified signatures on SmartScreen.
- **Winget & Scoop Publication:** Publish verified `v2.4.0+` manifests directly to `microsoft/winget-pkgs` and community Scoop buckets.
- **Extended Hardware Validation Matrix:** Expand test logs across Intel Arc discrete GPUs, Core Ultra hybrid P/E/LP-E topologies, and ARM64 emulation/native targets.
- **Live Notification Area Icon Customization & Compact Chart Pan:** Keyboard/mouse range scrubbing across multi-week SQLite windows and community Pill theme import presets.
