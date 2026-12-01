# OmniMeter v1.9.0 → v2.0.0 Master Audit, Butterfly-Effect Map & Execution Blueprint

> **Audit Scope:** All 15 v1.9.0 UI screenshots (`Live Monitor`, `Apps & Processes`, `System & Health`, `Usage History`, `Network & Ping`, `Pill Studio`, `Preferences`) cross-checked end-to-end against every workspace crate (`omnimeter-core`, `omnimeter-ipc`, `omnimeter-sensors`, `omnimeter-storage`, `omnimeter-service`, `omnimeter-agent`, `omnimeter-studio`) and [`installer/omnimeter.iss`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/omnimeter.iss).
>
> **How to use this document:** Start with **Section A** to understand how changes ripple across crates, browse **Section B** for the full prioritized inventory (`P0`–`P4`), and execute **Section C** phase-by-phase cleanly without regressions.

---

## Quick Navigation Index

| Section | Focus | Item Count |
| :--- | :--- | :---: |
| **A. Butterfly-Effect Architecture Webs** | Cross-crate causal chains showing upstream root causes & downstream blast radius | 6 webs |
| **B1. `P0` — Bugs, Safety & Hardware Accuracy** | Data corruption risks, missing sensor metrics, OS edge-case bugs, destructive 1-click guards | 12 items |
| **B2. `P1` — Studio UI/UX, Decluttering & Control Clarity** | Screenshot visual flaws, duplicated controls, truncated text, context-aware Pill Studio | 12 items |
| **B3. `P2` — Navigation, Keyboard Flow, Palette & Pill UX** | Click-through KPI/chart links, `Ctrl+1..7`, `Ctrl+K`/`--hud` polish, instant pill click | 7 items |
| **B4. `P3` — High-Value Features & Live Telemetry** | `By App` + Disk R/W, Quota banners & bar sync, History auto-refresh, Tray tooltip, Alert tints | 8 items |
| **B5. `P4` — System Design & Core Foundation** | Idle UIA/render/IPC CPU reduction, async sensor split, OS events, codebase modularization | 8 items |
| **C. Implementation-Ready Phased Execution Plan** | Ordered topological stages (`1 → 2A → 2B → 3 → 4 → 5 → 6`) + test gates | 7 stages |

---

## A. System-Wide Butterfly-Effect Recursion Chains

Fixing a symptom in one UI file without updating its upstream or downstream crate leaves torn behavior. Every issue in OmniMeter belongs to one of these **6 interconnected dependency webs**:

```mermaid
flowchart LR
    C["omnimeter-core\n(config · limits · format · pill_layout)"] --> I["omnimeter-ipc\n(shm · control · locking)"]
    S["omnimeter-sensors + service\n(etw · processes · gpu · probe · thermal · battery)"] --> A["omnimeter-agent\n(sampling · apps · render · widget · taskbar · tray)"]
    I --> A
    A --> DB["omnimeter-storage\n(SQLite WAL · minute · app_day · app_hour)"]
    I --> U["omnimeter-studio\n(main · pages · hud · pill_preview · theme_engine)"]
    DB --> U
    C --> U
    INST["installer/omnimeter.iss"] -. upgrades .-> A
    INST -. upgrades .-> U
```

