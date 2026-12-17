# Privacy Architecture & Data Controls

OmniMeter is local-first software. All collected telemetry stays on your Windows machine.

## What Stays Local

- **Time-series & Screen Time database:** Stored in `%LOCALAPPDATA%\OmniMeter\telemetry.db` (or a user-selected folder tracked via `db_location.txt`, or `%OMNIMETER_DATA_DIR%` when isolated).
- **Window titles & website contexts:** Parsed locally in memory inside `omnimeter.exe` using explicit suffix/domain rules. Nothing is transmitted externally.
- **OS SRUM import (`powercfg /srumutil`):** Stored separately in `srum_app_day` and never mixed silently into live OmniMeter collector rows.

## Built-in Privacy Controls

1. **Global Privacy Pause:** Toggle immediately from **Preferences -> General**, **Command Palette (`Ctrl+K` / `Ctrl+Alt+Space`)**, or the **Tray Menu**. While paused, Screen Time, website/title capture, per-app network attribution, and history minute app rows pause immediately while aggregate CPU/RAM/adapter health counters remain functional.
2. **Private / Incognito Browsing Suppression:** Browser titles containing `InPrivate`, `Incognito`, or `Private Browsing` patterns are suppressed before normalization or DB storage.
3. **Domain-Only Browser Mode:** Stores normalized site/domain categories instead of specific page window titles.
4. **App & Domain Exclusions:** Manage exact executable (`.exe`) and domain exclusions under **Preferences -> Wellbeing**. Excluded apps and domains are omitted from Screen Time tracking, minute attribution, hourly app alerts, and unattended traffic alerts.
5. **Independent Context Retention & Wipe:** Set website/title history retention (`7d` / `30d` / `90d` / `365d`) separately from aggregate traffic history, or wipe saved titles while preserving app totals.
6. **Encrypted `.ombak` Backups:** Manual backups support AES-256-GCM + PBKDF2-HMAC-SHA256 (`100,000` iterations) with a user passphrase, or passwordless Windows DPAPI encryption (`CryptProtectData` bound to current Windows user). Scheduled automatic backups can also be encrypted in **Preferences -> Maintenance**.

## Outbound Network Activity

OmniMeter makes outbound network requests **only** for:

1. **Latency probes:** Optional ICMP echo (default `1.1.1.1`, gateway echo when enabled) and on-demand DNS/Traceroute tools triggered by the user in **Network & Ping**.
2. **Update checks:** Optional HTTPS GET to pinned endpoints (`https://omni-meter.vercel.app/api/release/latest` and `https://api.github.com/repos/<owner>/<repo>/releases/latest`). Automatic startup update checks can be turned off in **Preferences -> Maintenance**.
