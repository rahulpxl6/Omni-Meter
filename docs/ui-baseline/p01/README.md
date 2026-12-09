# P01 · OmniMeter before the redesign

This inventory is the comparison point for subsequent UI work. Source base is `29bfc2e7c7286361bb0432700f40f0eada30c525` plus local edits. The supplied screenshots show useful populated and hardware-specific states from earlier builds. Keep their observations separate from the release captures in this folder. The design decisions and complete settings field inventory are in [the revamp plan](../../../OMNIMETER-UI-UX-REVAMP.md).

## Captures from 5 December 2026

All 14 images below use the same workspace release executable, `target/release/omnimeter-studio.exe`, SHA-256 `0320dfe2b623cc212c79f8ed59d11f5732e5648c3d4113b4352257542c4f488e`. The installed Studio executable has a different hash. Use the recorded release binary for pixel comparisons. The source commit above identifies the checkout, while the hash identifies the captured build.

Studio used a fresh temporary `OMNIMETER_DATA_DIR` with no sampling agent attached to that profile. This exposes standby, empty history and unavailable hardware views. Activity can still enumerate Windows processes. Any separate desktop pill visible over the maximized window belongs to the live desktop. Open a route with `omnimeter-studio.exe --page <route>` and, for the hyphenated entries below, append `--section <suffix>`. Dimensions are actual PNG pixels. The rows in the next two tables describe how to reproduce states outside these initial viewports.

| Route or route-section | Image dimensions |
|---|---|
| [activity](activity.png) | 1242 × 821 |
| [designer-appearance](designer-appearance.png) | 1242 × 821 |
| [designer-metrics](designer-metrics.png) | 1242 × 821 |
| [designer-themes](designer-themes.png) | 1242 × 821 |
| [diagnostics](diagnostics.png) | 1242 × 821 |
| [hardware](hardware.png) | 1242 × 821 |
| [history](history.png) | 1242 × 821 |
| [overview](overview.png) | 1920 × 1200 |
| [screentime](screentime.png) | 1242 × 821 |
| [settings-general](settings-general.png) | 1242 × 821 |
| [settings-maintenance](settings-maintenance.png) | 1920 × 1200 |
| [settings-monitoring](settings-monitoring.png) | 1242 × 821 |
| [settings-quotas](settings-quotas.png) | 1920 × 1200 |
| [settings-wellbeing](settings-wellbeing.png) | 1920 × 1200 |

## Route and state inventory

The page names in the first column are supported by the Studio executable via `--page`. Preferences and Pill Studio also accept the sections listed below via `--section`. Use the actual page controls for other subviews. The PNGs show the initial viewport. Scroll down for lower panels.

| Route and source | Views, controls and conditional content | Setup for states beyond the captured viewport |
|---|---|---|
| [overview](../../../crates/omnimeter-studio/src/pages/overview.rs) | Transfer and latency summaries, traffic range/pause, peak pin and history jump, resource gauges, compute timeline, wellbeing, thermals, logical cores, storage and power | Connect a sampling agent. Move across a zero, missing and high-rate bucket, pin the peak and jump. Compare a laptop and a desktop. |
| [activity](../../../crates/omnimeter-studio/src/pages/activity.rs) | All Processes, Network Active, By App, Services and Startup. Tab-specific filters, pause/refresh, keyed table selection, service status, startup scope and folder | Capture similar process names, a multi-instance group and same-name user/machine startup entries. Inspect without ending a process or toggling a startup entry. |
| [hardware](../../../crates/omnimeter-studio/src/pages/hardware.rs) | Thermal sources, battery retention and charge state, longevity analyzer, report/power actions, device/OS, compute/memory, graphics adapters and volumes | Hover/focus a source, scroll to volumes. Use plugged-in and unavailable battery data, multiple volumes sharing a drive and a missing sensor. |
| [history](../../../crates/omnimeter-studio/src/pages/history.rs) | Day/Month/Year/All, previous/next/today, exports, transfer totals, Traffic/Compute/Temp/Peak Speed, calendar, Top Apps/Categories and selected-app 30-day trend | In a populated fixture select a day, pin an hour, choose a ranking, open the trend and follow each related-page link. Test first/last day and an empty period. |
| [screentime](../../../crates/omnimeter-studio/src/pages/screentime.rs) | Period and exports, tracking/title controls, wellbeing/timer, live windows, focused/concurrent or AC/battery chart, categories/day rhythm, apps/sites, state filters, grouped contexts, trends and rules | Use a populated hour with overlapping activity, two same-name apps, unknown site, private title and 19+ rankings. Select and clear the hour. Scroll across the panel boundary. |
| [diagnostics](../../../crates/omnimeter-studio/src/pages/diagnostics.rs) | Network target and latency, gateway versus WAN, connectivity tools, adapters, sockets and process lookup | Collect Ethernet and Wi-Fi states, unavailable gateway, DNS/traceroute result, timeout and disappearing PID. |
| [designer](../../../crates/omnimeter-studio/src/pages/designer.rs) | Appearance, Metrics & layout, Themes. Preview, profile copy/import, shape, spacing, shadow, opacity/border, active order, position, grouping, click behavior, font, color presets and custom editor | Switch docked/floating, left/right, unified/separate and rest/hover preview. Compare with native pill at the same DPI. Check custom radius, separate theme controls, bad import and disabled floating-only settings. |
| [settings](../../../crates/omnimeter-studio/src/pages/settings.rs) | General, Monitoring, Wellbeing, Quotas, Maintenance. Field names and conditions are indexed in §19. Includes alert timeline, privacy actions, service state, backup, self-cost and data-folder actions | Exercise custom palette size, disabled OSD/threshold controls, enabled quotas, billing day, retention, bedtime and stored context history in a disposable profile. Scroll to each section end. |

