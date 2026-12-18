export interface ReleaseArtifact {
  version: string;
  tag: string;
  name: string;
  publishedAt: string;
  installerName: string;
  sizeBytes: number;
  sha256: string;
  portableName?: string;
  portableSizeBytes?: number;
  portableSha256?: string;
  githubRepo: string;
  githubReleaseUrl: string;
  highlights: string[];
}

export const SITE_META = {
  name: "OmniMeter",
  tagline: "Precision Windows 11 / 10 Telemetry, Kernel Network & Digital Wellbeing",
  author: "Rahul Patel",
  githubRepo: "rahulpxl6/Omni-Meter",
  githubUrl: "https://github.com/rahulpxl6/Omni-Meter",
  defaultWebsiteUrl: "https://omni-meter.vercel.app",
};

export const LATEST_RELEASE: ReleaseArtifact = {
  version: "2.8.1",
  tag: "v2.8.1",
  name: "OmniMeter v2.8.1 — Multi-GPU / Virtual Display Resilience, LHM GPU/Board Fallback & Dual-Module AMD PawnIO",
  publishedAt: "2026-12-18T14:35:31Z",
  installerName: "OmniMeter-Setup-2.8.1.exe",
  sizeBytes: 18626239,
  sha256: "09A904D6DACC49D9BF428838D39180C1CF188ADAABD6727E2DA312280534A8EF",
  portableName: "OmniMeter-2.8.1-portable-x64.zip",
  portableSizeBytes: 24185566,
  portableSha256: "62CA88C22A6637F4C492044404C010E860D5AB7976CC6E6BF333154EA0C643BB",
  githubRepo: SITE_META.githubRepo,
  githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.8.1",
  highlights: [
    "Virtual Display & Multi-GPU AMD ADL Resilience: fixed AdlApi::query dropping AMD CPU package temperature, SoC temperature, ASIC power, and GPU clocks when Virtual Display Drivers duplicate DXGI adapter LUIDs",
    "Expanded LibreHardwareMonitor / OpenHardwareMonitor WMI Coverage: priority-ranked CPU package/die fallback (CCD1 Tdie / Core Max), motherboard/chipset board temperature fallback, and LhmGpuReading support for Intel Iris Xe / UHD / Arc, NVIDIA, and AMD GPUs without waking sleeping hybrid dGPUs",
    "Dual-Module AMD PawnIO & Trusted Discovery: decoupled verified SMN (RyzenSMU.bin) and MSR (AMDFamily17.bin / AMDFamily15.bin) handles across expanded Program Files PawnIO/LHM/FanControl/HWiNFO64 directories",
  ],
};

