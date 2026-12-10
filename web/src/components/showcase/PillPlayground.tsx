"use client";

import Image from "next/image";
import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Layers, Monitor, Sliders, Wifi } from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";

type PillLayout = "stacked" | "inline";
type PillThemeKey = "obsidian" | "cyber" | "aurora" | "light";
type LoadProfile = "idle" | "compile" | "stream";

interface ThemeSpec {
  name: string;
  bg: string;
  border: string;
  text: string;
  muted: string;
  down: string;
  up: string;
  accent: string;
}

const THEMES: Record<PillThemeKey, ThemeSpec> = {
  obsidian: {
    name: "Obsidian Dither",
    bg: "bg-[#111216]/95",
    border: "border-white/15",
    text: "text-white",
    muted: "text-[#8e95a3]",
    down: "text-[#f87171]",
    up: "text-[#38bdf8]",
    accent: "#f87171",
  },
  cyber: {
    name: "Cyber HUD",
    bg: "bg-[#08101c]/95",
    border: "border-[#38bdf8]/40",
    text: "text-[#e6f6ff]",
    muted: "text-[#7dd3fc]/70",
    down: "text-[#38bdf8]",
    up: "text-[#f472b6]",
    accent: "#38bdf8",
  },
  aurora: {
    name: "Aurora Teal",
    bg: "bg-[#091815]/95",
    border: "border-[#34d399]/35",
    text: "text-[#ecfdf5]",
    muted: "text-[#6ee7b7]/70",
    down: "text-[#34d399]",
    up: "text-[#38bdf8]",
    accent: "#34d399",
  },
  light: {
    name: "Fluent Light",
    bg: "bg-[#f3f5f8]/95",
    border: "border-black/15",
    text: "text-[#111827]",
    muted: "text-[#4b5563]",
    down: "text-[#dc2626]",
    up: "text-[#2563eb]",
    accent: "#dc2626",
  },
};

const REAL_PILL_GALLERY = [
  { label: "Stacked Unified", src: "/images/pill-stacked.png", w: 280 },
  { label: "Inline Capsule", src: "/images/pill-capsule-inline.png", w: 280 },
  { label: "Separate Chips", src: "/images/pill-separate.png", w: 280 },
  { label: "Amber Focus", src: "/images/pill-amber-focus.png", w: 280 },
  { label: "Fluent Light", src: "/images/pill-fluent-light.png", w: 280 },
];

type ChipKey = "NET" | "CPU" | "RAM" | "GPU" | "DSK";

