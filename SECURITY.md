# Security Policy

## Local-First Privacy Architecture

OmniMeter is engineered to run **100% locally** on Windows 11 / 10 (`x64`):

- **Zero Telemetry Cloud:** OmniMeter never uploads process lists, window titles, URLs, network counters, or hardware sensor readings to any remote server.
- **Local SQLite Storage:** Time-series metrics (`telemetry.db`), rotating backups, and logs remain strictly inside `%LOCALAPPDATA%\OmniMeter` (`OMNIMETER_DATA_DIR` when isolated).
- **Minimal Network Activity:** Outbound connections occur only for:
  - User-configured ICMP / DNS / gateway latency probes (e.g., `1.1.1.1`)
  - Optional manual or scheduled release metadata checks querying `https://omni-meter.vercel.app/api/release/latest` and `https://api.github.com/repos/rahulpxl6/Omni-Meter/releases/latest`
- **Least-Privilege Service Isolation:** The optional `OmniMeterTelemetry` service (`omnimeter-service.exe`) runs solely to collect Kernel ETW L4 traffic flows (`Global\OmniMeter.Service.v1`) and perform on-demand Standby RAM / Working-Set trims over a scoped named pipe (`\\.\pipe\OmniMeter.Control.v1`).

## Verifying Official Releases

Every release binary published on [GitHub Releases](https://github.com/rahulpxl6/Omni-Meter/releases) and [`omni-meter.vercel.app/changelog`](https://omni-meter.vercel.app/changelog) includes a **SHA-256 checksum**. Verify before running:

```powershell
Get-FileHash .\OmniMeter-Setup-2.3.0.exe -Algorithm SHA256
```

Compare the output hash against the exact checksum published on the release page (`643A9666A646AF005D85B6012AC69F532D204B2308150184688E7B49B93E55F9` for `v2.3.0`).

## Supported Versions

Security and stability fixes are shipped for the latest minor release line (`2.3.x`).

## Reporting a Vulnerability

If you discover a privilege escalation risk, IPC shared-memory validation bug, parser issue, or updater vulnerability:

1. **Please report privately** via [GitHub Security Advisories](https://github.com/rahulpxl6/Omni-Meter/security/advisories/new) instead of opening a public issue.
2. Include reproduction steps, Windows build version, OmniMeter version, and affected binary/crate (`omnimeter-service.exe`, `omnimeter.exe`, `omnimeter-studio.exe`, or `web/`).
3. Expect an initial acknowledgment within 72 hours.
