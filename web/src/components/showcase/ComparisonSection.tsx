"use client";

import Image from "next/image";
import { ArrowUpRight, Check, Cpu, Gauge, HardDrive, ShieldCheck } from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";
import { useViewDensity } from "@/components/ViewDensityProvider";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

const HOST_METRICS = [
  {
    label: "Background Private RAM",
    value: "23.79 MB",
    sub: "56.26 MB WS · peak 26.74 MB",
    accent: "#34d399",
    icon: Cpu,
  },
  {
    label: "Idle Agent CPU",
    value: "0.19%",
    sub: "12s sample across 12 threads",
    accent: "#38bdf8",
    icon: Gauge,
  },
  {
    label: "Studio Cold Open",
    value: "534 ms",
    sub: "52.64 MB private · 10 ms tab switch",
    accent: "#fbbf24",
    icon: ShieldCheck,
  },
  {
    label: "Windows x64 Packages",
    value: "17.67 MB",
    sub: "Setup .exe · 22.92 MB Portable ZIP",
    accent: "#f87171",
    icon: HardDrive,
  },
];

const COMPARISON_ROWS: {
  feature: string;
  omni: string;
  trafficMonitor: string;
  glassWire: string;
  taskMgr: string;
}[] = [
  {
    feature: "Runtime & UI Stack",
    omni: "Rust + Direct2D + DX11 GPUI",
    trafficMonitor: "C++ / MFC / GDI+",
    glassWire: "Native UI + WFP service",
    taskMgr: "OS WinUI / Win32",
  },
  {
    feature: "Installer / Portable Package",
    omni: "17.67 MB setup · 22.92 MB ZIP",
    trafficMonitor: "~1.4 – 2 MB portable ZIP",
    glassWire: "~115 – 120 MB setup",
    taskMgr: "Built into Windows",
  },
  {
    feature: "Taskbar Pill + Hover Flyout + Live Tray",
    omni: "12 themes, Separate chips, Flyout & Tray bars",
    trafficMonitor: "Skinable taskbar / float widget",
    glassWire: "Mini graph viewer widget",
    taskMgr: "Tray tooltip only",
  },
  {
    feature: "Kernel ETW Per-App WAN vs. LAN Split",
    omni: "Yes (RFC1918 + CGNAT + CIDR)",
    trafficMonitor: "Interface byte totals only",
    glassWire: "WFP host log (24h Free limit)",
    taskMgr: "Live rate only (no history)",
  },
  {
    feature: "Hookless 1% / 0.1% Low Gaming OSD",
    omni: "Yes (WS_EX_TRANSPARENT DXGI)",
    trafficMonitor: "No FPS / frametime overlay",
    glassWire: "No",
    taskMgr: "Separate Xbox Game Bar",
  },
  {
    feature: "PC Screen Time & Local SQLite WAL",
    omni: "21 tables · Focused/Split/Bg · SRUM · .ombak",
    trafficMonitor: "Basic daily net history",
    glassWire: "Paid tier for >24h history",
    taskMgr: "Session app history tab",
  },
  {
    feature: "License & Cloud Policy",
    omni: "MIT Open Source · 100% Local",
    trafficMonitor: "MIT Open Source · Local",
    glassWire: "Freemium Proprietary",
    taskMgr: "Windows Component",
  },
];

