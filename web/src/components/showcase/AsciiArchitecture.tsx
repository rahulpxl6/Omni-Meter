import { BellOff, Database, Gauge, Laptop, Lock, Network, Cpu, Layers, HardDrive } from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";

const ARCH_CARDS = [
  {
    icon: Layers,
    accent: "#f87171",
    tag: "RUST + GPUI",
    title: "7-Crate Native Architecture",
    body: "Zero Node.js or Chromium overhead. omnimeter.exe collects 1 Hz metrics and renders Direct2D overlays; omnimeter-studio.exe accelerates UI on DX11/GPUI.",
  },
  {
    icon: Network,
    accent: "#38bdf8",
    tag: "KERNEL ETW",
    title: "True Internet vs. LAN Separation",
    body: "Optional elevated Telemetry Service isolates external WAN internet throughput from localhost builds, SMB NAS transfers, and virtual switches.",
  },
  {
    icon: Laptop,
    accent: "#fbbf24",
    tag: "SMBIOS AWARE",
    title: "Desktop AC vs. Laptop BMS",
    body: "Reads SMBIOS Type 3 System Enclosure + ACPI battery status to switch seamlessly between Desktop AC package power and Laptop wear/cycle analytics.",
  },
  {
    icon: Cpu,
    accent: "#f87171",
    tag: "RAPL & THERMAL",
    title: "Deep Hardware Sensors",
    body: "Reads Windows Energy Meter RAPL package watts, AMD SMU, PawnIO MSR, GPU VRAM/clocks, NVMe SMART thermal limits, and USB HID UPS if attached.",
  },
  {
    icon: Database,
    accent: "#34d399",
    tag: "SQLITE TSDB",
    title: "16-Table Local Time-Series Store",
    body: "DST-safe minute & hourly rollups, crash-safe journal replay, scheduled SQLite backups, and automated CSV/JSON exports stay completely inside %LOCALAPPDATA%.",
  },
  {
    icon: BellOff,
    accent: "#f87171",
    tag: "QUIET DEFAULTS",
    title: "Zero Unsolicited Popups",
    body: "Clean installs mute quota, thermal, battery, and eye-rest alerts until you opt in under Preferences.",
  },
  {
    icon: Lock,
    accent: "#38bdf8",
    tag: "PRIVACY FIRST",
    title: "No Telemetry Cloud. Ever.",
    body: "Zero tracking servers. Even website & IDE workspace context tracking runs a 100% local parser you can flip off for exe-only recording.",
  },
];

const ASCII_BUS = `┌─────────────────────────────────────────────────────────────────────┐
│  omnimeter-service.exe (Optional System Service)                    │
│  Kernel ETW L4 Internet Attribution  +  Working-Set / Standby Trim  │
└───────────────────────────────┬─────────────────────────────────────┘
                                │ Named Pipe / ETW Snapshots
                                ▼
┌─────────────────────────────────────────────────────────────────────┐
│  omnimeter.exe (Background Agent · Direct2D Engine · ~18 MB RAM)    │
│  1 Hz CPU/GPU/Net/Battery/Screen Sampler -> Taskbar Pill & OSD v2   │
└───────────────┬───────────────────────────────────┬─────────────────┘
                │ Shared Memory (Lock-Free Ring)    │ Batched WAL Write
                ▼                                   ▼
   ┌─────────────────────────┐         ┌──────────────────────────────┐
   │ omnimeter-studio.exe    │         │ telemetry.db (SQLite TSDB)   │
   │ GPUI Hardware UI / HUD  │◀───────▶│ 16 Tables · Backups · Export │
   └─────────────────────────┘         └──────────────────────────────┘`;

export function AsciiArchitecture() {
  return (
    <section
      id="architecture"
      className="border-b border-white/[0.08] bg-[#070709] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 space-y-2">
          <div className="font-mono text-[11px] uppercase tracking-widest text-[#fbbf24]">
            [06 // System Architecture]
          </div>
          <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
            Built Like a Flight Recorder, Not an Electron Tab
          </h2>
          <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
            Lock-free shared memory bus (<code className="font-mono text-white">Local\OmniMeter.Bus.v9</code>) decouples collection from rendering
            so the desktop pill keeps ticking smoothly at 1 Hz even when Studio is closed.
          </p>
        </div>

        {/* ASCII Blueprint Panel inspired by asciicn.sumak.dev */}
        <div className="mb-8 overflow-x-auto rounded-2xl border border-white/10 bg-black/75 p-4 sm:p-6">
          <div className="mb-3 flex items-center justify-between font-mono text-[11px] text-[#98a0ad]">
            <span className="inline-flex items-center gap-2">
              <Gauge className="h-3.5 w-3.5 text-[#f87171]" />
              IPC DATAPLANE DIAGRAM
            </span>
            <span className="inline-flex items-center gap-1.5 text-[#34d399]">
              <HardDrive className="h-3.5 w-3.5" />
              Atomic Config + SQLite WAL
            </span>
          </div>
          <pre className="font-mono text-[11px] leading-relaxed text-[#cfd6e3] sm:text-xs">
            {ASCII_BUS}
          </pre>
        </div>

        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {ARCH_CARDS.map((card) => {
            const Icon = card.icon;
            return (
              <SpotlightCard
                key={card.title}
                className="p-5"
                spotlightColor={`${card.accent}24`}
              >
                <div className="flex h-full flex-col justify-between gap-4">
                  <div className="space-y-2.5">
                    <div className="flex items-center justify-between">
                      <span
                        className="flex h-9 w-9 items-center justify-center rounded-xl border border-white/10 bg-black/50"
                        style={{ color: card.accent }}
                      >
                        <Icon className="h-4 w-4" />
                      </span>
                      <span className="font-mono text-[10px] tracking-wider text-[#98a0ad]">
                        {card.tag}
                      </span>
                    </div>
                    <h3 className="text-base font-semibold text-white">
                      {card.title}
                    </h3>
                    <p className="text-xs leading-relaxed text-[#98a0ad]">
                      {card.body}
                    </p>
                  </div>
                </div>
              </SpotlightCard>
            );
          })}
        </div>
      </div>
    </section>
  );
}
