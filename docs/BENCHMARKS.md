# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-17 17:48 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.5.0` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.81 MB · `omnimeter-studio.exe` 48.21 MB · `omnimeter-service.exe` 0.59 MB |
| **Local Benchmark Build Artifact** | `17.25 MB` (`18088315` bytes) · `239BA5A65E8C23BA5A03AFB6C506980291B06163BCA7708A3D73BED87B297A48` |
| **Published CI Release (`v2.5.0`)** | Setup `.exe`: `17.13 MB` (`17,964,632` bytes · `85428D716C68A01BAF092862B55C66078F1D9ACF47C12B776E8A4D56A104A9AA`)<br>Portable `.zip`: `22.32 MB` (`23,406,389` bytes · `BE5061FC54311B0ACC2EEDFD4EB9EEAABF3F63D606DE3B27ADB72D1C82EDB721`) |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **15-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **59.67 MB** | **24.44 MB** *(peak 26.51 MB)* | **0.249%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **86.81 MB** | **55.43 MB** | Interactive foreground only (0% when closed) | **981 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

```text
Compiling omnimeter-sensors v2.5.0 (C:\Users\mp902\.gemini\antigravity\scratch\omnimeter\crates\omnimeter-sensors)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.45s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/eb43730282822ac1\out\omnimeter_sensors-eb43730282822ac1.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=68C selected=67C memory-clock=1600MHz
CPU driver reading: Some(80.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(37.195892), cores_watts: Some(28.639574) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 320 bytes, Windows bounds 320..=320
tx: 250 bytes, Windows bounds 250..=250
rx: 148 bytes, Windows bounds 148..=148
tx: 148 bytes, Windows bounds 148..=148
rx: 549 bytes, Windows bounds 549..=549
tx: 1460 bytes, Windows bounds 1460..=1460
rx: 382613 bytes, Windows bounds 382613..=382613
tx: 8270 bytes, Windows bounds 8270..=8270
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 39 filtered out; finished in 4.02s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 39 filtered out; finished in 0.00s
```

---

## 4. Factual Capability & Architecture Comparison

The table below compares **documented public architecture, distribution, and features** across established Windows monitoring tools (we avoid fabricating unmeasured third-party RAM/CPU percentages where we have not run matched local harnesses):

| Dimension | **OmniMeter `v2.5.0`** | **TrafficMonitor** *(zhongyang219)* | **GlassWire** *(Windows)* | **Windows Task Manager** |
| :--- | :--- | :--- | :--- | :--- |
| **Stack & UI** | Native **Rust** · Direct2D overlays + DX11 **GPUI** Studio (`0` Electron/WebView) | Native **C++ / MFC / GDI+** | Hardware-accelerated desktop UI + background Windows service | Built-in OS WinUI / Win32 utility |
| **Installer / Package Size** | `17.13 MB` Inno Setup `.exe` / `22.32 MB` portable `.zip` *(measured CI v2.5.0)* | ~`1.4 – 2 MB` portable ZIP *(public GitHub releases)* | ~`115 – 120 MB` installer *(public Windows releases)* | `0 MB` *(ships with Windows)* |
| **Background Agent Footprint** | **24.44 MB private** (`59.67 MB WS`), **0.249% CPU** *(15s host measurement)* | Minimal tray-only footprint | Persistent WFP service + client UI | Active only while open |
| **Taskbar & Tray Integration** | **Direct2D Docked/Floating/Separate Pills**, 12 themes, hover flyout, live CPU/Net tray icon | Classic taskbar / floating skinable widget + hardware plugins | Mini graph viewer widget *(no taskbar slot probe)* | Taskbar tooltip icon when minimized |
| **WAN vs. LAN Attribution** | **Kernel ETW (`TcpIp`)** per-app split (RFC1918 + CGNAT + custom CIDR) & Process I/O separated from Disk I/O | Interface byte totals + historical daily traffic stats | Deep **WFP** firewall connection log, host map & click-to-block | Live per-process rate only *(no WAN/LAN split or history)* |
| **Gaming Overlay** | Hookless **`WS_EX_TRANSPARENT` OSD v2**: `Present/s`, `1%`/`0.1%` Low, frametime sparkline, bottleneck tag | None *(plugins show static temp/load)* | None | Xbox Game Bar widget *(separate overlay)* |
| **PC Screen Time & Wellbeing** | **Multitasking states** (`Focused` / `Split` / `Bg Work` / `Minimized`), Sites & Workspaces, Focus timer, Privacy Pause | None | None | App history CPU/net summary (`App history` tab, Store apps focus) |
| **Storage & Privacy** | **21-table SQLite WAL**, AES-256-GCM/DPAPI `.ombak`, zero cloud, SRUM baseline import | Plain config/log history, local | 24h graph limit on Free tier; unlimited history requires paid tier | Transient live session only |
| **License & Price** | **MIT Open Source · Free** | **MIT Open Source · Free** | **Proprietary Freemium** *(Free basic / Paid tiers)* | **Bundled Windows component** |

**Honest Tradeoffs:**
- Choose **TrafficMonitor** if you strictly want the smallest `~2 MB` portable download for basic numeric tray stats and wide multi-language community skins.
- Choose **GlassWire** if you need an interactive **Windows Filtering Platform (WFP)** host firewall with *Ask-to-Connect* popups and security threat alerts.
- Choose **OmniMeter** if you want unified native **taskbar telemetry + per-app WAN attribution + hardware diagnostics + hookless 1% Low Gaming OSD + multitasking PC Screen Time** in one local-first MIT Rust toolkit (`24.44 MB` background private RAM).