export const RELEASE_HISTORY: ReleaseArtifact[] = [
  LATEST_RELEASE,
  {
    version: "2.8.0",
    tag: "v2.8.0",
    name: "OmniMeter v2.8.0 — Direct In-Taskbar Free-Space Pill Dragging",
    publishedAt: "2026-12-18T12:52:48Z",
    installerName: "OmniMeter-Setup-2.8.0.exe",
    sizeBytes: 18606704,
    sha256: "828981838353624BBBA6E13E7DD376B2D73FD51B88F8722670BB6D33C49A551C",
    portableName: "OmniMeter-2.8.0-portable-x64.zip",
    portableSizeBytes: 24157048,
    portableSha256: "71A38A067DF6ABFD947F7B8EF4313B3F16B2164A2B4B0D5F55EF5A880D25BA7E",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.8.0",
    highlights: [
      "Default In-Taskbar Horizontal Free-Space Dragging: press and hold directly anywhere on a docked taskbar pill (no modifier keys or drag handles) to slide unified or contiguous Separate Micro-Pill groups horizontally across open empty taskbar space while skipping taskbar icons and tray bounds",
      "Smart Placement & Live Continuity: edge-anchored (Placement::TaskbarLeft | TaskbarRight, offset) saves immediately to config.json with zero telemetry sampler or counter resets, plus widened Pill Studio offset steppers (-400..=2400 px) and one-click Reset",
      "Optional Position Lock: toggle 'Lock taskbar pill position' anytime from Pill Studio or the right-click taskbar/tray menu (default unlocked for effortless positioning)",
    ],
  },
  {
    version: "2.7.1",
    tag: "v2.7.1",
    name: "OmniMeter v2.7.1 — Windows MSVC Common-Controls v6 Manifest & Resource Hotfix",
    publishedAt: "2026-12-18T10:04:42Z",
    installerName: "OmniMeter-Setup-2.7.1.exe",
    sizeBytes: 18617651,
    sha256: "BF10750C05B0229A76968C338EAF9F1291391929F862CCBABC75D65C05DB34BB",
    portableName: "OmniMeter-2.7.1-portable-x64.zip",
    portableSizeBytes: 24154617,
    portableSha256: "8920D675DA36D57A682788F6D8E3FAA524A984580DB15723A2137E224570CF93",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.7.1",
    highlights: [
      "Fixes GitHub Release Startup Errors (LoadIconMetric / TaskDialogIndirect): fixed build.rs Windows SDK rc.exe discovery on x86_64-pc-windows-msvc CI builds and passed /MANIFEST:NO so ComCtl32 v6.0.0.0, PerMonitorV2, app.ico, and VERSIONINFO embed reliably in every released .exe",
      "Fail-Fast Resource Verification Gates: CI and installer/build.ps1 now inspect compiled binaries for Microsoft.Windows.Common-Controls (6.0.0.0), PerMonitorV2, and VERSIONINFO before packaging or publishing",
      "Includes All v2.7.0 Usage History Speed Upgrades (534 ms cold Studio · 10 ms max UI switch ping): bounded 4,096-entry FIFO PeNameCache, chunked off-thread warm_unseen_app_names_async, HistoryViewCache, 50-row table pagination, and idx_minute_samples_day SQLite indexing",
    ],
  },
  {
    version: "2.7.0",
    tag: "v2.7.0",
    name: "OmniMeter v2.7.0 — Instant Usage History, Non-Blocking UI & 534 ms Studio",
    publishedAt: "2026-12-18T05:05:27Z",
    installerName: "OmniMeter-Setup-2.7.0.exe",
    sizeBytes: 18532176,
    sha256: "9F9B98D7A1956D24C4DEBC40492A7F7BD6CC306B483DC2705990587A7F9EDC96",
    portableName: "OmniMeter-2.7.0-portable-x64.zip",
    portableSizeBytes: 24030822,
    portableSha256: "80162CD05943AC7B2090A86663549D3326A4C26BEE5A35563748153CE7B65FE2",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.7.0",
    highlights: [
      "Instant Usage History & Screen Time Switching (534 ms cold Studio · 10 ms max UI switch ping across 165 apps): eliminated synchronous Win32 GetFileVersionInfoW PE metadata & NT path lookups from GPUI render paths behind a 4,096-entry FIFO PeNameCache",
      "Chunked Off-Thread PE Pre-Warming & History View Cache: decoupled warm_unseen_app_names_async from blocking SQLite loaders so charts & top-app tables render immediately while refining display names silently in background batches",
      "Bounded Table Rendering & Theme Polling Polish: added 50-row initial pagination (+100 / All) in Usage History and Screen Time Apps/Contexts, cached category summaries per revision, and throttled ThemePreset::System polling",
      "Indexed Storage & Poll Continuity (omnimeter-storage): added idx_minute_samples_day, bounded month/year SQLite aggregation joins, removed redundant db_stats table scans from the 2s live history poll loop, and isolated test writer logs",
    ],
  },
  {
    version: "2.6.0",
    tag: "v2.6.0",
    name: "OmniMeter v2.6.0 — Audit Hardening, Sensor Purity & 641 ms Studio",
    publishedAt: "2026-12-17T22:08:48Z",
    installerName: "OmniMeter-Setup-2.6.0.exe",
    sizeBytes: 18478060,
    sha256: "7939ABA975132DBA17B709FDBD22D44AF8C5EAAB3FFA9B1BD9608534AF2491E8",
    portableName: "OmniMeter-2.6.0-portable-x64.zip",
    portableSizeBytes: 23979107,
    portableSha256: "C7EEEDB1C5D44EFB820CB2237C98758FC3C447E03DA351FF484BC6BBC397C411",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.6.0",
    highlights: [
      "IPC & Service Resilience: monotonic sensor_age tracking, per-interval FLAG_ETW_INCOMPLETE event-loss propagation with AppTracker::reset_baselines(), 9-instance pipe server headroom, and transactional QUERY_SERVICE_CONFIGW rollback during service upgrades",
      "Sensor NaN Purity: unavailable ThermalReading, PowerReading, LiveGpu, and LiveDisk floats stay NaN (never 0.0), distinct PawnIO ModulesLoadedNoReading diagnostics, lowest-clock SMBIOS mixed-DIMM fallback, and SCManager post-timeout verification",
      "Faster Non-Blocking Studio (641 ms cold launch · 23.43 MB agent RAM · 0.16% idle CPU): async SMBIOS/adapter startup, background Visual Guide PNG decoding, non-blocking HUD config sync, and offscreen on_next_frame gating",
      "UX, Persistence & Accessibility: persisted Activity column masks and custom column widths, cached System & Health fallback when agent is paused, Bedtime -1h steppers, per-IP rDNS locks, modal Tab trapping, and ARIA/keyboard navigation on charts and tour controls",
    ],
  },
  {
    version: "2.5.0",
    tag: "v2.5.0",
    name: "OmniMeter v2.5.0 — Live Tray Meters, Day-1 SRUM Onboarding & Portable x64",
    publishedAt: "2026-12-17T17:09:03Z",
    installerName: "OmniMeter-Setup-2.5.0.exe",
    sizeBytes: 17964632,
    sha256: "85428D716C68A01BAF092862B55C66078F1D9ACF47C12B776E8A4D56A104A9AA",
    portableName: "OmniMeter-2.5.0-portable-x64.zip",
    portableSizeBytes: 23406389,
    portableSha256: "BE5061FC54311B0ACC2EEDFD4EB9EEAABF3F63D606DE3B27ADB72D1C82EDB721",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.5.0",
    highlights: [
      "Zero-install OmniMeter-2.5.0-portable-x64.zip release with optional portable.mode sibling storage, .sha256 sidecar updater fallback, updated Scoop/Winget manifests, and CI Authenticode / SignPath hooks",
      "Live Notification-Area Tray Meter Icon: switch between Static Brand, real-time CPU Load Meter, and dual Network Bars right inside the Windows system tray",
      "Day-1 OS SRUM Onboarding & Simple Mode Declutter: calm Windows Pre-Install History (SRUM) prompt on empty Day views in Simple mode with explicit separate-estimate badging",
      "Usage History & Screen Time Drill-Down Polish: zero-flicker async hour loading states, one-click 'View Process I/O apps' empty recovery, custom category pills across History, and unified category override cleanup",
      "End-to-End Pipeline Stability: multi-tick ETW Counters -> ServiceReader -> AppTracker -> SQLite pipeline and WAL soak tests plus bounded log rotation",
    ],
  },
  {
    version: "2.4.2",
    tag: "v2.4.2",
    name: "OmniMeter v2.4.2 — ETW Per-App Traffic & OSD Fix",
    publishedAt: "2026-12-17T13:15:00Z",
    installerName: "OmniMeter-Setup-2.4.2.exe",
    sizeBytes: 17907140,
    sha256: "0D8B412DF1E502305D6ED33AF2996E88B88B070DA14E1AA3C4F30B99C4B7FEE2",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.4.2",
    highlights: [
      "Fixed Service.v5 Publisher generation stability so omnimeter-agent accumulates per-app Usage History (Day/Hour), WAN attribution, live app speeds & Gaming OSD FPS without per-tick resets",
      "Usage History Top Apps UX: placed metric filter tabs directly below the card header above empty states and filtered Category counts consistently by active metric",
    ],
  },
  {
    version: "2.4.1",
    tag: "v2.4.1",
    name: "OmniMeter v2.4.1 — Simple & Pro UX, Diagnostic Timelines & OSD Recorder",
    publishedAt: "2026-12-17T10:45:00Z",
    installerName: "OmniMeter-Setup-2.4.1.exe",
    sizeBytes: 17917872,
    sha256: "9002255952D0D67BF1F8A08B85EE20A9A573A84A648B2983FB01F829F383A943",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.4.1",
    highlights: [
      "Simple vs. Pro UI density: cleaner onboarding, expandable Advanced Settings & auto-fitted 9-column By App tables without clipping",
      "Hardware & Storage depth: IPC Bus.v15 / Service.v5, NVMe Power-On Hours (PoH), Kernel Paged/Non-Paged Pools & 30-day Battery Health timeline",
      "Network & Ping additions: Packet Loss % & DNS Latency History charts plus manual 10 MB Download / 4 MB Upload throughput verification",
      "Pill & OSD Studio upgrades: WCAG AA contrast auditing with Auto-Fix Contrast, custom Metric Thresholds & 1 Hz Gaming OSD benchmark recorder (CSV/JSON)",
      "Maintenance transparency: Live SQLite DB table breakdown bars, redacted JSON Support Bundle export & SHA-256 verified self-updater",
    ],
  },
  {
    version: "2.4.0",
    tag: "v2.4.0",
    name: "OmniMeter v2.4.0 — Security Hardening, Gaming OSD v2, Encrypted Backups & Analytics",
    publishedAt: "2026-12-17T08:20:00Z",
    installerName: "OmniMeter-Setup-2.4.0.exe",
    sizeBytes: 17722408,
    sha256: "117115D2FFE2FC4A9509AC8BF5EC11B6FCB1E5E4F4C07FDC1F0FF797306929F9",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.4.0",
    highlights: [
      "Session-Isolated IPC (Bus.v14 / Service.v4), bounded overlapped named pipes, PE/WinVerifyTrust service verification, and CGNAT / custom CIDR LAN separation",
      "Gaming OSD v2: live rolling 1% Low & 0.1% Low FPS, frame-time sparkline, CPU/GPU bottleneck badge, and fullscreen auto-show without game DLL injection",
      "Taskbar Pill Hover Flyout card + per-app Pill profile auto-switching, explicit Unavailable/Stale sensor quality states, and non-finite guards",
      "21-Table SQLite WAL (Schema v5) with AES-256-GCM / Windows DPAPI encrypted .ombak backups, automatic pre-restore safety snapshots, custom DB relocation & cancellable formula-safe exports",
      "Usage History Range A vs. B comparison + chart Zoom slices + hatched 'No Agent Data / Offline' spans, Global Privacy Pause, Searchable Preferences (Ctrl+F), and customizable Overview widgets",
    ],
  },
  {
    version: "2.3.0",
    tag: "v2.3.0",
    name: "OmniMeter v2.3.0 — Desktop/Laptop Chassis Intelligence & Pill Continuity",
    publishedAt: "2026-12-10T14:15:00Z",
    installerName: "OmniMeter-Setup-2.3.0.exe",
    sizeBytes: 17260058,
    sha256: "78309C0F102CFBCFA3861AB4647CDC7DA13BFC60DF055467312419691721EBC0",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.3.0",
    highlights: [
      "SMBIOS Type 3 Chassis & ACPI Battery detection: adapts System & Health, Screen Time, Pill Studio & context menus cleanly between Desktop AC PCs and Laptops (while keeping USB HID UPS telemetry intact)",
      "Live Pill Continuity: dragging, switching Docked/Floating/Separate placement, toggling chips, or renaming ping targets preserves network counter baselines & sparklines without mid-transfer resets",
      "Finite NaN/negative guards keep idle/offline heat chips calm across theme presets instead of flashing peak red",
      "Studio Sidebar Z-Layer Fix: locked nav row heights and promoted the floating Live Telemetry Dock over scrolling items at compact window heights",
      "Website upgrades: eliminated ScrambleText block glitches, pre-mounted Studio Atlas cross-fades with zero panel shrink, and added Separate Pills + Desktop/Laptop controls in Pill Sandbox",
    ],
  },
  {
    version: "2.2.0",
    tag: "v2.2.0",
    name: "OmniMeter v2.2.0 — Core Stability, Accuracy & Lifecycle Release",
    publishedAt: "2026-12-10T12:41:00Z",
    installerName: "OmniMeter-Setup-2.2.0.exe",
    sizeBytes: 17052905,
    sha256: "5FAB31566C6A7039F1F052C518DA8208009BEAFA5532395CCD415CC00DF2ECFF",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.2.0",
    highlights: [
      "Hardened updater SemVer pre-release ordering, HTTPS host allowlist & sanitized AlertRules bounds",
      "Monotonic sensor freshness, PDH u32 counter checks, separate storage read/write wrap deltas & zero-sample DB fidelity",
      "Non-blocking agent SQLite write queue, midnight Screen Time rollover cleanup & sleep/wake timer reset",
      "Aligned Usage History & Screen Time bar drill-downs, IPC rollback without dirtying config & async Studio action guards",
      "Graceful upgrade & uninstall shutdown before taskkill fallback, plus automated SHA-256 verification and exact release matching",
    ],
  },
  {
    version: "2.0.5",
    tag: "v2.0.5",
    name: "OmniMeter v2.0.5 — Web Connected & Visual Guide",
    publishedAt: "2026-12-10T10:00:00Z",
    installerName: "OmniMeter-Setup-2.0.5.exe",
    sizeBytes: 17006054,
    sha256: "7118BBC56B378A8E54EC213F0269FC6771E47F9979041DAE1B88B0B3EF46D51A",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.0.5",
    highlights: [
      "Cleaner top titlebar typography without redundant header chrome icon",
      "Dual-source update checker querying omni-meter.vercel.app release feed alongside GitHub Releases",
      "Built-in F1 / Ctrl+9 Visual Guide & Docs plus replayable 9-step Interactive Tour",
      "Keyboard tour navigation fixes & preserved tour completion across config resets",
      "Quiet-by-default background notifications, unified Month Calendar heatmaps & Windows 11 Setup",
    ],
  },
  {
    version: "2.0.4",
    tag: "v2.0.4",
    name: "OmniMeter v2.0.4 — Visual Guide, Unified Calendars & Modern Setup",
    publishedAt: "2026-12-10T08:45:34Z",
    installerName: "OmniMeter-Setup-2.0.4.exe",
    sizeBytes: 17009384,
    sha256: "CC84C72ECF284B721060EF93DA6B7606E8E25B46EE18F632EE53C1FE0DD53695",
    githubRepo: SITE_META.githubRepo,
    githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.0.4",
    highlights: [
      "Added in-app Visual Guide & Docs (Quick Start setup checks, Feature Atlas, Workflows & Shortcuts)",
      "Added 9-step first-run & replayable Interactive Tour overlay",
      "Unified Month Calendar heatmap across Usage History & Screen Time",
      "Disabled unsolicited background notifications by default on clean installs",
      "Upgraded Inno Setup 6.7+ installer with Windows 11 modern dynamic styling",
    ],
  },
];

