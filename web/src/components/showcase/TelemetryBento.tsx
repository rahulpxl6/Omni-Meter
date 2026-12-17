"use client";

import { useState } from "react";
import {
  Activity,
  BellOff,
  CheckCircle2,
  Cpu,
  Database,
  Laptop,
  MemoryStick,
  Monitor,
  Network,
  Shield,
  Sliders,
  Sparkles,
  Wifi,
} from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";
import { useViewDensity } from "@/components/ViewDensityProvider";

export function TelemetryBento() {
  const { isSimple } = useViewDensity();
  const [trimmed, setTrimmed] = useState(false);
  const [chassisMode, setChassisMode] = useState<"desktop" | "laptop">("desktop");
  const [wanIsolated, setWanIsolated] = useState(true);

  const standbyGb = trimmed ? 0.6 : 4.9;
  const freeGb = trimmed ? 12.1 : 7.8;

  return (
    <section
      id="capabilities"
      className="border-b border-white/[0.08] bg-[#09090b] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 flex flex-col justify-between gap-4 sm:flex-row sm:items-end">
          <div className="space-y-2">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#fbbf24]">
              [03 // System Superpowers &amp; Bento Matrix]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Beyond Basic Graphs: Built for Real Windows Workloads
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              {isSimple
                ? "Try key features directly: reclaim standby memory, switch between desktop towers and laptops, separate internet from local LAN transfers, and keep private backups."
                : "Interactive subsystem previews from across OmniMeter Studio — working-set trim, SMBIOS chassis adaptation, session-isolated ETW routing, 1% Low FPS OSD v2, and encrypted backups."}
            </p>
          </div>
          <div className="font-mono text-[11px] text-[#98a0ad]">
            Hover &amp; click interactive cards
          </div>
        </div>

        <div className="grid gap-4 md:grid-cols-6">
          {/* Card 1: Memory Composition & Standby Trim (Interactive) */}
          <SpotlightCard
            className="min-w-0 md:col-span-3 p-5 sm:p-6"
            spotlightColor="rgba(56, 189, 248, 0.16)"
          >
            <div className="flex h-full flex-col justify-between gap-5">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="space-y-1.5">
                  <div className="inline-flex items-center gap-2 font-mono text-[10.5px] text-[#38bdf8]">
                    <MemoryStick className="h-3.5 w-3.5" />
                    <span>MEMORY COMPOSITION + WORKING-SET TRIM</span>
                  </div>
                  <h3 className="text-lg font-semibold text-white">
                    Trim Idle Process Working Sets in One Click
                  </h3>
                  <p className="text-xs leading-relaxed text-[#98a0ad]">
                    Separates Active Working Set from OS Standby cache and Commit Charge — run{" "}
                    <code className="font-mono text-white">Trim Working Sets</code> via{" "}
                    <code className="font-mono text-white">EmptyWorkingSet</code> without closing active apps.
                  </p>
                </div>

                <button
                  type="button"
                  onClick={() => setTrimmed((v) => !v)}
                  className={`shrink-0 rounded-lg border px-3 py-1.5 font-mono text-[11px] font-medium transition ${
                    trimmed
                      ? "border-[#34d399]/50 bg-[#34d399]/15 text-[#34d399]"
                      : "border-[#38bdf8]/40 bg-[#38bdf8]/15 text-white hover:bg-[#38bdf8]/25"
                  }`}
                >
                  {trimmed ? "Trimmed 4.3 GB" : "Trim Working Sets"}
                </button>
              </div>

              <div className="space-y-3 rounded-xl border border-white/[0.08] bg-black/55 p-3.5 font-mono text-[10.5px] sm:p-4 sm:text-[11px]">
                <div className="flex flex-wrap items-center justify-between gap-1 text-[#98a0ad]">
                  <span>32.0 GB DDR5-6000</span>
                  <span className="text-white tnum">
                    Active 19.3 GB · Standby {standbyGb.toFixed(1)} GB · Free {freeGb.toFixed(1)} GB
                  </span>
                </div>
                <div className="flex h-2.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
                  <div
                    className="h-full bg-[#38bdf8] transition-all duration-500"
                    style={{ width: "60%" }}
                    title="Active Working Set"
                  />
                  <div
                    className="h-full bg-[#fbbf24] transition-all duration-500"
                    style={{ width: trimmed ? "4%" : "16%" }}
                    title="Standby Cache"
                  />
                  <div
                    className="h-full bg-[#34d399]/70 transition-all duration-500"
                    style={{ width: trimmed ? "36%" : "24%" }}
                    title="Free RAM"
                  />
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2 text-[10px] text-[#98a0ad]">
                  <span className="inline-flex items-center gap-1.5">
                    <span className="h-2 w-2 rounded-full bg-[#38bdf8]" /> Active Working Set
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <span className="h-2 w-2 rounded-full bg-[#fbbf24]" /> Trimmable Standby Cache
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <span className="h-2 w-2 rounded-full bg-[#34d399]" /> Immediately Free
                  </span>
                </div>
              </div>
            </div>
          </SpotlightCard>

          {/* Card 2: SMBIOS Desktop vs Laptop Adaptation */}
          <SpotlightCard
            className="min-w-0 md:col-span-3 p-5 sm:p-6"
            spotlightColor="rgba(52, 211, 153, 0.16)"
          >
            <div className="flex h-full flex-col justify-between gap-5">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="space-y-1.5">
                  <div className="inline-flex items-center gap-2 font-mono text-[10.5px] text-[#34d399]">
                    <Cpu className="h-3.5 w-3.5" />
                    <span>SMBIOS TYPE 3 CHASSIS INTELLIGENCE</span>
                  </div>
                  <h3 className="text-lg font-semibold text-white">
                    Adapts Automatically to Desktops &amp; Laptops
                  </h3>
                  <p className="text-xs leading-relaxed text-[#98a0ad]">
                    Reads SMBIOS Type 3 enclosure + ACPI power status. Battery-less towers show
                    Direct AC &amp; RAPL watts; laptops show full BMS wear &amp; cycle longevity.
                  </p>
                </div>

                <div className="inline-flex rounded-lg border border-white/10 bg-black/50 p-0.5 font-mono text-[10px]">
                  <button
                    type="button"
                    onClick={() => setChassisMode("desktop")}
                    className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 transition ${
                      chassisMode === "desktop"
                        ? "bg-[#34d399]/20 text-[#34d399]"
                        : "text-[#98a0ad] hover:text-white"
                    }`}
                  >
                    <Monitor className="h-3 w-3" /> Desktop
                  </button>
                  <button
                    type="button"
                    onClick={() => setChassisMode("laptop")}
                    className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 transition ${
                      chassisMode === "laptop"
                        ? "bg-[#fbbf24]/20 text-[#fbbf24]"
                        : "text-[#98a0ad] hover:text-white"
                    }`}
                  >
                    <Laptop className="h-3 w-3" /> Laptop
                  </button>
                </div>
              </div>

              {chassisMode === "desktop" ? (
                <div className="grid grid-cols-2 gap-2.5 rounded-xl border border-white/[0.08] bg-black/55 p-4 font-mono text-xs">
                  <div>
                    <div className="text-[10px] text-[#98a0ad]">POWER &amp; CHASSIS</div>
                    <div className="mt-0.5 font-semibold text-[#34d399]">Direct AC</div>
                    <div className="text-[10px] text-[#98a0ad]">Desktop Tower · Balanced</div>
                  </div>
                  <div>
                    <div className="text-[10px] text-[#98a0ad]">PACKAGE POWER (AC)</div>
                    <div className="mt-0.5 font-semibold text-white tnum">58.4 W</div>
                    <div className="text-[10px] text-[#98a0ad]">PawnIO MSR · Up 4d 11h</div>
                  </div>
                </div>
              ) : (
                <div className="grid grid-cols-2 gap-2.5 rounded-xl border border-white/[0.08] bg-black/55 p-4 font-mono text-xs">
                  <div>
                    <div className="text-[10px] text-[#98a0ad]">BATTERY HEALTH</div>
                    <div className="mt-0.5 font-semibold text-[#fbbf24] tnum">88.4%</div>
                    <div className="text-[10px] text-[#98a0ad]">64.5 / 73.0 Wh · 142 cycles</div>
                  </div>
                  <div>
                    <div className="text-[10px] text-[#98a0ad]">BMS LONGEVITY</div>
                    <div className="mt-0.5 font-semibold text-[#34d399] tnum">80% Cap</div>
                    <div className="text-[10px] text-[#98a0ad]">OEM Care Active · +0.0 W</div>
                  </div>
                </div>
              )}
            </div>
          </SpotlightCard>

          {/* Card 3: ETW WAN vs LAN Packet Attribution */}
          <SpotlightCard
            className="min-w-0 md:col-span-2 p-5"
            spotlightColor="rgba(248, 113, 113, 0.16)"
          >
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 font-mono text-[10px] text-[#f87171]">
                    <Network className="h-3.5 w-3.5" /> KERNEL ETW SERVICE
                  </span>
                  <button
                    type="button"
                    onClick={() => setWanIsolated((v) => !v)}
                    className="rounded border border-white/10 bg-black/60 px-2 py-0.5 font-mono text-[10px] text-white hover:border-white/25"
                  >
                    {wanIsolated ? "WAN Only" : "WAN + LAN"}
                  </button>
                </div>
                <h3 className="text-base font-semibold text-white">
                  Per-App Internet Attribution
                </h3>
                <p className="text-xs leading-relaxed text-[#98a0ad]">
                  Separates external internet traffic per `.exe` from localhost servers, Docker, and
                  NAS SMB shares.
                </p>
              </div>
              <div className="space-y-1.5 rounded-xl border border-white/[0.07] bg-black/50 p-3 font-mono text-[11px] tnum">
                <div className="flex items-center justify-between text-white">
                  <span>brave.exe (YouTube)</span>
                  <span className="text-[#f87171]">↓ 18.4 MB/s</span>
                </div>
                <div className="flex items-center justify-between text-white">
                  <span>steam.exe (CDN)</span>
                  <span className="text-[#38bdf8]">↓ 31.2 MB/s</span>
                </div>
                <div
                  className={`flex items-center justify-between ${
                    wanIsolated ? "text-white/35 line-through" : "text-[#fbbf24]"
                  }`}
                >
                  <span>127.0.0.1 / SMB LAN</span>
                  <span>{wanIsolated ? "Filtered" : "240 MB/s"}</span>
                </div>
              </div>
            </div>
          </SpotlightCard>

          {/* Card 4: Network & Ping Diagnostics */}
          <SpotlightCard
            className="min-w-0 md:col-span-2 p-5"
            spotlightColor="rgba(56, 189, 248, 0.14)"
          >
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-2">
                <span className="inline-flex items-center gap-1.5 font-mono text-[10px] text-[#38bdf8]">
                  <Wifi className="h-3.5 w-3.5" /> DUAL PROBE + SOCKETS
                </span>
                <h3 className="text-base font-semibold text-white">
                  Router Gateway vs. ISP Latency
                </h3>
                <p className="text-xs leading-relaxed text-[#98a0ad]">
                  Pings your local router and upstream target side-by-side with Wi-Fi PHY specs,
                  Traceroute, DNS timing, and TCP/UDP socket filters.
                </p>
              </div>
              <div className="grid grid-cols-2 gap-2 rounded-xl border border-white/[0.07] bg-black/50 p-3 font-mono text-[11px] tnum">
                <div>
                  <div className="text-[9.5px] text-[#98a0ad]">GATEWAY (Wi-Fi 6)</div>
                  <div className="font-semibold text-[#34d399]">2 ms · -51 dBm</div>
                </div>
                <div>
                  <div className="text-[9.5px] text-[#98a0ad]">INTERNET RTT</div>
                  <div className="font-semibold text-white">13 ms · 0% loss</div>
                </div>
              </div>
            </div>
          </SpotlightCard>

          {/* Card 5: Quiet Defaults, Clock Format & SQLite */}
          <SpotlightCard
            className="min-w-0 md:col-span-2 p-5"
            spotlightColor="rgba(251, 191, 36, 0.14)"
          >
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-2">
                <span className="inline-flex items-center gap-1.5 font-mono text-[10px] text-[#fbbf24]">
                  <BellOff className="h-3.5 w-3.5" /> QUIET + CUSTOMIZABLE
                </span>
                <h3 className="text-base font-semibold text-white">
                  Zero Unsolicited Popups &amp; Global Units
                </h3>
                <p className="text-xs leading-relaxed text-[#98a0ad]">
                  Fresh installs keep all toast alerts muted until you opt in. Switch `12h` / `24h`,
                  `GB` vs. `GiB`, and `KB/s` vs. `Mbps` everywhere at once.
                </p>
              </div>
              <div className="flex flex-wrap gap-1.5 font-mono text-[10px] text-[#d1d5db]">
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <Database className="h-3 w-3 text-[#34d399]" /> 21-Table SQLite WAL (v5)
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <Sliders className="h-3 w-3 text-[#38bdf8]" /> F1 Tour &amp; Ctrl+F Prefs
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <Shield className="h-3 w-3 text-[#f87171]" /> Encrypted .ombak &amp; Pause
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <Sparkles className="h-3 w-3 text-[#fbbf24]" /> OSD v2 · 1% Low FPS
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <CheckCircle2 className="h-3 w-3 text-[#34d399]" /> Zero Cloud
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-black/50 px-2 py-1">
                  <Activity className="h-3 w-3 text-[#38bdf8]" /> Range A vs B Compare
                </span>
              </div>
            </div>
          </SpotlightCard>
        </div>
      </div>
    </section>
  );
}
