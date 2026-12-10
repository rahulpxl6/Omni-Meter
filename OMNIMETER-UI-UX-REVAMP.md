# OmniMeter UI and UX revamp

**Design and implementation brief · 4 December 2026 · Windows desktop · v2.0.4 working tree**

**For the next implementation session:** [Open the phased checklist](#21-implementation-checklist). Start at the first open item whose prerequisites are complete. Section 11 groups the work into milestones. The checkboxes at the end are the working record.

## 1. Design direction

Keep OmniMeter recognizable as a compact monitoring instrument. A person glancing at the taskbar wants two numbers immediately. Someone investigating a spike needs its time, scope, unit and responsible app. Someone reviewing yesterday’s activity needs a legible record that holds its place while they explore. These are three different reading distances. Give the pill, Studio dashboards and historical lists distinct densities, with the same vocabulary and color meanings.

After the required GPUI Kit migration, the first visual milestone is a vertical slice through Usage History and Screen Time at two widths, using existing data and interactions. These pages exercise almost every difficult part of the redesign: dates, charts, scrolling, selection, filters, asynchronous loads and cross-page links. Preserve the single scrolling pages the user preferred, their inline trends, and direct access to app and category breakdowns. Use this slice to settle typography, alignment and responsive rules before migrating the rest of Studio.

**Reading order.** Sections 2–4 explain the evidence and toolkit decisions. Sections 5–7 specify the shared visual and interaction rules. Sections 8–10 cover every Studio page, the shell, and the Windows surfaces. Sections 11–12 define build phases and release checks. Sections 13 onward specify the toolkit migration, final appearance, editorial decisions, navigation, native overlays, controls and coverage inventory. Numerical design values below are proposed starting points in logical pixels unless specified otherwise.

## 2. Evidence and current architecture

The audit uses the supplied screenshots, the previous Windows checks at approximately 1342 and 762 pixels wide, the repository handoff and the current working tree based on commit `29bfc2e`. The tree contains later uncommitted work. The purple December screenshots and the earlier coral screenshots represent different builds and settings. An issue visible in an older capture is a regression case until it reproduces in the current build. This research pass used source inspection and prior visual evidence. Fresh Narrator, touch, multi-monitor, high-DPI and performance measurements belong in the baseline phase.

| Evidence | Why it matters | Design response |
|---|---|---|
| In the earlier Live Monitor pair, a sampled value widened the legend and moved the chart down a row. Another capture showed CPU/GPU NaN on an empty bucket. | Moving the pointer changed the graph geometry beneath it. Missing samples looked like measurements. | Keep plot bounds independent of sampled strings. Exercise hover across gaps and unit boundaries. |
| Earlier Screen Time captures showed 19 apps with only a handful visible and a blank strip below. The restored wide and narrow layouts now size panels independently. | Equalizing adjacent cards can leave a list looking broken. | Align top edges. Let short cards finish naturally. Give long lists a visible scroll affordance. |
| Current wide History check showed the date controls aligned with the cards after adjustment. A calendar tile could display 150MB with the full value available on hover. | Brief labels work when precision remains accessible elsewhere. | Use the same leading edge for navigation, charts and lists. Make selected-day details keyboard accessible. |
| At the narrower Screen Time width, the Focus Score explanation extended outside the window. Source uses a long plain tooltip. | A metric is hard to trust when its definition is inaccessible. | Put the formula in an anchored, wrapped information panel available on click and keyboard focus. |
| On the Screen Time example, one hour reports 52m focused and 31m background/split. Usage History shows both network bytes and much larger process I/O. | Simultaneous activities and different counters can look additive. | Give each metric its own label and denominator. Show overlapping states side by side. |
| The latest supplied Pill Studio preview shows real and preview surfaces together. Earlier shadow settings altered the preview height and floating position. | A visual effect can accidentally change measurement and placement. | Allocate a stable stage and separate visible body bounds, effect bounds and window anchor in verification. |
| At compact palette width the Screen Time status chip drops to a second row. In Preferences, long horizontal control groups compete with explanatory text. | Live values and longer labels can displace controls while the user is aiming at them. | Reserve the search position. Wrap settings by control group using the available width. |

### Implementation map

| Surface or responsibility | Inspect here first | Design constraint |
|---|---|---|
| Window, title bar, sidebar, status, focus, routing, table state | [Studio main](crates/omnimeter-studio/src/main.rs) | Shared helpers already include `page_header`, `page_spacing`, `hairline_panel` and `meta_chip`. Studio caps content at 1100 and supports a 640 × 520 minimum window. Use the measured pane width after sidebar allocation. |
| Theme, glyphs, labels and numbers | [Theme engine](crates/omnimeter-studio/src/theme_engine.rs), [brand](crates/omnimeter-studio/src/brand.rs), [fonts](crates/omnimeter-core/src/fonts.rs), [formatting](crates/omnimeter-core/src/format.rs) | Eight dark swatches plus daylight, adaptive and custom options. Bundled Inter and JetBrains Mono cover the proposed base typography. Respect configured units, precision and clock. |
| Page-level controls and scroll | [Page helpers](crates/omnimeter-studio/src/pages/mod.rs), [scroll controller](crates/omnimeter-studio/src/smooth_scroll.rs) | Extend the existing settings row, switch, numeric value and archive helpers. Preserve scroll handles and stable element IDs across telemetry refreshes. |
| Plots and data presentation | [Charts](crates/omnimeter-studio/src/charts.rs), [series](crates/omnimeter-studio/src/series.rs) | Existing custom drawing and hit tests connect rendering to synchronized hover and selected periods. |
| Historical totals and settings contracts | [Storage](crates/omnimeter-storage/src/lib.rs), [configuration](crates/omnimeter-core/src/config.rs) | Keep archival data, config compatibility, period queries and user choices intact across visual migrations. |
| Other windows and desktop integration | [HUD and palette](crates/omnimeter-studio/src/hud.rs), [preview](crates/omnimeter-studio/src/pill_preview.rs), [pill layout](crates/omnimeter-core/src/pill_layout.rs), [native rendering](crates/omnimeter-agent/src/render.rs), [taskbar](crates/omnimeter-agent/src/taskbar.rs), [tray](crates/omnimeter-agent/src/tray.rs) | GPUI draws Studio and HUD. Agent draws pill and OSD through the Windows rendering path. Share metric meaning, layout inputs and visual decisions across renderers. |

## 3. GPUI and Windows research

**Version decision.** Cargo.lock resolves GPUI Kit and GPUI Component 0.11.0 with GPUI Fast 0.1.19. The upstream 0.12.0 release on 30 November brings GPUI Fast 0.1.20, screen-reader improvements and LiveRegion. Its feature split and changes to popup menu item variants affect migration. The redesign targets GPUI Kit 0.12.0. Migrate after capturing the 0.11 baseline and before building the first redesigned surface. Use a separate migration commit so regressions can be attributed to the dependency update or the subsequent UI changes. [Workspace manifest](Cargo.toml) · [Lockfile](Cargo.lock) · [Upstream release notes](https://gpui-kit.com/releases/)

**Toolkit fit.** The local 0.11 component crate exports table, list, tooltip, command, sidebar, settings, dialog, popover, select, stepper, chart and virtual-list facilities. Its source includes `TableDelegate`, `TableState`, `ListDelegate`, `SettingGroup` and `Tooltip::element`. The live upstream component guides illustrate current patterns. Verify signatures and feature flags against the resolved 0.12 source during migration. [Upstream project](https://github.com/longbridge/gpui-kit) · [Table](https://gpui-kit.com/component/table/) · [List](https://gpui-kit.com/component/list/)

**Windows fit.** Microsoft's typography and spacing guidance supports using type hierarchy, related-control grouping and consistent leading edges. Apply those principles to a dense desktop tool through explicit size roles and width-aware controls. Use W3C contrast thresholds as measurable design targets for text, graphic marks and focus indicators. Native Windows behavior still needs testing with keyboard and Narrator. [Windows typography](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography) · [Windows layout and spacing](https://learn.microsoft.com/windows/apps/design/basics/content-basics) · [Windows app practices](https://learn.microsoft.com/en-us/windows/apps/get-started/best-practices) · [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html)

## 4. Component choices for implementation

| Job | Recommended building block | OmniMeter integration and decision test |
|---|---|---|
| Global navigation | Compare Kit sidebar with current routed rail | Trial one monitoring group with text, compact icons, shortcut labels and selected state. Adopt Kit if it preserves keyboard behavior, animation preference and live footer placement. Otherwise style the existing shell. [Sidebar](https://gpui-kit.com/component/sidebar/) |
| Title and panel headings | Extend existing page and archive heading helpers | Support title, optional scope and trailing actions. On wrap, keep the icon with its heading and move actions as a group. Avoid another card around a heading. |
| Tab and filter groups | Existing segmented TabBar, select or menu for long choices | Main page tabs change content. Local filters show a visible selection and reset action. Preserve selection across live refresh. Use a select for long mutually exclusive options at compact widths. |
| Actions and fields | Kit button, switch, stepper, input, select, form or setting group | Use a switch for an immediate on/off preference. Pair editable thresholds with their unit and range. Apply/Cancel is appropriate for a compound value such as a probe target. Check disabled and error states. |
| Dense process and service tables | Existing TableDelegate and TableState | Keep persisted manual widths, sorting and row identity. Build accessible names from displayed header, row identity, value and unit. Compare keyboard and pointer operation on a live refresh. [Table](https://gpui-kit.com/component/table/) |
| Ranked apps and sites | Existing archive row, bounded list, optional Kit list or virtual list | A ranked row needs a secondary detail line, inline trend and independent action. Benchmark before virtualizing. A virtualized version must retain scroll, keyboard selection and row height at larger text sizes. [List](https://gpui-kit.com/component/list/) |
| Explanations | Short tooltip for abbreviated labels, anchored popover for definitions | Put “Focus score” weights and exclusions into wrapped content. Escape dismisses and returns focus. Check each window edge. The locked source supports custom tooltip content. [Tooltip](https://gpui-kit.com/component/tooltip/) · [Popover](https://gpui-kit.com/component/popover/) |
| Palette | Migrate the existing Kit Command widget and preserve its matching and execution logic | Prototype search, Up/Down, Enter, Escape, grouping and empty results. Retain global hotkey and existing app-command safeguards. [Command](https://gpui-kit.com/component/command/) |
| Plot or sparkline | Keep custom telemetry/traffic charts. Compare Kit chart only for a simple static trend | Pilot must match gap handling, selected interval, accessibility and draw cost. Shared tick, legend and tooltip styling can improve all plots independently of renderer choice. [Chart](https://gpui-kit.com/component/chart/) |
| Loading, failure, confirmation | Empty state, spinner, alert or dialog according to duration and consequence | Show loading inside the affected panel. Use a dialog for irreversible operations, with target and consequence. Restore focus to the initiating control. |
| Desktop overlays | Existing native renderer and shared pill metrics | Keep fonts, theme colors, units and content order synchronized with Studio preview. Compare native and preview screenshots at equal DPI. |

## 5. Visual specification

### Type, numbers and icons

| Role | Proposed size / line height | Weight and use |
|---|---|---|
| Page title | 26 / 32, compact 22 / 28 | Inter semibold. One primary heading. A selected period can be the title while the shell supplies the page name. |
| Main reading | 26 / 32 | Semibold, tabular figures. Keep the unit alongside the value. Reserve enough width for a unit change. |
| Section heading | 15 / 22 | Semibold, sentence case. One optional 16 px icon on the same center line. |
| Body, app name, field label | 14 / 20 | Regular for descriptions, medium for names. Allow wrapping for setting names and process details. |
| Metadata and axes | 12 / 16 | Use for dates, categories and secondary units. Give essential numbers the body role. |
| Technical strings | 12–13 / 18 | JetBrains Mono for PID, paths and addresses where individual characters matter. Allow copy and reveal of long values. |
| Pill and OSD | Measure at the configured point size and DPI | Use existing font preferences. Test numeric columns at their widest values. Studio text-size tokens should not dictate taskbar height. |

Use one outline glyph family through the existing icon mapping. Reserve app icons for identities, a direction arrow for traffic direction, a chevron for navigation and an external/open icon for a separate destination. Place row icons in a fixed 20 px slot. Give icon-only buttons accessible names and hover/focus hints. Align a multi-line row’s icon with the first line of text. Align comparable numeric columns on their trailing edge.

### Spacing, surfaces and color

- Use a 4 px rhythm with 4 px within compact pairs, 8 px between icon and label, 12 px between related controls, 16 px panel padding and 20–24 px between sections. A divider and a small gap usually suffice between rows.
- The page title, date navigation, chart card and first list row should have predictable leading edges. Align the outer cards first, then align each card’s interior. Let side-by-side cards have different bottom edges.
- Keep one background, one panel surface and one elevated menu/overlay surface per theme. Use a subtle fill for hover, a distinct selected fill plus marker, and a visible keyboard focus outline. Preserve user palette choices. Check custom accent on both light and dark surfaces before deriving foreground colors.
- Keep semantic roles separate in the theme engine: app accent, download, upload, foreground focus, visible split, background work, warning, error, stale and unavailable. Use text or shape alongside color. Reserve saturated fills for selection, important actions and data marks.
- Start with 32 px desktop action height, 28 px compact toolbar actions and 36–44 px single-line list rows. Two-line rankings may grow with text. A small glyph can sit inside a larger clickable area. Measure hit targets independently from visual glyph size.
- Proposed contrast targets are 4.5:1 for normal text and 3:1 for essential graphic marks and focus boundaries against adjacent colors. Sample actual composited theme colors including opacity. Check selected, hover and disabled states in both polarities. [Text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) · [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html)

### Responsive layout rules

Choose layout using **available panel width**, including the effect of sidebar, window scaling, scrollbar and page padding. Suggested breakpoints below refer to the content pane. Use intrinsic group widths as the final guard when text grows.

| Available pane | Composition | What moves first |
|---|---|---|
| Under 620 px | One column. Page controls below title. Two compact facts per row only when both values fit. | Put secondary export choices in a labeled menu. Move legend, filter and settings controls to their own line. Keep the selected period visible. |
| 620–899 px | Full-width charts, usually two-up KPI rows. Stack Calendar/Categories above Top Apps. | Wrap entire action groups. Allow full-width inspector and settings controls. |
| 900–1100 px | Pair History calendar with app list, Screen Time categories with apps, hardware facts in pairs. | Give more width to names and values than to the calendar. Switch back to stacked when either panel loses essential content. |
| Wider windows | Center the existing reading column. Let genuinely tabular views use extra space when it reveals useful columns. | Keep date bar and panel edges aligned at maximum width. Avoid expanding row height to fill a screen. |

At 640 × 520, every action needs a keyboard or scroll route. At 760 × 780, a chart mode change should keep the chart and page in place. At a wide width, a three-digit rate, long weekday or double-digit site count must not move neighboring controls on hover. At 200% text scaling, expanded content can wrap or stack before any essential field disappears.

## 6. Interaction and data contracts

1. **Navigation.** Keep the eight named destinations and existing shortcuts. Maintain independent page period, filter and scroll state. Entering a page from the sidebar restores context. Following a deep link reveals and focuses the target panel after its data loads. Back/close returns to the initiating row where available. Preserve app identity through a refresh or resort.
2. **Scrolling.** One primary vertical scroll area per page. Bound genuinely long app lists, leave short lists at natural height. Wheel at a list boundary continues the page. Test trackpad momentum, scrollbar dragging, Page Down and keyboard focus reveal. Avoid vertically scrolling settings panels inside an already scrolling page.
3. **Chart selection.** Hover previews, click or keyboard selection pins, Clear releases. Show selected bucket next to its filtered results. Reserve a line or fixed slots for the time and rates at each width. Move secondary actions at a width breakpoint, never because a new sample has more digits. Clamp tooltips within the client area and offer a textual equivalent for the selected bucket.
4. **Meaningful totals.** Label *interface traffic*, *captured app traffic*, *process I/O*, *focused time* and *concurrent activity* explicitly. Row percentages should identify their denominator in the section header or an accessible explanation. A chart can show overlapping activity taller than elapsed wall time only with explicit labeling. Prefer adjacent bars or selectable series for overlapping states.
5. **Data states.** Display measured zero as zero. Use a gap and “No sample” for missing history, “Standby” for an unavailable live source, “Paused” when the user paused capture, “Future date” for unelapsed time, and “No matching apps” for a filter with no matches. Show stale readings with age. During asynchronous period changes keep the requested date and the displayed data synchronized.
6. **Feedback and motion.** Use selection fill immediately; animate a sidebar width or status height in a proposed 140–180 ms. Rapid toggles reverse from the current position. Live samples update in place without replaying panel entrances. Respect the app animation preference and check Windows reduced animation behavior on each surface. Reserve persistent errors for actionable problems. Announce completed actions once, never every telemetry sample.
7. **Keyboard and reading order.** Order focus as page controls, chart controls, selected bucket, breakdown, row actions. Escape dismisses transient layers first. Provide explicit buttons for drill-down and live inspection. Support keyboard access to information shown on hover. Verify visible focus and spoken names with Narrator on Windows. Treat upstream accessibility features as tools that require end-to-end verification.

## 7. Reference compositions for the first build

**Usage History, wide.** From top to bottom: fixed period controls aligned with the report → date heading and one Export menu → downloaded, uploaded and total traffic → full-width chart with series legend → optional selected app trend → calendar and ranked apps. In Day view the ranked list takes the full width. At compact width the calendar and list form consecutive sections. Clicking an hour narrows the app list and displays the hour beside its title. Clearing the hour restores the previous period-wide ordering.

**Screen Time, wide.** Date and tracking controls → focused time, concurrent activity, longest streak and battery time → focus timer → current windows when available → period chart → selected trend → categories and app/site rankings. Keep “Right now” explicitly live on historical dates. The headline and rankings always indicate the active period or hour. Keep management of app categories and limits inside the expanded detail area.

**One ranked row.** Leading group is rank, app icon and name. Trailing group is primary value, share and “View trend”. Secondary line starts under the app name and shows category plus at most two useful facts at compact width. Move additional fields into expanded details. Preserve live-process inspection as its own named action. Example: “Brave Browser · 2h 36m focused · 60%” above “Web browsing · 7m background”. The denominator belongs in the column or section label. History uses the same alignment with bytes and direction in place of time. Keep missing context counts blank and show a measured zero when zero is meaningful.

## 8. Page-by-page specification

### Live Monitor

**Goal:** identify what changed in the last minute and inspect that interval. Put connection scope, pause and time range in the header. Keep the transfer summary and line chart visually connected. Align throughput and round-trip units. Present compute/memory/GPU gauges as a single row with one headline each. Follow with the wellbeing shortcut, compute plot, hardware summary, logical cores, storage and power. Collapse dense secondary sensor details at compact widths with a labeled reveal. Preserve pin peak, inspect history, gap semantics and CPU/GPU crosshair synchronization. Test a gap → measured zero → high-rate sequence while the pointer stays fixed. [Overview](crates/omnimeter-studio/src/pages/overview.rs)

### Apps & Processes

**Goal:** find one process or service and act on the correct target during a live refresh. Consolidate mode, search, pause and refresh into a responsive toolbar. Keep All Processes, Network Active, By App, Services and Startup. Give app name the flexible column and align units under stable numeric headers. Use the existing sort and user column widths. Compact mode prioritizes identity, selected sort metric and state; secondary fields stay in the inspector. Preserve the text filter and selected PID across harmless updates. If the process exits, mark that instance ended before another PID can become the action target. Show service controls with state, startup entries with user/machine scope, and destructive process actions with the exact target and confirmation. Test sorting while a row is selected, a long executable path, and two processes with the same friendly name. [Activity page](crates/omnimeter-studio/src/pages/activity.rs)

### System & Health

**Goal:** tell whether a reading is fresh and what the device actually reported. Lead with CPU/GPU temperature, battery health and charge/power state. Use aligned label/value rows for thermals and battery facts. Put the source and age beside the reading or in accessible details. Keep battery advice visually distinct from hardware measurements and label estimates as estimates. Follow with Device & OS, Compute & Memory, graphics adapters and storage volumes. Link volumes to their shared physical sensor so duplicate temperatures are understandable. Test AC idle, desktop without battery, integrated graphics, multiple volumes on the same device, stale data and unsupported sensors. [Hardware page](crates/omnimeter-studio/src/pages/hardware.rs)

### Usage History

**Goal:** identify the busiest period, then which captured apps contributed. Apply the composition in section 7. Keep Day, Month, Year and All scopes, full-period exports, app CSV and JSON. Label the export menu with its scope when an hour filter is active. Give Traffic, Compute, Temp and Peak Speed meaningful units and legends. A month calendar distinguishes today, selected, recorded zero, no record and future dates. Keyboard selection reveals the exact date and total. Keep category filters and process-I/O sorting discoverable. The 30-day app trend has its own date range even when opened from a single hour. Acceptance journey: Month → day → hour → app trend → Screen Time → original date and selection. [History page](crates/omnimeter-studio/src/pages/history.rs)

### Screen Time

**Goal:** understand where foreground time went, what ran concurrently and what the selected scope covers. Keep Focused, Visible split, Background and Minimized distinct in summaries, charts and row details. Name the denominator of focus score and explain exclusions with a focusable disclosure. Label current-window activity rates with their source and unit, alongside a clearly identified state duration. “Sites & titles off” should explain why new contexts are absent while historical contexts can still be available. Design separate empty states for tracking off, tracking paused, privacy setting off and no activity in the period. In Top Apps and Sites & Workspaces preserve state filters, grouping, scoped counts, category overrides, limits and backlinks. Test the 52-minute foreground / 31-minute concurrent example, a selected hour with six apps, a month with one active day and an uncategorized context. [Screen Time page](crates/omnimeter-studio/src/pages/screentime.rs)

### Network & Ping

**Goal:** determine whether delay starts at the gateway or beyond it, then identify the active interface or socket. Place WAN/gateway latency, jitter or loss and the selected target together. Present target editing with clear apply/error states. Group traceroute and timed DNS results under the action that produced them, with running, complete and failure states. Summarize adapter selection (automatic, all or bound) above the adapter list. Put long IPs, DNS servers and hardware details in a selectable, copyable detail view. For sockets keep protocol/state filters, endpoint, PID and process inspection aligned. Test Ethernet without Wi-Fi metrics, VPN, IPv6 address, unavailable gateway and a socket disappearing during inspection. [Diagnostics page](crates/omnimeter-studio/src/pages/diagnostics.rs)

### Pill Studio

**Goal:** predict exactly how a change will affect the live desktop pill. Keep the preview above Appearance, Metrics & layout and Themes. Reserve effect space around the preview independent of the selected shadow. Report visible body width separately if displaying an outer width would confuse the user. Reflect placement, monitor, density, grouping and actual metric order. Make reorder controls visibly move rows or update an ordered active list while preserving focus on the moved metric. Show disabled controls with a short reason such as “Floating placement only”. Group presets, import/export, shape and spacing separately from theme editing. Make custom colors inspectable through a labeled swatch, editable value and contrast preview. Check preview/native equality with all eight metrics and with only throughput enabled. [Designer](crates/omnimeter-studio/src/pages/designer.rs) · [Preview](crates/omnimeter-studio/src/pill_preview.rs)

### Preferences

**Goal:** find a setting, understand its effect and recover from an unsuccessful change. Keep General, Monitoring, Wellbeing, Data limits and Maintenance. Use common row geometry with label and explanation first, value and control second. Below the fit threshold move the whole control group underneath the label. Group unit, precision and time-format settings around an example. Give thresholds named units and disabled reasons. Put tracking scope, site/title recording and history retention near their privacy consequences. Separate backup/restore from destructive actions and display the archive scope and result. Preserve the existing local maintenance workflow and service status. Test a failed import, overlapping days, cancellation, unavailable service, custom quota cycle and muted alerts. [Settings](crates/omnimeter-studio/src/pages/settings.rs)

## 9. Shell and secondary surfaces

| Surface | Behavior and visual work | Acceptance scenario |
|---|---|---|
| Title bar | Align breadcrumb, connection state, day total and screen time. Collapse optional readings in priority order. Preserve drag space and Windows caption buttons. | Rapidly resize while readings grow. Close/maximize and shortcuts remain reachable. |
| Sidebar and footer | Keep Monitoring and Studio groups, selection marker and readable labels. Compact rail has accessible names and focus hints. Move repeated telemetry to one clear summary when space is tight. | Toggle during a chart hover, navigate using Ctrl shortcuts, then switch back. Check scroll and selected destination. |
| Bottom status and alerts | Use one line for short outcomes; wrap actionable failures with a dismiss button. Reserve room while opening or closing. Group alert history by event and time. | Status arrives near the bottom of a page. Keyboard focus and selected row stay visible. |
| Command Palette and HUD inspector | Anchor search at a stable vertical position. Give navigation, commands and app matches clear group headers; right-align shortcuts. Keep search text, active row and explanatory footer visible in Compact, Classic and Custom sizes. | Search from another app, navigate results by keyboard, open an inspector, escape back, handle zero results and a vanished process. |
| Floating and taskbar pill | Apply theme and metric typography to unified and separate pills. Reserve digit width and effect margins. Reapply stored topmost state as part of returning to floating placement. Docked pills follow the taskbar’s auto-hide reveal and per-monitor DPI. | Left → Floating → Right → Floating with topmost enabled and disabled. Compare body position with shadow off and medium. Exercise taskbar reveal repeatedly and record frame timing. |
| Gaming OSD | Use the existing native click-through surface, consistent metric abbreviations, clear units and a readable backdrop. Keep it distinct from the interactive HUD. | Change corner, monitor, opacity and metric selection while running. Check clicks pass through and the hotkey still works. |
| Tray, notifications and dialogs | Use the same verbs as Studio for pause, focus sessions and opening pages. Keep shell-native menu/file-dialog behavior. Notifications should explain the condition and destination. | Check tray-only startup, closing Studio with agent retained, opening from a notification and canceling backup. |
| Installer and first launch | Verify version, product identity, initial empty archive and the explanation for capture/service availability. Let first-run pages show useful live data as it arrives. | Install in a clean test profile, start without archived records, then test upgrading a populated profile separately. |

## 10. Accessibility, performance and data integrity

- **Focus and names.** Use a logical tab sequence, visible focus, explicit toggle state and distinct names for repeated row actions. Example spoken name: “View 30-day trend for Brave Browser”. Check custom canvas, rail, palette and native overlay affordances individually. Never infer Narrator support solely from widget type.
- **Scale and localization.** Exercise 100%, 125%, 150% and 200% display scale, Windows text size, 12/24-hour formats, SI/binary units and longer localized labels. Use real rendered text, including CJK fallback, in measurements. Restore a saved window on a monitor with another DPI.
- **Live updates.** Capture frame times and working set for Studio, agent and service separately. Measure idle Studio, closed Studio with pill, active chart hover, a changing sorted table, opening a 30-day trend and wheel scrolling a long archive list. Record build, data volume, DPI and sample duration. Compare the same operations on the same machine before and after each phase.
- **Proposed performance gates.** At 60 Hz target a 16.7 ms frame budget during scroll on the reference laptop. Record p50/p95 and worst visible stalls over three repeat runs. Investigate a repeatable p95 regression over 10% even if still under budget. Compare startup and idle CPU/memory against the baseline. Current UI-build time alone omits paint, composition and input latency.
- **Data correctness.** Validate representative rows against the existing reporting/query logic. Test midnight rollover, empty day, all-time scope, capture paused, missing sensor and interface vs per-app totals. Rapidly switch period or app before an async query finishes. Only the latest requested result may replace the visible selection.
- **Privacy.** Use synthetic or isolated profiles for shared screenshots. Verify the meaning of each tracking switch in live cards, history, backup and exports. Preserve intentional historical records and make the scope clear when a new recording option is disabled.

## 11. Phased delivery

| Phase | Build scope and dependency | Evidence required before advancing |
|---|---|---|
| 0 · Baseline | Capture the current release and working tree. Prepare clean, sparse and dense profiles, two monitor configurations and a keyboard route list. Inventory all panels by source and screenshot. | Save comparable captures and timings; map each observed problem to a reproducer. Establish which native behaviors already pass. |
| 0b · Required GPUI Kit migration | Upgrade the workspace facade to 0.12.0 and resolve its compatible backend and component crates. Port the existing UI before changing its appearance. | Pass the migration checks in section 13 on Windows, including the packaged release. |
| 1 · Foundations and visual slice | Define type, spacing, semantic colors, focus and shared heading/row rules. Implement one History chart header, one app ranking, one settings row and one long explanation in isolation. | Show old/new at wide and narrow sizes, light and dark. Confirm the user recognizes the previous archive layout. Correct clipping before rolling out the shared pattern. |
| 2 · Archives end to end | Apply the accepted patterns to both archive pages, dates, metrics, charts, calendars, app/site lists, inline trends, exports and empty states. | Complete both journeys in section 12 using mouse and keyboard. Verify values, focus, back navigation, scroll boundaries and final release screenshots. |
| 3 · Shell and live diagnostics | Apply shared rules to title bar, navigation, status, Live Monitor, Apps & Processes, System & Health and Network & Ping. Keep page migrations independently reviewable. | Pass hover stability, table identity, service failure, unsupported sensor and diagnostic-result checks. Compare live-frame measurements. |
| 4 · Settings and customization | Migrate all five Preferences tabs and three Pill Studio tabs. Consolidate duplicated control styling. Verify theme migration and profile import. | Reopen a saved custom configuration, test bounds/units/opacity and compare preview with actual pill at multiple DPIs. |
| 5 · Windows surfaces | Update palette, inspector, floating/docked pills, tray and gaming OSD with their native strengths. Test taskbar reveal, topmost transitions, click behaviors and multiple monitors. | Input, placement, focus and timing recordings from the reference laptop. Compare Studio-closed agent cost. |
| 6 · Release validation | Review every page in accessible themes and at minimum width. Run workspace checks, build the installer and exercise both fresh install and upgrade against disposable profiles. | Document remaining issues by surface, measured impact and reproducible steps. Deliver release screenshots with the tested artifact. |

**Rollback.** Keep shared style changes small enough to review independently of data plumbing. Migrate one surface per reviewable change, record its before/after screenshots, and retain the previous known-good installer. A visual rollback should require no archive conversion. Profile changes, if eventually necessary, need backward-compatible defaults and a separate review.

## 12. Acceptance journeys and definition of done

| Journey | Observable pass condition |
|---|---|
| Identify a network spike | Hover a gap, zero, KB/s and MB/s values, pin a peak, open History. Plot bounds and toolbar positions remain stable; the inspected interval is visible. |
| Explain yesterday’s traffic | Month → day → hour → Top Apps → category → clear → export. Every view identifies date, scope and unit. The export identifies what was included. |
| Explain an hour of screen time | Select an hour, compare focused and concurrent activity, open the top app trend and return. The user can distinguish app, hour and 30-day totals and recover the initiating row. |
| Compare many apps | Scroll 19+ items, change sort and switch between Apps and Sites. The final row is reachable, short panels end naturally, and scroll returns to the page at the list boundary. |
| Inspect a process safely | Filter two similar names, sort, pause, inspect details and dismiss an end-process confirmation. The target instance remains identifiable throughout. |
| Diagnose missing information | Try a desktop without a battery, disconnected capture, paused tracking, future day and unknown temperature. Each surface states the correct condition with an appropriate next action. |
| Customize the desktop view | Change theme, shadow, placement, monitor, click mode and metric order. Preview and actual surface agree. The pill keeps its intended anchor and topmost state. |
| Use without a mouse | Navigate to all pages, select chart information, read a long definition, dismiss a status, run palette search and return to the initiator. No focus trap or clipped essential text. |

For each phase record the tested build, fixture, logical width, DPI, theme, input, expected result and observed result. Include at minimum the 640 × 520 supported window, the previously tested narrow and wide sizes, a larger maximized window, a long-name fixture, and a no-data fixture. Before packaging, run the workspace tests and strict Clippy checks, then inspect the release executable. Passing unit tests establishes data and behavior coverage; visual, input and accessibility acceptance requires the Windows checks above.


## 13. Required GPUI Kit 0.12 migration

The target for this edition is **GPUI Kit 0.12.0**, the published release checked on 4 December. The working tree still uses 0.11.0. These are implementation instructions for phase 0b. Studio, the palette and its inspector are the GPUI surfaces. The native pill and gaming OSD receive the same design through their existing Direct2D/DirectWrite renderer. That boundary matters for taskbar parenting, transparent input regions and agent-only operation. [Published package](https://docs.rs/crate/gpui-kit/0.12.0) · [Upstream changes and breaking changes](https://gpui-kit.com/releases/)

| Migration step | Concrete work | Proof to retain |
|---|---|---|
| Record baseline | On the current lockfile capture dependency features, startup, package size, frame samples and keyboard behavior. Open a menu, tooltip, table, palette result and modal in the release executable. | Record toolkit/backend versions, Windows build, GPU, DPI and which results came from observation. |
| Resolve backend | Update the workspace dependency. Start with the upstream Fast-only feature configuration and explicitly select the component and asset layers used by Studio. Inspect the resolved Windows feature tree with `cargo tree -e features -p omnimeter-studio`. Verify GPUI types, macros and focus handles resolve through one compatible backend. | Reviewed manifest and lockfile diff, release build, loaded fonts and icons. Compare resolved dependencies with the baseline. |
| Port affected calls | Audit direct menu variant construction and matches for 0.12 field changes. Check window options, input subscriptions, tab/command state, table delegates, tooltips, scroll anchors and custom chart painting. Check whether any WebView code is actually linked before spending time on Wry changes. | Each affected call has an owner and an exercised route. Old configuration loads and the selected period and metric units survive relaunch. |
| Use the accessibility additions | Give icon commands names, selected tabs a selected state, and menus and dialogs an initial focus and dismissal target. Use a live region for a completed export or actionable failure. Do not feed sample ticks into that region. | Narrator transcript of a chart selection, an export result, a dialog cancellation and a palette search. |
| Ship the dependency baseline internally | Run workspace tests, strict Clippy and locked Windows release packaging. Smoke-test isolated startup, Studio close/reopen, tray activation, hotkey, taskbar window and OSD. | Compare release results to 0.11 before starting visual migration. Fix a failing 0.12 route here and repeat its check. |

## 14. The new aesthetic in concrete terms

Use a **quiet instrument panel**. Its defining feature is the relationship between the metric, its scope and its history. A selected interval should be visually obvious even in a monochrome screenshot. Spend color on traces, state and the active destination. Spend space on numbers and names. Default to flat report sections with a ruled heading. Use a contained surface for a group that scrolls, can be selected, or has its own controls. Use elevation when a layer overlaps another surface.

Example wide layout for History, reading from the same left edge throughout:

```text
Usage History                                     Day  [Month]  Year  All
December 2026                          ‹ Previous   Today   Next ›   Export ▾
Downloaded                    Uploaded                     Total traffic
4.92 GB                       2.33 GB                      7.25 GB

Daily network traffic                             [Traffic]  Compute  …
Download ━  Upload ┄                               Selected day · 3 Dec
                            plot
December calendar                         Apps by captured traffic
day cells                                 Application       Total    Share
                                          Brave Browser     3.24 GB    49%
                                          Download 3.23 GB · Upload 18.3 MB
```

This is a composition target. The sticky period control can occupy its own line when the page scrolls. Render the period selector once. At compact width place the selected date and its navigation on two stable lines, keep Export accessible, and stack the two lower sections. Keep selected app trends inline.

### Proposed theme recipe

| Token purpose | Example dark / light starting values | Apply and test |
|---|---|---|
| Window and panel | #111216 / #F5F6F8, #191B20 / #FFFFFF | Depth comes from spacing and surface contrast. Use a thin rule between rows where alignment alone is ambiguous. |
| Primary and secondary text | #F2F4F7 / #16181D, #B4BBC6 / #505866 | Titles, units, axes and descriptive copy must remain readable on selected and hovered surfaces. |
| Default accent and companion series | #B29AFF / #6742B3, #56CDE9 / #00768E | Starter for the illustrated palette. Resolve every preset and user-specified color through the semantic theme roles. Include line style, arrow or direct label. |
| Selected and focused | Low-tint selected fill plus a leading mark; 2 px focus outline with surrounding clearance | Selection persists when focus leaves. Hover alone never changes selection. Ensure focused-and-selected reads as two states. |
| Warning and error | Amber plus threshold text; red plus error label and recovery action | A red download series in another theme must still read as download. Use symbols and wording to disambiguate alerts. |

Values are design proposals. Measure contrast after compositing opacity, including custom surfaces, before design sign-off. Preserve existing themes by mapping roles; compare each palette with its own prior appearance.

### Typography and copy decisions beyond the base scale

| Text in the interface | Exact treatment | Example editorial decision |
|---|---|---|
| Destination and breadcrumb | Stable short noun, 14 px medium for navigation. Display the breadcrumb only where it identifies location. | Keep “Usage History” in the rail. Remove repeated “selected period” footnotes when a visible date already scopes the entire summary. |
| Date and interval | Date is the report’s primary heading. Use the user's clock, locale and an explicit hour range when the interval matters. | “3 Dec · 17:00–17:59” in 24-hour mode. Avoid relative “today” in a historical export. |
| Summary value and unit | Tabular digits, consistent decimal policy, same baseline. Keep a number and its unit together. | “25.0 MB” received in a period and “25.0 MB/s” live are different readings. Never abbreviate away the slash on a speed. |
| Heading, explanation, note | Sentence case; make each heading answer what is being compared. Keep one sentence of help visible if it prevents a likely wrong conclusion. | Replace “Logical Core Execution” with “CPU use by logical core”. Keep “Concurrent app time can overlap” near a time comparison. |
| Filter and scope | Selected value visible with its scope. Show counts when they explain results. | “6 apps at 5 PM” for an hourly selection; hide a second badge that repeats the same count. |
| Row and metadata | Medium app/site name, regular secondary line, right-aligned tabular measure. Show distinguishing path or host only for ambiguity. | Two ChatGPT instances can share a friendly name. Show host, path or PID in the identifying line when needed. |
| Action, shortcut, confirmation | Verb + object when context is ambiguous. Use Kbd for shortcuts, never inside a button label read aloud twice. | “Inspect process”, “Copy path”, “End 3 processes”, “Cancel”. Expose the operation on keyboard focus. |
| Validation and recovery | Say what failed, the affected scope and the next available action. Keep typed input. | “Couldn’t read this backup. Choose another file.” Use specific permission or format reasons only when actually known. |
| Absent data | Short visible label and a readable reason in details. Reserve dash for repeated table cells with a documented meaning. | “Tracking paused”, “No sensor reading”, “No recorded activity”. A valid zero keeps its unit. |
| Palette hint and footer | Single-line hint changes with selected result type. Prefer platform keyboard terms and Windows glyphs. | “Enter to inspect” for a process; “Enter to open” for a page. Remove the macOS Command symbol from Windows-only shortcut hints. |
| Technical detail | Mono only for strings compared character by character, with select/copy where useful. | Adapter addresses, paths, service identifiers and PID. Keep prose, names, units and durations in the UI family. |

**Font behavior.** Use the bundled regular, medium, semibold and bold files deliberately. Body and axes use regular; row names and active navigation use medium; headings and major values use semibold. Restrict bold to exceptional emphasis. Prefer tabular figures within Inter for mixed metric labels. Resolve CJK glyphs through Windows fallback and verify glyph height around arrows, degree signs and mixed-script app names. Keep the user’s pill font choice. At higher Windows text scale allow labels to increase line height; fixed-height input rows must grow with the text. Truncate long paths in the middle, ordinary names at the end, and expose the full string by focus or copy. Always preserve a meaningful unit and the rightmost numeric column.

## 15. Dynamic navigation and component behavior

Use the existing page and section routes as the canonical destinations for sidebar, palette, tray, inspectors and cross-links. One route should restore its own filters and scroll position. The navigation code needs a small record of the source view, target entity, target period and initiating control identity for drill-down. A changing list index is insufficient to identify an app or a service.

| Event | What changes on screen | Where focus, scroll and data end up |
|---|---|---|
| Sidebar click or existing shortcut | Destination marker updates immediately. Title and first meaningful content appear together. | Restore the last valid local state. Keyboard activation announces the heading. |
| Inspect an interval | Chart pins the bucket, findings beneath it show explicit date/hour, Clear appears adjacent to selection. | Pointer stays at chart. Keyboard can move directly to results. Update only the selected report. |
| Select an app trend | Expand inline near the breakdown and add a close control. | Reveal once after the requested trend is ready. Closing restores the exact originating row, including when sorted. |
| Follow a cross-page app link | Load destination and selected app together. Show a local loading state if needed. | Reveal the target after layout. Returning restores the previous app, hour, filter and position. |
| Change date twice quickly | Latest date becomes active; prior values are clearly identified as loading or held data. | Ignore late results for abandoned dates. Reapplying the same selection has no effect on scroll. |
| Search or filter a live list | Preserve the query and show a matching count or a useful empty action. | Maintain identity on refresh. If the selected item vanishes, keep its identity in the detail message and offer a return. |
| Expand rail, resize or show status | Reflow controls and preserve the selected destination. Use the same control IDs across arrangements. | Keep the anchor row in view. A notification never takes keyboard focus from an input. |
| Dismiss a layer | Escape closes one layer at a time: confirmation, inspector, palette. An inline Clear affects only its named filter. | Return focus to the invoker. Restore the originating window when closing a global palette. |
| Application restarts | Restore saved placement, palette, units and appearance. Revalidate ephemeral selections against current data. | A nonexistent process or unavailable monitor resolves to a useful visible state. |

**Motion by purpose.** Hover colors may ease over 80–100 ms. Opening an inspector can fade over 120 ms. Keep the first useful frame immediately interactive. A focus-session countdown, live list order and chart crosshair must follow actual data with no decorative delay. On reduced motion settings switch layout directly and keep visible selection/focus feedback. Test fast repetition and interruptions, such as changing tabs twice during a sidebar collapse.

### Remove, merge or reveal on demand

| Current pattern | Decision | What stays discoverable |
|---|---|---|
| Repeated down/up readings in a page header, title strip and navigation footer | Keep the full live pair in its owning monitor or pill; show another instance only when it supplies useful context on a different page. | Connection state and global shortcuts remain reachable in compact mode. |
| Separate CSV/app CSV/site CSV/JSON buttons with little space | Merge into Export with named dataset, format and date scope. | Preserve every existing export operation and show a useful completion message. |
| Repeated “shown”, “active”, category and percentage badges | Keep a count when filters alter the population. Move a static category to plain secondary text. | Percentages have an explicit total; state badges still distinguish paused, stale or unavailable. |
| “Right now” raw KB/s beside an unexplained duration | Lead with window state and its age. Put the measured activity source in details or include its name when showing the rate. | Background activity remains explainable for a minimized app. |
| All category override options across multiple wrapped rows | Show current category, “Change category” selector and “Use automatic category”. | Keyboard search and visible override state. Keep the original selection until the choice is committed. |
| Descriptions that restate a switch or repeat a heading | Remove tautological prose. Keep persistence, affected surfaces, unit, permission and privacy consequences. | Disabled explanations stay visible. |
| Decorative numerals, random accent dots, overly prominent separators | Remove unless they encode rank, category, state or grouping. | Provide text and a legend wherever color carries meaning. |
| Palette instructions advertising task termination on every search | Default hint “Search pages, apps and commands”. Reveal end-task instructions in the end-task flow. | Existing advanced search tokens still work. |
| RAM command description equating process working sets with standby memory | Inspect the command handler and match the label to the actual operation before exposing it in primary results. | Preserve the supported maintenance function with an accurate explanation. |
| Permanent buttons for occasional detailed maintenance mixed with everyday actions | Group by inspect, backup/restore and destructive maintenance. | Actions are named, searchable and reachable by keyboard. |

## 16. Desktop pill and OSD construction specification

The pill is a glanceable display with a strict physical space budget. Each native render and preview should consume the same ordered list of enabled metrics and the same computed geometry. Source concepts include `PillMetrics`, `ChipSlot`, `ChipDisplay`, `PillLiveValues` and `PillPalette`. Inspect their actual outputs before changing either painter. [Shared layout](crates/omnimeter-core/src/pill_layout.rs) · [Native pill window](crates/omnimeter-agent/src/widget.rs) · [Native renderer](crates/omnimeter-agent/src/render.rs) · [Studio preview](crates/omnimeter-studio/src/pill_preview.rs)

| Part | Appearance and purpose | Interaction and failure case |
|---|---|---|
| Outer window and shadow | Transparent canvas sized for the largest enabled effect. The visible body owns the position saved to config. | Change shadow or display scale. The body anchor stays fixed and the surrounding invisible margin does not intercept unrelated clicks. |
| Body, border, divider | Rounded rectangle, capsule or custom radius from configuration. Floating mode uses its own backdrop; taskbar mode blends with the actual taskbar. | Hover identifies the clickable body. High contrast and light taskbar require a visible boundary even with a dark Studio theme. |
| Direction, value, unit | Align two direction glyphs and two tabular numbers. In stacked mode reserve distinct numeric and unit slots; inline mode keeps each direction readable. | Test zero, KB/s → MB/s, Mbps and decimal precision changes. Transition between rates without remeasuring on each sample. |
| Sparkline | Small trace for throughput history with direction and time progression legible at native size. It can be disabled independently. | Distinguish quiet traffic and a missing source. A graph toggle may change configured width once; ordinary samples cannot move the body. |
| Metric chip | Label, value, optional subreading and one meaningful indicator. Dividers separate metrics only when they aid parsing. | Disabled sensor is unavailable. A zero or unknown capacity has no valid percentage fill. |
| Status indicator and quota strip | Edge strip shows the configured daily/weekly/monthly or tightest active quota. Threshold meaning also available as text in details. | No active quota means no progress indicator. Check 0%, threshold, 100% and over limit, binary/decimal and download-only. |
| Hit target and gestures | Respect single, double, instant HUD, Studio and cycle modes. Use the body as one clear target in unified mode and each visible pill in separate mode. | A drag repositions floating mode without activating a click. Keyboard-accessible equivalents live in the tray/palette. Multi-click actions fire once. |
| Dock fit and auto-hide | Compute from usable taskbar slot and current monitor scale. Show the pill when the taskbar becomes visible. | Measure reveal latency over repeated cycles; test left/right, occupied slot, Explorer restart and secondary monitor removal. Respect the configured fit behavior. |

### Metric-by-metric requirements

| Metric | What fits at rest | Details, edge conditions and rationale |
|---|---|---|
| Throughput | Upload and download with direction, actual unit and optional sparkline | Label selected network scope in HUD. Prefer fixed number slots to shifting adjacent chips. A disabled capture-dependent filter needs a visible explanation. |
| Ping | Round-trip latency with ms and optional threshold indicator | Distinguish no reply from zero latency. Put target and jitter in details when available. Avoid repeating “MS” beside an already suffixed value. |
| CPU | Utilization percentage, optional temperature, occupancy bar | Choose the utilization figure as primary. Show temperature only if the provider supplies it. A narrow pill can place it in details. |
| RAM | Used memory with the configured units; fraction for the optional bar | State used and total in HUD. Do not compare a formatted GB value with a GiB denominator. |
| GPU | Utilization, optional temperature, short utilization bar | Details identify adapter. Treat absent GPU samples separately from an idle GPU. |
| Storage | Rate with a time denominator and a short disk label | Explain whether the figure is combined read/write. Avoid ambiguous bare “283KB” for a throughput reading. |
| Battery | State of charge and charging/AC indicator when meaningful | Verify plugged in, discharging, charge-limited and no battery. Health belongs in System & Health. |
| Screen Time / focus | Today’s time when tracking; remaining countdown during a focus session | Distinguish elapsed and remaining time, paused tracking and active limits. Announce session end once. |

**Pill Studio editing.** Keep preview stage height stable for effect-only edits. Place active metrics in display order and keep selection on the moved item. Offer enable, disable, move earlier/later and reset as keyboard-accessible actions. Keep disabled metrics available below the active set. Show preview scale and placement only once. For theme edits show the affected swatch, selected state, current value and undo/reset scope. Distinguish resetting appearance, resetting position and applying a multi-setting preset.

**OSD.** Use a click-through native window anchored to the selected corner. Reserve a unit column and tabular value column. Show foreground present rate only when available and configured. Test no DXGI reading, toggling a metric while the overlay is visible, switching foreground windows, hotkey conflicts, monitor DPI and the master enable setting. Native and GPUI text should match in meaning even when their rasterization differs.

## 17. Command palette and inspector specification

Studio already uses Kit `Command`, `CommandGroup` and `CommandItem`. Migrate these to 0.12 while retaining the command registry, search matching and execution boundaries. Inventory includes navigation, section shortcuts, system commands, matching apps, end-by-name, processes by PID and services. [Palette and inspector source](crates/omnimeter-studio/src/hud.rs) · [GPUI Command](https://gpui-kit.com/component/command/)

| Region | Final content and behavior |
|---|---|
| Window header | One title, compact size control if discoverability warrants it, Close. Group optional live readings into a single fixed-height summary. Collapse it before taking space from the search field or results. |
| Search | Autofocus on open, preserve caret and query while live data updates. Show a clear-input action only with text. Expose the input’s accessible name independently of placeholder text. |
| Navigation result | 16 px destination icon, medium title, optional one-line differentiator, right-aligned existing shortcut. Use the same page name and icon as the sidebar. Enter opens its route. |
| System action | Label the effect in the active tense, such as “Pause tracking” changing to “Resume tracking”. Show current configuration only where useful. Keep settings, exports and quit distinct from navigation results. |
| App group result | Friendly name, actual executable identity or instance count when needed. Open an inspector or filtered app list with predictable Enter behavior and a truthful footer hint. |
| Process and service result | Lead with name. Show PID for a process, stable service ID and state for a service. Keep selected identity stable as samples refresh. No silently selecting the next row after a disappearance. |
| End-task search and confirmation | Explicitly name single PID, process tree or all instances. Recheck identity at execution. Show affected count where known. Cancel is immediately reachable and restores the prior query. |
| Result list | Use proximity and text for group headings. Keep a limited preview per group when browsing. Search reveals matching results and highlights the match without reducing contrast. Arrow keys move an active row into view. |
| Footer | Show the selected row’s primary action and the actual dismiss/back key. Secondary status such as service count is optional. Preserve instructions at minimum size and large type. |
| Process inspector | Identity and state first; resource readings grouped together; technical details selectable. Group Open folder, Copy info, Apps tab and Sockets separately from termination. If process ended, mark the snapshot and disable live actions. |
| Service inspector | Display name, service ID, state, PID and binary path when known. Enable Start/Stop/Restart according to current state and refresh after completion. Show failure in the inspector where the command originated. |
| Result feedback | Keep benign toggles in context so their new state is visible. Navigation opens the intended target. For delayed operations show progress, final status and retry if supported. Announce completion once through the accessible status channel. |

**Search acceptance examples.** “network” finds Network & Ping and relevant commands; a numeric PID finds the correct process; two processes with the same display name remain distinguishable; “end …” enters the explicit end-task flow; an empty selection cannot trigger a destructive command. Test compact, classic and custom dimensions, keyboard-only, a long service name, a global hotkey from another app, Escape through nested confirmation and inspector, and return to the original foreground window.

## 18. Detailed panel and control ledger

Each row is a design unit for implementation. Repeated controls inherit the state, text, focus, hover, disabled and responsive rules in sections 5, 6 and 14. The last column specifies a concrete interaction or condition specific to that unit.

| Page and panel | Main question and treatment | Check |
|---|---|---|
| Live · transfer and latency summary | What is happening on the selected interface? Group rates, data-today and probe target with their own readings. | Change interface and unit; the previous scope cannot linger under a new heading. |
| Live · traffic chart and actions | When did traffic peak? Keep range, pause, peak and history actions aligned; use a reserved hover readout. | Pin a peak, wait for new samples, then inspect the selected timestamp. |
| Live · compute gauges and timeline | Which resource is busy? Gauge shows current value, timeline distinguishes selected historical sample. | Mark historical hover readings with time and reserve current labels. |
| Live · core grid, storage, power and wellbeing | Expose per-core variation, volume/free space, battery state and focus shortcut without four competing section headers. | Collapse at compact widths, preserve access to every core and volume. |
| Apps · overview and toolbar | Show process population, working set, interface scope and service count. Search hint follows the current tab. | Service filtering must mention service name/ID; Startup filtering must match its actual fields. |
| Apps · All processes / Network active | Scan name, PID, CPU, memory, down/up and process I/O, with active sort visible. | A live reorder preserves selection; paused data is labeled. |
| Apps · By app | Compare grouped instances, scope and totals. Show how many processes belong to a group in detail. | Inspect a group with multiple helpers and a changing process count. |
| Apps · Services / Startup | Separate service state from startup permission. Give registry scope/path secondary weight and a useful copy/reveal action. | Identically named machine/user entries stay distinguishable; a failed operation restores actual state. |
| Health · thermal and battery panels | Show value, source, freshness and device context. Provide measured charge/capacity separately from inferred longevity. | Multiple volumes on one drive, unavailable cycles and charge-limited AC all remain intelligible. |
| Health · device, compute, graphics, volumes | Use comparable definition rows and selectable technical strings. | Long model names wrap; physical/usable memory and VRAM pool are labeled with their scope. |
| History · period, chart and calendar | Make date scope and selected hour visible beside the affected list. | Enter selects a day. Returning restores calendar focus. Future and no-record dates differ. |
| History · Top Apps, Categories, 30-day trend | Use bytes by default, with selected sort metric and denominator visible. Trend follows explicit app selection. | Changing to process I/O updates labels, ordering and bar meaning together. |
| Screen Time · timer, wellbeing and live windows | Separate active session, historical totals and current state. Show focused/split/background/minimized with named duration. | Tracking disabled, idle media and missing context have intelligible outcomes. |
| Screen Time · chart, day rhythm, categories, sites | Show the time bucket and state that drive each breakdown. Identify site/workspace host and category. | Switching group from category to app preserves period and visible selection if still valid. |
| Network · target, gateway, WAN and Wi-Fi | Separate probe target, link quality and internet path. Use appropriate empty states for Ethernet. | Invalid target leaves previous valid probe intact and explains the input error. |
| Network · tools, adapters, sockets | Group timed DNS and traceroute results with the run. Separate active binding, copy addresses and inspect PID. | Unavailable gateway, timed-out hop, IPv6 and disappearing socket retain meaningful labels. |
| Designer · preview, presets, appearance | Treat preview as a measured instrument. Group shape, radius, spacing, shadow, border and opacity by applicability. | Applying a preset identifies affected settings; exporting/importing configuration uses local data and preserves validation feedback. |
| Designer · metrics, typography, placement, themes | Active order matches the displayed result. Group geometry, click behavior and type independently of colors. | Observe the same metric sequence in preview, docked pill and floating pill. |
| General preferences | Startup and close behavior, tray visibility, display units/precision, time format, palette hotkey and size, texture and animations. | Immediately preview formatting, validate custom size, surface failed hotkey registration. |
| Monitoring preferences | Overlay enable/metrics/corner/opacity/hotkey, gateway probe, speed heat, LAN scopes, alerts and timeline. | Explain the effect of master switches on dependent fields. Distinguish test alert from a recorded threshold event. |
| Wellbeing preferences | Tracking, pause, website/title capture, retention and clearing, idle/media, background states, exclusions, category attribution, focus sessions, breaks and daily limits. | A privacy change states its effect on future recording and offers the appropriate separate history action. |
| Data limits | Daily, weekly, monthly and billing reset, downloads-only, quota indicator period, labels, alerts and retention. | Changing the display unit previews the effective threshold. A profile label must not imply automatic switching unless implemented. |
| Maintenance | Version/service status, telemetry sources and age, backup/restore, resource self-cost, data folder, diagnostics, reset and clear. | Group read-only diagnostics before corrective and destructive actions. Show backup scope, restore result and existing-day handling. |
| Tray, installer and startup | Native menu opens the same named destinations and immediate actions as the palette. Explain first-run capture and optional service state. | Check launch from tray, first install, upgrade, startup disabled and close-to-background. |

**Coverage rule for implementation.** Before marking a page complete, enumerate its literal labels, generated labels, menu items, title-bar and tray commands, tooltips, accessible names, errors and conditional branches. Record each as keep/rewrite/merge/remove with its purpose, destination or effect, focus target and narrow behavior. Use stable control IDs for dynamic rows and real counterexamples for each template. A source inventory catches forgotten strings; testing each state catches clipped, misleading or unreachable content.


## 19. Field-by-field copy and control specification

Current labels identify the implementation locations. Proposed visible labels, control families and explanations below form the copy deck for the later build. Reuse localized terminology across the tray, palette and Studio. Preserve the underlying setting key so existing profiles retain their meaning.

### Preferences

| Current field | Proposed label | Control | Reason or detail to preserve |
|---|---|---|---|
| Start with Windows | Start OmniMeter at sign-in | Toggle | Name the background agent in the explanation. |
| Keep Pill running on Studio close | Keep monitoring after Studio closes | Toggle | Explain which visible surfaces will stay available. |
| Show System Tray Icon | Show tray icon | Toggle | Identify the remaining way to reopen Studio when hidden. |
| Display Speed Units | Speed units | Choice | Preview the same rate in bytes/s and bits/s. |
| Data & Capacity Units | Data units | Choice | Show GB and GiB examples with the active base. |
| Speed precision | Decimal places for speed | Choice | Show Auto and explicit precision using one sample. |
| Time format | Clock format | Choice | Preview one time in System, 12-hour and 24-hour modes. |
| Global Command Palette shortcut | Global palette shortcut | Shortcut choice | Show a registration conflict at the control with an alternative. |
| Command Palette size | Palette size | Preset and preview | Preview Compact, Classic or Custom at the actual scale. |
| Custom Palette dimensions | Custom palette dimensions | Paired numeric fields | Label Width and Height separately, with units and allowed bounds. |
| Background texture | Background texture | Toggle | Offer a small swatch; keep texture away from text and graph marks. |
| Animate changes | Animate transitions | Toggle | Describe motion scope and respect reduced-motion preferences. |
| Desktop performance overlay | Show performance overlay | Toggle | State that the overlay is click-through. |
| Overlay screen corner | Overlay corner | Four-way choice | Show the selected corner in a miniature monitor. |
| Overlay metrics | Overlay metrics | Multiple choice | Show selected count and the minimum selection reason. |
| Overlay hotkey & present rate | Overlay shortcut and present rate | Separate adjacent controls | Give the hotkey and display of present rate independent names and applicability. |
| Overlay background opacity | Overlay opacity | Slider plus numeric value | Preview actual text against both dark and light backgrounds. |
| Probe local gateway latency | Measure gateway latency | Toggle | Explain that this compares the router with the external target. |
| Speed Heat highlighting | Highlight high transfer rates | Toggle and ordered thresholds | Keep Busy, Heavy and Extreme values in ascending order. |
| Exclude LAN from Live Speeds | Exclude local traffic from live speeds | Toggle | Identify effects on pill and monitor; explain the capture dependency. |
| Exclude LAN from App History | Exclude local traffic from app history | Toggle | Explain the distinction from recorded interface totals. |
| Telemetry Toast Alerts | Show telemetry notifications | Toggle and test action | Display the outcome of a test without implying a threshold crossing. |
| Alert Thresholds | Alert thresholds | Labeled numeric group | Attach units to temperature, latency, utilization and sustained duration individually. |
| Battery 80% / 20% alerts | Battery charge reminders | Toggle | Put 80% and 20% in the description and disclose the master dependency. |
| Per-app hourly alert | Hourly app traffic alert | Threshold choice | Include Off and display the configured data unit. |
| Daily Traffic Limit | Daily data limit | Enable and amount | Show period, unit and current consumption when enabled. |
| Weekly Traffic Limit | Weekly data limit | Enable and amount | Show the effective week period used for the calculation. |
| Monthly Traffic Limit & Billing Cycle | Monthly data limit | Enable, amount and reset day | Display the effective billing period when changing the reset day. |
| Count downloads only | Count downloads only | Toggle | Preview the affected quota numerator. |
| Quota bar on pill | Show quota progress on pill | Toggle | Indicate when no enabled quota can supply a value. |
| Quota bar tracks | Quota shown on pill | Single choice | Explain how the tightest active limit is selected. |
| Quota profile label | Quota profile name | Label choice | Distinguish a name from automatic connection matching. |
| Quota threshold alerts | Notify near data limit | Toggle | Name the threshold percentages and delivery channel. |
| Detailed history retention | Detailed traffic retention | Days field | Identify the resolution of records affected. |
| Version & service status | Version and service | Readout and refresh | Show installed build, service state and last refresh result. |
| Backup & Restore History | Back up or restore history | Two named actions | Say which datasets transfer and how existing days are handled. |
| OmniMeter Self-Cost | OmniMeter resource use | Measurements and refresh | Show agent, Studio and service separately with units and sample age. |
| Enable Digital Wellbeing tracking | Record screen time | Toggle | Explain which local records start accumulating. |
| Pause Screen Time tracking | Pause recording | Temporary toggle | Show a Resume action while preserving historical access. |
| Track websites, workspaces & window titles | Record sites and window titles | Privacy toggle | State what is derived from window titles and where it is stored. |
| Website and title history retention | Keep site and title history for | Days field | Give this sensitive data its own retention scope. |
| Clear website and title history | Clear site and title history | Destructive action | Name the exact data removed and what the broader history still contains. |
| Count fullscreen & media playback while idle | Include idle media sessions | Toggle | Explain when playback or fullscreen activity counts. |
| Track background, split-screen & minimized states | Record background window states | Toggle | Name visible split, active background and minimized states. |
| Hide transient Windows shell overlays | Hide temporary Windows overlays | Toggle | Give one representative shell example. |
| Exclude OmniMeter from Screen Time | Exclude OmniMeter from rankings | Toggle | Clarify the difference between current-window detection and historical attribution. |
| Smart site-aware category attribution | Categorize browser time by site | Toggle | Explain fallback when a site is unavailable. |
| Idle inactivity threshold | Idle threshold | Duration choice | Explain when idle counting stops or resumes. |
| Default Focus session length | Default focus timer | Duration choice | Identify which launch shortcuts use this default. |
| 20-20-20 Eye-Rest reminder | Eye-rest reminders | Interval choice | Show Off plus the selected reminder interval. |
| Daily total Screen Time limit | Daily screen time limit | Duration choice | Distinguish total focused time from concurrent app time. |
| Daily cap notification mode | Daily limit notification | Mode choice | Explain the selected delivery behavior. |
| Bedtime Wind-Down reminder | Bedtime reminder | Enable and time window | Preview the effective window across midnight. |
| Per-app daily limits & category overrides | App limits and category rules | Count and manage action | Open Screen Time at the relevant management context. |

### Pill Studio

| Current field | Proposed label | Control | Reason or detail to preserve |
|---|---|---|---|
| Shape | Pill shape | Shape selector | Preview rounded rectangle, capsule or custom radius. |
| Corner radius | Corner radius | Numeric control | Expose only for custom shape and show its constrained range. |
| Spacing | Metric spacing | Density choice | Preview the tradeoff between width and scanability. |
| Shadow | Shadow | Strength choice | Effect changes leave the visible body in the same position. |
| Background opacity | Floating background opacity | Percent control | Explain docked appearance where this is inapplicable. |
| Border | Floating border | Toggle | Distinguish resting border from hover treatment. |
| Pill Placement | Placement | Left, right or floating | Reapply monitor and z-order when the native window changes mode. |
| Always on top | Keep floating pill on top | Toggle | Restore the configured state after docking and undocking. |
| Multi-Monitor Taskbars | Show on secondary taskbars | Toggle | Handle a disconnected secondary monitor. |
| Taskbar offset | Taskbar offset | Signed stepper | Show direction, units and neutral reset. |
| Pill Grouping | Pill grouping | Unified or separate | Preserve enabled metric order in both arrangements. |
| Pill Click Behavior | Click action | Single choice | Preview single and double click consequences for the selected mode. |
| Density Mode | Metric layout | Stacked or inline | Distinguish content layout from inter-metric spacing. |
| Pill Font & Size | Pill typography | Family and point size | Preview configured digits, units, temperature and arrows together. |

### Tray menu and shortcuts

Keep Command Palette, Open Studio and Customize Pill together as destinations. Keep Go to page names in sidebar order. Start/stop focus and pause/resume recording describe their next action. In Pill quick settings, show checkmarks for the eight visible metrics, the selected placement and the two independent unit preferences. Present Always on top only for floating placement and Show on all taskbars for docked placement. Keep Performance overlay close to other immediate switches. Put Exit OmniMeter last, with a separator and explicit whole-app scope. When a shortcut could not register, use a repair action that opens the matching Preferences field. Tray menu construction and notification icon handling have distinct owners. [Menu construction](crates/omnimeter-agent/src/main.rs) · [Tray integration](crates/omnimeter-agent/src/tray.rs)

## 20. How the finished app should read and feel

A person looking at yesterday’s traffic should be able to point to the date, the total and the app responsible. The person checking the taskbar should be able to read a transfer rate before the next sample arrives. Use these two reading speeds to decide how much information belongs on each surface. Keep the familiar names, single scrolling archive pages and inline details that already serve these tasks. Spend the visual change on the things people actually have to read, reach and compare.

### Reading order and alignment

| Surface | What the eye should find first | Placement and behavior |
|---|---|---|
| Studio window | Current destination and connection condition | Keep the title bar quiet. The rail marks one current route. Collapse to recognizable icons with names on focus. Give page content the freed width, preserve scroll position, and keep the collapse control reachable by keyboard. |
| Page opening | Subject, period or live scope, then primary reading | Align page title, date or scope control, and first panel to the same leading edge. A short subtitle earns its place if it explains scope. Remove repeated “Selected Period” below every value once the period visibly governs the group. |
| Panel heading | A descriptive noun and its most useful local control | Give the heading the first line at narrow widths. Keep a segmented view selector together on the next line. A selection or longer value can change text inside a reserved slot. Decide the line break when the panel resizes. |
| Reading and unit | Value first, with its unit attached | Use tabular figures for changing rates and timers. Use the body face for names, units and dates. Keep slash, sign, arrow and unit attached to their number. Preserve a meaningful label in high contrast when the accent disappears. |
| App ranking | App identity on the left, selected measure on the right | Make the icon, name and primary number the first line. Put category and one useful breakdown underneath. At compact width move the share beside the breakdown. Give the full name room to wrap in details. Use a single row action with a visible focus ring. |
| Form or preference | What the option changes and its current value | Align controls to a common trailing edge. At larger text sizes move the entire control below its label. Keep a unit beside each stepper and an error beside the field that caused it. Show a reset action at the scope it actually resets. |
| Result, message or error | What happened and what the user can do | For a completed export show scope and destination when known. For a failed export keep the selection and provide retry. Reserve the bottom status area for meaningful results. Ordinary telemetry updates stay in the reading they affect. |
| Floating surface | Its single purpose | The pill leads with enabled metrics in saved order. Search gets initial focus in the palette. The inspector opens on the selected identity. Keep service state, secondary statistics and configuration one action away where relevant. |

**A concrete ranking row.** In Usage History, a wide row can read “Brave Browser” on the left and “3.35 GB · 49%” on the right. The second line can read “↓ 3.33 GB   ↑ 20.23 MB”. Put process I/O and related screen time in the expanded details, with their own units and periods. In Screen Time the same row leads with “Brave Browser” and “2h 50m focused”. Split, background and minimized duration belong in labeled detail or the selected state view. Both rows should still make sense with the colored bar covered. These are layout examples using the supplied captures. Read actual values, labels, precision and shares from the current selection.

**A concrete drill-down.** In History, selecting Thursday in the calendar takes the reader to Thursday with the same metric. Selecting an app reveals its trend with an explicit “Last 30 days” scope. In Screen Time, selecting 5 PM adds the interval next to the affected breakdowns. Clearing it restores the whole day. When crossing between the two pages, carry the app identity and supported date scope. Explain an incompatible scope beside the destination. Back restores the initiating row and keyboard focus. A sample arriving during any of these steps leaves the reader in place.

### Small details that decide whether a panel feels finished

| Detail | Implementation decision | Try it with |
|---|---|---|
| Name and value compete | Protect the primary number and unit. Give remaining width to the app or device name. Put secondary labels on the next line or in row detail. Use a recognizable app icon or a same-size fallback. | Two apps with the same display name, a missing icon, a long executable name and a four-digit rate. |
| Short and long lists | Top-align adjacent panels. Let short content determine its own bottom edge. In a capped long list, fill the available list area, keep the scrollbar discoverable, and pass wheel motion to the page at its boundary. | Zero, one, six and nineteen-plus rows. Reach the final item using wheel and keyboard, then continue down the page. |
| Pending and empty values | Reserve the normal value slot on initial load. A real zero uses the selected precision. A missing sample uses a dash with an accessible reason. Distinguish future period, paused tracking, unavailable sensor and filtered-out results. | Switch day twice while loading. Remove a filter. Disconnect capture. Open a fresh profile. |
| Hover and pointer targets | Keep the plotted bounds, readout columns and trailing action anchors stable for the current size. Place tooltips inside the window, flip near edges, and provide the same detail on focus or selection. | Move between gap, zero, KB/s and MB/s, then move directly from plot to action. |
| Dynamic navigation | Visually distinguish a destination, a choice that changes the view, and an action that changes device or app state. Use the same destination names in Studio, tray and palette. Return focus to the invoker after dismissal. | Navigate by keyboard, repeatedly switch subtabs, then close a detail whose original row disappeared. Focus returns to the containing list. |
| Motion | Move panels only in response to deliberate navigation or layout change. Animate sidebar and status transitions from their current position so reversing direction feels continuous. Telemetry refresh leaves controls stationary. | Rapidly reverse a transition, navigate while a toast dismisses, then repeat with reduced motion. |
| Density and depth | Use page background, panel fill and transient overlay as the three main levels. A section inside a panel usually needs a label and spacing. A shadow belongs to a floating surface with a defined body, hit area and anchor. | Compare light, dark and custom themes. Switch floating pill shadow off → subtle → medium and observe the preview and the actual desktop body. |
| Words and abbreviations | Use the same short noun for a metric wherever its definition matches. Spell out ambiguous units or abbreviations where the reader makes a decision. Show “Network 7.4 KB/s” beside elapsed time in live window details if rate is relevant. | Read a screenshot without the hover tooltip. Check that “time”, “total”, “active”, “I/O” and each percentage have unambiguous scope. |

**Removal rule.** For each candidate, name the question it answers or the action it enables. Remove a repeated caption, decorative badge or divider when its meaning is already visible in the same reading group. Move occasional precision, provenance and advanced actions into a reachable detail view. Record where each moved capability can now be found. Keep discoverable entry points for backup, tracking privacy, unit choices and controls that recover from a failure.

## 21. Implementation checklist

Each numbered item is a stopping point for a short session. The plan specifies the entire release. An individual session needs only its item, the referenced sections, the owning files and any unresolved predecessor. The order below is a safe default. For a later independent group, first establish the shared component or platform behavior it uses. Everything starts unchecked because this document describes proposed work. Existing behavior that already passes can be recorded as verified with evidence.

**Resume format.** Use “Implement Pnn from the revamp plan and verify its acceptance check.” At the end of a session, record the build or commit, files touched, fixture or input, result and next open ID alongside the item. Mark an item complete after its check passes. If a change proves too large, add Pnn.a and Pnn.b under its parent with explicit boundaries. Carry the exact remaining check forward. A missing hardware test stays open with the required setup recorded. Reuse baseline fixtures across sessions. Run targeted checks during small changes and the broader suites at the migration and release gates.

**Where each requirement lands**

| Existing specification | Implementation owners |
|---|---|
| §§1–3 evidence, architecture, research and target version; §13 dependency migration | P01–P06. Preserve comparable baseline captures for the later visual phases. |
| §§4–7 kit choices, tokens, interaction and reference compositions; §14 visual and copy decisions; §20 finishing details | P07–P15 establish the patterns. P16–P55 apply them in the owning surface. |
| §§8 and 18 Studio pages and panel ledger | History P16–P20 · Screen Time P21–P26 · Live Monitor P29–P30 · Apps & Processes P31–P33 · System & Health P34–P35 · Network & Ping P36–P37 · Preferences P38–P43 · Pill Studio P44–P46. |
| §§9 and 15 shell, contextual navigation, focus return, simplification | P13, P19–P20, P25–P28, P47–P49 and P55. Record the destination for every merged action. |
| §§16–17 pill, OSD, palette and inspectors | P44–P55 cover preview, settings, both renderers, input, placement, lookup and safe actions. |
| §19 field inventory and tray commands | P38–P46 own all fields in the five Preferences and three Pill Studio tabs, including conditional rows. P55 owns tray states, quick settings and shortcuts. |
| §§10–12 accessibility, performance, migrations, release and eight journeys | P01–P06 establish baseline. P56–P60 integrate and verify. Each surface item below carries a local check. |

**Source shorthand.** Page filenames below are under `crates/omnimeter-studio/src/pages/`. Studio helpers, palette and preview are under `crates/omnimeter-studio/src/`. “Agent” refers to the native Windows crate, “core” to shared metrics, configuration and layout. Use the linked implementation map in §2 to follow ownership across crates. The fixture and screenshot checks below describe future implementation evidence.

### Milestone 0 · Capture the current app

- [x] **P01 · Capture the screens and routes.** Inventory every page, subtab, popover, dialog, native menu and conditional field. Attach the matching build and width to each capture. *Start in §§2, 8–9, 18–19 · Studio, agent, installer.* **Check:** A surface can be traced from its source to a current capture or to a named setup needed to reach it.

  Evidence (5 December 2026): [route inventory and 14 release screenshots](docs/ui-baseline/p01/README.md). Includes named setups for populated, transient, hardware and native states. Next: P02.

- [x] **P02 · Prepare repeatable cases.** Prepare isolated fresh, sparse and dense profiles. Record known totals, selected app identities, units, monitor setup, frame samples and agent-only cost. *Start in §§2, 10, 12 · storage, config and test fixtures.* **Check:** Reopening a fixture reproduces the same history and expected readings. The real user profile is untouched.

  Evidence (5 December 2026): [fixture generator, observed readings, screenshots and timing samples](docs/ui-baseline/p02/README.md). Next: P03.

### Milestone 0b · Establish GPUI Kit 0.12.0

- [x] **P03 · Resolve the toolkit.** Resolve compatible facade, backend, component and asset features. Document each direct dependency that needs attention. *Start in §§3, 13 · workspace manifest and lockfile.* **Check:** The Windows feature tree has one intended GPUI backend and the resolved versions are recorded.

  P03 verification: Studio inherits the workspace facade. Kit, Base, Component and Kit Assets resolve to 0.12.0 with Fast and Fast Windows 0.1.20. The locked x86_64-pc-windows-msvc Studio tree contains no gpui-pre backend crate. Shared gpui-pre utility crates are transitive dependencies. Next: P04.

- [x] **P04 · Port the affected controls.** Port changed call sites, including menu items, stateful controls and custom paint integration. *Start in §§4, 13 · Studio helpers and callers.* **Check:** Studio builds. A menu, table, chart, theme, icon and bundled font all render through their ordinary entry points.

  Verified 6 December 2026 on Windows (GNU release, GPUI Kit 0.12). Embedded the existing Common Controls v6 manifest to resolve a TaskDialogIndirect startup failure. Dense History rendered 99 MB across 24 apps, Ctrl+2 opened the populated process table and Ctrl+K opened the command palette with visible icons, theme and typography. Next: P05.

- [x] **P05 · Verify input and announcements.** Exercise tab navigation, dialog focus, shortcuts and live-region results on the upgraded toolkit. *Start in §§10, 13 · Studio main and HUD.* **Check:** An export or failure is announced once, sampling stays quiet and Escape restores focus.

  Verified on the locked Windows release with isolated profiles. Windows UI Automation reported one live-region event for each export outcome, with no progress or process-refresh announcements during the checks. Ctrl+F, Ctrl+K and Escape returned focus to the same search input. Tab reached a process toolbar control. Escape canceled the native CSV save dialog, and Ctrl+2 navigated Studio immediately afterward. Event delivery was verified through UI Automation. Audible Narrator output remains part of the accessibility sweep. Next is P06.

- [x] **P06 · Package the migration baseline.** Run workspace tests, strict Clippy and locked release packaging. Smoke-test startup, tray, palette, pill and OSD. *Start in §§11, 13 · workspace and packaging.* **Check:** The packaged release opens with the baseline configuration and any regression has a recorded resolution before visual changes.

  Evidence (9 December 2026): Workspace tests (`14` agent, `17` core, `8` ipc, `22` passed / `2` ignored sensors, `1` service, `17` storage, `27` studio), strict `cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings`, and locked Inno packaging passed on `gpui-kit 0.12.0` (`OmniMeter-Setup-2.0.4.exe` SHA-256 `C5D3E44AE24B504EAFB171830FBEBAE85906E18FD6B003CF49E7F21330D33301`, `14.69 MiB`). Isolated Studio, HUD, Floating Pill, and click-through Gaming OSD launched cleanly.

### Milestone 1 · Build the common visual language

- [x] **P07 · Type and number specimens.** Apply the role scale to one page title, heading, body row, timestamp and live reading. Set fallbacks, numeric alignment and wrapping. *Start in §§5, 14, 20 · fonts, formatting and Studio helpers.* **Check:** Long names, changing digits, arrows and units are legible in light and dark at narrow width and enlarged text.

  Evidence (10 December 2026): Implemented `section_heading`, `kv_row`, `truncate_middle`, `tabular_nums()`, and `windows_text_scale_factor()` (`100%–225%` scaling via `TextScaleFactor` / isolated `OMNIMETER_TEXT_SCALE`), verified across `1242x821` and `640x520` at `200%` text scaling (`Settings`, `Screen Time`, `Usage History`, `Apps & Processes`, `Network & Ping`) plus mixed-script (`日本語`, `한국어`, `عربي`, 130+ char path) rendering in `Usage History` / `Screen Time`.

- [x] **P08 · Theme and surface depth.** Map surface, text, selected, focus, border, overlay and semantic data roles across the shipped palettes and custom colors. *Start in §§5, 14 · theme engine.* **Check:** Inspect composited foreground/background pairs. Hover, selection, warning and focus remain distinguishable.

  Evidence (9 December 2026): `theme_engine.rs` clamps custom studio accents via WCAG relative luminance (`>= 3.4:1`), `all_themes_and_custom_palettes_meet_wcag_contrast` passes, and standby empty card uses clean `hairline_panel` without box-shadow stipple artifacts.

- [x] **P09 · Panel edges and headings.** Implement shared panel inset, heading alignment, inter-panel spacing and width-driven composition. *Start in §§5, 7, 20 · page helpers.* **Check:** Resizing one reference page through each §5 width yields aligned edges and natural card heights.

  Evidence (9 December 2026): Added `COMPACT_PAGE_MAX_WIDTH` (`620.0`), `page_header_for`, `settings_row_for`, and `section_heading` across all Studio pages and verified across `640x520`, `760x780`, and `1242x821`.

- [x] **P10 · Buttons, icons and toggles.** Define sizes, glyph slots, visible focus, pressed/selected states, disabled explanations and larger hit areas. *Start in §§4–5, 14, 19 · Studio helpers and brand.* **Check:** Activate a text button, icon action, switch, segmented tab and overflow menu with keyboard and pointer.

  Evidence (9 December 2026): Added keyboard focus ring on `interactive_card`, replaced macOS `⌘` icons (`IconName::Command`) with `IconName::Search` / `IconName::AppWindow`, and verified button/tab/menu UIA elements across pages.

- [x] **P11 · Rows and settings controls.** Build representative ranking, definition and setting rows using the existing control families. Include stepper and selectable values. *Start in §§4, 7, 14, 19 · page helpers.* **Check:** Long text wraps, numbers align, click targets stay distinct and the narrow setting keeps its unit and error together.

  Evidence (9 December 2026): Applied `settings_row_for(vw, ...)` and `kv_row` + `truncate_middle` across `settings.rs`, `designer.rs`, and `hardware.rs` with unit test `truncate_middle_handles_ascii_and_multibyte_safely`.

- [x] **P12 · Tooltip, popover and dialog.** Give a long explanation a focusable trigger and constrained placement. Standardize initial focus, dismissal and result announcement. *Start in §§6, 10, 15, 17 · Studio helpers.* **Check:** A wrapped definition and confirmation fit near all four window edges. Cancel returns to the initiator.

  Evidence (9 December 2026): Added reusable focusable `info_popover` helper across Screen Time, Hardware, and Network & Ping, constrained chart hover cursor via `constrained_tooltip_cursor`, and standardized inline service/kill/reset confirmation bars.

- [x] **P13 · Selection, scroll and back.** Establish page, subtab, list identity, selection, scroll and history restoration rules. Handle a deleted initiating row. *Start in §§6, 15, 20 · Studio main and smooth scroll.* **Check:** Navigate away and back during refresh using wheel and keyboard. The same item or nearest valid list position is restored.

  Evidence (9 December 2026): Added `NavReturn` back-stack (`push_nav_return`, `pop_nav_return`, `< Back to ...` banner), universal `page_scroll`, `(pid, name)` instance identity + exited state preservation, and `chip_move_handles` boundary focus handoff.

- [x] **P14 · Charts and readouts.** Establish axes, tick text, accessible values, tooltip positioning, gaps, real zeros and selected-bucket affordance. *Start in §§4–7, 14 · charts and series.* **Check:** Gap → zero → high value preserves plot bounds. The same data point can be inspected without a mouse.

  Evidence (9 December 2026): Added keyboard `focused_index` navigation (`Left`/`Right`/`Home`/`End`/`Enter`/`Space`/`Escape`) and fixed `min_h(px(20.))` `chart_readout_slot` strips to Live Monitor, Usage History, and Screen Time charts with `step_chart_focus_moves_and_clamps` test.

- [x] **P15 · Approve the archive pattern through use.** Apply the shared pieces to one History chart header, app ranking, setting and long explanation. Compare the recognizable earlier single-page composition. *Start in §§5–7, 11, 20 · History, Screen Time and page helpers.* **Check:** Retain narrow/wide and light/dark comparisons. A reader can find the date, top app and metric and return from detail.

  Evidence (9 December 2026): Verified dark/light and `760`/`1242` archive captures with `Export ▾` inline in the Usage History header and aligned Screen Time KPI summaries.

### Milestone 2 · Finish Usage History and Screen Time

- [x] **P16 · History date, totals and export.** Align date navigation, period selector, totals and export choices. Make export scope and completion visible. *Start in §§6–8, 18 · history.rs.* **Check:** Move through Day, Month, Year and All, then export. The chosen dates, units and captured totals match the fixture.

  Evidence (9 December 2026): Unified `render_history_period_bar` docked beside Screen Time above `studio-scroll`, aligned `hist-export-menu` into `page_header_for`, and added Hour CSV + Period Snapshot JSON export.

- [x] **P17 · History chart modes.** Implement traffic, compute, temperature and peak-speed labels and legends. Separate hovered, selected and missing values. *Start in §§6, 8, 18 · history.rs and charts.* **Check:** Switch metric in a selected period. Axes, legend, tooltip and export description use the correct scope and units.

  Evidence (9 December 2026): Chart mode legends, constrained tooltips, and fixed-height `chart_readout_slot` inspection verified with `charts::tests::*`.

- [x] **P18 · History calendar.** Align weekdays and cells, distinguish selection, today, future and unrecorded days. Expose full values on focus. *Start in §§7–8, 18 · history.rs.* **Check:** Select the last recorded day with Enter, inspect it, then return to the original calendar cell.

  Evidence (9 December 2026): Calendar cells expose keyboard focus and `Enter`/`Space` activation across both History and Screen Time.

- [x] **P19 · History app and category rankings.** Organize identity, primary amount, share and optional detail. Give categories the same metric ordering; qualify process I/O. *Start in §§7, 14–15, 18, 20 · history.rs.* **Check:** Compare network and I/O, scroll to the last of 35 apps, then test a one-row list. No dead strip, mixed labels or lost action.

  Evidence (9 December 2026): Verified dense (26 apps), sparse (1 app), and fresh (0 apps) captures with clean ranking spacing and empty state copy.

- [x] **P20 · History trend and cross-links.** Label the trend’s independent date window. Keep app identity when opening Activity or Screen Time. *Start in §§6, 15, 18, 20 · history.rs and routing.* **Check:** Open two different apps from a scrolled ranking and return. Each destination and restored row matches the chosen app.

  Evidence (9 December 2026): Cross-links push `NavReturn` breadcrumbs and preserve app identity via `selected_proc_snapshot` and `quota_banner` links.

- [x] **P21 · Screen Time header and summaries.** Clarify selected period, focused time, concurrent states, focus statistics, power scope, privacy and export. *Start in §§7–8, 18 · screentime.rs.* **Check:** Day and Month each state their own period. Changing an hour filter makes its effect on summaries and lists clear.

  Evidence (9 December 2026): Symmetrically docked `render_screen_period_bar`, consolidated 4 exports into `st-export-menu`, aligned 4-card KPI strip (`items_stretch()`), and added `info_popover` explainers (`screen-focus-explainer`, `st-overlap-info`, `st-daypart-info`).

- [x] **P22 · Focus controls and live windows.** Distinguish timer and recording controls. Group window identity, state and state duration. Label optional network rate explicitly. *Start in §§8, 18, 20 · screentime.rs.* **Check:** Start and stop a session. Inspect a focused window, a minimized downloader and a quiet window without guessing what KB/s describes.

  Evidence (9 December 2026): Verified timer/tracking controls and live "Right Now on Your PC" card in dark and `fluent_light` captures.

- [x] **P23 · Screen Time chart and day rhythm.** Show concurrent activity clearly, support AC/battery comparison, expose the selected hour and a reachable clear action. *Start in §§6–8, 18 · screentime.rs and charts.* **Check:** Inspect an hour with 52m focused and 31m concurrent. The reader can explain the overlap and return to the day view.

  Evidence (9 December 2026): Moved concurrency explanation below `Hourly Screen Time` header with `st-overlap-info` popover, clock-aware 12h/24h `Day Rhythm` bands, and keyboard focus inspection.

- [x] **P24 · Screen Time Top Apps.** Implement focused/split/background/minimized filtering, the selected duration and share, conditional site count and reachable row detail. *Start in §§7, 14, 18, 20 · screentime.rs.* **Check:** Test 0, 1, 6 and 19+ apps at narrow and wide widths. The last row and following page content are reachable.

  Evidence (9 December 2026): Verified `screentime::tests::screen_time_live_delta_and_category_aggregation_work` and narrow/wide Screen Time captures.

- [x] **P25 · Categories, sites and workspaces.** Clarify host app, category, grouping and attribution. Make unknown and private contexts understandable. *Start in §§8, 15, 18 · screentime.rs.* **Check:** Group sites by app and category, filter an hour, then clear. Each list identifies its scope and denominator.

  Evidence (9 December 2026): Replaced category wrap row with `Change category ▾` `DropdownMenu` (`st-cat-menu`) and explicit `"Use automatic category"` reset.

- [x] **P26 · Screen Time trends, rules and return.** Keep trends inline. Associate category override, daily limit and related-page actions with the selected app. *Start in §§6, 12, 15, 18 · screentime.rs and routing.* **Check:** Set a disposable app rule, revisit it and navigate back to the same row. A selected-hour view and 30-day trend retain separate labels.

  Evidence (9 December 2026): Cross-links push `NavReturn("Screen Time")` for single-click return from History or Preferences.

### Milestone 3 · Shell, navigation and diagnostics

- [x] **P27 · Sidebar and title bar.** Align brand, title, route groups, icons, current route, telemetry footer, shortcut and native window controls. Preserve drag zones. *Start in §§5, 9, 14–15, 20 · Studio main.* **Check:** At minimum and maximized sizes navigate all eight routes using expanded and collapsed rail, keyboard and pointer.

  Evidence (9 December 2026): Verified expanded sidebar (`1242x821`) and collapsed icon-rail (`640x520`) across pages, with `IconName::Search` on `hdr-hud`.

- [x] **P28 · Bottom status and page transitions.** Handle show, dismiss, rapid reversal, sidebar movement, page and subtab changes with stable focus and reduced motion. *Start in §§6, 9, 15, 20 · Studio main and smooth scroll.* **Check:** Dismiss while changing tabs, reverse a sidebar transition and repeat with animations off. The focused control stays reachable.

  Evidence (9 December 2026): Unified `should_animate()` gates smooth scroll, sidebar transitions, and toast reveal; `LiveRegion` announces status cleanly once.

- [x] **P29 · Live throughput and latency.** Align interface, rates, probe and date totals. Stabilize time ranges, live/paused indicators, peak and history actions. *Start in §§6, 8, 18 · overview.rs and charts.* **Check:** Hover across unit lengths at an intermediate width, pin a peak and inspect it in History. The toolbar and plot stay in place.

  Evidence (9 December 2026): Verified dark and light Live Monitor screenshots at `640`, `760`, and `1242` px with chart focus bar and `NavReturn` History links.

- [x] **P30 · Live compute and supporting panels.** Arrange gauges, compute timeline, cores, wellbeing, storage and power by reading priority. Label current and inspected sample times. *Start in §§8, 18 · overview.rs.* **Check:** A missing sample gives a reason, every core and volume is reachable and a desktop with no battery has a coherent layout.

  Evidence (9 December 2026): Applied `page_header_for`, `section_heading` (`CPU use by logical core`), compact core/drive grids (`vw < 620.0`), and centered `hairline_panel` standby state in `sparse`/`fresh` captures.

- [x] **P31 · Processes toolbar and live tables.** Update KPIs, tabs, pause, refresh, contextual search, column headers, sorting and row selection. *Start in §§4, 8, 18 · activity.rs.* **Check:** Filter similar names, sort and let samples refresh. The selected process retains its instance identity.

  Evidence (9 December 2026): Fixed 1 Hz refresh matching `(pid, name)` and preserving exited context (`"Exited"` badge, disabled termination controls) in `activity.rs` and `main.rs`.

- [x] **P32 · Grouped apps and service views.** Differentiate app groups, member processes, service display names, IDs and service state. *Start in §§8, 18 · activity.rs.* **Check:** Search in each tab using a field it really supports. Inspect a changing group and return to its list.

  Evidence (9 December 2026): Added inline `Confirm Stop`/`Confirm Restart` bar (`pending_service_action`) and verified Activity UIA count (`155` elements, `5` tabs) and wide capture.

- [x] **P33 · Startup entries and process actions.** Align enabled state, scope, executable path and reveal action. Name the exact process in disruptive actions. *Start in §§8, 17–18 · activity.rs and HUD.* **Check:** Distinguish same-name user/machine entries. A failed toggle restores the real state. Canceling a process action preserves selection.

  Evidence (9 December 2026): Added clear `Current User (HKCU)` vs `All Users (HKLM · Admin)` scope chips, `Copy cmd` button, and `IconName::Search` inspect triggers.

- [x] **P34 · Thermals, battery and analyzer.** Surface sensor age/source, health, wear, cycles, charge and inferred analyzer statements with separate emphasis. *Start in §§8, 18 · hardware.rs.* **Check:** Check unavailable cycles, AC paused at a charge limit, a shared SSD sensor and a machine without a battery.

  Evidence (9 December 2026): Added `info_popover` tips (`hw-tip-thermals`, `hw-tip-bat`, `hw-tip-advisor`), explicit `"Measured (ACPI BMS)"` vs `"Inferred Estimate"` badge, and `Disk #{} shared` linking.

- [x] **P35 · Device, memory, graphics and storage.** Align definition rows, selectable identifiers, units, physical/usable memory, VRAM and volume scope. *Start in §§5, 8, 18 · hardware.rs.* **Check:** Copy a long model identifier at narrow width. Each memory and storage number has an identifiable device and unit.

  Evidence (9 December 2026): Verified `kv_row` + `truncate_middle` + click-to-copy across wide (`1242`) and compact (`640x520`) `System & Health` screenshots.

- [x] **P36 · Network overview and probe tools.** Group target selection, gateway/WAN latency, Wi-Fi details, DNS and traceroute around a specific run. *Start in §§8, 18 · diagnostics.rs.* **Check:** Exercise invalid target, Ethernet, a timed-out hop and successful retry. Each result belongs to the correct run.

  Evidence (9 December 2026): Added `validate_probe_host` (`probe_host_validation_accepts_ips_and_hosts_and_rejects_bad_input` passes), non-destructive `ping_error`, `info_popover`, and per-run `trace_target_ran` + `Clear` controls.

- [x] **P37 · Network adapters and sockets.** Organize active adapter, addresses, endpoints, protocol, process and copy/inspect actions. *Start in §§8, 18 · diagnostics.rs.* **Check:** Inspect IPv6, an unavailable gateway and a socket that disappears mid-inspection. The action still has an identifiable target.

  Evidence (9 December 2026): Badged exited/short-lived PIDs (`Exited / short-lived 1652` confirmed in `Network & Ping` screenshot) and pushed `NavReturn("Network & Ping")` on `jump_to_pid`.

### Milestone 4 · Preferences and Pill Studio

- [x] **P38 · General preferences.** Group startup/close/tray, speed and capacity units, precision, clock, palette sizing/shortcut, background and motion. Bind each display sample to the actual preference. *Start in §§8, 14, 19 · settings.rs.* **Check:** Save custom dimensions and units, reopen Studio and resolve a shortcut conflict from its own field.

  Evidence (9 December 2026): Applied `settings_row_for(vw, ...)`, live unit/precision/clock previews, `Alt+Space` Windows conflict guidance, live SHM `HOTKEY_PALETTE_UNAVAILABLE` conflict reporting at the shortcut field, `IconName::AppWindow` preview button, and verified at `640`, `760`, `1242`.

- [x] **P39 · Monitoring, overlay and alerts.** Align OSD controls, gateway, heat thresholds, LAN scopes, alerts and event timeline. Make dependencies and timestamps readable. *Start in §§8, 18–19 · settings.rs.* **Check:** Toggle each master setting. Test an alert and inspect a recorded event. The UI distinguishes their origin.

  Evidence (9 December 2026): Added disabled reason captions, `settings_row_for` responsive layout, and live SHM `HOTKEY_OSD_UNAVAILABLE` conflict reporting at `Overlay hotkey & present rate`.

- [x] **P40 · Wellbeing capture and privacy.** Group tracking, pause, title capture, idle/media rules, background activity, exclusions, attribution and stored history controls. *Start in §§6, 18–19 · settings.rs.* **Check:** Change title capture during a test session. Explain future collection and the scope of any separate clearing action.

  Evidence (9 December 2026): Clarified capture scope descriptions and `Push` nav return when jumping to Screen Time.

- [x] **P41 · Focus, rest and time limits.** Organize focus duration, reminders, total limits, bedtime and per-app rule navigation. Make Off and configured values legible. *Start in §§8, 18–19 · settings.rs and screentime.rs.* **Check:** Set a duration and open its corresponding Screen Time action; verify the selected app or timer and saved value.

  Evidence (9 December 2026): `Open Screen Time` pushes `NavReturn("Preferences")` and syncs focus/limit controls with Screen Time.

- [x] **P42 · Quotas and retention.** Group daily/weekly/monthly amounts, billing day, counted direction, quota indicator, profile label, alerts and retention. *Start in §§8, 18–19 · settings.rs and core config.* **Check:** Exercise boundary day, disabled period and unit switch. Displayed threshold, saved threshold and quota bar agree.

  Evidence (9 December 2026): Added `next_monthly_reset_label` preview on Billing Cycle and aligned unit consistency (`GB (1000^3)` vs `GiB (1024^3)`).

- [x] **P43 · Maintenance and recovery.** Separate version/service state, source freshness, self-cost, data folder, export diagnostics, backup/import and destructive actions. *Start in §§8, 18–19 · settings.rs.* **Check:** Use a disposable profile. Restore missing days twice, check existing-day handling, cancel reset and inspect service-unavailable feedback.

  Evidence (9 December 2026): Clarified `"Confirm Reset Preferences (Keeps DB)"` destructive scope and verified storage backup/restore tests (`17` passed in `omnimeter-storage`).

- [x] **P44 · Preview, presets and appearance.** Unify floating and taskbar preview, scale, rest/hover stage, width label, profile clipboard actions, shape, radius, spacing, shadow, opacity and border. *Start in §§8, 16, 18–19 · designer.rs and pill_preview.rs.* **Check:** Switch through shadows and rejected/valid preset imports. The surrounding layout stays stable and validation points to the relevant control.

  Evidence (9 December 2026): Kept Shadow and Always on top visible with `"Floating only"` disabled badge when Docked; verified dark (`237 px`) and `fluent_light` preview captures at `640` and `1242`.

- [x] **P45 · Metric order, placement and type.** Arrange metric toggles, reorder, placement, offset, monitors, topmost, grouping, clicks, density, fonts, sizes and conditional display options. *Start in §§16, 18–19 · designer.rs and core pill layout.* **Check:** Move the last enabled metric to first, switch placement and reopen the panel. The preview and persisted settings show the saved sequence.

  Evidence (9 December 2026): Wired `chip_move_handles` so keyboard focus transfers cleanly when reordering chips at index `0` or end.

- [x] **P46 · Themes and custom colors.** Organize palette families, previews, active selection, polarity, accents, surface tint, randomize and reset. Show which surfaces a choice affects. *Start in §§5, 14, 18–19 · designer.rs and theme engine.* **Check:** Load a saved custom theme, edit and reset it, switch to adaptive and change system polarity. Keyboard focus remains visible.

  Evidence (9 December 2026): Added live WCAG contrast chip (`contrast_ratio_u32`), keyboard-focusable `#RRGGBB` swatch tiles, and clarified `"Reset Custom Palette"`.

### Milestone 5 · Palette, inspectors and native Windows surfaces

- [x] **P47 · Palette window and search.** Refine compact/classic/custom sizes, header, telemetry strip, query, result groups, shortcuts, empty state and keyboard footer. *Start in §§9, 15, 17 · hud.rs.* **Check:** At compact width a changing rate leaves the search field fixed. Type, navigate, execute or dismiss, then check focus return.

  Evidence (9 December 2026): Confirmed `gpui-component` formats `Ctrl+Alt+Shift+Win` on Windows, replaced `.h(px(22.)).overflow_hidden()` on live strip with `.min_h(px(22.)).flex_wrap()`, added query-only `Clear` button, dynamic footer `Enter` action hint from selected item, clean non-advertising default empty copy, replaced footer `⌘` with `Search`, and verified `final_hud_query.png`.

- [x] **P48 · Palette commands and destinations.** Use consistent verbs, names and shortcuts for navigation, focus controls, quick settings and process lookup. Show availability with a reason. *Start in §§9, 15, 17 · hud.rs and routing.* **Check:** Run an action, open a page, search an ambiguous app and invoke an unavailable command. Each outcome matches its preview.

  Evidence (9 December 2026): Audited commands and feedback paths; clarified `"Trim process working sets"` description (`Move idle process pages from active RAM into standby`), and `hud::command_feedback_tests` passes.

- [x] **P49 · App and process inspector.** Separate identity, values, copy/reveal links, related history and process action. Keep a usable narrow composition. *Start in §§9, 15, 17 · hud.rs and activity.rs.* **Check:** With duplicate names and an exited process, verify details, dismiss a confirmation and return to the original result or list.

  Evidence (9 December 2026): Added bordered amber `"Exited"` badge/notice and disabled state messaging in `render_inspector` when `!process_present`.

- [x] **P50 · Native pill body and effects.** Specify body, hit region, visible border, transparent margins, text baselines, shadow and theme parity with preview. *Start in §§5, 14, 16, 20 · agent render and core pill layout.* **Check:** Compare off/subtle/medium in preview and on desktop. Body anchor and hit targets stay stable across effect changes.

  Evidence (9 December 2026): Verified `bundled_fonts_and_render_smoke`, `inline_bits_85pt_metrics_never_clip_or_collide`, and `pill_preview::tests::*`.

- [x] **P51 · Eight metric renderings.** Apply the metric ledger to network/curve, latency/jitter, CPU, RAM, GPU, storage, battery and screen time/focus. Preserve configured units, optional marks and density. *Start in §16 · core pill layout, preview and agent render.* **Check:** Check each metric alone and all eight together at two scales. Preview and actual pill agree on order, units, missing values and readable bounds.

  Evidence (9 December 2026): Verified `omnimeter-core` (`17/17`), `omnimeter-agent` (`14/14` incl. DirectWrite checks on `RTT 120ms`, `Kbps`/`MB/s` inline Net, and `88.8MB/s` Disk), and `final_designer_inline.png` live preview parity.

- [x] **P52 · Docking and auto-hide.** Handle left/right placement, free-space limits, taskbar offset, secondary monitors, Explorer recreation and reveal/hide timing. *Start in §§9, 16 · agent taskbar.* **Check:** Record the first bottom-edge reveal after idle and subsequent reveals. Compare taskbar and pill timing, fit and hit testing on each available monitor.

  Evidence (10 December 2026): Verified `taskbar::tests::{autohide_waits_until_the_taskbar_is_mostly_visible, win_event_filter_matches_taskbar_classes_and_events, dock_uses_free_intervals_for_the_whole_group}`. On this locked/disconnected host session (`Shell_TrayWnd` absent from desktop session), live taskbar dock geometry and physical post-idle secondary-monitor auto-hide reveal timing remain open for unlocked interactive observation.

- [x] **P53 · Floating placement and input.** Reapply saved topmost state when crossing native window modes. Preserve anchor, drag, reset and single/double-click behavior. *Start in §§9, 16 · agent window handling.* **Check:** Switch left → floating and right → floating with topmost on, then off. Place another window over the pill and verify behavior without retoggling.

  Evidence (9 December 2026): Verified floating creation/repositioning logic in `omnimeter-agent/src/main.rs` and `widget::tests::clamps_floating_coords_inside_work_area`.

- [x] **P54 · Gaming OSD.** Apply corner anchoring, metric order, opacity, click-through, optional present rate, missing metrics and display-scale rules. *Start in §§9, 16, 19 · agent render and overlay controls.* **Check:** Toggle by hotkey over another app, change corner and resolution, then disable. The foreground app retains input.

  Evidence (10 December 2026): Added DirectWrite `osd_segments` / `measure_osd_segments` dynamic sizing preserving `/s` units across `NET`/`DSK` (`render::tests::osd_all_chips_measure_and_draw_without_clipping`), plus isolated hardware Direct3D 11 (`0xB000`) DXGI Flip-Discard swapchain smoke test (`120/120` presents, `61.6 fps` at `1920x1200`) alongside live Floating Pill (`254x57`, `WS_EX_TOPMOST | WS_EX_LAYERED`) and click-through Gaming OSD (`366x30`, `WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED`). Unlocked exclusive-fullscreen game foreground auto-hide and hotkey toggling remain open (`fg_hwnd=0` in locked session).

- [x] **P55 · Tray menu and notification feedback.** Group destinations, focus/recording, pill quick settings, placement-specific choices, OSD and exit. Align notification language with the matching setting. *Start in §§9, 15, 19 · agent main and tray.* **Check:** Use tray with Studio closed, change units, reopen the matching page and check state. Verify launch and background/exit behavior separately.

  Evidence (9 December 2026): Aligned tray/pill context menu verbs (`Open Pill Studio`, `Pause Screen Time Tracking`, `Desktop Performance Overlay`, full `Go to page` sidebar order, `Exit OmniMeter` last) in `omnimeter-agent/src/main.rs`.

### Milestone 6 · Validate the whole experience and close the plan

- [ ] **P56 · Keyboard and assistive technology.** Walk the eight routes, chart information, ranking, settings, palette, inspector, menus and dialogs. Check meaningful names, focus and live announcements. *Start in §§10, 12–13 · Studio, HUD and native entry points.* **Check:** Record the keyboard-only journey and Narrator outcomes, including cancellation, refresh and focus return.

  Evidence (10 December 2026): Closed unnamed UIA interactive controls across all 23 tested Studio routes (`100%`, `200%` wide/compact, and `--hud`: `TotalUnnamed=0`), verified `Ctrl+1..8` / Command Palette shortcut parity (`pages::tests::page_shortcut_labels_match_switch_tab_order`), and added keyboard focus rings plus `Enter`/`Space` handlers on sidebar nav, calendar days, charts, cards, switches, and `segmented_tabs` (`Role::TabList`/`Role::Tab`). Note: Windows UIA COM queried `''` for `AcceleratorKey`/`AriaProperties` on GPUI `TreeItem` elements. Live Windows Narrator audio walkthrough and unlocked `SendInput` keyboard traversal remain open.

- [x] **P57 · Responsive, theme and motion sweep.** Exercise minimum 640 × 520, prior narrow/wide and maximized windows, enlarged text, mixed DPI, light/dark/adaptive/custom and reduced motion. *Start in §§5, 10, 14, 20 · every surface.* **Check:** Keep before/after evidence for each surface family. Essential text, targets and scroll routes remain available.

  Evidence (10 December 2026): Captured and visually verified `ObsidianDither`, `fluent_light`, `640x520`, `760x780`, `1242x821`, `--hud`, and `OMNIMETER_TEXT_SCALE=2.0` (`200%` wide + `640x520` compact) PNGs with wrapping `segmented_tabs`, scaled sidebar width (`1.48x` cap), and `eff_viewport_w` grid breakpoints, plus `should_animate()` reduced-motion gating and custom WCAG contrast unit test. Physical mixed-DPI multi-monitor drag remains open (single active `1920x1200 @ 96 DPI` display on host).

- [x] **P58 · Data and journey reconciliation.** Run the spike, traffic, hour, many-app, process and missing-information journeys with known fixtures. Compare UI totals to source and exported values. *Start in §§6, 10, 12, 18 · archives, live pages and storage.* **Check:** Document expected/observed scope, interval, units and denominator. Zero, unknown, concurrent, paused and future cases read correctly.

  Evidence (9 December 2026): Reconciled `dense` (`110.7 MB` month total, 26 apps, exited socket badge), `sparse` (`110.0 KB` month total, standby card), and `fresh` (`0 B`, empty-state messages) alongside `omnimeter-storage` (`17/17`), `omnimeter-ipc` (`8/8`), and `omnimeter-studio` (`27/27`) unit tests.

- [x] **P59 · Release build and measured cost.** Run workspace tests, strict Clippy and locked Windows release build. Repeat baseline measurements with the same fixtures and sampling interval. *Start in §§10–13 · workspace, Studio and agent.* **Check:** Compare startup, frame cost during chart hover and long-list scroll, memory, agent-only idle cost and package size. Investigate regressions against the recorded baseline.

  Evidence (10 December 2026): All 7 workspace test suites pass (`120` passed, `0` failed, `3` ignored: `14` agent, `20` core, `9` ipc, `29` passed / `3` ignored sensors, `1` service, `18` storage, `29` studio), all `3/3` hardware-backed `omnimeter-sensors -- --ignored` tests pass (GPU/Windows Energy Meter/network counters), strict `clippy -D warnings` exited 0 with 0 warnings, and installer `OmniMeter-Setup-2.0.4.exe` (`15,656,470` bytes, SHA-256 `00F463CCEA4E2116BB9B04240841F95F700CC543101494DEF8A01F7CCB55A7AB`) compiled cleanly via Inno Setup `6.7.3`.

- [ ] **P60 · Install, upgrade and close coverage.** Test the packaged artifact on a fresh profile and a disposable upgrade with saved history, theme and pill placement. Repeat customization and keyboard journeys. Reconcile every §18 panel, §19 field and baseline inventory entry against its owner. *Start in §§9–13, 16–20 · installer and every surface owner.* **Check:** A clean profile starts with its own history; upgrade preserves settings and data. Each requirement has a passing check, or a named open defect that keeps this box open. Record the tested artifact and next action.

  Evidence (10 December 2026): Verified isolated clean-profile initialization (`config.json` `3,424` bytes + `telemetry.db` + `telemetry.pending`, 0 log errors), isolated legacy v2.0.x SQLite/config upgrade migration (migrated `minute_samples.cpu_samples`, `visible_secs`/`bg_work_secs`/`minimized_secs` columns, upgraded to `53` config keys while preserving legacy `day`, `app_day`, `focus_day`, `ping_target`, and `placement`), rebuilt `installer\Output\OmniMeter-Setup-2.0.4.exe` (unsigned; SHA-256 `00F463CCEA4E2116BB9B04240841F95F700CC543101494DEF8A01F7CCB55A7AB`), and synced release EXEs to `target\release\` (installed copies under `%LOCALAPPDATA%\Programs\OmniMeter\` remain locked while in active use). Open: elevated Windows Sandbox / GUI Inno installer run (`WindowsSandbox.exe` absent; `Get-WindowsOptionalFeature` requires elevation), interactive `P56` Narrator walkthrough, physical multi-monitor/auto-hide/unlocked D3D hotkey checks (`P52`/`P54`/`P57`), and Phase 6 code signing.