## Shell, transient UI and native surfaces

| Owner | How to reveal it | Capture condition or comparison |
|---|---|---|
| [Studio shell](../../../crates/omnimeter-studio/src/main.rs) | Collapse sidebar, switch route/subtab, resize; produce a status result | Record in-flight/reversed transition with motion enabled and disabled. Verify bottom feedback, dismiss action, restored focus and window caption controls. |
| [Palette and inspector](../../../crates/omnimeter-studio/src/hud.rs) | Ctrl+K in Studio; also open the standalone palette through the agent. Search pages, commands, apps, processes and services, open inspector and dismiss | Compare compact/classic/custom sizes, no matches, duplicate process names, exited target, keyboard selection, error feedback and process confirmation. Cancel disruptive commands. |
| [Charts](../../../crates/omnimeter-studio/src/charts.rs) and page definitions | Hover/focus a bucket, chart edge, source marker or explanation icon; select an interval | Capture long definition near window edge, tooltip on missing/zero, pinned versus transient sample, and toolbar position near a wrapping breakpoint. |
| [File pickers](../../../crates/omnimeter-studio/src/pages/mod.rs) and Preferences | Open export/save, backup or restore/open dialog and cancel. Open clear-history, clear-context or reset confirmation and cancel | Record owner window, scope, cancel behavior and focus return. Use disposable data for success/error paths. |
| [Native pill](../../../crates/omnimeter-agent/src/widget.rs), [renderer](../../../crates/omnimeter-agent/src/render.rs), [taskbar](../../../crates/omnimeter-agent/src/taskbar.rs) | Observe floated, docked left/right, grouped/separate, hover and click. Enable auto-hide and reveal taskbar | Record screen positions, DPI, topmost before/after both dock-to-float routes, first reveal timing and shadow bounds. Requires agent and real Windows taskbar. |
| [Tray and Windows menus](../../../crates/omnimeter-agent/src/main.rs) | Right-click pill/tray; open page navigation and pill quick settings. Check metrics, units, placement-specific toggles, focus, tracking and overlay | Capture both placements and an active focus session. Compare checked items with Studio and keep Exit last. |
| [OSD and notifications](../../../crates/omnimeter-agent/src/main.rs) | Enable overlay, select corner/metrics and use its hotkey. Trigger a test notification in a disposable profile | Check click-through, hotkey conflict, multiple displays, optional present rate and muted alerts. Windows notification settings affect visibility. |
| [Installer](../../../installer) | Open the packaged installer in a clean Windows test environment and separately in an upgrade environment | Record first launch, optional service status, retained settings/history on upgrade and empty historical archive on clean install. |

P02 supplies repeatable data and performance baselines. Native timing, accessibility and fixture-dependent behavioral checks remain assigned to their implementation and verification phases.
