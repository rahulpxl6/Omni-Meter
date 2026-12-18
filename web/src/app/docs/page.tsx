import type { Metadata } from "next";
import Link from "next/link";
import { Cpu, Database, Keyboard, Layers, Monitor, ShieldCheck, Sliders } from "lucide-react";
import { KEYBOARD_SHORTCUTS, LATEST_RELEASE } from "@/data/release";
import { SpotlightCard } from "@/components/SpotlightCard";

export const metadata: Metadata = {
  title: "Visual Docs & Architecture — OmniMeter",
  description:
    "Setup guide, Telemetry Service ETW explanation, thermal sensor requirements, Taskbar Pill modes, and keyboard shortcuts for OmniMeter.",
};

const PERMISSION_GUIDE = [
  {
    icon: ShieldCheck,
    accent: "#34d399",
    title: "Session-Isolated Telemetry Service (Optional)",
    status: "ETW + Working-Set Trim",
    points: [
      "Windows restricts raw kernel ETW IPv4/IPv6 packet tracing to Administrator / LocalService privileges.",
      "Installing Telemetry Service once into Program Files via Preferences -> Maintenance publishes session-scoped WAN vs. LAN attribution over SID-restricted ACLs without ongoing UAC prompts.",
    ],
  },
  {
    icon: Cpu,
    accent: "#fbbf24",
    title: "Desktop AC vs. Laptop BMS Hardware Sensors",
    status: "SMBIOS + RAPL / PawnIO",
    points: [
      "SMBIOS Type 3 Chassis detection automatically adapts System & Health, Screen Time, and Pill Studio for battery-less Desktop PCs vs. Laptops.",
      "RAM usage, GPU Direct3D stats, CPU clocks, and network counters work immediately on any Windows 10/11 system; CPU watts/temps read Energy Meter, AMD drivers, or PawnIO.",
    ],
  },
  {
    icon: Sliders,
    accent: "#38bdf8",
    title: "Taskbar Pill Docking vs. Floating Capsule",
    status: "Multi-DPI Direct2D",
    points: [
      "Docked mode measures available empty space across your Windows 11 taskbar and lets you press, hold, and drag the pill left or right across empty gaps without covering icons.",
      "If your taskbar is full, OmniMeter safely switches to Floating mode — drag the capsule anywhere across monitors and snap cleanly.",
    ],
  },
  {
    icon: Monitor,
    accent: "#f87171",
    title: "PC Screen Time & Window Context Privacy",
    status: "100% Local Parsing",
    points: [
      "Captures Focused, Visible Split, Background Work, and Minimized states simultaneously across desktop apps.",
      "Includes one-click Global Privacy Pause, per-app/website exclusions, InPrivate/Incognito redaction, and retention controls — all 100% local.",
    ],
  },
];

const GLOSSARY = [
  {
    term: "Interface vs. Internet (WAN)",
    def: "Interface counts all adapter traffic including LAN file copies, WSL virtual switches, and localhost traffic. ETW WAN mode isolates external internet packets per app.",
  },
  {
    term: "Process I/O",
    def: "OS Read + Write byte throughput (storage + IPC pipes) tracked separately so disk cache bursts don't disguise themselves as network traffic.",
  },
  {
    term: "Decimal GB vs. Binary GiB",
    def: "Toggle base-1000 (MB / GB) or base-1024 (MiB / GiB), Bytes/s vs. Bits/s (Mbps), and 12-hour vs. 24-hour timestamps uniformly across Studio & Pill.",
  },
  {
    term: "Local Database, Encrypted Backups & Migrations",
    def: "Telemetry persists locally in %LOCALAPPDATA%\\OmniMeter\\telemetry.db (21 tables, Schema v5 with WAL journaling, SRUM baseline & battery wear history), or a custom folder chosen in Preferences. Supports encrypted .ombak snapshots (AES-256-GCM / Windows DPAPI), automatic pre-restore safety backups, and cancellable formula-safe CSV/JSON exports.",
  },
  {
    term: "Gaming OSD v2 & Usage History Comparisons",
    def: "Click-through DXGI gaming overlay shows 1% Low FPS, 0.1% Low FPS, frame times, GPU VRAM, and bottleneck hints. Usage History supports side-by-side Range A vs B period comparisons, chart zoom slices, and hatched 'No Agent Data / Offline' gap bands so missing samples never show as zero.",
  },
  {
    term: "Searchable Preferences (Ctrl+F) & Custom Overview",
    def: "Press Ctrl+F inside Preferences to search every setting across General, Sampling, Sensors, Privacy, and Maintenance, or customize Overview widget order and visibility directly.",
  },
];

