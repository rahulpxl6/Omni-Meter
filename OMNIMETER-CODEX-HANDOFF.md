# OmniMeter — Engineering Handoff (`v2.0.0` `fbf9389` → `v2.0.4` Latest)

This document summarizes everything implemented, fixed, refactored, built, and deployed on the local `main` branch of `omnimeter` **from the moment Codex hit its quota limit during the `v2.0.4` codebase audit** (just after `fbf9389`) through our latest session changes (`1c3cbb1`), so Codex can immediately resume with full context.

> [!IMPORTANT]
> **Repository & Deployment Status**
> - **Branch:** Local `main` (`29` commits from `a119261` through `1c3cbb1`, plus this handoff doc commit).
> - **Workspace Version:** `2.0.4` ([Cargo.toml](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/Cargo.toml#L14)).
> - **Git Remote:** Intentionally **unpushed** (`git push` withheld until user explicitly requests push / Authenticode signing).
> - **Live Runtime:** Updated `omnimeter.exe` and `omnimeter-studio.exe` are built in [target/release-installer/release](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/target/release-installer/release), synced to `target\release\` and `C:\Users\mp902\AppData\Local\Programs\OmniMeter\`, and running (`omnimeter.exe --background`, `omnimeter-studio.exe`, and `omnimeter-service`).
> - **Code Signing:** Hooks in [build.ps1](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/build.ps1) and [omnimeter.iss](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/omnimeter.iss) remain ready whenever `-SignThumbprint` or `-PfxPath` is supplied.

---

## 1. Complete Commit Chronology (`fbf9389` → `1c3cbb1`)

### Phase A: Finishing Codex's Interrupted `v2.0.4` Audit (`a119261` → `da52608`)
| Commit | Date (`+0530`) | Subject & Highlights |
| :--- | :--- | :--- |
| `a119261` | `2026-12-02 12:33:07` | `core, sensors, storage: add PDH standby counters, DST-safe hour queries, and drop SpeedMeter startup import` — PDH Standby Cache counters in [memory.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/memory.rs), DST-safe `apps_for_hour` + isolated `tempfile::tempdir()` storage tests in [lib.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-storage/src/lib.rs). |
| `ea662a0` | `2026-12-02 12:33:08` | `agent: throttle auto-hide taskbar UIA queries and relabel OSD rate to Present/s` — UIA throttling in [taskbar.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/taskbar.rs), consistent `Present/s` OSD metric label. |
| `8c998e8` | `2026-12-02 12:33:08` | `studio: polish UI transitions, independent history charts, telemetry diagnostics, and OmniMeter-only restore` — independent non-stacked History charts (`Compute`, `Temp`, `Peak Speed`), fade transitions, Telemetry Diagnostics, SpeedMeter restore title cleanup. |
| `da52608` | `2026-12-02 12:33:08` | `release: bump workspace to v2.0.4, verify Authenticode signatures, and update README` — `signtool verify /pa` installer checks and [README.md](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/README.md) updates. |

### Phase B: Theme Engine, Connected UX, History & Taskbar Polish (`43f990a` → `9ebcb28`)
| Commit | Date (`+0530`) | Subject & Highlights |
| :--- | :--- | :--- |
| `43f990a` | `2026-12-02 13:58:26` | `studio, core, agent: align live chart crosshairs, equalize preset cards, and add 12-theme gallery with Custom Theme Studio` — added `ThemePreset` (8 dark + light + Custom Theme Studio) and [theme_engine.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/theme_engine.rs) synced with agent pill palettes & [designer.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/designer.rs). |
| `aabccd2` | `2026-12-02 14:11:21` | `studio, core: top-align preset and theme card text and tighten chip spacing` |
| `cbef411` | `2026-12-02 14:21:08` | `studio: separate Usage & History scale switcher from navigation and export toolbar` |
| `f687483` | `2026-12-02 14:52:44` | `storage, agent, studio: deduplicate NT device-path apps and fix pinned spike History and Activity drill-downs` — translated `\Device\HarddiskVolume...` NT paths to DOS drive paths across [sys.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/sys.rs), [apps.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/apps.rs), and [app_icons.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/app_icons.rs). |
| `71cd224` | `2026-12-02 15:04:13` | `studio: split Activity inspector actions onto second row and rename Disk I/O column` |
| `1560559` | `2026-12-02 15:12:41` | `studio: replace dotted process micro-bars with smooth CPU and Net sparkline wells` |
| `fd0e0f8` | `2026-12-02 15:21:27` | `studio: anchor Usage & History metric tabs to the right to prevent layout shift` |
| `80fcbe3` | `2026-12-02 15:35:23` | `studio: add scrollable Top apps list and full 30-day timeline trend in History` |
| `d2c9f7f` | `2026-12-02 15:56:30` | `studio: auto-size ActivityTable columns to item content and table viewport` |
| `2e9d071` | `2026-12-02 17:49:28` | `Refine connected UX, shortcuts, HUD, selection sync, and agent integration` — improved `Ctrl+K` Command Palette (`hud.rs`), keyboard shortcuts, and cross-page navigation. |
| `edc2012` | `2026-12-02 18:30:47` | `Fix AC battery power label, nested scroll isolation, language cleanup, and HUD/shortcut polish` — trimmed stale localization clutter in [i18n.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/i18n.rs) and fixed Hardware battery labels. |
| `4d6011c` | `2026-12-02 23:56:24` | `Fix floating pill transition & topmost, decimal MB/s & Compact defaults, and palette Enter-confirm + fade` |
| `9de5205` | `2026-12-03 01:03:08` | `Fix adaptive defaults, docked taskbar contrast, live theme sync, and real-time history` — live today delta projection into History charts before 60s flush commits. |
| `9ebcb28` | `2026-12-03 01:54:36` | `Blend docked pill with taskbar, fix hide-on-close, and fix menu z-order` |

### Phase C: Digital Wellbeing & Screen Time Architecture (`b6ed119` → `d1d85b4`)
| Commit | Date (`+0530`) | Subject & Highlights |
| :--- | :--- | :--- |
| `b6ed119` | `2026-12-03 04:48:20` | `feat(wellbeing): add Digital Wellbeing Screen Time, Focus timer, site context tracking, and cross-app integrations` — introduced [wellbeing.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/wellbeing.rs), SQLite `focus_*` tables, `ScreenTimeSnapshot` in [shm.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/shm.rs), Screen Time page [screentime.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/screentime.rs), Focus session commands, 20-20-20 Eye-Rest reminders, bedtime wind-down, daily & per-app limits. |
| `51aa7a0` | `2026-12-03 13:09:13` | `polish(wellbeing): friendly app names, workspace category fix, Deep Work & Peak chips, cleaner Screen Time layout` |
| `0502090` | `2026-12-03 13:51:49` | `feat(wellbeing): desktop multitasking states, OS overlay filtering, and smart context categories` — added `AppActivityState` (`Foreground`, `VisibleSplit`, `BgAudio`, `BgWorking`, `BgOpen`, `Minimized`), `LiveWindowApp`, window occlusion detection, `Right Now on Your PC` live multitasking card, and smart browser-site category attribution. |
| `086ee72` | `2026-12-03 14:13:58` | `feat(wellbeing): 12-category taxonomy, PE/UWP app naming, Focus Score, and inline site overrides` — expanded `AppCategory` to 12 categories (`CodeDev`, `AiResearch`, `Creative`, `Office`, `Communication`, `Social`, `Entertainment`, `Audio`, `Gaming`, `Browsers`, `Utilities`, `Other`) with `ProductivityTier`, PE version-info / UWP display resolution, Focus Score pill, and inline app/site category override UI. |
| `3e17960` | `2026-12-03 14:32:44` | `fix(screentime): promote 30d inspector above columns, trap panel scroll, normalize sites, exclude self-app` — fixed corner scroll propagation leaks, promoted Screen Time `30-Day Trend` above the 2-col layout, added `canonical_context_name`, and added `exclude_self_app`. |
| `d1d85b4` | `2026-12-03 15:32:49` | `feat(screentime,pill): add Sites & Workspaces category/app grouping and unify stacked pill vertical geometry` — added `Top List` \| `By Category` \| `By App` grouping in Sites & Workspaces and unified vertical alignment/spacing across pill chips & stacked bars in [pill_layout.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/pill_layout.rs). |

### Phase D: Global Formatting & Unit Defaults (`d6213d0`, `233ad41`)
| Commit | Date (`+0530`) | Subject & Highlights |
| :--- | :--- | :--- |
| `d6213d0` | `2026-12-03 14:49:50` | `feat(settings): add System/12h/24h time format option across app` — added `ClockFormat` (`System`, `Hour12`, `Hour24`), Windows locale lookup in `sys.rs`, and unified clock helpers across charts, series tooltips, Screen Time, Usage History, and Settings. |
| `233ad41` | `2026-12-03 15:06:38` | `feat(units): make decimal KB/MB/GB the consistent default across core, Studio, and pill menu` — set `decimal_gb = true` as consistent default across `config.rs`, `format.rs`, `limits.rs`, Studio preferences, and tray/pill readouts (toggleable between `GB (1000³)` and `GiB (1024³)`). |

### Phase E: Latest Polish — Hourly Contexts, Usage History Parity, Card Alignment & Notifications (`5daf1e5` → `1c3cbb1`)
| Commit | Date (`+0530`) | Subject & Highlights |
| :--- | :--- | :--- |
| `5daf1e5` | `2026-12-03 16:45:03` | `Add hourly site/workspace tracking, upgrade Usage History, and equalize panel heights` — added `context_focus_hour` table + `focus_contexts_for_hour` query in SQLite, upgraded [history.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/history.rs) with `merge_history_apps`, `Top Apps` \| `Categories` tabs, DL/UL split bars, and full-width `30-Day Trend`, and moved Screen Time `Month` Calendar full-width below an equalized 2-col row. |
| `369f589` | `2026-12-03 17:31:17` | `Fix Usage History row overlaps, expand app categories, and track split/audio sites hourly` — switched crowded single-line app/category rows in [history.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/history.rs) and [screentime.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/screentime.rs) to clean non-overlapping rows with `.overflow_hidden()`, added `VisibleSplit` + `BgAudio` site attribution in [main.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1254-L1278), and categorized common Windows/Office/Codex/Defender/Updater executables in `config.rs`. |
| `1c3cbb1` | `2026-12-03 17:59:43` | `Upgrade toast notifications, alert timeline badges, and equal-height Top Apps cards` — replaced the broken `64×64` half-arc toast logo in [tray.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/tray.rs) with `128×128` 2×2 supersampled symmetrical gauge badges (`toast-badge-v3.png`, `toast-warn-v3.png`, `toast-wellbeing-v3.png`), added structured `Tray::notify_card` multi-line toast XML with context attribution & action buttons, humanized `Recent Alert Event Timeline` badges in [settings.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/settings.rs#L27-L56), polished Studio's bottom toast banner, and dynamically sized `Top Apps` scroll viewports to sibling card height to remove bottom-edge empty gaps. |

---

## 2. Current Crate & Schema Architecture (`v2.0.4`)

### Workspace Highlights by Crate
- **`omnimeter-core`**:
  - [config.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/config.rs): `ThemePreset`, `CustomTheme`, `AppCategory` (12 categories + productivity tiers + `classify_context_for_app`), `WellbeingConfig` (`track_window_context`, `track_background_states`, `ignore_os_shell_overlays`, `exclude_self_app`, `smart_context_categories`, per-app `app_limits`, `category_overrides`, `site_category_overrides`), `ClockFormat`, `friendly_app_name`, `canonical_context_name`, decimal `GB` default.
  - [format.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/format.rs), [sys.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/sys.rs), [pill_layout.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/pill_layout.rs): Windows PE/UWP app-name resolution, NT device path normalization, `12h`/`24h` clock formatting helpers, and unified pill layout metrics.
- **`omnimeter-sensors`**:
  - [wellbeing.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/wellbeing.rs): Enumerates top-level desktop windows with occlusion checks, `active_audio_pids()`, `user_idle_secs()`, browser tab/site normalization (`extract_window_context`), editor workspace detection, and `minimize_window`.
  - [memory.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/memory.rs): PDH Standby Cache counters alongside physical RAM usage.
- **`omnimeter-ipc`**:
  - [shm.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/shm.rs): `AppActivityState`, `LiveWindowApp`, `ScreenTimeSnapshot` (focus timer state, daily active/split/bg/battery seconds, switches, eye-break countdown).
  - [control.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/control.rs): Added Wellbeing control commands (`StartFocus`, `StopFocus`, `ToggleScreenTracking`, navigation to `StudioPage::ScreenTime`).
- **`omnimeter-storage`**:
  - [lib.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-storage/src/lib.rs): SQLite `telemetry.db` now maintains **16 tables**: `minute`, `day`, `app`, `app_day`, `app_hour`, `minute_samples`, `committed_bucket`, `alert_events`, `focus_day`, `focus_hour`, `app_focus_day`, `app_focus_hour`, `context_focus_day`, `context_focus_hour`, `sqlite_sequence`, and `meta`, plus full `focus_*` query APIs (`focus_day_totals`, `focus_hours_of_day`, `focus_days_of_month`, `focus_months_of_year`, `focus_years_summary`, `focus_apps_between`, `focus_apps_for_hour`, `focus_contexts_between`, `focus_contexts_for_hour`, `focus_app_history_series`).
- **`omnimeter-agent`**:
  - [main.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs): 1s wellbeing accounting for foreground, split-screen, background audio/work, minimized apps, break/bedtime/limit checks, and per-hour/day context flushing (`context_focus_hour` + `context_focus_day`).
  - [tray.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/tray.rs): `ToastStyle` (`Telemetry`, `Warning`, `Wellbeing`), 2×2 supersampled `128×128` PNG badge generator (`toast-*-v3.png`), `Tray::notify_card` structured WinRT Toast notifications with action buttons.
- **`omnimeter-studio`**:
  - [screentime.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/screentime.rs): Full Digital Wellbeing page with Focus controls, live `Right Now on Your PC` strip, interactive hourly/daily/monthly/annual chart (`Focused vs BG Work` \| `AC vs Battery`), `Categories` + `Focus Balance` + `Day Rhythm`, `Top Apps` \| `Sites & Workspaces` (`Top List` \| `By Category` \| `By App`), promoted full-width `30-Day Trend` inspector with inline Category Overrides & Daily Caps, equalized panel heights, and `Month` Calendar below.
  - [history.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/history.rs): Shares [category_color](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/mod.rs#L43-L45), deduplicates store app builds (`merge_history_apps`), adds `Top Apps` \| `Categories` tabs, category filtering, stacked DL/UL progress bars, promoted full-width `30-Day Trend`, and equalized `Calendar` \| `Top Apps` heights in `Month` view.
  - [settings.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/settings.rs), [designer.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages/designer.rs), [theme_engine.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/theme_engine.rs), [hud.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/hud.rs), [main.rs](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs).

---

## 3. Latest Verification & Deployment Baseline (`1c3cbb1`)

Verified after the latest code edits via [build.ps1](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/build.ps1):

| Check | Outcome | Observed Counts / Notes |
| :--- | :--- | :--- |
| Strict Clippy Gate | **0 warnings / 0 errors** | `cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings` |
| Workspace Unit Tests | **96 passed, 0 failed, 2 ignored** | `cargo test --locked --workspace` (`omnimeter-agent`: 12, `omnimeter-core`: 16, `omnimeter-ipc`: 8, `omnimeter-sensors`: 22 passed + 2 ignored live-hardware tests, `omnimeter-service`: 1, `omnimeter-storage`: 14, `omnimeter-studio`: 23) |
| Release Build & Installer | **Succeeded** | Compiled `release` workspace + Inno Setup 6.7.3 -> [OmniMeter-Setup-2.0.4.exe](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/Output/OmniMeter-Setup-2.0.4.exe) (unsigned locally) |
| Live Local Deployment | **Running & Hash-Verified** | `omnimeter.exe` (SHA-256 `39B74EDC...`, `PID 3584`) & `omnimeter-studio.exe` (SHA-256 `2E09DCBA...`, `PID 8796`) + `omnimeter-service` (`PID 17332`) |

---

## 4. Operational Notes for Codex Picking Up Next

1. **Pre-Upgrade Historical Hourly Contexts (`2026-12-03` 9:00 AM–3:59 PM):**
   - `context_focus_hour` was introduced in `5daf1e5` (`~16:45` local time on `2026-12-03`). Hours logged earlier (`09:00–15:59`) exist in `app_focus_hour` and rolled up into daily `context_focus_day`, so clicking `1:00 PM` or `3:00 PM` shows `"No website or workspace rows saved for this hour."` with a one-click **"Show full day sites & workspaces"** reset button, whereas hours `16:00+` (`4:00 PM`, `5:00 PM`, and all future hours) populate full per-hour sites & workspaces.
2. **Release Signing & Pushing:**
   - Local `main` remains intentionally **unpushed**. Do not run `git push` or create remote tags unless explicitly requested by the user.
   - To produce signed release installers, invoke `.\installer\build.ps1` with `-SignThumbprint` or `-PfxPath` / `-PfxPassword`.
3. **Deployment Gotcha When Rebuilding While Agent Runs:**
   - [build.ps1](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/build.ps1) builds into `target\release-installer\release\` so active processes don't lock compilation, so after building always stop `omnimeter` & `omnimeter-studio`, copy both `.exe`s to `target\release\` and `%LOCALAPPDATA%\Programs\OmniMeter\`, verify `Get-FileHash`, and relaunch.
