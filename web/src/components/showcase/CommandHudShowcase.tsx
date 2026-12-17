"use client";

import { useState } from "react";
import { ArrowRight, Command, Cpu, Flame, MemoryStick, Search, Sparkles, Terminal } from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";
import { useViewDensity } from "@/components/ViewDensityProvider";

interface DemoCmd {
  id: string;
  label: string;
  category: string;
  shortcut: string;
  outputTitle: string;
  outputDetail: string;
  accent: string;
}

const DEMO_COMMANDS: DemoCmd[] = [
  {
    id: "trim",
    label: "Trim Process Working Sets",
    category: "Action",
    shortcut: "EmptyWorkingSet",
    outputTitle: "Process Working Sets Trimmed",
    outputDetail: "Moved 4.28 GB idle mapped pages out of active working sets via OmniMeterTelemetry · Running apps untouched.",
    accent: "#34d399",
  },
  {
    id: "focus",
    label: "Start 25m Focus Session",
    category: "Screen Time",
    shortcut: "Ctrl+8",
    outputTitle: "Focus Session Started · 25:00",
    outputDetail: "Taskbar Pill switched to FOC countdown · Eye Rest timer armed in 20m.",
    accent: "#fbbf24",
  },
  {
    id: "units",
    label: "Toggle Bits/s (Mbps) & 24h Clock",
    category: "Preferences",
    shortcut: "Instant Sync",
    outputTitle: "Synced Across Pill, Studio & OSD",
    outputDetail: "Pill, Live Monitor, Usage History, and Screen Time charts updated with zero sampler reset.",
    accent: "#38bdf8",
  },
  {
    id: "ping",
    label: "Run Traceroute & Gaming 1% Low OSD",
    category: "Network / OSD",
    shortcut: "Ctrl+5",
    outputTitle: "12 hops · Gateway 2 ms · 1% Low 131 FPS",
    outputDetail: "ISP peer healthy · DXGI Present monitor active without DLL game injection.",
    accent: "#f87171",
  },
  {
    id: "privacy",
    label: "Toggle Global Privacy Pause & Export .ombak",
    category: "Privacy",
    shortcut: "Ctrl+9",
    outputTitle: "Privacy Pause Armed · AES-256-GCM Ready",
    outputDetail: "App/title logging paused globally; pre-restore snapshot protects existing history.",
    accent: "#a78bfa",
  },
];

