# P02 · Repeatable archive profiles and pre-migration measurements

Run the following in PowerShell at the repository root. It creates a new temporary directory every time, prints its path on success and keeps the profiles available after verification. The generator uses the production SQLite writers and read-only History and Screen Time queries. All app identities and contexts are synthetic. The installed agent can keep using its own profile throughout.

```powershell
$fixtureRoot = cargo run --locked --quiet -p omnimeter-storage --example ui_baseline
if ($LASTEXITCODE -ne 0) { throw 'Fixture verification failed' }
$env:OMNIMETER_DATA_DIR = Join-Path $fixtureRoot 'dense'
& .\target\release\omnimeter-studio.exe --page history
```

Use a dedicated PowerShell window for the last two commands so the environment override is scoped to that shell and its children. Choose December 2026 in Month view, or December 3 in Day view. Select Screen Time from the sidebar and choose the same period. Use `fresh` or `sparse` in place of `dense` to repeat the comparison. These profiles use the app defaults for decimal capacity units and byte rates. Open Studio directly without launching a capture agent for these profiles.

| Fixture | Local hours on Dec 3 | Apps / contexts | Download / upload, bytes | Focused / background | Selected identity and expected network total |
|---|---|---:|---:|---:|---|
| Fresh | None | 0 / 0 | 0 / 0 | 0 / 0 | Empty selection |
| Sparse | 17 | 1 / 1 | 100,000 / 10,000 | 1 s / 5 s | Fixture App 01 · 110,000 B |
| Dense | 09, 12, 17 | 24 / 24 | 90,000,000 / 9,000,000 | 900 s / 360 s | Fixture App 24 · 7,920,000 B |

The dense app key is `c:\fixture\app24.exe`. Select that app under Total network. Each populated hour contains 33 MB of interface traffic. The intervening hours provide a gap case. Time buckets are generated in the local time zone. Two independent generation runs passed. Each run closed the writer and opened each profile twice to verify daily/monthly and hourly traffic, ranking count and leading app identity, focused and background seconds, and distinct contexts. [Generator and assertions](../../../crates/omnimeter-storage/examples/ui_baseline.rs)

Studio independently displayed **90.00 MB down, 9.00 MB up and 24 apps** in History, and **15m focused, 6m background and 24 apps** in Screen Time. History also displayed “1 active intervals” for the single populated day. Track singular wording in P16 when updating period summaries. [History capture](dense-history.png) · [Screen Time capture](dense-screentime.png)

## Measurements on 5 December 2026

Windows build 26300.10075, one active primary display at 1920 × 1200 and 60 Hz, AMD Radeon Graphics, 12 logical processors. Studio reported 96 window DPI through GetDpiForWindow. Both dense captures are 1242 × 821 pixels. The workspace Studio release matched the [P01 binary](../p01/README.md) by SHA-256 and was 45,373,952 bytes. The separate installed agent sampled below had SHA-256 `2D2E42FE80DA70A0CB57C54C806A13DFAC5EDC76E374A33E5E028E512465E80F`.

| Measurement | Result | Method and comparison scope |
|---|---|---|
| Studio startup | 454 ms, one launch | Dense profile directly into Preferences → Maintenance. Stopwatch before Start-Process through first nonzero MainWindowHandle, polled every 20 ms. This measures window creation. |
| Studio UI build | 0.32 ms and 0.24 ms | Two separate observations of the visible Maintenance self-cost row at rest, with isolated telemetry in standby. Studio records elapsed time to build its view. End-to-end GPU presentation and interactive hover/scroll timing are separate P59 measurements. The Windows DXGI tracing session was denied access on this run. |
| Studio working set | 87.0 MiB | OS process working set after navigating from Maintenance to dense History. One sample. |
| Agent with Studio closed | 56.12 MiB working set in all five samples | Installed agent, usual service running, no Studio process. Read only the agent process counters. CPU consumed 218.75 ms over approximately 10.16 s, about 2.15% of one logical core or 0.18% of machine CPU capacity. |

For comparison runs, close the test Studio, leave the usual agent and service running, and read the same agent PID's TotalProcessorTime and WorkingSet64 at two-second intervals using a stopwatch. Refresh the process object each interval. Keep CPU accounting separate from the service and note any change in workload or binary. Five consecutive intervals in this run measured 62.50, 31.25, 31.25, 31.25 and 62.50 ms of CPU over 2.05, 2.04, 2.04, 2.01 and 2.02 s respectively. Treat these short samples as comparison points for the toolkit migration.
