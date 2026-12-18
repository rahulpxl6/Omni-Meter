# Security Policy

## Local-First Privacy Architecture

OmniMeter is engineered to run **100% locally** on Windows 11 / Windows 10 (1809+ `x64`):

- **Zero Telemetry Cloud:** OmniMeter never uploads process lists, window titles, URLs, network counters, SRUM records, or hardware sensor readings to any remote server.
- **Local SQLite Storage, Encrypted Backups & Privacy Controls:** Time-series metrics (`telemetry.db`, 21 tables / Schema v5), rotating backups, AES-256-GCM / Windows DPAPI encrypted `.ombak` snapshots, and logs remain strictly inside `%LOCALAPPDATA%\OmniMeter` (`OMNIMETER_DATA_DIR` when isolated, or user-chosen custom DB path). Screen Time supports one-click **Global Privacy Pause**, configurable exe/domain exclusion lists, optional **Domain-Only Browser Mode**, and automatic **Private / Incognito** suppression before any title is parsed or stored.
- **Transparent Outbound Activity:** Outbound network connections occur strictly for:
  - User-configured ICMP / DNS / gateway latency probes (default `1.1.1.1` when enabled, switchable or turnable off)
  - Optional manual or scheduled release metadata checks querying HTTPS-pinned endpoints `https://omni-meter.vercel.app/api/release/latest` and `https://api.github.com/repos/rahulpxl6/Omni-Meter/releases/latest` (installer downloads enforce safe filename sanitization and HTTPS host allowlisting).
- **Session-Isolated Least-Privilege Service:** The optional `OmniMeterTelemetry` service (`omnimeter-service.exe`, verified and installed under protected `%ProgramFiles%\OmniMeter`) runs as `LocalService` to publish session-scoped Kernel ETW L4 traffic flows (`Global\OmniMeter.Service.v5.S<session>`) over strict SID-restricted ACLs (`LocalSystem` + `LocalService` + owning session user) and execute scoped working-set (`EmptyWorkingSet`) trim / LAN policy commands over a bounded overlapped named pipe (`\\.\pipe\OmniMeter.Control.v1`, local clients only). See [PRIVACY.md](PRIVACY.md) and [ARCHITECTURE.md](ARCHITECTURE.md).
- **Spreadsheet Formula Neutralization:** CSV exporters neutralize leading formula triggers (`=`, `+`, `-`, `@`, `\t`, `\r`) via `tsdb::csv_cell` so untrusted process names or browser titles cannot execute formulas in Excel.

## Verifying Official Releases

Every release artifact published on [GitHub Releases](https://github.com/rahulpxl6/Omni-Meter/releases) and [`omni-meter.vercel.app/changelog`](https://omni-meter.vercel.app/changelog) includes **SHA-256 checksums** and `.sha256` sidecars. Verify before running:

```powershell
Get-FileHash .\OmniMeter-Setup-2.6.0.exe -Algorithm SHA256
Get-FileHash .\OmniMeter-2.6.0-portable-x64.zip -Algorithm SHA256
```

Compare the output hash against the exact checksum published on the release page (`7939ABA975132DBA17B709FDBD22D44AF8C5EAAB3FFA9B1BD9608534AF2491E8` for the `v2.6.0` installer, `C7EEEDB1C5D44EFB820CB2237C98758FC3C447E03DA351FF484BC6BBC397C411` for `v2.6.0` portable x64).

## Supported Versions

Security and stability fixes are shipped for the latest minor release line (`2.6.x`).

## Reporting a Vulnerability

If you discover a privilege escalation risk, IPC shared-memory validation bug, parser issue, or updater vulnerability:

1. **Please report privately** via [GitHub Security Advisories](https://github.com/rahulpxl6/Omni-Meter/security/advisories/new) instead of opening a public issue.
2. Include reproduction steps, Windows build version, OmniMeter version, and affected binary/crate (`omnimeter-service.exe`, `omnimeter.exe`, `omnimeter-studio.exe`, or `web/`).
3. Expect an initial acknowledgment within 72 hours.