export function CommandHudShowcase() {
  const { isSimple } = useViewDensity();
  const [query, setQuery] = useState("");
  const [executed, setExecuted] = useState<DemoCmd>(DEMO_COMMANDS[0]);

  const filtered = DEMO_COMMANDS.filter((c) => {
    const q = query.trim().toLowerCase();
    return !q || c.label.toLowerCase().includes(q) || c.category.toLowerCase().includes(q);
  });

  return (
    <section
      id="command-hud"
      className="border-b border-white/[0.08] bg-[#070709] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="grid items-stretch gap-8 lg:grid-cols-12">
          {/* Interactive Command HUD Replica */}
          <div className="min-w-0 lg:col-span-7">
            <SpotlightCard className="h-full p-5 sm:p-6" spotlightColor="rgba(248, 113, 113, 0.14)">
              <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 font-mono text-[11px] uppercase tracking-widest text-[#f87171]">
                  <Command className="h-3.5 w-3.5" />
                  <span>[04 // Global Raycast Command HUD]</span>
                </div>
                <span className="rounded-md border border-white/10 bg-black/60 px-2 py-0.5 font-mono text-[10px] text-[#98a0ad]">
                  Ctrl+Alt+Space Anywhere in Windows
                </span>
              </div>

              <div className="overflow-hidden rounded-xl border border-white/15 bg-[#0c0d11] shadow-2xl">
                {/* Live Telemetry Header inside HUD */}
                <div className="flex flex-wrap items-center gap-2 border-b border-white/[0.07] bg-black/45 px-3.5 py-2.5 font-mono text-[10.5px] tnum">
                  <span className="inline-flex items-center gap-1.5 rounded-full bg-[#34d399]/10 px-2 py-0.5 text-[#34d399]">
                    <span className="h-1.5 w-1.5 rounded-full bg-[#34d399]" /> Live
                  </span>
                  <span className="rounded-md border border-white/10 bg-white/[0.04] px-2 py-0.5 text-white">
                    ↓ 14.2 MB/s · ↑ 1.9 MB/s
                  </span>
                  <span className="rounded-md border border-white/10 bg-white/[0.04] px-2 py-0.5 text-white">
                    CPU 16% · 58°C
                  </span>
                  <span className="rounded-md border border-white/10 bg-white/[0.04] px-2 py-0.5 text-white">
                    RAM 18.4 GB
                  </span>
                </div>

                {/* Search Input */}
                <div className="flex items-center gap-2.5 border-b border-white/[0.07] px-3.5 py-2.5">
                  <Search className="h-4 w-4 text-[#98a0ad]" />
                  <input
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="Try typing: trim, focus, ping, units..."
                    className="w-full bg-transparent text-xs text-white placeholder-[#98a0ad] focus:outline-none sm:text-sm"
                  />
                </div>

                {/* Commands List */}
                <div className="divide-y divide-white/[0.05] p-1.5">
                  {filtered.map((cmd) => {
                    const active = executed.id === cmd.id;
                    return (
                      <button
                        key={cmd.id}
                        type="button"
                        onClick={() => setExecuted(cmd)}
                        className={`flex w-full items-center justify-between gap-3 rounded-lg px-3 py-2 text-left transition ${
                          active ? "bg-white/[0.08]" : "hover:bg-white/[0.04]"
                        }`}
                      >
                        <div className="flex items-center gap-2.5">
                          <span
                            className="h-2 w-2 rounded-full"
                            style={{ backgroundColor: cmd.accent }}
                          />
                          <span className="text-xs font-medium text-white">{cmd.label}</span>
                          <span className="hidden rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[9.5px] text-[#98a0ad] sm:inline">
                            {cmd.category}
                          </span>
                        </div>
                        <div className="flex items-center gap-2 font-mono text-[10px] text-[#98a0ad]">
                          <span>{cmd.shortcut}</span>
                          <ArrowRight className="h-3 w-3" />
                        </div>
                      </button>
                    );
                  })}
                </div>

                {/* Action Result Strip */}
                <div className="border-t border-white/[0.08] bg-black/60 px-3.5 py-2.5 font-mono text-[11px]">
                  <div className="flex items-center gap-2 font-semibold" style={{ color: executed.accent }}>
                    <Sparkles className="h-3.5 w-3.5 shrink-0" />
                    <span>{executed.outputTitle}</span>
                  </div>
                  <div className="mt-0.5 text-[10.5px] text-[#98a0ad]">
                    {executed.outputDetail}
                  </div>
                </div>
              </div>
            </SpotlightCard>
          </div>

          {/* Native Rust vs Electron Resource Footprint */}
          <div className="flex min-w-0 flex-col justify-between gap-6 lg:col-span-5">
            <div className="space-y-3">
              <div className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-widest text-[#38bdf8]">
                <Terminal className="h-3.5 w-3.5" />
                <span>Native Resource Envelope</span>
              </div>
              <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-3xl">
                Monitoring Should Never Starve Your PC
              </h2>
              <p className="text-sm leading-relaxed text-[#98a0ad]">
                {isSimple
                  ? "Most modern desktop monitors embed an entire Chromium browser just to show a tray widget. OmniMeter is written directly for Windows so it stays out of your way while you game or work."
                  : "Many modern system utilities bundle Chromium and Node.js just to draw a tray meter. OmniMeter runs pure native Rust, Direct2D, and GPU-accelerated GPUI with zero JavaScript runtime overhead when closed to the taskbar."}
              </p>
            </div>

            <div className="space-y-4 rounded-2xl border border-white/[0.09] bg-[#111216]/90 p-5 font-mono text-xs">
              <div className="space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="flex items-center gap-2 font-semibold text-white">
                    <Cpu className="h-3.5 w-3.5 shrink-0 text-[#34d399]" />
                    OmniMeter Background Agent (`omnimeter.exe`)
                  </span>
                  <span className="text-[#34d399] tnum">23.5 MB Private</span>
                </div>
                <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.06]">
                  <div className="h-full w-[7%] rounded-full bg-[#34d399]" />
                </div>
                <div className="text-[10.5px] text-[#98a0ad]">
                  0.21% CPU · Direct2D Pill + Gaming OSD v2 + SQLite WAL + 1 Hz Probes
                </div>
              </div>

              <div className="space-y-2 border-t border-white/[0.07] pt-3">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="flex items-center gap-2 text-[#98a0ad]">
                    <MemoryStick className="h-3.5 w-3.5 shrink-0 text-[#fbbf24]" />
                    OmniMeter Studio Open (`omnimeter-studio.exe`)
                  </span>
                  <span className="text-[#fbbf24] tnum">57 MB Private (712 ms launch)</span>
                </div>
                <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.06]">
                  <div className="h-full w-[22%] rounded-full bg-[#fbbf24]" />
                </div>
              </div>

              <div className="space-y-2 border-t border-white/[0.07] pt-3">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="flex items-center gap-2 text-[#98a0ad]">
                    <Flame className="h-3.5 w-3.5 shrink-0 text-[#f87171]/75" />
                    Typical Electron / WebView Telemetry Apps
                  </span>
                  <span className="text-[#f87171]/80 tnum">320–580 MB</span>
                </div>
                <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.06]">
                  <div className="h-full w-[92%] rounded-full bg-[#f87171]/55" />
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
