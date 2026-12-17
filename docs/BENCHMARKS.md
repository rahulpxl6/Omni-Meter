# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-17 21:44 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.6.0` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.99 MB · `omnimeter-studio.exe` 48.37 MB · `omnimeter-service.exe` 0.6 MB |
| **Installer / Packages (`v2.6.0`)** | Setup `.exe`: `17.35 MB` (`18,190,767` bytes · `F49BFF3F4A2FE7B889BB5DF7F98E983D3A0AB208E9C6F3D16BE2C0DC4818DE33`)<br>Portable `.zip`: `23.33 MB` (`24,462,144` bytes · `F0C950EDFC8109BC65109C9F7EBD68F9788EB4CCE934DF1F510F179461973779`) |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **12-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **58.54 MB** | **23.43 MB** *(peak 25.95 MB)* | **0.16%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **79.66 MB** | **52.75 MB** | Interactive foreground only (0% when closed) | **641 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

---

## 4. Factual Capability & Architecture Comparison

The table below compares **documented public architecture, distribution, and features** across established Windows monitoring tools:

| Dimension | **OmniMeter `v2.6.0`** | **TrafficMonitor** *(zhongyang219)* | **GlassWire** *(Windows)* | **Windows Task Manager** |
| :--- | :--- | :--- | :--- | :--- |
| **Stack & UI** | Native **Rust** · Direct2D overlays + DX11 **GPUI** Studio (`0` Electron/WebView) | Native **C++ / MFC / GDI+** | Hardware-accelerated desktop UI + background Windows service | Built-in OS WinUI / Win32 utility |
| **Installer / Package Size** | `17.35 MB` Inno Setup `.exe` / `23.33 MB` portable `.zip` *(measured v2.6.0)* | ~`1.4 – 2 MB` portable ZIP *(public GitHub releases)* | ~`115 – 120 MB` installer *(public Windows releases)* | `0 MB` *(ships with Windows)* |
| **Background Agent Footprint** | **23.43 MB private** (`58.54 MB WS`), **0.16% CPU** *(12s host measurement)* | Minimal tray-only footprint | Persistent WFP service + client UI | Active only while open |
| **Taskbar & Tray Integration** | **Direct2D Docked/Floating/Separate Pills**, 12 themes, hover flyout, live CPU/Net tray icon | Classic taskbar / floating skinable widget + hardware plugins | Mini graph viewer widget *(no taskbar slot probe)* | Taskbar tooltip icon when minimized |
| **WAN vs. LAN Attribution** | **Kernel ETW (`TcpIp`)** per-app split (RFC1918 + CGNAT + custom CIDR) & Process I/O separated from Disk I/O | Interface byte totals + historical daily traffic stats | Deep **WFP** firewall connection log, host map & click-to-block | Live per-process rate only *(no WAN/LAN split or history)* |
| **Gaming Overlay** | Hookless **`WS_EX_TRANSPARENT` OSD v2**: `Present/s`, `1%`/`0.1%` Low, frametime sparkline, bottleneck tag | None *(plugins show static temp/load)* | None | Xbox Game Bar widget *(separate overlay)* |
| **PC Screen Time & Wellbeing** | **Multitasking states** (`Focused` / `Split` / `Bg Work` / `Minimized`), Sites & Workspaces, Focus timer, Privacy Pause | None | None | App history CPU/net summary (`App history` tab, Store apps focus) |
| **Storage & Privacy** | **21-table SQLite WAL**, AES-256-GCM/DPAPI `.ombak`, zero cloud, SRUM baseline import | Plain config/log history, local | 24h graph limit on Free tier; unlimited history requires paid tier | Transient live session only |
| **License & Price** | **MIT Open Source · Free** | **MIT Open Source · Free** | **Proprietary Freemium** *(Free basic / Paid tiers)* | **Bundled Windows component** |

