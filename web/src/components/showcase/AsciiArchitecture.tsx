"use client";

import { useState } from "react";
import {
  Activity,
  BellOff,
  Cpu,
  Database,
  Gauge,
  HardDrive,
  Laptop,
  Layers,
  Lock,
  Network,
  Radio,
  Shield,
  Zap,
} from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";
import { useViewDensity } from "@/components/ViewDensityProvider";
import { BorderBeam } from "@/components/shaders/BorderBeam";
import { DitherMatrixField } from "@/components/shaders/DitherMatrixField";

type NodeId = "service" | "agent" | "studio" | "db";
type FlowRegime = "steady" | "trim" | "burst";

interface NodeSpec {
  id: NodeId;
  title: string;
  badge: string;
  accent: string;
  rgb: string;
  fx: number;
  fy: number;
  primitive: string;
  guarantee: string;
}

const NODE_SPECS: Record<NodeId, NodeSpec> = {
  service: {
    id: "service",
    title: "omnimeter-service.exe",
    badge: "OPTIONAL SYSTEM SERVICE · PRIVILEGE ISOLATED",
    accent: "#38bdf8",
    rgb: "56, 189, 248",
    fx: 0.5,
    fy: 0.16,
    primitive: "Global\\OmniMeter.Service.v5.S<sid> (4,096 flows) · \\\\.\\pipe\\OmniMeter.Control.v1",
    guarantee: "SID-isolated shared tables track WAN vs. LAN traffic cleanly with per-user access control.",
  },
  agent: {
    id: "agent",
    title: "omnimeter.exe",
    badge: "ALWAYS-ON AGENT · ~24 MB PRIVATE · 1 HZ",
    accent: "#f87171",
    rgb: "248, 113, 113",
    fx: 0.5,
    fy: 0.5,
    primitive: "1 Hz Core Collector + Direct2D Taskbar Pill & DXGI OSD v2",
    guarantee: "Seqlock crash-recovery writer keeps taskbar & Screen Time continuous even when Studio is closed.",
  },
  studio: {
    id: "studio",
    title: "omnimeter-studio.exe",
    badge: "ON-DEMAND GPUI UI · DX11 ACCELERATED",
    accent: "#fbbf24",
    rgb: "251, 191, 36",
    fx: 0.24,
    fy: 0.84,
    primitive: "Local\\OmniMeter.Bus.v15 (3,600-sample POD Ring Buffer)",
    guarantee: "Generation + monotonic head dirty-check lets Studio render up to 120 FPS with zero redundant copies.",
  },
  db: {
    id: "db",
    title: "telemetry.db (SQLite TSDB v5)",
    badge: "LOCAL TIME-SERIES STORE · WAL MODE",
    accent: "#34d399",
    rgb: "52, 211, 153",
    fx: 0.76,
    fy: 0.84,
    primitive: "21 Tables inside custom DB folder or %LOCALAPPDATA% · WAL Writer",
    guarantee: "DST-safe rollups, Windows SRUM baseline, encrypted .ombak backups (AES-256-GCM/DPAPI) & formula-safe exports.",
  },
};

