# OmniMeter `v2.8.3` Public Launch Kit

Pre-verified release copy and fact sheet for **`r/Windows11`**, **`r/rust`**, and **`r/opensource`** based directly on [`docs/BENCHMARKS.md`](BENCHMARKS.md), [`docs/ACCURACY.md`](ACCURACY.md), and the live `v2.8.3` release.

---

## Key Verified Links

- **Live Website & Pill Sandbox:** [`https://omni-meter.vercel.app`](https://omni-meter.vercel.app)
- **GitHub Repository:** [`https://github.com/rahulpxl6/Omni-Meter`](https://github.com/rahulpxl6/Omni-Meter)
- **Download `v2.8.3` (Installer `.exe` & Zero-Install Portable `.zip`):** [`https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.8.3`](https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.8.3)
- **Verified Checksums (`v2.8.3`):**
  - `OmniMeter-Setup-2.8.3.exe` (`18,630,800 bytes`, SHA-256: `D82BC0DC4614A8D72D681BFB34265A8734B9ECD2D2CEB02A76D9EB8494F55BDB`)
  - `OmniMeter-2.8.3-portable-x64.zip` (`24,197,334 bytes`, SHA-256: `36CBEB0482CA4F06AF338A70092EBBB927822D30F4A27AA51FBA261208657435`)

---

## 1. Draft for `r/Windows11`

**Title:**
> I built an open-source native Windows 11 taskbar speed/hardware pill, hookless Gaming OSD & PC Screen Time app in Rust (`v2.8.3`, portable x64, ~23.8 MB private RAM)

**Body:**
> I wanted a clean, native alternative to running separate taskbar speed widgets, hardware monitors, network trackers, and phone-style screen time tools on Windows 11 — without Electron or Chromium eating 400 MB in the background.
>
> **OmniMeter (`v2.8.3`, MIT)** splits a lightweight always-on collector + Direct2D taskbar pill (`omnimeter.exe`) from a DX11-accelerated GPUI desktop app (`omnimeter-studio.exe`) and an optional `LocalService` (`omnimeter-service.exe`) for kernel ETW per-app internet attribution.
>
> **What’s inside (`v2.8.3`):**
> - **Taskbar & Tray Integration:** Direct2D pill docks cleanly beside your Windows 11 clock (UI Automation taskbar space probe so pinned icons aren't covered) and lets you **press-and-hold and drag horizontally across any open taskbar space** without keys or handles, auto-matches taskbar Light/Dark polarity, offers a rich **Hover Flyout**, **Separate floating micro-pills**, or **live CPU / Network bars directly inside the tray icon**.
> - **Kernel ETW WAN vs. LAN Split:** Separates internet usage per app from localhost/SMB/CGNAT transfers and tracks historical usage + per-app breakdowns in local 21-table indexed SQLite WAL (`telemetry.db`), plus optional pre-install **Windows SRUM (`powercfg /srumutil`) onboarding**.
> - **PC-Aware Screen Time & Instant History:** Distinguishes *Focused*, *Visible Split*, *Background Work*, and *Minimized* windows simultaneously, with optional local **Sites & Workspaces**, **Global Privacy Pause**, InPrivate/Incognito suppression, Pomodoro Focus timer, and instant cached/indexed historical view switching (`10 ms` max UI message ping across 165 tracked apps).
> - **Hookless Click-Through Gaming OSD v2 (`Ctrl+Alt+O`):** Shows `Present/s`, rolling `1%` / `0.1%` Low FPS, frame-time sparkline, and CPU/GPU bottleneck tags using `WS_EX_TRANSPARENT` + ETW DXGI `Present` events (zero game DLL injection).
> - **Desktop AC & Laptop BMS Aware:** Automatically adapts to towers (no dead battery panels!) vs. laptops (charge wear %, design vs full Wh, cycles, OEM 80% cap checks).
> - **Local-first & Portable:** Ships with both an Inno Setup installer (`17.77 MB`) and a zero-install `OmniMeter-2.8.3-portable-x64.zip` (`23.08 MB`, supports `portable.mode` for sibling folder data), plus AES-256-GCM / DPAPI encrypted `.ombak` backups.
>
> **Measured on Windows 11 (`Ryzen 5 5600H`, 12s isolated release run):**
> - Background agent (`omnimeter.exe --background`): **23.79 MB private RAM** (`56.26 MB` working set), **0.193% CPU** across 12 threads
> - Desktop UI (`omnimeter-studio.exe`): **52.64 MB private RAM**, **534 ms** cold window open (`0%` CPU when closed to tray)
>
> Full transparency note: release binaries are currently unsigned (authenticode CI hooks + SignPath readiness are wired; SmartScreen prompt is expected until OSS code-signing enrollment in Phase 6). Always verify SHA-256 hashes published on the release page.
>
> **Website & Interactive Pill Sandbox:** https://omni-meter.vercel.app
> **GitHub & Source:** https://github.com/rahulpxl6/Omni-Meter

---

## 2. Draft for `r/rust`

**Title:**
> Show `r/rust`: OmniMeter `v2.8.3` — Native Windows telemetry, Direct2D taskbar pills, kernel ETW & DX11 GPUI desktop workbench (7-crate MIT workspace)

**Body:**
> **OmniMeter** is a 7-crate Rust workspace targeting Windows 10/11 x64 (`omnimeter-ipc`, `omnimeter-core`, `omnimeter-sensors`, `omnimeter-storage`, `omnimeter-service`, `omnimeter-agent`, `omnimeter-studio`) designed to keep the background footprint lean (~**23.8 MB private / 0.19% CPU** on a 12-thread Ryzen laptop) while offering a 534 ms cold-start **GPUI** workbench (`omnimeter-studio.exe`).
>
> **Interesting Rust / Win32 engineering bits in the repo:**
> - **Lock-minimized IPC (`omnimeter-ipc`):** `#[repr(C)]` POD seqlock snapshot + 3,600-sample ring buffer (`Local\OmniMeter.Bus.v15`) with generation/head dirty checking and `Service.v5.S<sid>` DACL isolation per Windows logon session, paired with overlapped bounded named pipes (`\\.\pipe\OmniMeter.Control.v1`) and PE/`WinVerifyTrust` elevation boundary checks.
> - **Direct2D + DirectWrite Overlays (`omnimeter-agent`):** Pixel-accurate Win32 layered windows (`UpdateLayeredWindow` + `B8G8R8A8` premultiplied DIB surfaces) sharing layout/heat computation (`omnimeter-core::pill_layout`) 1:1 with GPUI previews.
> - **Non-Zero-Masked Data Quality Model:** Missing hardware sensors retain `NaN` / validity bitmasks and sample counts (`coverage_secs`, RTD3 discrete-GPU sleep states) rather than fabricating `0%` or `0°C` baselines.
> - **Durable Local Storage (`omnimeter-storage`):** 21-table SQLite WAL TSDB with `.pending/` crash-recovery journals, malformed-record quarantine, formula-safe CSV exports, and AES-256-GCM / Windows DPAPI encrypted `.ombak` snapshots.
> - **Zero-Install & CI:** GitHub Actions runs `cargo fmt`, `cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings`, workspace + E2E ETW-to-SQLite pipeline tests (`197 passed` + `3` live hardware tests), CycloneDX SBOM generation, and Inno Setup + Portable x64 builds.
>
> **Repo:** https://github.com/rahulpxl6/Omni-Meter
> **Benchmarks & Methodology:** [`docs/BENCHMARKS.md`](https://github.com/rahulpxl6/Omni-Meter/blob/main/docs/BENCHMARKS.md) · [`docs/ACCURACY.md`](https://github.com/rahulpxl6/Omni-Meter/blob/main/docs/ACCURACY.md)
>
> Happy to hear feedback on the Rust/Win32 FFI boundaries, GPUI architecture, or ETW edge cases!

---

## 3. Launch Checklist

- [ ] Attach `assets/screenshots/demo-walkthrough.gif` (plus `usage-history.png` / `pill-hover-flyout.png`) directly when posting to `r/Windows11` / `r/rust`.
- [ ] Link straight to `docs/BENCHMARKS.md` and `docs/ACCURACY.md` in a first comment so technical readers can inspect test commands and SHA-256 hashes immediately.
- [ ] Clearly disclose current unsigned SmartScreen status and Phase 6 multi-GPU / PresentMon test roadmap upfront.