**Honest Tradeoffs:**
- Choose **TrafficMonitor** if you strictly want the smallest `~2 MB` portable download for basic numeric tray stats and wide multi-language community skins.
- Choose **GlassWire** if you need an interactive **Windows Filtering Platform (WFP)** host firewall with *Ask-to-Connect* popups and security threat alerts.
- Choose **OmniMeter** if you want unified native **taskbar telemetry + per-app WAN attribution + hardware diagnostics + hookless 1% Low Gaming OSD + multitasking PC Screen Time** in one local-first MIT Rust toolkit (`23.43 MB` background private RAM, `641 ms` Studio cold launch).text
Finished `test` profile [unoptimized + debuginfo] target(s) in 0.56s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/dd485fee1ebe5e0f\out\omnimeter_sensors-dd485fee1ebe5e0f.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=52C selected=52C memory-clock=1600MHz
CPU driver reading: Some(57.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(11.512892), cores_watts: Some(3.244909) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 3788818 bytes, Windows bounds 3783310..=3797154
tx: 159517 bytes, Windows bounds 159517..=160183
rx: 3619632 bytes, Windows bounds 3614050..=3625140
tx: 143700 bytes, Windows bounds 143700..=143700
rx: 4732282 bytes, Windows bounds 4732282..=4732282
tx: 164958 bytes, Windows bounds 164958..=164958
rx: 4360138 bytes, Windows bounds 4354630..=4360138
tx: 175432 bytes, Windows bounds 175432..=175432
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 40 filtered out; finished in 4.01s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

---

## 4. Factual Capability & Architecture Comparison

The table below compares **documented public architecture, distribution, and features** across established Windows monitoring tools:

| Dimension | **OmniMeter `v2.6.0`** | **TrafficMonitor** *(zhongyang219)* | **GlassWire** *(Windows)* | **Windows Task Manager** |
| :--- | :--- | :--- | :--- | :--- |
| **Stack & UI** | Native **Rust** · Direct2D overlays + DX11 **GPUI** Studio (`0` Electron/WebView) | Native **C++ / MFC / GDI+** | Hardware-accelerated desktop UI + background Windows service | Built-in OS WinUI / Win32 utility |
| **Installer / Package Size** | `17.35 MB` Inno Setup `.exe` / `23.33 MB` portable `.zip` *(measured v2.6.0)* | ~`1.4 – 2 MB` portable ZIP *(public GitHub releases)* | ~`115 – 120 MB` installer *(public Windows releases)* | `0 MB` *(ships with Windows)* |
| **Background Agent Footprint** | **23.43 MB private** (`58.54 MB WS`), **0.16% CPU** *(12s host measurement)* | Minimal tray-only footprint | Persistent WFP service + client UI | Active only while open |
| **Taskbar & Tray Integration** | **Direct2D Docked/Floating/Separate Pills**, 12 themes, hover flyout, live CPU/Net tray icon | Classic taskbar / floating skinable widget + hardware plugins | Mini graph viewer widget *(no taskbar slot probe)* | Taskbar tooltip icon when minimized |
| **WAN vs. LAN Attribution** | **Kernel ETW (`TcpIp`)** per-app split (RFC1918 + CGNAT + custom CIDR) & Process I/O separated from Disk I/O | Interface byte totals + historical daily traffic stats | Deep **WFP** firewall connection log, host map & click-to-block | Live per-process rate only *(no WAN/LAN split or history)* |
| **Gaming Overlay** | Hookless **`WS_EX_TRANSPARENT` OSD v2**: `Present/s`, `1%`/`0.1%` Low, frametime sparkline, bottleneck tag | None *(plugins show static temp/load)* | None | Xbox Game Bar widget *(separate overlay)* |
| **PC Screen Time & Wellbeing** | **Multitasking states** (`Focused` / `Split` / `Bg Work` / `Minimized`), Sites & Workspaces, Focus timer, Privacy Pause | None | None | App history CPU/net summary (`App history` tab, Store apps focus) |
| **Storage & Privacy** | **21-table SQLite WAL**, AES-256-GCM/DPAPI `.ombak`, zero cloud, SRUM baseline import | Plain config/log history, local | 24h graph limit on Free tier; unlimited history requires paid tier | Transient live session only |
| **License & Price** | **MIT Open Source · Free** | **MIT Open Source · Free** | **Proprietary Freemium** *(Free basic / Paid tiers)* | **Bundled Windows component** |

**Honest Tradeoffs:**
- Choose **TrafficMonitor** if you strictly want the smallest `~2 MB` portable download for basic numeric tray stats and wide multi-language community skins.
- Choose **GlassWire** if you need an interactive **Windows Filtering Platform (WFP)** host firewall with *Ask-to-Connect* popups and security threat alerts.
- Choose **OmniMeter** if you want unified native **taskbar telemetry + per-app WAN attribution + hardware diagnostics + hookless 1% Low Gaming OSD + multitasking PC Screen Time** in one local-first MIT Rust toolkit (`23.43 MB` background private RAM, `641 ms` Studio cold launch).