export function ComparisonSection() {
  const { isSimple } = useViewDensity();

  return (
    <section
      id="benchmarks"
      className="border-b border-white/[0.08] bg-[#070709] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 flex flex-col justify-between gap-4 sm:flex-row sm:items-end">
          <div className="space-y-2">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#34d399]">
              [07 // Measured Footprint &amp; Ecosystem Comparison]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Verified Host Footprint. Honest Tradeoffs.
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              {isSimple
                ? `Measured directly on Windows 11 x64 (${LATEST_RELEASE.tag}) — see how OmniMeter compares against lightweight tray widgets, firewall suites, and Task Manager.`
                : `Measured directly on Windows 11 (Ryzen 5 5600H, 12 threads, ${LATEST_RELEASE.tag}) via scripts/benchmark.ps1 alongside published competitor specifications.`}
            </p>
          </div>
          <a
            href={`${SITE_META.githubUrl}/blob/main/docs/BENCHMARKS.md`}
            target="_blank"
            rel="noreferrer"
            className="inline-flex w-fit items-center gap-1.5 rounded-lg border border-white/15 bg-[#111216] px-3 py-1.5 font-mono text-xs text-white transition hover:border-white/30 hover:bg-white/[0.06]"
          >
            <span>Inspect Raw Host Logs</span>
            <ArrowUpRight className="h-3.5 w-3.5 text-[#34d399]" />
          </a>
        </div>

        {/* Measured Host KPI Strip */}
        <div className="mb-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {HOST_METRICS.map((m) => {
            const Icon = m.icon;
            return (
              <SpotlightCard
                key={m.label}
                className="p-5"
                spotlightColor={`${m.accent}20`}
              >
                <div className="flex items-center justify-between gap-2 font-mono text-[10.5px] uppercase tracking-wider text-[#98a0ad]">
                  <span>{m.label}</span>
                  <Icon className="h-3.5 w-3.5 shrink-0" style={{ color: m.accent }} />
                </div>
                <div className="mt-2 font-mono text-2xl font-semibold text-white tnum">
                  {m.value}
                </div>
                <div className="mt-1 font-mono text-[11px] text-[#98a0ad] tnum">{m.sub}</div>
              </SpotlightCard>
            );
          })}
        </div>

        {/* Factual Capability Matrix */}
        <SpotlightCard className="mb-8 overflow-hidden p-0" spotlightColor="rgba(56, 189, 248, 0.12)">
          <div className="overflow-x-auto">
            <table className="w-full min-w-[720px] border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-white/[0.08] bg-[#111216] font-mono text-[10.5px] uppercase tracking-wider text-[#98a0ad]">
                  <th className="px-4 py-3.5 font-medium">Dimension</th>
                  <th className="px-4 py-3.5 font-semibold text-[#f87171]">
                    OmniMeter {LATEST_RELEASE.tag}
                  </th>
                  <th className="px-4 py-3.5 font-medium">TrafficMonitor</th>
                  <th className="px-4 py-3.5 font-medium">GlassWire</th>
                  <th className="px-4 py-3.5 font-medium">Task Manager</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.06]">
                {COMPARISON_ROWS.map((row) => (
                  <tr key={row.feature} className="transition hover:bg-white/[0.02]">
                    <td className="px-4 py-3 font-medium text-white">{row.feature}</td>
                    <td className="px-4 py-3 font-mono text-[11px] text-[#6ee7b7]">
                      <span className="inline-flex items-center gap-1.5">
                        <Check className="h-3.5 w-3.5 shrink-0 text-[#34d399]" />
                        <span>{row.omni}</span>
                      </span>
                    </td>
                    <td className="px-4 py-3 text-[#b2bac6]">{row.trafficMonitor}</td>
                    <td className="px-4 py-3 text-[#b2bac6]">{row.glassWire}</td>
                    <td className="px-4 py-3 text-[#98a0ad]">{row.taskMgr}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </SpotlightCard>

        {/* New v2.5.0 Highlight Cards: Hover Flyout + Day-1 Simple Onboarding */}
        <div className="grid gap-4 lg:grid-cols-2">
          <SpotlightCard className="p-5 sm:p-6" spotlightColor="rgba(251, 191, 36, 0.14)">
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-1.5">
                <div className="font-mono text-[10.5px] uppercase tracking-wider text-[#fbbf24]">
                  Direct2D Hover Summary Flyout + Tray Meters
                </div>
                <h3 className="text-lg font-semibold text-white">
                  Context on Hover Without Opening Studio
                </h3>
                <p className="text-xs leading-relaxed text-[#98a0ad]">
                  Hover any Docked or Floating Pill for the active window, top WAN consumer, CPU/GPU
                  thermals, DNS RTT &amp; Focus timer — or flip the system-tray icon to live{" "}
                  <code className="font-mono text-white">CPU Load</code> /{" "}
                  <code className="font-mono text-white">Network Bars</code>.
                </p>
              </div>
              <div className="flex items-center justify-center rounded-xl border border-white/[0.08] bg-[#0a0b0e] p-4">
                <Image
                  src="/images/pill-hover-flyout.png"
                  alt="OmniMeter Direct2D Hover Summary Flyout showing Brave, CPU/GPU/RAM and Focus timer"
                  width={648}
                  height={236}
                  className="h-auto max-h-40 w-auto rounded-lg object-contain"
                />
              </div>
            </div>
          </SpotlightCard>

          <SpotlightCard className="p-5 sm:p-6" spotlightColor="rgba(52, 211, 153, 0.14)">
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-1.5">
                <div className="font-mono text-[10.5px] uppercase tracking-wider text-[#34d399]">
                  Simple Day-1 Experience · Windows SRUM Backfill
                </div>
                <h3 className="text-lg font-semibold text-white">
                  Zero Clutter on Day 1, Historical Continuity in One Click
                </h3>
                <p className="text-xs leading-relaxed text-[#98a0ad]">
                  Clean installs launch into calm <strong className="text-white">Simple</strong>{" "}
                  mode and invite importing pre-install Windows SRUM totals cleanly separated from
                  live ETW counters.
                </p>
              </div>
              <div className="overflow-hidden rounded-xl border border-white/[0.08] bg-[#0a0b0e]">
                <Image
                  src="/images/simple-day1-srum.png"
                  alt="OmniMeter Simple Mode Day-1 OS SRUM onboarding card on Usage History"
                  width={1242}
                  height={821}
                  className="h-44 w-full object-cover object-bottom"
                />
              </div>
            </div>
          </SpotlightCard>
        </div>
      </div>
    </section>
  );
}