const FLOW_MODES: {
  id: FlowRegime;
  label: string;
  summary: string;
  focusNode: NodeId;
}[] = [
  {
    id: "steady",
    label: "1 Hz Shared Ring",
    summary: "Agent publishes CPU/GPU/Net/Battery frames via seqlock into Local\\OmniMeter.Bus.v15 for Pill & Studio.",
    focusNode: "agent",
  },
  {
    id: "trim",
    label: "Working-Set Trim RPC",
    summary: "Control request travels over \\\\.\\pipe\\OmniMeter.Control.v1 to trim idle process working sets safely.",
    focusNode: "service",
  },
  {
    id: "burst",
    label: "ETW + SQLite WAL",
    summary: "Elevated kernel ETW L4 flow snapshots attribute WAN traffic per app and batch-commit into telemetry.db.",
    focusNode: "db",
  },
];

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
    icon: Zap,
    accent: "#fbbf24",
    tag: "SEQLOCK SHM",
    title: "Seqlock 3,600-Sample Ring Bus",
    body: "Local\\OmniMeter.Bus.v15 uses pure #[repr(C)] POD fields, writer-serialized seqlock crash recovery, and generation dirty-checks so 120 FPS readers never re-copy stale ticks.",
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
    tag: "SQLITE TSDB v5",
    title: "21-Table Local Time-Series Store",
    body: "DST-safe minute & hourly rollups, crash-safe journal replay, Windows SRUM & battery wear history, AES-256-GCM / DPAPI encrypted .ombak backups, and formula-safe exports.",
  },
  {
    icon: Radio,
    accent: "#38bdf8",
    tag: "DIRECT2D ENGINE",
    title: "Zero-Reset Taskbar Pill",
    body: "Dragging, docking, floating, or toggling chips preserves live throughput baselines and sparklines smoothly without resetting interface counters.",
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
    title: "Privacy First & Instant Pause",
    body: "Zero cloud servers. Toggle Global Privacy Pause anytime, set per-app exclusions, redact InPrivate browser titles automatically, and encrypt backups locally.",
  },
];

