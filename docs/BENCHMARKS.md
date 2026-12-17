# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (`OMNIMETER_DATA_DIR` sandbox) on **2026-12-17 08:19 UTC**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | `v2.4.0` (Release LTO binaries in `target\release-installer\release`) |
| **Operating System** | Microsoft Windows 11 Home Single Language (10.0.26300, 64-bit) |
| **CPU / Logical Threads** | AMD Ryzen 5 5600H with Radeon Graphics (12 logical threads) |
| **Installed Physical RAM** | 15.4 GB (15773 MB) |
| **Release Binary Sizes** | `omnimeter.exe` 7.65 MB · `omnimeter-studio.exe` 47.19 MB · `omnimeter-service.exe` 0.58 MB |
| **Installer Artifact** | 16.7 MB (17511809 bytes) · `BE186A5C08FD69BE66AFEBB1EC1C108728F6D041D34F9B705B182B266D793D98` |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **12-second** steady-state background run of `omnimeter.exe --background` and a cold window launch of `omnimeter-studio.exe`:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **`omnimeter.exe --background`** *(Balanced steady-state)* | **61.19 MB** | **23.53 MB** *(peak 26.28 MB)* | **0.214%** *(across 12 threads)* | Immediate tray + Direct2D pill loop |
| **`omnimeter-studio.exe`** *(Cold GPUI DX11 window launch + 2s settle)* | **99.12 MB** | **56.98 MB** | Interactive foreground only (0% when closed) | **712 ms** |

*(Script: [`scripts/benchmark.ps1`](../scripts/benchmark.ps1). Measurements in decimal MB = `1024^2` PowerShell `1MB` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed `cargo test --locked -p omnimeter-sensors -- --ignored` directly against this Windows host hardware (exit code: **0**):

```text
Compiling omnimeter-ipc v2.4.0 (C:\Users\mp902\.gemini\antigravity\scratch\omnimeter\crates\omnimeter-ipc)
   Compiling omnimeter-core v2.4.0 (C:\Users\mp902\.gemini\antigravity\scratch\omnimeter\crates\omnimeter-core)
   Compiling omnimeter-sensors v2.4.0 (C:\Users\mp902\.gemini\antigravity\scratch\omnimeter\crates\omnimeter-sensors)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 26.42s
     Running unittests src\lib.rs (target\debug\build\omnimeter-sensors/f327a8e90e83ef2f\out\omnimeter_sensors-f327a8e90e83ef2f.exe)

running 3 tests
vendor=1002 luid=0x00000000_0x0000c5a3 AMD Radeon(TM) Graphics Windows=68C selected=68C memory-clock=1600MHz
CPU driver reading: Some(75.0)
test gpu::compare_windows_and_selected_gpu_sensors ... ok
Live Windows Energy Meter reading: CpuPowerReading { package_watts: Some(18.502583), cores_watts: Some(7.5236) }
test cpu_power::tests::live_windows_energy_meter_sample_if_supported ... ok
rx: 246 bytes, Windows bounds 246..=246
tx: 222 bytes, Windows bounds 222..=222
rx: 9682 bytes, Windows bounds 9682..=9682
tx: 46103 bytes, Windows bounds 46103..=46103
rx: 21938 bytes, Windows bounds 21938..=21938
tx: 10320 bytes, Windows bounds 10320..=10320
rx: 5802 bytes, Windows bounds 5802..=5802
tx: 4326 bytes, Windows bounds 4326..=4326
test network::live_counter_tests::selected_adapter_bytes_match_windows_counter_bounds ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 37 filtered out; finished in 4.01s

   Doc-tests omnimeter_sensors

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```