export default function DocsPage() {
  return (
    <div className="mx-auto w-full max-w-6xl space-y-12 px-4 py-12 sm:px-6 sm:py-16">
      <div className="flex flex-col justify-between gap-4 border-b border-white/[0.08] pb-8 sm:flex-row sm:items-end">
        <div className="space-y-2">
          <div className="font-mono text-[11px] uppercase tracking-widest text-[#38bdf8]">
            Documentation · In Sync With In-App Visual Guide (F1)
          </div>
          <h1 className="text-3xl font-semibold tracking-tight text-white sm:text-4xl">
            OmniMeter User Guide &amp; System Reference
          </h1>
          <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
            Everything needed to install, configure ETW/thermal sensors, customize the Taskbar
            Pill, and master keyboard navigation in OmniMeter {LATEST_RELEASE.tag}.
          </p>
        </div>

        <Link
          href="/changelog#download"
          className="inline-flex w-fit items-center gap-2 rounded-xl bg-[#f87171] px-4 py-2.5 text-xs font-semibold text-[#09090b] transition hover:bg-[#fca5a5]"
        >
          Get {LATEST_RELEASE.tag} Installer
        </Link>
      </div>

      {/* Permissions & Subsystems */}
      <section className="space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-white">
          <Layers className="h-4 w-4 text-[#f87171]" />
          <span>Windows Setup, Permissions &amp; Subsystems</span>
        </div>
        <div className="grid gap-4 md:grid-cols-2">
          {PERMISSION_GUIDE.map((item) => {
            const Icon = item.icon;
            return (
              <SpotlightCard
                key={item.title}
                className="p-5"
                spotlightColor={`${item.accent}20`}
              >
                <div className="mb-3 flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2.5">
                    <span
                      className="flex h-8 w-8 items-center justify-center rounded-lg border border-white/10 bg-black/50"
                      style={{ color: item.accent }}
                    >
                      <Icon className="h-4 w-4" />
                    </span>
                    <h2 className="text-sm font-semibold text-white">{item.title}</h2>
                  </div>
                  <span className="rounded-full border border-white/10 bg-black/50 px-2.5 py-0.5 font-mono text-[10px] text-[#98a0ad]">
                    {item.status}
                  </span>
                </div>
                <ul className="space-y-2 text-xs leading-relaxed text-[#98a0ad]">
                  {item.points.map((pt) => (
                    <li key={pt} className="flex gap-2">
                      <span
                        className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full"
                        style={{ backgroundColor: item.accent }}
                      />
                      <span>{pt}</span>
                    </li>
                  ))}
                </ul>
              </SpotlightCard>
            );
          })}
        </div>
      </section>

      {/* Keyboard Shortcuts */}
      <section className="space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-white">
          <Keyboard className="h-4 w-4 text-[#38bdf8]" />
          <span>Studio Keyboard Navigation</span>
        </div>
        <div className="overflow-hidden rounded-2xl border border-white/[0.08] bg-[#111216]">
          {KEYBOARD_SHORTCUTS.map((row, idx) => (
            <div
              key={row.keys}
              className={`flex flex-wrap items-center justify-between gap-3 px-5 py-3.5 ${
                idx < KEYBOARD_SHORTCUTS.length - 1 ? "border-b border-white/[0.06]" : ""
              }`}
            >
              <span className="text-xs text-[#c6ccd6] sm:text-sm">{row.desc}</span>
              <kbd className="rounded-lg border border-white/15 bg-black/70 px-2.5 py-1 font-mono text-xs font-semibold text-white">
                {row.keys}
              </kbd>
            </div>
          ))}
        </div>
      </section>

      {/* Glossary */}
      <section className="space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-white">
          <Database className="h-4 w-4 text-[#34d399]" />
          <span>Telemetry &amp; Unit Glossary</span>
        </div>
        <div className="overflow-hidden rounded-2xl border border-white/[0.08] bg-[#111216]">
          {GLOSSARY.map((g, idx) => (
            <div
              key={g.term}
              className={`grid gap-2 px-5 py-4 sm:grid-cols-12 sm:gap-4 ${
                idx < GLOSSARY.length - 1 ? "border-b border-white/[0.06]" : ""
              }`}
            >
              <div className="text-xs font-semibold text-white sm:col-span-4 sm:text-sm">
                {g.term}
              </div>
              <div className="text-xs leading-relaxed text-[#98a0ad] sm:col-span-8">
                {g.def}
              </div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
