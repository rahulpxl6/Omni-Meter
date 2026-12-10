export interface ReleaseArtifact {
  version: string;
  tag: string;
  name: string;
  publishedAt: string;
  installerName: string;
  sizeBytes: number;
  sha256: string;
  githubRepo: string;
  githubReleaseUrl: string;
  highlights: string[];
}

export const SITE_META = {
  name: "OmniMeter",
  tagline: "Precision Windows 11 Telemetry, Kernel Network & Digital Wellbeing",
  author: "Rahul Patel",
  githubRepo: "rahulpxl6/Omni-Meter",
  githubUrl: "https://github.com/rahulpxl6/Omni-Meter",
  defaultWebsiteUrl: "https://omni-meter.vercel.app",
};

export const LATEST_RELEASE: ReleaseArtifact = {
  version: "2.1.0",
  tag: "v2.1.0",
  name: "OmniMeter v2.1.0 — Studio Craft & Specular Rim Polish",
  publishedAt: "2026-12-10T10:45:00Z",
  installerName: "OmniMeter-Setup-2.1.0.exe",
  sizeBytes: 16931494,
  sha256: "C47974FC7576AB1FF83179F3986450C8AED6DA332F1B2B38E168648D1E9A36EB",
  githubRepo: SITE_META.githubRepo,
  githubReleaseUrl: "https://github.com/rahulpxl6/Omni-Meter/releases/tag/v2.1.0",
  highlights: [
    "Inline 36-second monotone Bezier micro-sparklines inside Live Monitor Download, Upload, and Round-Trip KPI cards",
    "Specular top edge sheen and soft ambient accent washes across hero Studio panels and status toast notifications",
    "Unified tactile segmented switches with keyboard arrow navigation and compact tab sizing in Pill Studio",
    "Cleaner Screen Time & Usage History row density, stretched side-by-side cards, and lifted recorded calendar tiles",
    "Matching 1px top specular highlights across Direct2D Taskbar Pills, Gaming OSD v2, and Pill Studio previews",
  ],
};

export const RELEASE_HISTORY: ReleaseArtifact[] = [
  LATEST_RELEASE,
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
    subtitle: "1 Hz throughput waves, synchronized compute gauges & instant Standby RAM trim",
    image: "/images/live-monitor.png",
    accent: "#f87171",
    bullets: [
      "Inline 36-second Bezier sparklines in Download, Upload, and Round-Trip KPI cards plus 1m/5m/15m/1h zoom.",
      "Click or drag-scrub any speed spike (or press Left/Right + Enter) to inspect app bandwidth.",
      "Trim Standby RAM directly from the header without disturbing open workspaces.",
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
    subtitle: "16-table SQLite TSDB with Day/Week/Month heatmaps & zero-truncation side-by-side panels",
    image: "/images/usage-history.png",
    accent: "#f87171",
    bullets: [
      "Toggle Download, Upload, or Process OS I/O metrics and filter by category.",
      "Click any hour bar or Month Calendar tile to drill straight into active apps.",
      "Supports scheduled SQLite backups and automated CSV/JSON reports.",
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
      "Optional Sites & Workspaces grouping parses browser & IDE context 100% locally.",
      "Custom Category Rules, App Daily Caps, Focus Timer & Wind-Down schedules.",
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
    subtitle: "Click-through DXGI Present/s, CPU/GPU/VRAM & thermal corner HUD for fullscreen play",
    image: "/images/gaming-osd.png",
    accent: "#34d399",
    bullets: [
      "Uses WS_EX_TRANSPARENT click-through Direct2D composition — zero frame interception.",
      "Configurable corner placement, translucency, metric chips, and global toggle shortcut.",
      "Tiny footprint: designed to coexist cleanly with borderless & fullscreen titles.",
    ],
  },
];

export const KEYBOARD_SHORTCUTS = [
  { keys: "F1 / Ctrl+9", desc: "Open built-in Visual Guide & Live Setup Checklist" },
  { keys: "Ctrl+K", desc: "Toggle Command Palette inside Studio" },
  { keys: "Ctrl+Alt+Space", desc: "Global Raycast HUD hotkey from any app (customizable)" },
  { keys: "Ctrl+1 .. Ctrl+9", desc: "Switch directly between Monitor, Apps, Hardware, History, Ping, Pill, Settings, Screen Time, and Visual Guide" },
  { keys: "Ctrl+F", desc: "Focus search filter in Apps & Processes or Network Sockets" },
  { keys: "Space", desc: "Pause / resume 1 Hz live feed on Live Monitor & Apps" },
  { keys: "Left / Right + Enter", desc: "Scrub chart intervals or usage bars and pin app breakdown" },
  { keys: "Esc", desc: "Dismiss Command Palette, Tour overlay, or pinned interval" },
];
