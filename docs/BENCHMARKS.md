# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-17 13:15 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.4.2` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.75 MB · `omnimeter-studio.exe` 47.82 MB · `omnimeter-service.exe` 0.59 MB |
| **Installer Artifact** | 16.86 MB (17675087 bytes) · `616CE779AA689EF2FA1B58AD714E4FABE55CEE5D8969B6F9734323320B21C455` |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **12-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **58.94 MB** | **23.64 MB** *(peak 26.45 MB)* | **0.192%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **84.08 MB** | **53.2 MB** | Interactive foreground only (0% when closed) | **694 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

```text
Finished `test` profile [unoptimized + debuginfo] target(s) in 0.45s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/1af30ac0b61cdb06\out\omnimeter_sensors-1af30ac0b61cdb06.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=69C selected=69C memory-clock=1600MHz
CPU driver reading: Some(76.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(26.879488), cores_watts: Some(11.326619) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 3337 bytes, Windows bounds 3337..=3337
tx: 1192 bytes, Windows bounds 1192..=1192
rx: 3548 bytes, Windows bounds 3548..=3548
tx: 1093 bytes, Windows bounds 1093..=1093
rx: 13105 bytes, Windows bounds 13105..=13105
tx: 9686 bytes, Windows bounds 9686..=9686
rx: 2557 bytes, Windows bounds 2557..=2557
tx: 2796 bytes, Windows bounds 2796..=2796
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 38 filtered out; finished in 4.01s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```