export function AsciiArchitecture() {
  const { isSimple } = useViewDensity();
  const [selectedNode, setSelectedNode] = useState<NodeId>("agent");
  const [flowMode, setFlowMode] = useState<FlowRegime>("steady");

  const activeNode = NODE_SPECS[selectedNode];
  const activeFlow = FLOW_MODES.find((f) => f.id === flowMode) ?? FLOW_MODES[0];

  const handleSelectFlow = (f: (typeof FLOW_MODES)[number]) => {
    setFlowMode(f.id);
    setSelectedNode(f.focusNode);
  };

  const pipeActive =
    flowMode === "trim" || flowMode === "burst" || selectedNode === "service";
  const shmActive =
    flowMode === "steady" || selectedNode === "studio" || selectedNode === "agent";
  const walActive =
    flowMode === "steady" || flowMode === "burst" || selectedNode === "db";
  const studioDbActive =
    flowMode === "burst" || selectedNode === "studio" || selectedNode === "db";

  return (
    <section
      id="architecture"
      className="border-b border-white/[0.08] bg-[#070709] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 flex flex-col justify-between gap-4 lg:flex-row lg:items-end">
          <div className="space-y-2">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#fbbf24]">
              [06 // System Architecture]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Built Like a Flight Recorder, Not an Electron Tab
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              {isSimple ? (
                <>
                  A tiny background collector keeps the taskbar meter, gaming overlay, and history
                  database running independently — so closing the main dashboard drops GPU overhead
                  to near zero without losing a second of data.
                </>
              ) : (
                <>
                  Seqlock shared memory bus (
                  <code className="font-mono text-white">Local\OmniMeter.Bus.v15</code>) decouples
                  collection from rendering so the desktop pill keeps ticking smoothly at 1 Hz even
                  when Studio is closed.
                </>
              )}
            </p>
          </div>
          <div className="font-mono text-[11px] text-[#98a0ad]">
            Click any subsystem node or packet flow to inspect
          </div>
        </div>

        {/* Interactive Animated-Beam + Ordered-Dither Schematic */}
        <div className="relative mb-8 overflow-hidden rounded-2xl border border-white/10 bg-[#06070a] p-4 sm:p-6">
          {/* Interactive Bayer 8x8 Ordered Dither Matrix Backdrop */}
          <DitherMatrixField
            focalX={activeNode.fx}
            focalY={activeNode.fy}
            accentRgb={activeNode.rgb}
            secondaryRgb="56, 189, 248"
            intensity={0.4}
            className="absolute inset-0 h-full w-full opacity-90"
          />
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_at_center,rgba(6,7,10,0.35)_0%,rgba(6,7,10,0.88)_100%)]"
          />

          <div className="relative z-10">
            {/* Diagram Header + Interactive Flow Regime Selector */}
            <div className="mb-5 flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] pb-3.5 font-mono text-[11px]">
              <span className="inline-flex items-center gap-2 text-[#cbd5e1]">
                <Gauge className="h-3.5 w-3.5 text-[#f87171]" />
                <span>IPC DATAPLANE DIAGRAM</span>
              </span>

              <div
                className="flex flex-wrap items-center gap-1 rounded-lg border border-white/10 bg-black/65 p-1"
                role="group"
                aria-label="Inspect telemetry flow mode"
              >
                {FLOW_MODES.map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => handleSelectFlow(f)}
                    className={`rounded-md px-2.5 py-1 text-[10px] transition ${
                      flowMode === f.id
                        ? "bg-white text-[#09090b] font-semibold"
                        : "text-[#98a0ad] hover:text-white"
                    }`}
                  >
                    {f.label}
                  </button>
                ))}
              </div>

              <span className="inline-flex items-center gap-1.5 text-[#34d399]">
                <HardDrive className="h-3.5 w-3.5" />
                <span>Atomic Config + SQLite WAL</span>
              </span>
            </div>

            {/* Tier 1: Optional Elevated Service */}
            <div className="mx-auto max-w-xl">
              <button
                type="button"
                onClick={() => setSelectedNode("service")}
                className={`group relative w-full rounded-xl border px-4 py-3 text-left transition ${
                  selectedNode === "service"
                    ? "border-[#38bdf8]/70 bg-[#0d1420]/95 shadow-[0_0_28px_-8px_rgba(56,189,248,0.45)]"
                    : "border-white/15 bg-[#0c0d12]/90 hover:border-[#38bdf8]/40"
                }`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Shield className="h-4 w-4 text-[#38bdf8]" />
                    <span className="font-mono text-xs font-semibold text-white sm:text-sm">
                      {NODE_SPECS.service.title}
                    </span>
                  </div>
                  <span className="rounded-full border border-[#38bdf8]/35 bg-[#38bdf8]/10 px-2 py-0.5 font-mono text-[9.5px] text-[#7dd3fc]">
                    Optional System Service
                  </span>
                </div>
                <p className="mt-1.5 font-mono text-[11px] text-[#98a0ad]">
                  Kernel ETW L4 Internet Attribution (4,096 flows) + Working-Set Trim (EmptyWorkingSet)
                </p>
              </button>
            </div>

            {/* Connector 1: Vertical Animated Trace (Service <-> Agent) */}
            <div className="relative mx-auto flex h-14 max-w-xl items-center justify-center">
              <svg
                viewBox="0 0 36 56"
                className="h-14 w-9 overflow-visible"
                aria-hidden="true"
              >
                <path
                  d="M 18 0 L 18 52"
                  stroke="rgba(255,255,255,0.12)"
                  strokeWidth="1.5"
                  fill="none"
                />
                <path
                  d="M 18 0 L 18 52"
                  stroke={pipeActive ? "#38bdf8" : "rgba(56,189,248,0.35)"}
                  strokeWidth={pipeActive ? "2" : "1.5"}
                  strokeDasharray="6 6"
                  fill="none"
                  className={flowMode === "trim" ? "omni-dash-flow-reverse" : "omni-dash-flow"}
                />
                <path
                  d="M 13 46 L 18 53 L 23 46"
                  stroke={pipeActive ? "#38bdf8" : "rgba(255,255,255,0.35)"}
                  strokeWidth="1.5"
                  fill="none"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                {pipeActive && (
                  <circle r="3" fill="#38bdf8">
                    <animateMotion
                      dur={flowMode === "trim" ? "1.1s" : "1.8s"}
                      repeatCount="indefinite"
                      path={flowMode === "trim" ? "M 18 52 L 18 2" : "M 18 2 L 18 52"}
                    />
                  </circle>
                )}
              </svg>
              <span
                className={`ml-2 rounded-md border px-2 py-0.5 font-mono text-[10px] transition ${
                  pipeActive
                    ? "border-[#38bdf8]/40 bg-[#0d1420]/95 text-[#7dd3fc]"
                    : "border-white/10 bg-[#0a0b0f]/90 text-[#98a0ad]"
                }`}
              >
                Named Pipe / ETW Snapshots
              </span>
            </div>

            {/* Tier 2: Central Background Agent Hub */}
            <div className="mx-auto max-w-2xl">
              <button
                type="button"
                onClick={() => setSelectedNode("agent")}
                className={`group relative w-full overflow-hidden rounded-xl border px-4 py-3.5 text-left transition ${
                  selectedNode === "agent"
                    ? "border-[#f87171]/70 bg-[#140e12]/95 shadow-[0_0_32px_-8px_rgba(248,113,113,0.45)]"
                    : "border-white/15 bg-[#0c0d12]/90 hover:border-[#f87171]/40"
                }`}
              >
                <BorderBeam colorFrom="#f87171" colorTo="#fbbf24" durationSecs={8} />
                <div className="relative z-10">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="relative flex h-2.5 w-2.5">
                        <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-[#f87171] opacity-60" />
                        <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-[#f87171]" />
                      </span>
                      <span className="font-mono text-xs font-semibold text-white sm:text-sm">
                        {NODE_SPECS.agent.title}
                      </span>
                      <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[9.5px] text-[#cbd5e1]">
                        ~23 MB Private
                      </span>
                    </div>
                    <span className="rounded-full border border-[#f87171]/35 bg-[#f87171]/12 px-2 py-0.5 font-mono text-[9.5px] text-[#fca5a5]">
                      Background Agent · Direct2D Engine
                    </span>
                  </div>
                  <p className="mt-1.5 font-mono text-[11px] text-[#cbd5e1]">
                    1 Hz CPU / GPU / Net / SMBIOS Battery / Screen Time Sampler{" "}
                    <span className="text-[#f87171]">-&gt;</span> Taskbar Pill &amp; DXGI OSD v2
                  </p>
                </div>
              </button>
            </div>

            {/* Connector 2 (Desktop Y-Branch Split SVG matching exact aspect ratio) */}
            <div className="relative hidden md:block">
              <svg
                viewBox="0 0 1000 84"
                className="aspect-[1000/84] w-full overflow-visible"
                aria-hidden="true"
              >
                {/* Base tracks */}
                <path
                  d="M 500 0 V 26 Q 500 38 488 38 H 242 Q 230 38 230 50 V 78"
                  stroke="rgba(255,255,255,0.12)"
                  strokeWidth="1.5"
                  fill="none"
                />
                <path
                  d="M 500 0 V 26 Q 500 38 512 38 H 758 Q 770 38 770 50 V 78"
                  stroke="rgba(255,255,255,0.12)"
                  strokeWidth="1.5"
                  fill="none"
                />

                {/* Animated Left Branch: Shared Memory Ring -> Studio */}
                <path
                  d="M 500 0 V 26 Q 500 38 488 38 H 242 Q 230 38 230 50 V 78"
                  stroke={shmActive ? "#fbbf24" : "rgba(251,191,36,0.3)"}
                  strokeWidth={shmActive ? "2" : "1.5"}
                  strokeDasharray="6 6"
                  fill="none"
                  className="omni-dash-flow"
                />
                <path
                  d="M 225 72 L 230 80 L 235 72"
                  stroke={shmActive ? "#fbbf24" : "rgba(255,255,255,0.3)"}
                  strokeWidth="1.75"
                  fill="none"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                {shmActive && (
                  <circle r="3.5" fill="#fbbf24">
                    <animateMotion
                      dur="1.7s"
                      repeatCount="indefinite"
                      path="M 500 2 V 26 Q 500 38 488 38 H 242 Q 230 38 230 50 V 78"
                    />
                  </circle>
                )}

                {/* Animated Right Branch: Batched WAL Write -> telemetry.db */}
                <path
                  d="M 500 0 V 26 Q 500 38 512 38 H 758 Q 770 38 770 50 V 78"
                  stroke={walActive ? "#34d399" : "rgba(52,211,153,0.3)"}
                  strokeWidth={walActive ? "2" : "1.5"}
                  strokeDasharray="6 6"
                  fill="none"
                  className="omni-dash-flow"
                />
                <path
                  d="M 765 72 L 770 80 L 775 72"
                  stroke={walActive ? "#34d399" : "rgba(255,255,255,0.3)"}
                  strokeWidth="1.75"
                  fill="none"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                {walActive && (
                  <circle r="3.5" fill="#34d399">
                    <animateMotion
                      dur={flowMode === "burst" ? "1.15s" : "2.1s"}
                      repeatCount="indefinite"
                      path="M 500 2 V 26 Q 500 38 512 38 H 758 Q 770 38 770 50 V 78"
                    />
                  </circle>
                )}
              </svg>

              {/* Floating transport labels aligned strictly over branch shoulders */}
              <div className="pointer-events-none absolute inset-x-0 top-[20%] flex justify-between px-[8%] lg:px-[14%]">
                <span
                  className={`rounded-md border px-2 py-0.5 font-mono text-[10px] transition ${
                    shmActive
                      ? "border-[#fbbf24]/45 bg-[#12100a]/95 text-[#fde68a]"
                      : "border-white/10 bg-[#0a0b0f]/95 text-[#98a0ad]"
                  }`}
                >
                  {isSimple ? "Live Memory Feed (Zero Lag)" : "Local\\OmniMeter.Bus.v15 (Seqlock Ring)"}
                </span>
                <span
                  className={`rounded-md border px-2 py-0.5 font-mono text-[10px] transition ${
                    walActive
                      ? "border-[#34d399]/45 bg-[#08130f]/95 text-[#6ee7b7]"
                      : "border-white/10 bg-[#0a0b0f]/95 text-[#98a0ad]"
                  }`}
                >
                  Batched SQLite WAL Write
                </span>
              </div>
            </div>

            {/* Mobile compact connector labels */}
            <div className="my-3 flex flex-wrap items-center justify-center gap-2 font-mono text-[10px] md:hidden">
              <span className="rounded-md border border-[#fbbf24]/35 bg-black/75 px-2 py-0.5 text-[#fde68a]">
                ↓ Shared Mem Ring
              </span>
              <span className="rounded-md border border-[#34d399]/35 bg-black/75 px-2 py-0.5 text-[#6ee7b7]">
                ↓ Batched WAL Write
              </span>
            </div>

            {/* Tier 3: Bottom Dual Consumers + Bidirectional Bridge */}
            <div className="grid items-stretch gap-3 md:grid-cols-[1fr_auto_1fr] md:items-center md:gap-0">
              {/* Bottom-Left: GPUI Studio */}
              <button
                type="button"
                onClick={() => setSelectedNode("studio")}
                className={`group relative h-full min-w-0 rounded-xl border px-4 py-3.5 text-left transition ${
                  selectedNode === "studio"
                    ? "border-[#fbbf24]/70 bg-[#151209]/95 shadow-[0_0_28px_-8px_rgba(251,191,36,0.42)]"
                    : "border-white/15 bg-[#0c0d12]/90 hover:border-[#fbbf24]/40"
                }`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Activity className="h-4 w-4 text-[#fbbf24]" />
                    <span className="font-mono text-xs font-semibold text-white sm:text-sm">
                      {NODE_SPECS.studio.title}
                    </span>
                  </div>
                  <span className="rounded-full border border-[#fbbf24]/35 bg-[#fbbf24]/10 px-2 py-0.5 font-mono text-[9.5px] text-[#fde68a]">
                    GPUI / DX11
                  </span>
                </div>
                <p className="mt-1.5 font-mono text-[11px] text-[#98a0ad]">
                  120 FPS Hardware UI · Ctrl+K HUD · On-Demand Reader
                </p>
              </button>

              {/* Center Horizontal Bidirectional Bridge (md+) */}
              <div className="hidden flex-col items-center justify-center px-1 md:flex">
                <span className="mb-1 font-mono text-[9.5px] text-[#98a0ad]">
                  History · Exports
                </span>
                <svg
                  viewBox="0 0 96 28"
                  className="h-7 w-24 overflow-visible"
                  aria-hidden="true"
                >
                  {/* Top path: Studio -> DB */}
                  <path
                    d="M 4 8 H 92"
                    stroke={studioDbActive ? "#fbbf24" : "rgba(255,255,255,0.2)"}
                    strokeWidth="1.5"
                    strokeDasharray="5 5"
                    className="omni-dash-flow"
                  />
                  <path
                    d="M 87 4 L 93 8 L 87 12"
                    stroke={studioDbActive ? "#fbbf24" : "rgba(255,255,255,0.35)"}
                    strokeWidth="1.5"
                    fill="none"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                  {/* Bottom path: DB -> Studio */}
                  <path
                    d="M 4 20 H 92"
                    stroke={studioDbActive ? "#34d399" : "rgba(255,255,255,0.2)"}
                    strokeWidth="1.5"
                    strokeDasharray="5 5"
                    className="omni-dash-flow-reverse"
                  />
                  <path
                    d="M 9 16 L 3 20 L 9 24"
                    stroke={studioDbActive ? "#34d399" : "rgba(255,255,255,0.35)"}
                    strokeWidth="1.5"
                    fill="none"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                  {studioDbActive && (
                    <>
                      <circle r="2.7" fill="#fbbf24">
                        <animateMotion
                          dur="1.6s"
                          repeatCount="indefinite"
                          path="M 6 8 L 90 8"
                        />
                      </circle>
                      <circle r="2.7" fill="#34d399">
                        <animateMotion
                          dur="1.6s"
                          repeatCount="indefinite"
                          path="M 90 20 L 6 20"
                        />
                      </circle>
                    </>
                  )}
                </svg>
              </div>

              {/* Bottom-Right: SQLite TSDB */}
              <button
                type="button"
                onClick={() => setSelectedNode("db")}
                className={`group relative h-full min-w-0 rounded-xl border px-4 py-3.5 text-left transition ${
                  selectedNode === "db"
                    ? "border-[#34d399]/70 bg-[#081510]/95 shadow-[0_0_28px_-8px_rgba(52,211,153,0.42)]"
                    : "border-white/15 bg-[#0c0d12]/90 hover:border-[#34d399]/40"
                }`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Database className="h-4 w-4 text-[#34d399]" />
                    <span className="font-mono text-xs font-semibold text-white sm:text-sm">
                      telemetry.db
                    </span>
                  </div>
                  <span className="rounded-full border border-[#34d399]/35 bg-[#34d399]/10 px-2 py-0.5 font-mono text-[9.5px] text-[#6ee7b7]">
                    SQLite TSDB · WAL
                  </span>
                </div>
                <p className="mt-1.5 font-mono text-[11px] text-[#98a0ad]">
                  21 Tables (v5) · DST Rollups · Encrypted .ombak · Formula-Safe Export
                </p>
              </button>
            </div>

            {/* Interactive Contract Inspector Strip */}
            <div className="mt-5 grid gap-3 rounded-xl border border-white/[0.08] bg-black/70 p-3.5 font-mono text-[11px] lg:grid-cols-12 lg:items-center">
              <div className="flex min-w-0 items-center gap-2 lg:col-span-4">
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full"
                  style={{ backgroundColor: activeNode.accent }}
                />
                <div className="min-w-0">
                  <div className="truncate font-semibold text-white">{activeNode.title}</div>
                  <div className="truncate text-[10px]" style={{ color: activeNode.accent }}>
                    {activeNode.badge}
                  </div>
                </div>
              </div>

              <div className="min-w-0 border-white/[0.07] text-[#cbd5e1] lg:col-span-4 lg:border-l lg:pl-3">
                <div className="text-[9.5px] uppercase tracking-wider text-[#98a0ad]">
                  Transport / Storage Contract
                </div>
                <div className="mt-0.5 truncate text-[10.5px] text-white">
                  {activeNode.primitive}
                </div>
              </div>

              <div className="min-w-0 border-white/[0.07] text-[#98a0ad] lg:col-span-4 lg:border-l lg:pl-3">
                <div className="text-[9.5px] uppercase tracking-wider text-[#34d399]">
                  {activeFlow.label}
                </div>
                <div className="mt-0.5 text-[10.5px] leading-snug text-[#cbd5e1]">
                  {selectedNode === activeFlow.focusNode
                    ? activeNode.guarantee
                    : activeFlow.summary}
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Balanced 3x3 Architecture Capabilities Grid */}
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
