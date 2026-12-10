# Contributing to OmniMeter

Thanks for helping make **OmniMeter** faster, cleaner, and more accurate on Windows 11/10!

## Workspace Overview

| Crate / Folder | Purpose |
| :--- | :--- |
| `crates/omnimeter-ipc` | Pure `#[repr(C)]` lock-free shared-memory ring (`Local\OmniMeter.Bus.v9`), service flow table (`Global\OmniMeter.Service.v1`), and named-pipe control channel |
| `crates/omnimeter-core` | Atomic `config.json`, 12-category app/site taxonomy, unit/clock formatters, OS DPI text-scale sync, and HTTPS updater |
| `crates/omnimeter-sensors` | RAPL Energy Meter watts, AMD SMU / PawnIO MSR, WDDM/DXGI GPU metrics, NVMe SMART temps, SMBIOS Type 3 chassis & ACPI BMS battery detection, ICMP/DNS probes |
| `crates/omnimeter-storage` | 16-table SQLite TSDB v2 (`telemetry.db`), WAL rollups, `.pending/` crash journal, rotating backups, and CSV/JSON exports |
| `crates/omnimeter-service` | Optional `OmniMeterTelemetry` Windows `LocalService` for elevated ETW L4 traffic attribution & Standby RAM trim |
| `crates/omnimeter-agent` | Always-on 1 Hz collector, Win32/Direct2D Taskbar Pill (`Docked`, `Floating`, `Separate`), Gaming OSD v2, WinRT notifications & hotkeys |
| `crates/omnimeter-studio` | Hardware-accelerated GPUI (DX11) multi-view desktop studio + `Ctrl+Alt+Space` global Command HUD |
| `web/` | Next.js 16 + Tailwind showcase website, interactive Pill Sandbox, `/docs`, `/changelog`, and release feeds |

## Local Development Setup (Windows 11/10 x64)

### Prerequisites
- **Rust** `1.80+` with `clippy` and `rustfmt`
- **Windows 10/11 SDK** providing `fxc.exe` (set `$env:GPUI_FXC_PATH` if not in `PATH`, needed to compile GPUI HLSL shaders)
- **Node.js 22+** (only if editing `web/`)
- **Inno Setup 6.7+** (optional, for building `OmniMeter-Setup-<version>.exe`)

### Checks Before Opening a Pull Request

```powershell
# Locate fxc.exe for GPUI shader compilation if needed
$env:GPUI_FXC_PATH = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\fxc.exe" | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName)

# 1. Rust formatting, strict Clippy lints & unit tests
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace

# 2. Optional: live hardware sensor integration checks on your machine
cargo test --locked -p omnimeter-sensors -- --ignored
```

If your changes touch `web/`:

```powershell
cd web
npm ci
npm run lint
npm run build
```

## Pull Request Guidelines

- Keep PRs focused and scoped (avoid mixing unrelated formatting churn with feature changes).
- Preserve existing `#[repr(C)]` POD layout discipline inside `crates/omnimeter-ipc`—never place non-POD Rust types (`Option<T>`, `String`, `Vec<T>`) across shared memory.
- Update or add unit tests when changing sensor math, DB rollups, unit formatters, or config migrations.
- For UI tweaks in Studio, Pill, OSD, or `web/`, attach before/after screenshots in your PR description.
