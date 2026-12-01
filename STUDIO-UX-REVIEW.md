# OmniMeter Studio and pill review

The screenshots point to three distinct jobs. The pill answers “Did something change?” while another app has focus. Studio answers “What changed, when, and where?” Preferences sets the rules for measurement and alerts. These jobs give each screen a reason to exist and a way to decide what belongs on it.

| Surface | What the screenshots reveal | Decision for 1.5 |
| --- | --- | --- |
| Live Monitor | A peak of 4.1 KiB/s sits at the bottom of a chart whose first major tick is 21. Low traffic looks almost flat. | Scale to the visible peak with a floor of one displayed unit. Keep the axis and units visible. |
| Apps & Processes | A total working set of 7.65 GiB sits above 6.11 GiB of system memory used. The juxtaposition implies both describe the same quantity. | Explain that the sum includes shared memory. Identify a missing or stopped capture service, an unavailable feed and pending counters. Reserve the idle message for a current, matching capture. |
| System & Health | The large “Power” card can represent either CPU or battery power. A signed zero looks like discharge on AC. | Name the power source. Use a neutral zero at display precision and honor the battery power validity flag in the overview. Show an 80% battery on AC as plugged in when it is not charging. Label C: and D: as volumes. |
| Usage History | The badge says 20 apps but the list stops at 12. A row's bar indicates rank relative to the largest app while its percentage compares against interface traffic. | Show the full top list, at most 20. Each bar and percentage represents the same share of all captured application bytes for that period and scope, including apps outside the displayed top list. |
| Network & Ping | An Ethernet session shows “Signal 0 dBm” and a zero link rate. Neither is a valid conclusion from a missing Wi-Fi query. | Display an unavailable state when the Wi-Fi reading is absent. Identify the Windows-derived signal estimate and the receive link rate when present. |
| Pill Studio | Floating mode offers taskbar-only controls. The dark/light preview button appears to change Windows. The sparkline can show a sample wave during idle periods. | Show docking controls in docked mode, label the preview button, and draw the sparkline from observations. Keep the layout preview visible when waiting for data. |
| Preferences | Startup, styling, network filters, quotas and destructive maintenance share one scrolling page. Download counting and minute retention occupy a single row. | Split the page into General, Monitoring, Data limits and Maintenance. Give counting and retention individual controls. Calculate quota totals outside the render path. |
| Command Palette | The search prompt advertises process termination before the user has typed anything. A normal name search offers group termination alongside inspection. | Lead with search and inspection. Show group termination in search results for explicit end-task queries. |
| Native pill | The expanded docked group overlaps launch icons. A visible pill is of little use if it prevents launching another app. | Measure the complete group in physical pixels, search the observed free intervals and apply the offset inside a fitting interval. Temporarily hide a group that cannot fit. Floating placement remains available in Pill Studio. |

## What to build next

1. **Make capture recovery actionable.** Pair the new status with a targeted recovery action. For an installed but stopped service, provide a Start control with progress and the result from Windows. Test permission refusal and a successful start on a machine with per-app capture enabled.
2. **Make one investigation continuous.** From a spike on Live Monitor, let the user inspect the exact sample time, adapter, traffic scope and capture coverage. Link into the corresponding history interval. Only offer app attribution at time resolutions the database actually stores.
3. **Validate the widget on real desktops.** Exercise centered and left-aligned taskbars, changing icon counts, auto-hide, Explorer restart, DPI changes and two displays. Record whether Start, pinned apps and the tray remain clickable. Include an explicit dock-status explanation in Pill Studio if users cannot tell why a group is hidden.
4. **Measure the utility's own cost.** Record idle CPU, working set, wakeups and frame times separately with the pill alone, Studio open, and the process table active. Use the same hardware, sampling interval and capture mode for comparisons. Set performance targets from that baseline.

Start with service recovery, then add chart-to-history inspection. These two workflows give users a way from an unexplained blank cell or spike to an answer.