### Web 1 — Units, Quotas & Pill Bar (`config.rs` → `limits.rs` → `format.rs` → `agent` → `pill_preview.rs` → `pages.rs`)
1. Enabling `Limits::decimal_gb = true` changes threshold bytes in `Limit::bytes_with_unit`, **which breaks** [`limits::limit_text`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/limits.rs#L75-L82) and [`Usage::summary`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/limits.rs#L106-L108) (both hardcode `1024³` `GiB`, displaying a `100 GB` cap as `93.1 GiB`) and leaves `"{:.0} GiB"` hardcoded on Preferences Daily/Weekly/Monthly steppers ([`pages.rs:3490,3513,3541`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L3490)).
2. Upstream, [`omnimeter-agent/src/main.rs:466`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L466) already computes `limit_bar` (`limits::for_bar`) and triggers `limits.notify` alerts—**but** `Preferences → Data limits` exposes no UI toggle for either, `Usage History` displays no quota progress banner, and [`pill_preview.rs`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pill_preview.rs) never draws the quota bar seen on the real Direct2D pill ([`render.rs:544-563`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/render.rs#L544-L563)).

### Web 2 — Per-App ETW Traffic & Dormant Disk I/O (`service/etw.rs` + `processes.rs` → `apps.rs` → `agent/main.rs` → `storage` → `studio` → `hud.rs`)
1. During idle 1-second ticks, [`apps.rs:205`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/apps.rs#L205) omits processes with zero traffic from `traffic.live`. Downstream, `studio/main.rs:495` drops them from `measured_pids`, causing `Apps & Processes` (Screenshot 2) to print **`—`** identically to `"Capture broken"` and `"0 with measured traffic"`, even when capture is healthy (`Capture active`).
2. Meanwhile, `omnimeter-storage` **already has `disk_read` and `disk_write` columns** in `app_day` and `app_hour` ([`lib.rs:155,165,319,327`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-storage/src/lib.rs#L155-L165)) and `AppDelta` (`lib.rs:54,94`), and [`processes.rs`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/processes.rs) reads `SystemProcessInformation` (`read_transfer_count`/`write_transfer_count`) every second—**yet** [`agent/main.rs:669-677`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L669-L677) initializes `tsdb::AppDelta { ..Default::default() }` and never populates `disk_read` or `disk_write`!
3. Closing the loop on Studio: `Usage History` never auto-refreshes `Today` when minute buckets flush, `Top apps` rows aren't clickable, standalone `--hud` discards `_pid` on `FilterInActivity(_pid)` ([`hud.rs:1427`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/hud.rs#L1427)), and `Apps & Processes` lacks a `By App` grouped tab (even though `hud.rs:90` already implements `build_app_groups`).
4. Upstream in [`counters.rs:90-96,130-137`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-service/src/counters.rs#L90-L96), `Adapters::classify` only marks traffic as `lan` when `is_link_scoped()`, matching a local IP, or `same_subnet` on the NIC prefix—so routed multi-subnet local traffic (Docker/WSL2 virtual switches, VLANs `192.168.2.x` ↔ `.1.x`, Tailscale CGNAT `100.64.0.0/10`, IPv6 ULA `fc00::/7`) leaks into `Internet-only` (`wan_rx`/`wan_tx`) counters.

### Web 3 — Hardware, GPU/VRAM, Disk Space, ACPI & OEM Power (`gpu.rs` + `thermal.rs` + `storage.rs` + `battery_advisor.rs` + `pawnio.rs` → `sampling.rs` → `agent` → `studio`)
1. [`gpu.rs:709-718`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/gpu.rs#L709-L718) sets `vram_used_bytes: u64::MAX` in `dxgi_adapters()` and never queries `IDXGIAdapter3::QueryVideoMemoryInfo` (only NVML fills it), leaving AMD/Intel VRAM at **`VRAM —`** (Screenshots 1, 4, 5). Dual-GPU laptops (`Intel + NVIDIA` / `AMD + NVIDIA`) also bind `Live Monitor` strictly to `gpus.first()` (usually iGPU `#0`), hiding the discrete GPU.
2. [`sampling.rs:66-102`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/sampling.rs#L66-L102) polls `net`, `cpu`, `memory`, `gpu` (`0.5 Hz`), `disk`, `power`, `thermal`, `specs`, and `apps.tick()` synchronously on one thread and passes an empty [`pawnio::HardwareSensors::default()`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/sampling.rs#L87) (while `pawnio.rs:38-47` returns `None`).
3. [`thermal.rs:154`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/thermal.rs#L154) strips the PDH instance name (e.g. `\_TZ.THRM`), making an `88°C` chassis thermistor look alarming in `System & Health` (Screenshot 3).
4. `battery_advisor` confirms OEM 80% caps (`MyASUS` in Screenshot 3) inside **Studio only**—so [`agent/main.rs:534-548`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L534-L548) keeps nagging `"Battery at 80% on AC"`.
5. `Live Monitor` (Screenshot 5) shows `C:` has only `10.51 GiB free`, whereas `System & Health → Graphics & Storage` ([`pages.rs:2197`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L2197), Screenshot 4) shows only `179.1 GiB` with no free/used indicator.

### Web 4 — Ping Consistency, Cadence & Socket Discovery (`probe.rs` → `shm.rs` → `Live Monitor` + `Network & Ping` + `Sidebar`)
- [`probe.rs:69-95`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/probe.rs#L69-L95) resolves hostnames synchronously (`to_socket_addrs()`) every ~2s cycle, filters strictly for IPv4 (`IcmpSendEcho`), and writes discrete probe points onto a 1s `BusSnapshot` grid. Whenever a single probe times out (`7/60 unanswered` in Screenshot 8), `Live Monitor` ([`main.rs:1957`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L1957)), `Network & Ping` ([`pages.rs:898`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L898)), and the Sidebar ([`main.rs:3752`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3752)) snap to `"No recent reply"` / `"—"` instead of gracefully holding last known RTT with a missed-probe cue.

### Web 5 — Desktop Surfaces, Pill Rendering Parity, Power/DPI & Upgrades (`taskbar.rs` + `widget.rs` + `render.rs` + `tray.rs` + `agent` ↔ `installer`)
1. [`agent/main.rs:1420`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1420) subscribes to `TaskbarCreated`, **but lacks** `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, and `WM_POWERBROADCAST`. Disconnecting an external monitor leaves floating pills off-screen because [`widget.rs:275-295`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/widget.rs#L275-L295) never clamps coordinates to `MONITOR_DEFAULTTONEAREST` `rcWork`.
2. [`agent/main.rs:947-970`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L947-L970) gates the **Gaming OSD** behind `!fullscreen_blocked()` (hiding the overlay during fullscreen games!), hardcodes `(18, 18)`, **and passes the taskbar Pill's `&chips_list` + `self.hover_t` straight into `build_scene`**, so users with a network-only taskbar pill see network speeds instead of CPU/GPU/Temp in their Gaming OSD.
3. [`render.rs:453,456`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/render.rs#L453-L456) silently ignores `appearance.opacity` and `appearance.border` when `s.floating == false` (`Docked`), yet `Pill Studio → Appearance` (Screenshot 9) leaves those sliders/toggles active without clarification.
4. `spawn_layout_watcher()` ([`taskbar.rs:268-333`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/taskbar.rs#L268-L333)) walks Explorer's UIAutomation tree every `220ms`/`1600ms` forever even in `Floating` or hidden pill states; [`widget.rs:110`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/widget.rs#L110) delays every single click by `GetDoubleClickTime()` (~500 ms); menu item ID `15` collides ([`agent/main.rs:1212-1224`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1212-L1224)); and [`installer/omnimeter.iss:44,106-115`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/omnimeter.iss#L106-L115) stops `omnimeter.exe` on upgrade **without stopping `OmniMeterTelemetry`** before overwriting `omnimeter-service.exe`.

### Web 6 — Studio Navigation, Performance Loops & Control Plane (`studio/main.rs` + `pages.rs` + `hud.rs` + `control.rs`)
1. Studio binds only `alt-f4`, `ctrl-k`, and `escape` ([`main.rs:4071-4075`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L4071-L4075)), KPI cards/charts/Top Apps aren't clickable drill-downs, and cross-page links don't target exact `SettingsSection` / `Pill Studio` sub-tabs.
2. Meanwhile, Studio's `450 ms` timer (`main.rs:943-985, 1784-1815`) + 60–144 Hz `ease_step` animation (`main.rs:3310-3342`) keep rebuilding data and repainting **even when minimized/hidden in tray or sitting on unrelated pages** (`Preferences`, `Pill Studio`, `Usage History`).
3. [`control.rs:158-200`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/control.rs#L158-L200) services one blocking pipe instance without explicit SDDL permissions (unlike [`locking.rs:24`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/locking.rs#L24)).

---

## B. Prioritized Master Inventory

### B1. `P0` — Critical Bugs, Safety Guards & Hardware Accuracy

1. **Finish `GB (1000³)` vs `GiB (1024³)` Formatting End-to-End**
   - `Limits::decimal_gb` updates threshold math in `Limit::bytes_with_unit`, but [`limits::limit_text`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/limits.rs#L75-L82), [`Usage::summary`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-core/src/limits.rs#L106-L108), and `Preferences → Data limits` steppers ([`pages.rs:3490,3513,3541`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L3490)) hardcode `GiB` (`1024³`).
   - *Fix:* Add unit-aware `format::bytes_decimal` / `limit_text_with_unit` / `Usage::summary_with_unit` and bind `GB` vs `GiB` dynamically in Preferences steppers, notifications, and History quota banners.

2. **Add 2-Step Confirmation Before Killing Processes (`Apps & Processes` + `Command Palette`)**
   - *Safety Bug:* Both [`main.rs:3000-3064`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3000-L3064) (`End Entire App`, `End PID`, `Kill Tree`) and `hud.rs:408-436` terminate processes—including entire multi-window browsers (`brave.exe`)—on a **single accidental click / keypress** with zero confirmation.
   - *Fix:* Require an inline 2-step confirmation (`Confirm End?`) matching `Clear History`, both on the `Apps & Processes` selection strip and in `Ctrl+K` / `--hud`.

3. **Live GPU VRAM Usage (`VRAM — / 495.8 MiB`) & Multi-GPU Selection ([`gpu.rs:709-718`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/gpu.rs#L709-L718))**
   - `dxgi_adapters()` leaves `vram_used_bytes = u64::MAX`, so AMD/Intel GPUs display `VRAM —`. Meanwhile `Live Monitor` reads only `self.snap.gpus.first()` (usually iGPU `#0` on Optimus laptops).
   - *Fix:* Query `IDXGIAdapter3::QueryVideoMemoryInfo` (`LOCAL` & `NON_LOCAL`) for all DXGI adapters and let `Live Monitor` / `Pill` prioritize or pick active/discrete GPUs.

4. **Gaming OSD Suppressed by `fullscreen_blocked()` & Reuses Pill Chips ([`omnimeter-agent/src/main.rs:947-970,1019`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L947-L970))**
   - `!fullscreen_blocked()` hides the Gaming Performance Overlay whenever Windows enters `QUNS_RUNNING_D3D_FULL_SCREEN` or `QUNS_BUSY`—the exact state where the OSD should appear—hardcodes `(18, 18)`, and reuses the Pill's `chips_list` & `hover_t` (so a Network-only taskbar pill forces a Network-only Gaming OSD).
   - *Fix:* Decouple Gaming OSD visibility from taskbar fullscreen suppression, give OSD its own metric preset (defaulting to `CPU + GPU + Temps`), and add a 4-corner selector (`Top-Left / Top-Right / Bottom-Left / Bottom-Right`).

5. **Floating Pill Stranded Off-Screen on Monitor Disconnect ([`widget.rs:275-295`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/widget.rs#L275-L295))**
   - `place_floating` and `resize_floating` pass coordinates directly to `SetWindowPos` without clamping to the nearest connected monitor's `rcWork` (`MONITOR_DEFAULTTONEAREST`).
   - *Fix:* Clamp floating coordinates to `rcWork` on placement, resize, and `WM_DISPLAYCHANGE`.

6. **Ping Headline Flicker vs Sidebar & IPv6 Support ([`probe.rs:69-95`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/probe.rs#L69-L95))**
   - A single dropped ICMP probe flashes `"No recent reply"` across `Live Monitor` ([`main.rs:1957`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L1957)), `Network & Ping` ([`pages.rs:898`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L898)), and Sidebar ([`main.rs:3752`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3752)). `spawn_probe` also re-runs blocking `to_socket_addrs()` every cycle and only supports IPv4 (`IcmpSendEcho`).
   - *Fix:* Hold last valid RTT cleanly over a short grace window (`69 ms · 1 missed`), cache DNS resolution until target changes, and add `Icmp6SendEcho2`.

7. **Wire Dormant Per-App `disk_read` / `disk_write` Pipeline ([`agent/main.rs:669-677`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L669-L677) → [`storage/lib.rs:155,165`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-storage/src/lib.rs#L155-L165))**
   - SQLite `app_day` and `app_hour` already have `disk_read` and `disk_write` columns, but `account_minute` never populates them from per-process I/O counters, leaving them permanently `0`.
   - *Fix:* Track per-process `read_transfer_count` / `write_transfer_count` deltas in `agent`, accumulate into `AppDelta`, and surface in Studio.

8. **Tray & Pill Context Menu ID `15` Collision ([`agent/main.rs:1212-1224`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1212-L1224))**
   - `"Shortcut unavailable"` and `"Go to page → Preferences"` share command ID `15`. Give `"Shortcut unavailable"` its own ID routing directly to `Preferences → General`.

9. **Suppress `Battery at 80% on AC` Alert When OEM Charge Cap Is Active ([`agent/main.rs:534-548`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L534-L548))**
   - Share cached OEM limit status (`detect_oem_charge_limit` / `BatteryCare` / `ConservationMode`) with `omnimeter-agent` so laptops with confirmed 80% hardware caps aren't nagged to unplug.

10. **Identify Specific ACPI Thermal Zone Name ([`thermal.rs:154`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/thermal.rs#L154))**
    - Include firmware instance name from `PDH_FMT_COUNTERVALUE_ITEM_W.szName` (e.g., `ACPI Zone (\_TZ.THRM)`) instead of an anonymous `88°C` reading next to `CPU 64°C`.

11. **Stop `OmniMeterTelemetry` Service cleanly Before Overwriting in Installer Upgrades ([`installer/omnimeter.iss:44,106-115`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/installer/omnimeter.iss#L106-L115))**
    - `PrepareToInstall` stops `omnimeter.exe --quit` but leaves `omnimeter-service.exe` running while `[Files]` overwrites it on upgrade. Stop the service cleanly (when installed) before `[Files]` copy and restart/re-register in `ssPostInstall`.

12. **Live CPU Clock Stuck at Nominal Base Frequency ([`cpu.rs:139-157`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/cpu.rs#L139-L157), Screenshots 1/4/5)**
    - `query_cpu_clocks` reads `CallNtPowerInformation(ProcessorInformation).current_mhz`, which Windows holds static at ACPI P0 nominal base frequency (`~3.30 GHz` / `3301 MHz` on Ryzen 5 5600H) instead of real turbo boost or idle downclocking.
    - *Fix:* Read PDH `\Processor Information(_Total)\% Processor Performance` scaled by nominal base MHz (matching Windows Task Manager's effective live clock).

---

### B2. `P1` — Studio UI/UX, Decluttering & Option Clarity

1. **Remove Duplicate `"Command Palette"` Button on `Apps & Processes` ([`main.rs:2862-2864`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L2862-L2864))** — Global TitleBar already has `⌘ Ctrl+K` (`hdr-hud`) right above it (Screenshot 2).
2. **Deduplicate Sidebar `Live telemetry` Card on `Live Monitor` ([`main.rs:3441-3530`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3441-L3530))** — Avoid repeating `DOWN`/`UP` speeds right next to the giant `Download`/`Upload` KPI cards on Screenshot 1; show a compact `Day / Mo Quota + Ping` strip on `Live Monitor` and full rate card on secondary pages.
3. **Fix `Pill Studio` Scroll Clipping, Dual Dark Toggles & Uniform Theme Grid ([`pages.rs`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs) + [`pill_preview.rs:429-455`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pill_preview.rs#L429-L455), Screenshots 9–10):**
   - Merge competing header `Pill preview: Dark` and card `Backdrop: Dark` buttons into one inline toolbar (`Pill: Auto/Dark/Light` + `Stage: Dark/Light` + `1× / 2×` zoom).
   - Keep **Header + Compact Preview Stage (`min_h(px(64.))`)** sticky above scrolled tabs so `"Pill Studio"` never clips at `820px` height when adjusting `Pill Font & Size`.
   - Use a fixed 3- or 4-column grid for Theme cards instead of 5-on-row-1 + 2 stretched 50%-width cards on row 2.
4. **Make `Pill Studio` Options Honestly Context-Aware ([`render.rs:453,456`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/render.rs#L453-L456)):**
   - Show **`Always on top`** only when `Placement::Floating` is active.
   - Visually reflect (or disable/annotate) that **`Background opacity`** (`453`) and **`Border`** (`456`) currently apply only in `Floating` placement, or support them cleanly in Docked mode too.
   - Add inline **`↑` / `↓` reorder controls** next to enabled chips in `Metrics and display order`.
5. **Hide `Auto-Import SpeedMeter` Unless Legacy Data Is Found ([`pages.rs:3370-3388`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L3370-L3388)):**
   - Keep `Preferences → Maintenance` clean by showing `Auto-Import SpeedMeter` only when a legacy `history.db` is detected on disk (or under a secondary `"Migrate…"` menu).
   - Add **2-step confirm for `Reset Defaults`** (matching `Clear History`) and separate destructive actions cleanly on the right.
6. **Improve Segmented `TabBar` Active Contrast ([`theme_engine.rs:158-160`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/theme_engine.rs#L158-L160)):**
   - Raise active tab surface/border contrast for `1m/5m/15m/1h`, `Day/Month/Year/All`, and `Preferences` sub-tabs.
7. **Fix Truncated Subtitles, Narrow Columns & Wrapping Headers:**
   - `Apps & Processes`: shorten `"Includes memory shared by proce..."` → `"Includes shared process memory"`.
   - `System & Health`: tighten `"AMD CPU sensor · 0.0s ago · 3.0 W (CPU sensor)"` ([`pages.rs:1515`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L1515), clipped to `3.0...`) and `"34.8/50.0Wh · 134 cycles · 30.5..."` so cards never truncate at `1240px`. Keep `Battery Longevity Analyzer` header chips + buttons on clean non-wrapping rows (Screenshot 3).
   - `Network & Ping`: widen `PROCESS · PID` (`148 px` → `184 px`) so `"Service / Protect..."` doesn't clip, restyle `Auto Primary (Active)` as a semantic status chip rather than a primary Coral CTA button, and add a `"Click any row for Host Lookup, Copy, or Jump to PID"` cue.
8. **Show Free/Used Storage & Low-Space Warning in `System & Health → Graphics & Storage` ([`pages.rs:2197`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L2197), Screenshot 4 vs 5):**
   - Surface `free / total` (e.g. `10.5 / 179.1 GiB free`, amber when `<10%` free) instead of only total partition size.
9. **Dim Sub-Toggles When Master `Telemetry Toast Alerts` Is Off (`Preferences → Monitoring`):**
   - Visually dim Battery `80% / 20%` and Per-app hourly alerts + show `"Toast alerts muted"` banner when `cfg.alerts.enabled == false`.
10. **Append Units to `Live Monitor` Peak Chips (Screenshot 1):**
    - Show `Peak ↓ 16.5 KiB/s` / `Peak ↑ 4.8 KiB/s` instead of unitless numbers.
11. **Auto-Dismiss Non-Error `status_toast` Bars ([`studio/main.rs:3960-3985`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3960-L3985)):**
    - Non-error status banners (`"Copied socket endpoint details"`, `"Theme switched..."`) stay pinned at the bottom of Studio forever until manually clicking `Dismiss`. Auto-clear info toasts after ~4s while keeping errors pinned until dismissed.
12. **Deduplicate Multi-Partition Drive Temperatures in `System & Health → Thermals` ([`pages.rs:1680-1691`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/pages.rs#L1680-L1691), Screenshot 3):**
    - Iterating `for d in &self.snap.disks` renders identical `30°C` rows for partitions sharing one physical NVMe SSD (`Drive C:` & `Drive D: · SAMSUNG MZVL4512HBLU-00BTW`) and double-counts `"6 readings"`. Group partitions on the same physical drive into a single thermal row (`SSD (C:, D:)`), while keeping per-volume free space & I/O separate.

---

### B3. `P2` — Seamless Navigation, Keyboard Shortcuts, Palette & Pill Flow

1. **Direct Click-Through Drill-Downs on KPI Cards, Bars & Rows:**
   - `Live Monitor`: `Download`/`Upload` → `Usage History` (Day); `CPU`/`Memory`/`Logical Core Execution` → `Apps & Processes` (sorted); `Round trip` → `Network & Ping`; `Storage & Power` drives/battery → `System & Health`.
   - `Usage History`: make **`Month` / `Year` stacked bars** drill down to `Day` / `Month`, and **`Top apps` rows** jump to `Apps & Processes` filtered by that executable.
   - `Preferences` Deep-Linking: tray/alert/shortcut links open the exact `SettingsSection` (`Monitoring`, `General`, `Data limits`) rather than always landing at top of `General`.
2. **Essential Keyboard Shortcuts ([`main.rs:4071-4075`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L4071-L4075)):**
   - Add **`Ctrl+1`..`Ctrl+7`** tab switching, **`Ctrl+F`** search focus (`Apps` / `Network`), and **`Esc`** to clear active filters/selections/pinned peaks before closing overlays.
3. **Selection Strip Ergonomics & Table Freeze (`Apps & Processes`, [`main.rs:3000-3086`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L3000-L3086)):**
   - Add **`Copy Path`**, **`Sockets`** (jump to `Network & Ping` filtered to PID), and **`✕` Deselect** buttons on the process selection strip.
   - Add a **Pause Updates (`Space` / button)** toggle next to Refresh (`↻`) (and on `Live Monitor` charts) so live-resorting rows stop jumping under the cursor.
4. **Eliminate the ~500 ms Pill Single-Click Delay ([`widget.rs:110-127`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/widget.rs#L110-L127), [`agent/main.rs:1106-1115`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1106-L1115)):**
   - Every single click waits `GetDoubleClickTime()` before opening `--hud`. Expose configurable **Pill Click Action** (`Command HUD`, `Matching Studio Page`, `Cycle Metric`) and bypass the double-click wait timer when single-click-only is active.
5. **Polish `Ctrl+K` Command Palette Presentation & Sub-Page Jumps ([`hud.rs:226-343`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/hud.rs#L226-L343)):**
   - Replace verbose single-string em-dash labels (`"Live Monitor  —  Throughput graphs..."`) with **crisp title + muted subtitle + right-aligned category/shortcut badge** (`Ctrl+1`..`Ctrl+7`).
   - Add direct jumps for **`Pill Studio` tabs**, **`Preferences` sections**, and quick commands (**Pin Peak**, **Export Diagnostics**, **Export History**, **Toggle LAN Exclusion**, **Switch `GB`/`GiB`**, **Start/Stop ETW Service**), plus `Backspace` to step back out of inspect view.
6. **Full `--hud` ↔ Studio Parity (`FilterInActivity(_pid)` [`hud.rs:1427`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/hud.rs#L1427) + [`control.rs:31`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/control.rs#L31)):**
   - Extend `ControlCommand::OpenStudio` with `filter_pid: Option<u32>`, `settings_section`, `designer_tab` (and ensure Studio restores cleanly if minimized) so `--hud` deep-links match in-app `Ctrl+K`.
7. **Persist Studio Window Geometry & `sidebar_collapsed` ([`studio/main.rs:805,3874`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L805)):**
   - Remember window bounds (clamped to connected displays) and sidebar state across launches.

---

### B4. `P3` — High-Value Features & Missing Integrations

1. **Expose `limits.bar` & `limits.notify` Switches + Preview Sync (`Preferences → Data limits` + `pill_preview.rs`):**
   - `agent/main.rs:466-470` already powers both, but Studio hides the toggles and omits `limit_bar` from `pill_preview.rs`.
2. **Live Data Quota Progress Banner (`Usage History` & `Live Monitor`):**
   - Display active Daily/Weekly/Monthly quota usage, percentage, and reset window whenever a cap is enabled.
3. **`Apps & Processes`: `By App` Grouping, Today Transfer, `0 B/s` Semantics & Disk `R/W`:**
   - Reuse `hud.rs:90` `build_app_groups` for a `By App` tab, show muted `0 B/s` instead of `—` whenever `capture_live == true`, add **Today ↓ / ↑**, replace `"0 with measured traffic"` with `"0 active this second"`, and expose per-process **Disk Read/s & Write/s**.
4. **Auto-Refresh Open `Today` History (`Usage History`):**
   - Refresh `reload_history()` cleanly when minute buckets commit or at midnight rollover so an open `Usage History` tab never freezes.
5. **Richer Adapter Metadata (`Network & Ping`):**
   - Surface **Link Speed (Gbps/Mbps), Default Gateway, DNS Servers, and Copy IP** from `GetAdaptersAddresses`.
6. **Live Stats in System Tray Tooltip ([`tray.rs:85`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/tray.rs#L85)):**
   - Periodically update `szTip` from static `"OmniMeter"` to `"OmniMeter · ↓ 1.4 MiB/s ↑ 120 KiB/s · CPU 16% · 64°C"`.
7. **Alert-Threshold Color Tints on CPU/GPU/Ping Pill Chips (`heat.rs` + `render.rs` + `pill_preview.rs`)**
8. **Standby Gap Annotations on Live Charts (`series.rs`):**
   - Label `NaN` gaps in `15m`/`1h` tooltips as `"Standby / No samples"`.

---

### B5. `P4` — System Design, Performance & Architecture Foundation

1. **Gate Explorer `UIAutomation` Polling When Pill Is Floating or Hidden ([`taskbar.rs:268-333`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/taskbar.rs#L268-L333)):**
   - Pause the `220ms`/`1600ms` UIA `FindAllBuildCache(TreeScope_Descendants, ...)` loop unless Docked taskbar placement is active & visible, pairing with WinEvent hooks in Docked mode.
2. **Split Fast 1 Hz Telemetry from Slow Hardware Probes ([`sampling.rs:66-145`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/sampling.rs#L66-L145)):**
   - Move `GPU` (`0.5 Hz`), `Thermal`, `Disk SMART/Temp`, `Battery`, and `Specs` onto an async hardware worker (2–5s) so slow PDH/WMI/NVML/storage wakes never jitter `Net` + `ETW` + `CPU` + `RAM` 1 Hz frames.
3. **Resolve Dead `PawnIO` Bridge ([`sampling.rs:87`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/sampling.rs#L87), [`pawnio.rs:1-47`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-sensors/src/pawnio.rs#L1-L47)):**
   - Either wire signed PawnIO MSR temperature/power reads cleanly or remove the stubbed struct/module.
4. **Pause Hidden / Off-Tab Studio Polling & `60fps` Ease Animations ([`studio/main.rs:943-985,1784-1815,3310-3342`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-studio/src/main.rs#L943-L985)):**
   - Stop calling `rebuild_live_points()` (and `maybe_reload_recent_minutes()` SQLite reads), `is_telemetry_service_running()`, and `ease_step` `window.on_next_frame()` loops when Studio is minimized/occluded or on unrelated pages (`Pill Studio`, `Preferences`, `History`).
5. **Harden Named-Pipe Control Server & ACLs ([`control.rs:158-200`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/control.rs#L158-L200)):**
   - Add explicit local SDDL permissions (matching [`locking.rs:24`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-ipc/src/locking.rs#L24)) plus overlapped I/O or timeouts so one slow client never blocks `ReloadConfig` / `OpenStudio` / `QuitAll`.
6. **Handle Windows Display, DPI & Sleep/Resume Events ([`agent/main.rs:1420`](file:///C:/Users/mp902/.gemini/antigravity/scratch/omnimeter/crates/omnimeter-agent/src/main.rs#L1420)):**
   - Handle `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, and `WM_POWERBROADCAST` (`PBT_APMRESUMEAUTOMATIC`) alongside `TaskbarCreated` for immediate pill re-clamping, crisp DPI scaling, and clean post-sleep probe recovery.
7. **Clarify Studio vs Agent Localization (`i18n.rs`):**
   - Studio has `0` `i18n` calls; either wire `i18n` across Studio + `locales/*.json` or accurately label Preferences Language as `"Tray & alert language"`.
8. **Modularize Giant Studio Files (`pages.rs` ~3,860L, `main.rs` ~4,160L):**
   - Split cleanly into `pages/{overview,activity,hardware,history,diagnostics,designer,settings}.rs` before or alongside UI phases.

---

## C. Implementation-Ready Phased Execution Plan

### Code-to-UI Reference Map (`StudioPage` Enum ↔ Sidebar Label)
| UI Label | Enum Variant (`shm::StudioPage`) | Primary Source Region |
| :--- | :--- | :--- |
| Live Monitor | `Overview` | `studio/main.rs` (`render_overview`) |
| Apps & Processes | `Activity` | `studio/main.rs` (`render_activity`) |
| System & Health | `Hardware` | `studio/pages.rs` (`render_hardware`) |
| Usage History | `History` | `studio/pages.rs` (`render_history`) |
| Network & Ping | `Diagnostics` | `studio/pages.rs` (`render_diagnostics`) |
| Pill Studio | `Designer` | `studio/pages.rs` + `pill_preview.rs` |
| Preferences | `Settings` | `studio/pages.rs` (`render_settings`) |

### Execution Strategy (Single Run vs Phased Batches)
- **Can all phases be implemented in one go?** Yes—if driven sequentially strictly in **Phase 1 → Phase 6** order with a mandatory **`cargo test` gate after every phase** (best suited for `/goal` on Gemini 4 Hydrogen High/XHigh with ample quota, ~100% context discipline).
- **Recommended Zero-Regression Schedule (3 Batches):**
  1. **Batch 1 (`Phase 1` + `Phase 2A` + `Phase 2B`):** Core/IPC contracts, sensor accuracy, ETW/Disk pipeline, and background Agent/OSD/Taskbar fixes + full non-UI crate tests.
  2. **Batch 2 (`Phase 3` + `Phase 4`):** Studio file modularization, idle/hidden CPU optimization, decluttering, safety confirmation guards, and visual polish + visual UI verification.
  3. **Batch 3 (`Phase 5` + `Phase 6`):** Cross-page click/keyboard navigation, Command Palette/`--hud` UX overhaul, live Quota/`By App`/History features, installer service upgrade fix, and hardware QA.

---

### Phase 1 — Shared Core Contracts, Formatting, Quotas & IPC (`omnimeter-core`, `omnimeter-ipc`, `omnimeter-storage`)
*Must land first because both `agent` and `studio` compile against these structs and helpers.*
- **Work:**
  1. Add `format::bytes_decimal`, `limits::limit_text_with_unit`, and `Usage::summary_with_unit` (`limits.rs`, `format.rs`) for end-to-end `GB (1000³)` vs `GiB (1024³)` support (`B1.1`).
  2. Add alert-threshold severity helper in `heat.rs` so CPU/GPU/Ping chip warning colors match between `agent/render.rs` and `studio/pill_preview.rs` (`B4.7`).
  3. Extend `Config` (`config.rs`) with: `studio_bounds` + `studio_sidebar_collapsed` (`B3.7`), `osd_corner` + `osd_chips` (`B1.4`), `pill_click_action` (`B3.4`), `preferred_gpu_luid` / priority (`B1.3`), and `lan_private_ranges` (`Web 2.4`).
  4. Extend `BusSnapshot` / per-app SHM struct (`shm.rs`) for `oem_charge_limit_pct` (`B1.9`), per-app `disk_read_bps` / `disk_write_bps` (`B1.7`, `B4.3`), and extended ping last-valid/missed metadata (`B1.6`).
  5. Extend `ControlCommand::OpenStudio` (`control.rs:31`) with `filter_pid: Option<u32>`, `settings_section: Option<String>`, and `designer_tab: Option<String>` (`B3.6`); apply explicit owner/AU SDDL permissions (matching `locking.rs:24`) and non-blocking/timeout protection in `spawn_named_server` (`B5.5`).
- **Gate:** `cargo test -p omnimeter-core -p omnimeter-ipc -p omnimeter-storage`.

### Phase 2A — Hardware Sensors, ETW Classification & Telemetry Worker (`omnimeter-sensors`, `omnimeter-service`)
*Independent of UI; locks down accurate telemetry upstream.*
- **Work:**
  1. `gpu.rs`: Query `IDXGIAdapter3::QueryVideoMemoryInfo` (`LOCAL` & `NON_LOCAL`) for all DXGI adapters and expose discrete/active GPU metadata (`B1.3`).
  2. `cpu.rs`: Replace static `CallNtPowerInformation.current_mhz` with PDH `\Processor Information(_Total)\% Processor Performance` scaled by nominal MHz (`B1.12`).
  3. `thermal.rs`: Preserve firmware zone instance names from `PDH_FMT_COUNTERVALUE_ITEM_W.szName` (`B1.10`); wire physical disk index cleanly in `storage.rs` for downstream grouping (`B2.12`).
  4. `probe.rs`: Cache DNS lookup until `host` changes, retain last valid RTT during transient probe drops (`B1.6`), and add `Icmp6SendEcho2` IPv6 probing.
  5. `battery_advisor.rs` + `pawnio.rs`: Surface confirmed OEM charge cap cleanly to SHM/Agent (`B1.9`), and either complete or remove dead `pawnio.rs` hooks (`B5.3`).
  6. `omnimeter-service/src/counters.rs`: Refine `Adapters::classify` (`Web 2.4`) for multi-subnet/WSL2/Docker/CGNAT/ULA LAN accuracy.
- **Gate:** `cargo test -p omnimeter-sensors -p omnimeter-service`.

### Phase 2B — Agent Sampling Split, Disk Pipeline, Desktop Surfaces & Tray (`omnimeter-agent`)
*Consumes Phase 1 contracts + Phase 2A sensors cleanly.*
- **Work:**
  1. `sampling.rs`: Decouple Fast Telemetry (`1 Hz`: Net + ETW + CPU + RAM) from an async Hardware Sensor Worker (`2–5s`: GPU + Thermal + Disk SMART + Battery + Specs) and fix the `pawnio.rs` stub call (`B5.2`, `B5.3`).
  2. `apps.rs` + `agent/main.rs`: Track per-process Disk `Read/s` & `Write/s` deltas into SHM and populate `AppDelta.disk_read` / `disk_write` in `account_minute` (`B1.7`, `B4.3`).
  3. `agent/main.rs` + `render.rs`: Decouple Gaming OSD from `fullscreen_blocked()`, give it independent `osd_chips` + 4-corner placement (`B1.4`), add alert tints on CPU/GPU/Ping chips (`B4.7`), suppress `Battery at 80% on AC` when OEM cap confirmed (`B1.9`), and clarify or support Docked `Opacity`/`Border` consistency (`B2.4`).
  4. `taskbar.rs` + `widget.rs` + `tray.rs` + `agent/main.rs`: Gate `UIAutomation` polling (`taskbar.rs`) when Floating/Hidden (`B5.1`); clamp floating coordinates to `rcWork` (`B1.5`); handle `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_POWERBROADCAST` (`B5.6`); bypass 500 ms single-click wait timer when single-click mode is chosen (`B3.4`); fix Tray/Pill menu ID `15` collision (`B1.8`); and update `tray.rs` `szTip` dynamically (`B4.6`).
- **Gate:** `cargo test -p omnimeter-agent` + quick desktop verification (docked/floating/drag/OSD/tray).

### Phase 3 — Studio Modularization, Lifecycle & Background Performance (`omnimeter-studio`)
*Zero behavior regressions while separating giant files so Phases 4–5 are fast and clean.*
- **Work:**
  1. Split `pages.rs` (~3,860L) & `main.rs` (~4,160L) into `pages/{overview,activity,hardware,history,diagnostics,designer,settings}.rs` (`B5.8`).
  2. Gate `poll_bus` rebuilds (`rebuild_live_points`, `maybe_reload_recent_minutes`), `is_telemetry_service_running()` checks, and `ease_step` `window.on_next_frame()` loops (`main.rs:3310-3342`) on window visibility & relevant tabs (`B5.4`).
  3. Persist/restore clamped Studio window bounds + `sidebar_collapsed` (`B3.7`), and cleanly `SW_RESTORE` + focus existing Studio windows on `STUDIO_NAVIGATION` (`B3.6`).
- **Gate:** `cargo check -p omnimeter-studio` + `cargo test -p omnimeter-studio` (confirm identical rendering).

### Phase 4 — Studio Decluttering, P0 Safety Guards & Visual Polish (`omnimeter-studio`)
- **Work:**
  1. **Safety Guards:** 2-step inline confirms (`Confirm End?`) on `Apps & Processes` (`End Entire App`, `End PID`, `Kill Tree`), `Ctrl+K` / `--hud` kills (`B1.2`), and `Preferences → Maintenance → Reset Defaults` (`B2.5`).
  2. **Decluttering & Pill Studio Overhaul (`B2.1`–`B2.5`):** Remove duplicate `Apps` Command Palette button; make sidebar `Live telemetry` card adapt on `Live Monitor`; hide `Auto-Import SpeedMeter` when no legacy `history.db` exists; merge `Pill preview: Dark` + `Backdrop: Dark` into one preview toolbar (`Pill` + `Stage` + `1×/2×` zoom); make `Pill Studio` header + compact `64px` preview stage sticky; hide `Always on top` in Docked mode, annotate/adjust Floating-only `Opacity`/`Border`, add `↑`/`↓` chip reorder buttons, and fix Theme card 3/4-column grid.
  3. **Visual Polish (`B2.6`–`B2.12`, `B5.7`):** Fix `TabBar` active contrast (`theme_engine.rs`); fix truncated labels (`pages.rs:1515`, `Apps` RAM subtitle, Battery subtitle); keep `Battery Longevity` header clean; group multi-partition SSD thermals (`pages.rs:1680-1691`); show `free / total` + `<10%` warning on `Graphics & Storage`; add `Peak ↓/↑` units; dim sub-alerts when muted; widen `Network & Ping` `PROCESS · PID` + restyle `Auto Primary (Active)` + add socket click hint; clarify `"Tray & alert language"` on Language option (`B5.7`); auto-dismiss non-error `status_toast` banners after ~4s (`B2.11`).
- **Gate:** Visual review at `1240×820` & `840×580` (Dark + Light) + `cargo test -p omnimeter-studio`.

### Phase 5 — Navigation, Keyboard Flow, Command Palette & Live Data Upgrades (`omnimeter-studio` + `pill_preview.rs`)
- **Work:**
  1. **Keyboard & Click-Through Flow (`B3.1`–`B3.3`):** Bind `Ctrl+1..7`, `Ctrl+F`, smart `Esc`, and `Backspace` in Palette inspect view; make `Live Monitor` KPIs (`Download`/`Upload`, `CPU`/`Memory`/`Cores`, `Round trip`, `Storage & Power`), `Usage History` Month/Year bars & `Top apps` rows clickable drill-downs; deep-link alert/tray triggers to exact `SettingsSection` / `Pill Studio` tabs; add **`Copy Path`**, **`Sockets`**, **`✕` Deselect**, and Table/Chart **`Pause`** button.
  2. **Command Palette & `--hud` Parity (`B3.5`, `B3.6`):** Upgrade `hud.rs` rows (crisp title + subtitle + category/shortcut badges), add Pill/Preferences sub-page jumps + quick toggle commands, and forward `filter_pid` / sub-sections cleanly from `--hud`.
  3. **Live Features & Preview Parity (`B4.1`–`B4.8`):** Add `By App` grouping + `Today ↓/↑` + `Disk R/W` + `0 B/s` vs `—` in `Apps & Processes`; live Quota Banner + `Today` auto-refresh in `Usage History`; `limits.bar` + `limits.notify` UI switches + dynamic `GB`/`GiB` steppers (`B1.1`, `B4.1`); render `limit_bar` + alert chip tints in `pill_preview.rs`; show Link Speed / Gateway / DNS / Copy IP in `Network & Ping`; label Standby `NaN` gaps on Live charts (`series.rs`).
- **Gate:** Full workspace `cargo test --workspace` + interactive multi-process smoke run (`Service` + `Agent` + `Studio` + `--hud`).

### Phase 6 — Packaging & Cross-Hardware QA (`installer/omnimeter.iss` + Real Hardware Matrix)
- **Work:**
  1. Stop `OmniMeterTelemetry` cleanly in `PrepareToInstall` before copying `omnimeter-service.exe` on upgrade (`B1.11`, `installer/omnimeter.iss:44,106-115`), then re-register/start in `ssPostInstall`.
  2. Hardware & desktop QA matrix: **AMD iGPU**, **Intel + NVIDIA Optimus**, **Lenovo/Dell OEM charge limits**, **mixed-DPI multi-monitor** (left/center Win11 taskbar, monitor unplug recovery), and **fullscreen DirectX games** (OSD + docked pill suppression).
- **Gate:** Fresh install + live v1.9.0 → v2.0.0 upgrade test preserving settings & SQLite `history.db`.
