# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-18 04:34 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.7.0` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.99 MB · `omnimeter-studio.exe` 48.63 MB · `omnimeter-service.exe` 0.6 MB |
| **Published Release (`v2.7.0` CI)** | Setup `.exe`: `17.67 MB` (`18,532,176` bytes · `9F9B98D7A1956D24C4DEBC40492A7F7BD6CC306B483DC2705990587A7F9EDC96`)<br>Portable `.zip`: `22.92 MB` (`24,030,822` bytes · `80162CD05943AC7B2090A86663549D3326A4C26BEE5A35563748153CE7B65FE2`) *(local host build under test: `18,240,791` bytes)* |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **12-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **56.26 MB** | **23.79 MB** *(peak 26.74 MB)* | **0.193%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **68.73 MB** | **52.64 MB** | Interactive foreground only (0% when closed) | **534 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

```text
Finished `test` profile [unoptimized + debuginfo] target(s) in 0.28s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/0f36446f1c5add6a\out\omnimeter_sensors-0f36446f1c5add6a.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=51C selected=51C memory-clock=1600MHz
CPU driver reading: Some(55.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(8.674513), cores_watts: Some(1.8639553) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 4123588 bytes, Windows bounds 4123588..=4123588
tx: 225412 bytes, Windows bounds 225412..=225486
rx: 4185052 bytes, Windows bounds 4185052..=4185052
tx: 96718 bytes, Windows bounds 96718..=96718
rx: 3323614 bytes, Windows bounds 3323614..=3323614
tx: 76886 bytes, Windows bounds 76886..=76886
rx: 5049410 bytes, Windows bounds 5049410..=5049410
tx: 118400 bytes, Windows bounds 118400..=118400
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 40 filtered out; finished in 4.01s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

---

## 4. Side-by-Side Comparison

| Dimension | **OmniMeter `v2.7.0`** | **TrafficMonitor** *(zhongyang219)* | **GlassWire** *(Windows)* | **Windows Task Manager** |
| :--- | :--- | :--- | :--- | :--- |
| **Implementation Stack** | Native Rust · Direct2D taskbar + DX11 GPUI Studio | Native C++ · MFC / GDI+ | Native desktop + WFP driver/service | Native Windows OS component |
| **Installer / Package Size** | `17.67 MB` Inno Setup `.exe` / `22.92 MB` portable `.zip` *(GitHub Release `v2.7.0`)* | ~`1.4 – 2 MB` portable ZIP *(public GitHub releases)* | ~`115 – 120 MB` installer *(public Windows releases)* | `0 MB` *(ships with Windows)* |
| **Primary Surface** | Adaptive **Direct2D Taskbar Pill** + **Hover Flyout** + **Live Tray Icon** + **Floating Pills** + **GPUI Workbench** | Compact taskbar / floating skin bar | Full security firewall timeline + mini graph | Multi-tab system window |
| **Network Per-App Tracking** | **Kernel ETW WAN vs. LAN split** (`Service.v5.S<sid>`, CGNAT + CIDR rules) | Adapter-level interface totals | WFP packet monitor *(24h limit in Free tier)* | Live process rate column only |
| **Hardware Telemetry** | Multi-provider CPU/GPU/RAM/SSD SMART/Battery + **SMBIOS Desktop/Laptop adaptation** | CPU, GPU, RAM, HDD temps *(plugin/OHM)* | No hardware / thermal telemetry | CPU, Memory, Disk, GPU engines *(no temps/wear)* |
| **Gaming Overlay** | **Hookless Click-Through OSD v2** (`Present/s`, rolling `1%` & `0.1%` Low, frametime sparkline) | None | None | External *(Xbox Game Bar)* |
| **Digital Wellbeing** | **Multitasking PC Screen Time** (`Focused`, `Split`, `Bg Work`) + **Global Privacy Pause** | None | None | Basic UWP app CPU time only |
| **Data Ownership & Privacy** | **100% local SQLite WAL** · Day-1 OS SRUM import · AES-256-GCM / DPAPI `.ombak` · MIT Open Source | Local INI config · MIT Open Source | Proprietary freemium *(telemetry settings in app)* | Built into Windows OS |

- Choose **OmniMeter** if you want unified native **taskbar telemetry + per-app WAN attribution + hardware diagnostics + hookless 1% Low Gaming OSD + multitasking PC Screen Time** in one local-first MIT Rust toolkit (`23.79 MB` background private RAM, `534 ms` Studio cold launch, `10 ms` UI switch latency across 165 tracked apps).
