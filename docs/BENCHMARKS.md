# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-17 10:45 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.4.1` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.75 MB · `omnimeter-studio.exe` 47.82 MB · `omnimeter-service.exe` 0.59 MB |
| **Installer Artifact** | 16.86 MB (17676553 bytes) · `D05B4D26A5BD35C04827BDACB505D1F6308440C90076B55805C4EF2BE33FA2A5` |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **12-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **56.16 MB** | **23.28 MB** *(peak 25.86 MB)* | **0.139%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **76.51 MB** | **55.03 MB** | Interactive foreground only (0% when closed) | **121 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

```text
Finished `test` profile [unoptimized + debuginfo] target(s) in 0.31s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/55ab86009bec6dce\out\omnimeter_sensors-55ab86009bec6dce.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=48.2C selected=49C memory-clock=1600MHz
CPU driver reading: Some(53.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(10.114997), cores_watts: Some(2.4107108) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 246 bytes, Windows bounds 246..=246
tx: 250 bytes, Windows bounds 250..=250
rx: 296 bytes, Windows bounds 296..=296
tx: 222 bytes, Windows bounds 222..=222
rx: 74 bytes, Windows bounds 74..=74
tx: 148 bytes, Windows bounds 148..=148
rx: 388 bytes, Windows bounds 388..=388
tx: 298 bytes, Windows bounds 298..=298
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 38 filtered out; finished in 4.01s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```