export interface StudioScreen {
  id: string;
  shortcut: string;
  title: string;
  subtitle: string;
  image: string;
  accent: string;
  bullets: string[];
}

export const STUDIO_SCREENS: StudioScreen[] = [
  {
    id: "live",
    shortcut: "Ctrl+1",
    title: "Live Monitor",
    subtitle: "1 Hz throughput waves, customizable Overview cards & working-set control",
    image: "/images/live-monitor.png",
    accent: "#f87171",
    bullets: [
      "Switch cleanly between 1m, 5m, 15m, and 1h time horizons backed by Bus.v15 memory ring + SQLite.",
      "Customize Overview widget visibility & ordering, or scrub any spike with Left/Right + Enter.",
      "Switch Operating Modes (Eco/Balanced/Performance/Diagnostic) or trim process working sets from Ctrl+K.",
    ],
  },
  {
    id: "apps",
    shortcut: "Ctrl+2",
    title: "Apps & Processes",
    subtitle: "Grouped executables with real shell icons, per-app ETW traffic & startup audit",
    image: "/images/apps-processes.png",
    accent: "#38bdf8",
    bullets: [
      "By App merges Chrome, Edge, and Electron child PIDs under one clean icon + live rate.",
      "Double-click any multi-process group to isolate its PIDs or inspect binaries in Ctrl+K.",
      "Inspect Windows Services and Startup programs in unified tabbed views.",
    ],
  },
  {
    id: "hardware",
    shortcut: "Ctrl+3",
    title: "System & Health",
    subtitle: "CPU/GPU/SoC thermals, RAPL package power, memory composition & battery wear advisor",
    image: "/images/system-health.png",
    accent: "#fbbf24",
    bullets: [
      "Reads Windows Energy Meter, AMD driver, PawnIO MSR/SMU, and LHM thermal zones.",
      "Separates Active Working Set vs. Standby Cache vs. Commit Charge clearly.",
      "Battery Longevity Advisor tracks cycle count, wear percentage & charge/discharge watts.",
    ],
  },
  {
    id: "history",
    shortcut: "Ctrl+4",
    title: "Usage History",
    subtitle: "21-table SQLite TSDB (Schema v5) with Range A/B compare, Zoom & encrypted .ombak backups",
    image: "/images/usage-history.png",
    accent: "#f87171",
    bullets: [
      "Compare Range A vs. Range B periods side-by-side, inspect Zoom slices, and view hatched 'No Agent Data / Offline' bands.",
      "Click any hour bar or Month Calendar tile to drill straight into active apps and Process I/O.",
      "AES-256-GCM / DPAPI encrypted .ombak backups with pre-restore snapshots, custom DB relocation & cancellable exports.",
    ],
  },
  {
    id: "screentime",
    shortcut: "Ctrl+8",
    title: "Screen Time",
    subtitle: "Desktop-aware multitasking states, Browser Sites & Code Workspaces, Focus & Budgets",
    image: "/images/screen-time.png",
    accent: "#34d399",
    bullets: [
      "Separates Focused, Visible Split, Background Work, and Minimized windows simultaneously.",
      "Optional Sites & Workspaces grouping parses browser & IDE context 100% locally with Private/Incognito suppression.",
      "Global Privacy Pause toggle, custom exe/domain exclusions, Domain-Only mode, App/Category Caps, and Focus Timer.",
    ],
  },
  {
    id: "network",
    shortcut: "Ctrl+5",
    title: "Network & Ping",
    subtitle: "Gateway vs. Internet ping jitter, Wi-Fi PHY specs, Traceroute, DNS & TCP/UDP sockets",
    image: "/images/network-ping.png",
    accent: "#38bdf8",
    bullets: [
      "Compares router Gateway RTT against Internet ICMP probes to isolate Wi-Fi vs. ISP drops.",
      "Inline Traceroute hops, DNS timing, and reverse-DNS resolution per remote peer.",
      "Searchable TCPv4, TCPv6, UDP, Established, and Listening socket table.",
    ],
  },
  {
    id: "pill",
    shortcut: "Ctrl+6",
    title: "Pill Studio",
    subtitle: "Hardware-accelerated Direct2D taskbar pill designer with live preview zoom",
    image: "/images/pill-studio.png",
    accent: "#fbbf24",
    bullets: [
      "Dock directly beside the Windows 11 tray clock or float anywhere across multi-monitors.",
      "Drag & reorder Net, CPU, RAM, GPU, Disk, Battery, and Focus chips with threshold heat.",
      "Stacked Dual-Line, Inline Capsule, Obsidian, Cyber, Aurora & Fluent Light presets.",
    ],
  },
  {
    id: "hud",
    shortcut: "Ctrl+K",
    title: "Command HUD",
    subtitle: "Instant Raycast-style keyboard palette inside Studio or globally from any window",
    image: "/images/command-hud.png",
    accent: "#f87171",
    bullets: [
      "Jump across all 9 pages/subsections, inspect or terminate tasks (`end <app>`), start Focus.",
      "Ping targets, toggle LAN exclusion or GB/GiB units, or start/stop the ETW Service.",
      "Available inside Studio (Ctrl+K) or globally via customizable desktop hotkey.",
    ],
  },
  {
    id: "osd",
    shortcut: "Overlay",
    title: "Gaming OSD v2",
    subtitle: "Click-through 1% Low FPS, frame-time sparkline & bottleneck corner HUD without DLL injection",
    image: "/images/gaming-osd-v2.png",
    accent: "#34d399",
    bullets: [
      "Uses WS_EX_TRANSPARENT click-through Direct2D composition — zero frame interception.",
      "Displays live DXGI Present FPS, rolling 1% & 0.1% Low FPS, frame-time sparkline, and CPU/GPU bottleneck badge.",
      "Supports fullscreen auto-show triggers, corner placement, translucency & global Ctrl+Alt+O toggle.",
    ],
  },
];

export const KEYBOARD_SHORTCUTS = [
  { keys: "F1 / Ctrl+9", desc: "Open built-in Visual Guide & Live Setup Checklist" },
  { keys: "Ctrl+K", desc: "Toggle Command Palette inside Studio" },
  { keys: "Ctrl+Alt+Space", desc: "Global Raycast HUD hotkey from any app (customizable)" },
  { keys: "Ctrl+1 .. Ctrl+8", desc: "Switch directly between Monitor, Apps, Hardware, History, Ping, Pill, Settings, Screen Time" },
  { keys: "Ctrl+F", desc: "Search apps, sockets, or live-filter all 5 Preferences tabs" },
  { keys: "Space", desc: "Pause / resume 1 Hz live feed on Live Monitor & Apps" },
  { keys: "Left / Right + Enter", desc: "Scrub chart intervals or usage bars and pin app breakdown" },
  { keys: "Esc", desc: "Dismiss Command Palette, Tour overlay, or pinned interval" },
];