export function PillPlayground() {
  const [layout, setLayout] = useState<PillLayout>("stacked");
  const [theme, setTheme] = useState<PillThemeKey>("obsidian");
  const [profile, setProfile] = useState<LoadProfile>("stream");
  const [wanOnly, setWanOnly] = useState(true);
  const [chips, setChips] = useState<ChipKey[]>(["NET", "CPU", "RAM", "GPU"]);
  const [tick, setTick] = useState(0);

  useEffect(() => {
    const id = window.setInterval(() => setTick((t) => (t + 1) % 1000), 1000);
    return () => window.clearInterval(id);
  }, []);

  const toggleChip = (k: ChipKey) => {
    setChips((prev) => {
      if (prev.includes(k)) {
        return prev.length > 1 ? prev.filter((x) => x !== k) : prev;
      }
      return [...prev, k];
    });
  };

  const base =
    profile === "idle"
      ? { down: 0.4, up: 0.1, cpu: 6, ram: 38, gpu: 3, temp: 46, dsk: 1.2 }
      : profile === "compile"
        ? { down: 2.1, up: 0.9, cpu: 84, ram: 71, gpu: 12, temp: 76, dsk: 410 }
        : { down: 46.8, up: 6.4, cpu: 28, ram: 52, gpu: 44, temp: 61, dsk: 28 };

  const jitter = (seed: number, amp: number) =>
    Math.sin(tick * 0.9 + seed) * amp;

  const downRate = (base.down * (wanOnly ? 1 : 1.18) + Math.abs(jitter(1, base.down * 0.08))).toFixed(1);
  const upRate = (base.up * (wanOnly ? 1 : 1.12) + Math.abs(jitter(2, base.up * 0.08))).toFixed(1);
  const cpuPct = Math.min(99, Math.max(2, Math.round(base.cpu + jitter(3, 4))));
  const ramPct = Math.min(98, Math.max(10, Math.round(base.ram + jitter(4, 1))));
  const gpuPct = Math.min(99, Math.max(1, Math.round(base.gpu + jitter(5, 3))));
  const diskVal = (base.dsk + Math.abs(jitter(6, base.dsk * 0.1))).toFixed(base.dsk >= 100 ? 0 : 1);

  const th = THEMES[theme];

  return (
    <section
      id="pill-sandbox"
      className="border-b border-white/[0.08] bg-[#09090b] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 flex flex-col justify-between gap-4 sm:flex-row sm:items-end">
          <div className="space-y-2">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#f87171]">
              [01 // Direct2D Taskbar Pill Sandbox]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Your Live System Pulse, Right Beside the Clock
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              Toggle chip telemetry, switch stacked vs. inline capsules, and audition OmniMeter
              themes — mirroring <span className="text-white">Pill Studio</span> directly in your browser.
            </p>
          </div>
          <div className="font-mono text-[11px] text-[#98a0ad]">
            Hover &amp; click controls below
          </div>
        </div>

        <SpotlightCard className="p-5 sm:p-8" spotlightColor="rgba(56, 189, 248, 0.12)">
          <div className="grid gap-8 lg:grid-cols-12">
            {/* Controls Column */}
            <div className="space-y-5 lg:col-span-5">
              <div>
                <div className="mb-2 flex items-center gap-2 text-xs font-semibold text-white">
                  <Layers className="h-3.5 w-3.5 text-[#f87171]" />
                  <span>Pill Geometry</span>
                </div>
                <div className="inline-flex rounded-xl border border-white/10 bg-black/50 p-1">
                  {(["stacked", "inline"] as PillLayout[]).map((mode) => (
                    <button
                      key={mode}
                      type="button"
                      onClick={() => setLayout(mode)}
                      className={`relative rounded-lg px-3.5 py-1.5 text-xs font-medium capitalize transition ${
                        layout === mode ? "text-white" : "text-[#98a0ad] hover:text-white"
                      }`}
                    >
                      {layout === mode && (
                        <motion.span
                          layoutId="pill-geom"
                          className="absolute inset-0 rounded-lg bg-white/12"
                          transition={{ type: "spring", stiffness: 420, damping: 32 }}
                        />
                      )}
                      <span className="relative z-10">
                        {mode === "stacked" ? "Stacked Dual-Line" : "Inline Capsule"}
                      </span>
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center gap-2 text-xs font-semibold text-white">
                  <Sliders className="h-3.5 w-3.5 text-[#38bdf8]" />
                  <span>Theme Preset</span>
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {(Object.keys(THEMES) as PillThemeKey[]).map((key) => {
                    const active = theme === key;
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => setTheme(key)}
                        className={`flex items-center gap-2 rounded-xl border px-3 py-2 text-left text-xs transition ${
                          active
                            ? "border-[#f87171]/60 bg-[#f87171]/10 text-white"
                            : "border-white/10 bg-black/40 text-[#98a0ad] hover:border-white/20 hover:text-white"
                        }`}
                      >
                        <span
                          className="h-2.5 w-2.5 rounded-full"
                          style={{ backgroundColor: THEMES[key].accent }}
                        />
                        <span>{THEMES[key].name}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center gap-2 text-xs font-semibold text-white">
                  <Monitor className="h-3.5 w-3.5 text-[#34d399]" />
                  <span>Metric Chips</span>
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {(["NET", "CPU", "RAM", "GPU", "DSK"] as ChipKey[]).map((k) => {
                    const on = chips.includes(k);
                    return (
                      <button
                        key={k}
                        type="button"
                        onClick={() => toggleChip(k)}
                        className={`rounded-lg border px-3 py-1 font-mono text-xs transition ${
                          on
                            ? "border-[#38bdf8]/50 bg-[#38bdf8]/15 text-white"
                            : "border-white/10 bg-black/40 text-[#98a0ad] hover:text-white"
                        }`}
                      >
                        {k}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-black/45 p-3">
                <div>
                  <div className="text-xs font-medium text-white">Workload &amp; Scope</div>
                  <div className="font-mono text-[11px] text-[#98a0ad]">
                    {wanOnly ? "ETW Internet WAN Only" : "Full Interface (LAN + WAN)"}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  {(["idle", "stream", "compile"] as LoadProfile[]).map((p) => (
                    <button
                      key={p}
                      type="button"
                      onClick={() => setProfile(p)}
                      className={`rounded-md px-2.5 py-1 font-mono text-[10px] uppercase transition ${
                        profile === p
                          ? "bg-white text-[#09090b] font-semibold"
                          : "border border-white/10 text-[#98a0ad] hover:text-white"
                      }`}
                    >
                      {p}
                    </button>
                  ))}
                  <button
                    type="button"
                    onClick={() => setWanOnly((v) => !v)}
                    className={`rounded-md border px-2.5 py-1 font-mono text-[10px] transition ${
                      wanOnly
                        ? "border-[#34d399]/50 bg-[#34d399]/15 text-[#34d399]"
                        : "border-white/10 text-[#98a0ad] hover:text-white"
                    }`}
                  >
                    {wanOnly ? "WAN" : "ALL"}
                  </button>
                </div>
              </div>
            </div>

            {/* Live Simulated Windows 11 Taskbar Stage */}
            <div className="flex flex-col justify-between gap-6 lg:col-span-7">
              <div
                className={`relative flex min-h-[260px] flex-col justify-end overflow-hidden rounded-2xl border border-white/10 p-4 ${
                  theme === "light"
                    ? "bg-gradient-to-br from-[#dbe4f0] via-[#cbd5e1] to-[#94a3b8]"
                    : "bg-gradient-to-br from-[#141722] via-[#0d0f15] to-[#070709]"
                }`}
              >
                <div className="mb-auto flex items-center justify-between text-[11px] font-mono">
                  <span
                    className={`rounded-md px-2 py-1 ${
                      theme === "light"
                        ? "bg-black/10 text-[#111827]"
                        : "bg-white/[0.06] text-[#98a0ad]"
                    }`}
                  >
                    Taskbar Mockup · Multi-DPI Direct2D Preview
                  </span>
                  <span
                    className={`rounded-md px-2 py-1 ${
                      theme === "light"
                        ? "bg-black/10 text-[#111827]"
                        : "bg-white/[0.06] text-[#98a0ad]"
                    }`}
                  >
                    {profile === "compile" ? "Thermal Load > 75°C" : "Healthy Thermal Band"}
                  </span>
                </div>

                {/* Windows 11 Taskbar Surface */}
                <div
                  className={`flex flex-wrap items-center justify-between gap-3 rounded-xl border px-3 py-2 backdrop-blur-xl ${
                    theme === "light"
                      ? "border-black/10 bg-white/75 text-[#111827]"
                      : "border-white/10 bg-[#0b0c10]/90 text-white"
                  }`}
                >
                  <div className="hidden items-center gap-2 sm:flex">
                    <span className="h-6 w-6 rounded-md bg-white/10 border border-white/10" />
                    <span className="h-6 w-20 rounded-md bg-white/10 border border-white/10" />
                  </div>

                  {/* Interactive Pill Component */}
                  <motion.div
                    layout
                    transition={{ type: "spring", stiffness: 380, damping: 30 }}
                    className={`ml-auto flex items-center gap-3 border px-3 py-1.5 font-mono shadow-lg tnum ${
                      layout === "inline" ? "rounded-full" : "rounded-xl"
                    } ${th.bg} ${th.border} ${th.text}`}
                  >
                    {chips.includes("NET") &&
                      (layout === "stacked" ? (
                        <div className="flex flex-col text-[10.5px] leading-tight">
                          <span className={th.up}>↑ {upRate} MB/s</span>
                          <span className={th.down}>↓ {downRate} MB/s</span>
                        </div>
                      ) : (
                        <div className="flex items-center gap-2 text-[11px]">
                          <span className={th.down}>↓{downRate}M</span>
                          <span className={th.up}>↑{upRate}M</span>
                        </div>
                      ))}

                    {chips.includes("CPU") &&
                      (layout === "stacked" ? (
                        <div className="flex flex-col border-l border-current/15 pl-2.5 text-[10.5px] leading-tight">
                          <span className={`text-[9px] ${th.muted}`}>CPU</span>
                          <span className={cpuPct >= 75 ? "text-[#fbbf24] font-semibold" : th.text}>
                            {cpuPct}% · {base.temp}°
                          </span>
                        </div>
                      ) : (
                        <span className="border-l border-current/15 pl-2.5 text-[11px]">
                          <span className={th.muted}>CPU </span>
                          {cpuPct}%
                        </span>
                      ))}

                    {chips.includes("RAM") &&
                      (layout === "stacked" ? (
                        <div className="flex flex-col border-l border-current/15 pl-2.5 text-[10.5px] leading-tight">
                          <span className={`text-[9px] ${th.muted}`}>RAM</span>
                          <span>{ramPct}%</span>
                        </div>
                      ) : (
                        <span className="border-l border-current/15 pl-2.5 text-[11px]">
                          <span className={th.muted}>RAM </span>
                          {ramPct}%
                        </span>
                      ))}

                    {chips.includes("GPU") &&
                      (layout === "stacked" ? (
                        <div className="flex flex-col border-l border-current/15 pl-2.5 text-[10.5px] leading-tight">
                          <span className={`text-[9px] ${th.muted}`}>GPU</span>
                          <span>{gpuPct}%</span>
                        </div>
                      ) : (
                        <span className="border-l border-current/15 pl-2.5 text-[11px]">
                          <span className={th.muted}>GPU </span>
                          {gpuPct}%
                        </span>
                      ))}

                    {chips.includes("DSK") &&
                      (layout === "stacked" ? (
                        <div className="flex flex-col border-l border-current/15 pl-2.5 text-[10.5px] leading-tight">
                          <span className={`text-[9px] ${th.muted}`}>DISK</span>
                          <span>{diskVal}M</span>
                        </div>
                      ) : (
                        <span className="border-l border-current/15 pl-2.5 text-[11px]">
                          <span className={th.muted}>DSK </span>
                          {diskVal}M
                        </span>
                      ))}
                  </motion.div>

                  {/* Windows Tray Clock */}
                  <div className="hidden items-center gap-2 border-l border-current/10 pl-3 text-[11px] font-mono sm:flex">
                    <Wifi className="h-3.5 w-3.5 opacity-75" />
                    <div className="text-right leading-tight opacity-80">
                      <div>14:22</div>
                      <div className="text-[9px]">Dec 10</div>
                    </div>
                  </div>
                </div>
              </div>

              {/* Actual Captured Desktop Pill Previews */}
              <div>
                <div className="mb-2 font-mono text-[11px] text-[#98a0ad]">
                  Actual Windows 11 Direct2D Captures from Pill Studio:
                </div>
                <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-5">
                  {REAL_PILL_GALLERY.map((item) => (
                    <div
                      key={item.label}
                      className="flex flex-col items-center justify-between gap-2 rounded-xl border border-white/[0.08] bg-black/50 p-2.5"
                    >
                      <Image
                        src={item.src}
                        alt={item.label}
                        width={item.w}
                        height={44}
                        className="h-8 w-auto object-contain"
                      />
                      <span className="text-[10px] font-mono text-[#98a0ad]">
                        {item.label}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </SpotlightCard>
      </div>
    </section>
  );
}
