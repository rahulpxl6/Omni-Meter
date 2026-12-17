"use client";

import Image from "next/image";
import Link from "next/link";
import { useEffect, useState } from "react";
import { ArrowDownToLine, ArrowUpRight, BookOpen, Check, Copy, Cpu, Monitor, Play, Sparkles } from "lucide-react";
import { LATEST_RELEASE } from "@/data/release";
import { useViewDensity } from "@/components/ViewDensityProvider";
import { BorderBeam } from "@/components/shaders/BorderBeam";
import { ScrambleText } from "@/components/shaders/ScrambleText";
import { ThermalDitherCanvas } from "@/components/shaders/ThermalDitherCanvas";

export function HeroSection() {
  const { isSimple } = useViewDensity();
  const [copiedCmd, setCopiedCmd] = useState(false);
  const [stageMode, setStageMode] = useState<"demo" | "static">("demo");
  const [pulse, setPulse] = useState({
    down: "14.8",
    up: "2.4",
    cpu: 19,
    ram: 44,
    ping: 14,
    history: [7.2, 9.4, 8.1, 12.6, 10.4, 15.8, 13.2, 11.9, 16.4, 14.2, 12.8, 14.8],
  });

  useEffect(() => {
    const timer = window.setInterval(() => {
      const now = Date.now() / 1000;
      const dn = Number((11.2 + Math.sin(now * 1.1) * 5.6 + Math.cos(now * 2.3) * 1.8).toFixed(1));
      setPulse((prev) => ({
        down: dn.toFixed(1),
        up: (1.8 + Math.cos(now * 0.9) * 0.9).toFixed(1),
        cpu: Math.round(16 + Math.sin(now * 0.8) * 6),
        ram: Math.round(42 + Math.cos(now * 0.4) * 3),
        ping: Math.round(13 + Math.sin(now * 1.5) * 2),
        history: [...prev.history.slice(-15), dn],
      }));
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

  const verifyCmd = `Get-FileHash .\\${LATEST_RELEASE.installerName} -Algorithm SHA256`;

  const copyVerify = () => {
    navigator.clipboard?.writeText(verifyCmd);
    setCopiedCmd(true);
    window.setTimeout(() => setCopiedCmd(false), 1800);
  };

  return (
    <section className="relative overflow-hidden border-b border-white/[0.08] bg-hairline-grid">
      {/* Real-time GPU-friendly thermal contour ribbon backdrop */}
      <ThermalDitherCanvas
        mode="paper"
        className="absolute inset-0 h-full w-full opacity-95"
      />
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 bg-gradient-to-b from-[#09090b]/45 via-[#09090b]/35 to-[#09090b]"
      />

      <div className="relative z-10 mx-auto max-w-7xl px-4 pb-16 pt-12 sm:px-6 lg:pb-24 lg:pt-16">
        {/* Top instrument bar: Build Spec + Interactive Shader Selector */}
        <div className="mb-8 flex flex-wrap items-center justify-between gap-3">
          <div className="flex max-w-full flex-wrap items-center gap-2">
            <div className="inline-flex max-w-full items-center gap-2 rounded-xl border border-white/10 bg-[#111216]/90 px-2.5 py-1 font-mono text-[10px] leading-snug text-[#98a0ad] sm:rounded-full sm:px-3 sm:text-[11px]">
              <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#34d399]" />
              <span>
                {isSimple
                  ? "NATIVE WINDOWS 11 / 10 UTILITY · TASKBAR + DASHBOARD"
                  : "RUST + GPUI + DIRECT2D + ETW KERNEL · WINDOWS 11 / 10 x64"}
              </span>
            </div>
            <Link
              href="/changelog"
              className="inline-flex items-center gap-1 rounded-full border border-[#f87171]/30 bg-[#f87171]/10 px-2.5 py-1 font-mono text-[10px] font-medium text-[#fca5a5] transition hover:border-[#f87171]/55 hover:bg-[#f87171]/15"
            >
              <span>{LATEST_RELEASE.tag}</span>
              <ArrowUpRight className="h-3 w-3" />
            </Link>
          </div>

          <div className="inline-flex max-w-full items-center gap-1 rounded-full border border-white/10 bg-[#111216]/95 p-1 backdrop-blur-md">
            <span className="hidden items-center gap-1 px-2 font-mono text-[10px] text-[#98a0ad] sm:inline-flex">
              <Sparkles className="h-3 w-3 text-[#f87171]" />
              SHADER
            </span>
            <span className="whitespace-nowrap rounded-full bg-white px-2.5 py-1 font-mono text-[9.5px] font-semibold text-[#09090b] sm:text-[10px]">
              THERMAL CONTOUR
            </span>
          </div>
        </div>

        <div className="grid items-center gap-8 lg:grid-cols-12 lg:gap-10">
          {/* Editorial left column */}
          <div className="min-w-0 w-full space-y-5 sm:space-y-6 lg:col-span-6">
            <h1 className="text-[2rem] leading-[1.1] font-semibold tracking-tight text-white sm:text-5xl lg:text-[3.4rem] lg:leading-[1.06]">
              Windows Telemetry,{" "}
              <span className="block text-[#f87171]">
                <ScrambleText text="Engineered Without Bloat." />
              </span>
            </h1>

            <p className="max-w-xl text-base leading-relaxed text-[#b2bac6] sm:text-lg">
              {isSimple ? (
                <>
                  A fast, lightweight taskbar meter and desktop companion for{" "}
                  <span className="text-white">
                    live speeds, CPU/GPU thermals, battery health, and multitasking screen time
                  </span>
                  {" "}— with{" "}
                  <span className="text-white">
                    one-click Privacy Pause, gaming FPS overlay, and encrypted local backups
                  </span>
                  .
                </>
              ) : (
                <>
                  One tiny native Rust &amp; Direct2D agent on your taskbar. One GPU-accelerated GPUI
                  Studio for{" "}
                  <span className="text-white">
                    1 Hz CPU/GPU thermals, ETW per-app WAN attribution, 21-table SQLite WAL history
                  </span>
                  , adaptive <span className="text-white">Desktop/Laptop power telemetry</span>,{" "}
                  <span className="text-white">1% Low FPS OSD v2</span>, and{" "}
                  <span className="text-white">PC Screen Time with Privacy Pause</span>.
                </>
              )}
            </p>

            {/* Quick capability micro-badges — wraps cleanly on small phones */}
            <div className="flex flex-wrap items-center gap-1.5 font-mono text-[10px] sm:text-[10.5px]">
              <span className="rounded-md border border-white/10 bg-white/[0.04] px-2 py-1 text-[#d4d8e0] sm:px-2.5">
                {isSimple ? "Desktop & Laptop Aware" : "Desktop AC & Laptop BMS"}
              </span>
              <span className="rounded-md border border-white/10 bg-white/[0.04] px-2 py-1 text-[#d4d8e0] sm:px-2.5">
                {isSimple ? "1% Low Game Overlay" : "Ctrl+Alt+Space HUD · OSD v2"}
              </span>
              <span className="rounded-md border border-[#34d399]/25 bg-[#34d399]/10 px-2 py-1 text-[#34d399] sm:px-2.5">
                {isSimple ? "Private & Encrypted Backups" : "Privacy Pause & AES-256 .ombak"}
              </span>
            </div>

            {/* Live simulated 1 Hz telemetry ribbon with aligned columns */}
            <div className="grid grid-cols-2 gap-3 rounded-xl border border-white/10 bg-[#111216]/90 px-3.5 py-3 font-mono text-xs backdrop-blur-md sm:grid-cols-[1.55fr_1fr_0.95fr_1.15fr] sm:gap-0 sm:divide-x sm:divide-white/[0.08]">
              <div className="flex items-center justify-between gap-2 sm:pr-3">
                <div className="min-w-0">
                  <div className="text-[10px] text-[#98a0ad]">DOWN / UP</div>
                  <div className="mt-0.5 whitespace-nowrap font-semibold text-white tnum">
                    <span className="text-[#f87171]">{pulse.down}</span>
                    <span className="text-[#98a0ad]"> / </span>
                    <span className="text-[#38bdf8]">{pulse.up}</span>{" "}
                    <span className="text-[10px] font-normal text-[#98a0ad]">M/s</span>
                  </div>
                </div>
                <svg
                  viewBox="0 0 48 18"
                  className="hidden h-4 w-9 shrink-0 xl:block"
                  aria-hidden="true"
                >
                  <polyline
                    fill="none"
                    stroke="#f87171"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    points={pulse.history
                      .map((v, idx, arr) => {
                        const x = (idx / Math.max(1, arr.length - 1)) * 46 + 1;
                        const y = 16 - (Math.min(20, Math.max(2, v)) / 20) * 14;
                        return `${x.toFixed(1)},${y.toFixed(1)}`;
                      })
                      .join(" ")}
                  />
                </svg>
              </div>
              <div className="sm:px-3">
                <div className="text-[10px] text-[#98a0ad]">CPU / RAM</div>
                <div className="mt-0.5 whitespace-nowrap font-semibold text-white tnum">
                  {pulse.cpu}% · {pulse.ram}%
                </div>
              </div>
              <div className="sm:px-3">
                <div className="text-[10px] text-[#98a0ad]">GATEWAY RTT</div>
                <div className="mt-0.5 whitespace-nowrap font-semibold text-[#34d399] tnum">
                  {pulse.ping} ms
                </div>
              </div>
              <div className="sm:pl-3">
                <div className="text-[10px] text-[#98a0ad]">SELF-COST</div>
                <div className="mt-0.5 whitespace-nowrap font-semibold text-white tnum">
                  ~24.4 MB · Local
                </div>
              </div>
            </div>

            <div className="flex flex-col gap-3 pt-1 sm:flex-row sm:flex-wrap sm:items-center">
              <Link
                href="/changelog#download"
                className="inline-flex w-full items-center justify-center gap-2 rounded-xl bg-[#f87171] px-5 py-3 text-sm font-semibold text-[#09090b] shadow-lg shadow-[#f87171]/20 transition hover:bg-[#fca5a5] sm:w-auto"
              >
                <ArrowDownToLine className="h-4 w-4 shrink-0" />
                <span>Download OmniMeter {LATEST_RELEASE.tag}</span>
              </Link>

              <Link
                href="/docs"
                className="inline-flex w-full items-center justify-center gap-2 rounded-xl border border-white/15 bg-[#111216]/95 px-5 py-3 text-sm font-medium text-white transition hover:border-white/30 hover:bg-[#171920] sm:w-auto"
              >
                <BookOpen className="h-4 w-4 shrink-0 text-[#38bdf8]" />
                <span>Read Visual Docs</span>
              </Link>
            </div>

            {/* Verify SHA-256 micro terminal strip */}
            <div className="flex w-full min-w-0 max-w-xl items-center justify-between gap-2 rounded-xl border border-white/[0.08] bg-black/65 px-3 py-2 font-mono text-[11px] text-[#98a0ad]">
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <Cpu className="h-3.5 w-3.5 shrink-0 text-[#f87171]" />
                <code className="truncate text-white/85">{verifyCmd}</code>
              </div>
              <button
                type="button"
                onClick={copyVerify}
                className="inline-flex shrink-0 items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2 py-1 text-[10px] text-white hover:bg-white/[0.1]"
              >
                {copiedCmd ? (
                  <>
                    <Check className="h-3 w-3 text-[#34d399]" />
                    <span>Copied</span>
                  </>
                ) : (
                  <>
                    <Copy className="h-3 w-3" />
                    <span>Verify</span>
                  </>
                )}
              </button>
            </div>
          </div>

          {/* Real GPUI Dashboard Stage with docked Taskbar Pill showcase */}
          <div className="relative min-w-0 w-full lg:col-span-6">
            <div
              aria-hidden="true"
              className="pointer-events-none absolute -inset-3 rounded-3xl bg-gradient-to-tr from-[#f87171]/15 via-transparent to-[#38bdf8]/15 blur-2xl"
            />
            <div className="relative rounded-2xl border border-white/15 bg-[#0e1015]/95 p-2 shadow-2xl shadow-black/70 sm:p-2.5">
              <BorderBeam colorFrom="#f87171" colorTo="#38bdf8" durationSecs={8} />
              <div className="beam-hairline h-[1px] w-full" />
              <div className="flex items-center justify-between gap-2 border-b border-white/[0.07] px-2.5 py-2 text-[10.5px] sm:px-3 sm:text-[11px]">
                <div className="flex min-w-0 items-center gap-1.5 truncate font-mono text-[#98a0ad]">
                  <span className="truncate text-white font-medium">OmniMeter Studio</span>
                  <span>·</span>
                  <span className="truncate">
                    {stageMode === "demo" ? "19s Walkthrough" : "Live Monitor"}
                  </span>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <div className="inline-flex rounded-lg border border-white/10 bg-black/60 p-0.5 font-mono text-[10px]">
                    <button
                      type="button"
                      onClick={() => setStageMode("demo")}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 transition ${
                        stageMode === "demo"
                          ? "bg-[#f87171]/20 text-[#fca5a5]"
                          : "text-[#98a0ad] hover:text-white"
                      }`}
                    >
                      <Play className="h-2.5 w-2.5" />
                      <span>Demo</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setStageMode("static")}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 transition ${
                        stageMode === "static"
                          ? "bg-white/[0.12] text-white"
                          : "text-[#98a0ad] hover:text-white"
                      }`}
                    >
                      <Monitor className="h-2.5 w-2.5" />
                      <span>Still</span>
                    </button>
                  </div>
                  <span className="hidden items-center gap-1.5 rounded-full border border-[#34d399]/30 bg-[#34d399]/10 px-2 py-0.5 font-mono text-[10px] text-[#34d399] sm:inline-flex">
                    <span className="h-1.5 w-1.5 rounded-full bg-[#34d399]" />
                    Live · Wi-Fi
                  </span>
                </div>
              </div>

              <div className="relative mt-2 overflow-hidden rounded-xl border border-white/[0.08] bg-[#08090c]">
                {stageMode === "demo" ? (
                  <video
                    autoPlay
                    loop
                    muted
                    playsInline
                    poster="/images/live-monitor.png"
                    className="h-auto w-full object-contain"
                  >
                    <source src="/images/demo-walkthrough.webm" type="video/webm" />
                    <source src="/images/demo-walkthrough.mp4" type="video/mp4" />
                  </video>
                ) : (
                  <Image
                    src="/images/live-monitor.png"
                    alt="OmniMeter Studio Live Monitor running on Windows 11"
                    width={1242}
                    height={821}
                    priority
                    className="h-auto w-full object-cover"
                  />
                )}
              </div>

              {/* Floating Direct2D Taskbar Pill preview card */}
              <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-white/10 bg-[#13151b] px-3 py-2.5 sm:gap-3 sm:px-3.5">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-xs font-medium text-white">
                    Always-on Direct2D Taskbar Pill
                  </div>
                  <div className="text-[11px] leading-snug text-[#98a0ad]">
                    Docks beside the clock or floats anywhere · Unified or Separate chips
                  </div>
                </div>
                <div className="flex max-w-full items-center gap-2">
                  <Image
                    src="/images/pill-cyberhud.png"
                    alt="OmniMeter CyberHUD pill"
                    width={320}
                    height={56}
                    className="h-7 w-auto max-w-full rounded-lg object-contain sm:h-8"
                  />
                  <Image
                    src="/images/pill-aurora-teal.png"
                    alt="OmniMeter Aurora Teal focus pill"
                    width={320}
                    height={56}
                    className="hidden h-8 w-auto rounded-lg object-contain sm:block"
                  />
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
