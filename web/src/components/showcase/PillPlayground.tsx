"use client";

import Image from "next/image";
import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Laptop, Layers, Monitor, Sliders, Terminal, Wifi } from "lucide-react";
import { BorderBeam } from "@/components/shaders/BorderBeam";
import { SpotlightCard } from "@/components/SpotlightCard";

type PillLayout = "stacked" | "inline" | "separate";
type PillThemeKey = "obsidian" | "cyber" | "aurora" | "amber" | "crimson" | "light";
type LoadProfile = "idle" | "stream" | "compile";
type ChassisMode = "laptop" | "desktop";
type PlacementMode = "docked" | "floating";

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
  amber: {
    name: "Amber Focus",
    bg: "bg-[#18130a]/95",
    border: "border-[#fbbf24]/35",
    text: "text-[#fef3c7]",
    muted: "text-[#fcd34d]/70",
    down: "text-[#fbbf24]",
    up: "text-[#38bdf8]",
    accent: "#fbbf24",
  },
  crimson: {
    name: "Crimson Pulse",
    bg: "bg-[#190c10]/95",
    border: "border-[#fb7185]/40",
    text: "text-[#ffe4e6]",
    muted: "text-[#fda4af]/70",
    down: "text-[#fb7185]",
    up: "text-[#f59e0b]",
    accent: "#fb7185",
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

const REAL_PILL_GALLERY: {
  label: string;
  hint: string;
  src: string;
  w: number;
  lightWell?: boolean;
  preset: { layout: PillLayout; theme: PillThemeKey };
}[] = [
  {
    label: "Stacked Unified",
    hint: "Two-line dual metrics",
    src: "/images/pill-stacked.png",
    w: 280,
    preset: { layout: "stacked", theme: "obsidian" },
  },
  {
    label: "Inline Capsule",
    hint: "Single-row compact bar",
    src: "/images/pill-capsule-inline.png",
    w: 280,
    preset: { layout: "inline", theme: "cyber" },
  },
  {
    label: "CyberHUD",
    hint: "Ping · CPU · GPU capsule",
    src: "/images/pill-cyberhud.png",
    w: 320,
    preset: { layout: "stacked", theme: "cyber" },
  },
  {
    label: "Aurora Focus",
    hint: "Focus timer countdown",
    src: "/images/pill-aurora-teal.png",
    w: 320,
    preset: { layout: "stacked", theme: "aurora" },
  },
  {
    label: "Crimson Thermal",
    hint: "Dynamic heat bar alerts",
    src: "/images/pill-crimson-noir.png",
    w: 320,
    preset: { layout: "stacked", theme: "crimson" },
  },
  {
    label: "Separate Chips",
    hint: "Detachable micro-pills",
    src: "/images/pill-separate.png",
    w: 280,
    preset: { layout: "separate", theme: "obsidian" },
  },
  {
    label: "Amber Focus",
    hint: "Warm laptop battery",
    src: "/images/pill-amber-focus.png",
    w: 280,
    preset: { layout: "stacked", theme: "amber" },
  },
  {
    label: "Fluent Light",
    hint: "Windows light polarity",
    src: "/images/pill-fluent-light.png",
    w: 320,
    lightWell: true,
    preset: { layout: "inline", theme: "light" },
  },
];

type ChipKey = "NET" | "PNG" | "CPU" | "RAM" | "GPU" | "DSK" | "BAT" | "FOC";

const CHIP_ORDER: ChipKey[] = ["NET", "PNG", "CPU", "RAM", "GPU", "DSK", "BAT", "FOC"];

const STUDIO_PRESETS: {
  id: string;
  label: string;
  layout: PillLayout;
  theme: PillThemeKey;
  chips: ChipKey[];
}[] = [
  { id: "minimal", label: "Minimal Net", layout: "inline", theme: "obsidian", chips: ["NET", "PNG"] },
  { id: "dev", label: "Dev Workstation", layout: "stacked", theme: "obsidian", chips: ["NET", "CPU", "RAM", "DSK"] },
  { id: "gamer", label: "Gamer HUD", layout: "stacked", theme: "cyber", chips: ["NET", "PNG", "CPU", "GPU"] },
  { id: "eco", label: "Focus Eco", layout: "stacked", theme: "aurora", chips: ["NET", "CPU", "BAT", "FOC"] },
];

export function PillPlayground() {
  const [layout, setLayout] = useState<PillLayout>("stacked");
  const [theme, setTheme] = useState<PillThemeKey>("obsidian");
  const [profile, setProfile] = useState<LoadProfile>("stream");
  const [chassis, setChassis] = useState<ChassisMode>("laptop");
  const [placement, setPlacement] = useState<PlacementMode>("docked");
  const [wanOnly, setWanOnly] = useState(true);
  const [showSpark, setShowSpark] = useState(true);
  const [showTemps, setShowTemps] = useState(true);
  const [capsuleCorners, setCapsuleCorners] = useState(false);
  const [chips, setChips] = useState<ChipKey[]>(["NET", "CPU", "RAM", "GPU", "BAT"]);
  const [tick, setTick] = useState(0);

  const pillRadiusClass =
    capsuleCorners || layout === "inline" ? "rounded-full" : "rounded-xl";

  const applyStudioPreset = (p: (typeof STUDIO_PRESETS)[number]) => {
    setLayout(p.layout);
    setTheme(p.theme);
    setChips(
      chassis === "desktop" ? p.chips.filter((c) => c !== "BAT") : p.chips
    );
  };

  const isPresetMatched = (p: (typeof STUDIO_PRESETS)[number]) => {
    const expectedChips =
      chassis === "desktop" ? p.chips.filter((c) => c !== "BAT") : p.chips;
    return (
      layout === p.layout &&
      theme === p.theme &&
      chips.length === expectedChips.length &&
      expectedChips.every((c) => chips.includes(c))
    );
  };

  useEffect(() => {
    const id = window.setInterval(() => setTick((t) => (t + 1) % 1000), 1000);
    return () => window.clearInterval(id);
  }, []);

  const switchChassis = (next: ChassisMode) => {
    setChassis(next);
    if (next === "desktop") {
      setChips((prev) => {
        const filtered = prev.filter((c) => c !== "BAT");
        return filtered.length > 0 ? filtered : ["NET", "CPU", "RAM", "GPU"];
      });
    } else {
      setChips((prev) => (prev.includes("BAT") ? prev : [...prev, "BAT"]));
    }
  };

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
      ? { down: 0.4, up: 0.1, ping: 11, cpu: 6, ram: 38, gpu: 3, temp: 46, dsk: 1.2, bat: 84 }
      : profile === "compile"
        ? { down: 2.1, up: 0.9, ping: 18, cpu: 84, ram: 71, gpu: 12, temp: 76, dsk: 410, bat: 79 }
        : { down: 46.8, up: 6.4, ping: 13, cpu: 28, ram: 52, gpu: 44, temp: 61, dsk: 28, bat: 82 };

  const jitter = (seed: number, amp: number) =>
    Math.sin(tick * 0.9 + seed) * amp;

  const downRate = (base.down * (wanOnly ? 1 : 1.18) + Math.abs(jitter(1, base.down * 0.08))).toFixed(1);
  const upRate = (base.up * (wanOnly ? 1 : 1.12) + Math.abs(jitter(2, base.up * 0.08))).toFixed(1);
  const pingMs = Math.max(4, Math.round(base.ping + jitter(7, 3)));
  const cpuPct = Math.min(99, Math.max(2, Math.round(base.cpu + jitter(3, 4))));
  const ramPct = Math.min(98, Math.max(10, Math.round(base.ram + jitter(4, 1))));
  const gpuPct = Math.min(99, Math.max(1, Math.round(base.gpu + jitter(5, 3))));
  const diskVal = (base.dsk + Math.abs(jitter(6, base.dsk * 0.1))).toFixed(base.dsk >= 100 ? 0 : 1);

  const th = THEMES[theme];
  const visibleChips = CHIP_ORDER.filter(
    (k) => chips.includes(k) && !(chassis === "desktop" && k === "BAT")
  );
  const isSeparate = layout === "separate";

  const renderChip = (k: ChipKey, index: number) => {
    const borderCls =
      !isSeparate && index > 0 ? "border-l border-current/15 pl-2.5" : "";

    let inner: React.ReactNode = null;
    if (k === "NET") {
      inner =
        layout === "inline" ? (
          <div className="flex items-center gap-2 text-[11px]">
            <span className={th.down}>↓{downRate}M</span>
            <span className={th.up}>↑{upRate}M</span>
          </div>
        ) : (
          <div className="flex items-center gap-2">
            <div className="flex flex-col text-[10.5px] leading-tight">
              <span className={th.up}>↑ {upRate} MB/s</span>
              <span className={th.down}>↓ {downRate} MB/s</span>
            </div>
            {showSpark && (
              <svg viewBox="0 0 26 14" className="h-3.5 w-6 shrink-0" aria-hidden="true">
                <polyline
                  fill="none"
                  stroke={th.accent}
                  strokeWidth="1.5"
                  strokeLinecap="round"
                  points={[0, 1, 2, 3, 4, 5, 6]
                    .map((i) => {
                      const v = 5 + Math.sin(tick * 0.7 + i * 0.9) * 3.5;
                      return `${i * 4},${(13 - v).toFixed(1)}`;
                    })
                    .join(" ")}
                />
              </svg>
            )}
          </div>
        );
    } else if (k === "PNG") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>PNG </span>
            {pingMs}ms
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>PING</span>
            <span className="text-[#fbbf24]">{pingMs}ms</span>
          </div>
        );
    } else if (k === "CPU") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>CPU </span>
            {cpuPct}%
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>
              {showTemps ? `CPU ${base.temp}°` : "CPU"}
            </span>
            <span className={cpuPct >= 75 ? "text-[#fbbf24] font-semibold" : th.text}>
              {cpuPct}%
            </span>
          </div>
        );
    } else if (k === "RAM") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>RAM </span>
            {ramPct}%
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>RAM</span>
            <span>{ramPct}%</span>
          </div>
        );
    } else if (k === "GPU") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>GPU </span>
            {gpuPct}%
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>GPU</span>
            <span>{gpuPct}%</span>
          </div>
        );
    } else if (k === "DSK") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>DSK </span>
            {diskVal}M
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>DISK</span>
            <span>{diskVal}M</span>
          </div>
        );
    } else if (k === "BAT") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>BAT </span>
            {base.bat}%
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>BAT</span>
            <span className="text-[#34d399]">{base.bat}%</span>
          </div>
        );
    } else if (k === "FOC") {
      inner =
        layout === "inline" ? (
          <span className="text-[11px]">
            <span className={th.muted}>TIME </span>
            3h42m
          </span>
        ) : (
          <div className="flex flex-col text-[10.5px] leading-tight">
            <span className={`text-[9px] ${th.muted}`}>TIME</span>
            <span>3h42m</span>
          </div>
        );
    }

    if (isSeparate) {
      return (
        <motion.div
          key={k}
          layout
          className={`flex items-center ${pillRadiusClass} border px-2.5 py-1.5 font-mono shadow-lg tnum ${th.bg} ${th.border} ${th.text}`}
        >
          {inner}
        </motion.div>
      );
    }

    return (
      <div key={k} className={borderCls}>
        {inner}
      </div>
    );
  };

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
              Toggle unified or separate pill islands, swap Direct2D color themes, compare{" "}
              <span className="text-white">Desktop AC vs. Laptop BMS</span> chip adaptation, and
              audition <span className="text-white">Pill Studio</span> live in your browser.
            </p>
          </div>
          <div className="font-mono text-[11px] text-[#98a0ad]">
            Zero baseline reset when dragging or resizing
          </div>
        </div>

        <SpotlightCard className="p-4 sm:p-8" spotlightColor="rgba(56, 189, 248, 0.12)">
          <div className="grid items-stretch gap-7 lg:grid-cols-12">
            {/* Controls Column */}
            <div className="flex min-w-0 flex-col justify-between gap-3.5 lg:col-span-5">
              <div>
                <div className="mb-2 flex items-center gap-2 text-xs font-semibold text-white">
                  <Layers className="h-3.5 w-3.5 text-[#f87171]" />
                  <span>Pill Geometry &amp; Placement</span>
                </div>
                <div className="flex flex-wrap gap-2">
                  <div className="inline-flex rounded-xl border border-white/10 bg-black/50 p-1">
                    {(
                      [
                        ["stacked", "Stacked"],
                        ["inline", "Capsule"],
                        ["separate", "Separate"],
                      ] as [PillLayout, string][]
                    ).map(([mode, lbl]) => (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => setLayout(mode)}
                        className={`relative rounded-lg px-2.5 py-1.5 text-xs font-medium transition ${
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
                        <span className="relative z-10">{lbl}</span>
                      </button>
                    ))}
                  </div>

                  <div className="inline-flex rounded-xl border border-white/10 bg-black/50 p-1">
                    {(
                      [
                        ["docked", "Docked"],
                        ["floating", "Floating"],
                      ] as [PlacementMode, string][]
                    ).map(([mode, lbl]) => (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => setPlacement(mode)}
                        className={`rounded-lg px-2.5 py-1.5 text-xs font-medium transition ${
                          placement === mode
                            ? "bg-[#38bdf8]/20 text-white"
                            : "text-[#98a0ad] hover:text-white"
                        }`}
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center gap-2 text-xs font-semibold text-white">
                  <Sliders className="h-3.5 w-3.5 text-[#38bdf8]" />
                  <span>Theme Preset</span>
                </div>
                <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-3">
                  {(Object.keys(THEMES) as PillThemeKey[]).map((key) => {
                    const active = theme === key;
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => setTheme(key)}
                        className={`flex items-center gap-2 rounded-xl border px-2.5 py-1.5 text-left text-xs transition ${
                          active
                            ? "border-[#f87171]/60 bg-[#f87171]/10 text-white"
                            : "border-white/10 bg-black/40 text-[#98a0ad] hover:border-white/20 hover:text-white"
                        }`}
                      >
                        <span
                          className="h-2.5 w-2.5 shrink-0 rounded-full"
                          style={{ backgroundColor: THEMES[key].accent }}
                        />
                        <span className="truncate">{THEMES[key].name}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center justify-between gap-2 text-xs font-semibold text-white">
                  <span className="flex items-center gap-2">
                    <Monitor className="h-3.5 w-3.5 text-[#34d399]" />
                    <span>Metric Chips</span>
                  </span>
                  <div className="inline-flex rounded-lg border border-white/10 bg-black/50 p-0.5 font-mono text-[10px]">
                    <button
                      type="button"
                      onClick={() => switchChassis("laptop")}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 transition ${
                        chassis === "laptop" ? "bg-white/15 text-white" : "text-[#98a0ad]"
                      }`}
                    >
                      <Laptop className="h-3 w-3" />
                      Laptop
                    </button>
                    <button
                      type="button"
                      onClick={() => switchChassis("desktop")}
                      className={`rounded-md px-2 py-0.5 transition ${
                        chassis === "desktop" ? "bg-[#34d399]/20 text-[#34d399]" : "text-[#98a0ad]"
                      }`}
                    >
                      Desktop AC
                    </button>
                  </div>
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {CHIP_ORDER.map((k) => {
                    const hiddenOnDesktop = chassis === "desktop" && k === "BAT";
                    const on = !hiddenOnDesktop && chips.includes(k);
                    return (
                      <button
                        key={k}
                        type="button"
                        disabled={hiddenOnDesktop}
                        title={
                          hiddenOnDesktop
                            ? "Hidden automatically on battery-less Desktop PCs (SMBIOS Type 3)"
                            : `Toggle ${k}`
                        }
                        onClick={() => toggleChip(k)}
                        className={`rounded-lg border px-2.5 py-1 font-mono text-xs transition ${
                          hiddenOnDesktop
                            ? "cursor-not-allowed border-white/5 bg-white/[0.02] text-white/25 line-through"
                            : on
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

              {/* Studio Profile Presets + Direct2D Surface Toggles */}
              <div className="space-y-3 rounded-xl border border-white/[0.08] bg-black/45 p-3">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-white">Curated Studio Presets</span>
                  <span className="font-mono text-[10px] text-[#98a0ad]">1-click sync</span>
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {STUDIO_PRESETS.map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => applyStudioPreset(p)}
                      className={`rounded-lg border px-2.5 py-1.5 text-left font-mono text-[10.5px] transition ${
                        isPresetMatched(p)
                          ? "border-[#38bdf8]/50 bg-[#38bdf8]/12 text-white"
                          : "border-white/10 bg-black/40 text-[#98a0ad] hover:border-white/20 hover:text-white"
                      }`}
                    >
                      {p.label}
                    </button>
                  ))}
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.07] pt-2.5 font-mono text-[10.5px]">
                  <div className="flex flex-wrap gap-1.5">
                    <button
                      type="button"
                      onClick={() => setShowSpark((v) => !v)}
                      className={`rounded-md border px-2 py-1 transition ${
                        showSpark
                          ? "border-[#f87171]/45 bg-[#f87171]/12 text-white"
                          : "border-white/10 text-[#98a0ad]"
                      }`}
                    >
                      Sparkline {showSpark ? "On" : "Off"}
                    </button>
                    <button
                      type="button"
                      onClick={() => setShowTemps((v) => !v)}
                      className={`rounded-md border px-2 py-1 transition ${
                        showTemps
                          ? "border-[#fbbf24]/45 bg-[#fbbf24]/12 text-white"
                          : "border-white/10 text-[#98a0ad]"
                      }`}
                    >
                      Inline °C {showTemps ? "On" : "Off"}
                    </button>
                    <button
                      type="button"
                      onClick={() => setCapsuleCorners((v) => !v)}
                      className={`rounded-md border px-2 py-1 transition ${
                        capsuleCorners
                          ? "border-[#38bdf8]/45 bg-[#38bdf8]/12 text-white"
                          : "border-white/10 text-[#98a0ad]"
                      }`}
                    >
                      {capsuleCorners || layout === "inline" ? "Full Pill" : "Rounded"}
                    </button>
                  </div>
                </div>
              </div>
            </div>

            {/* Live Simulated Windows 11 Taskbar Stage */}
            <div className="flex min-w-0 flex-col justify-between gap-4 lg:col-span-7">
              <div
                className={`relative flex min-h-[268px] flex-col justify-between overflow-hidden rounded-2xl border border-white/15 p-3.5 sm:p-4 ${
                  theme === "light"
                    ? "bg-gradient-to-br from-[#e2e8f0] via-[#cbd5e1] to-[#94a3b8]"
                    : "bg-gradient-to-br from-[#141724] via-[#0c0e14] to-[#070709]"
                }`}
              >
                <BorderBeam
                  colorFrom={th.accent}
                  colorTo="#38bdf8"
                  durationSecs={10}
                />

                {/* Top Status Chips */}
                <div className="relative z-10 flex flex-wrap items-center justify-between gap-2 font-mono text-[10.5px]">
                  <span
                    className={`rounded-md border px-2 py-1 ${
                      theme === "light"
                        ? "border-black/10 bg-black/10 text-[#111827]"
                        : "border-white/10 bg-black/45 text-[#98a0ad]"
                    }`}
                  >
                    {placement === "floating"
                      ? "Floating Desk Capsule · Drag Anywhere"
                      : "Docked Taskbar · UIA Space Clear"}
                  </span>
                  <span
                    className={`rounded-md border px-2 py-1 ${
                      theme === "light"
                        ? "border-black/10 bg-black/10 text-[#111827]"
                        : "border-white/10 bg-black/45 text-[#98a0ad]"
                    }`}
                  >
                    {chassis === "desktop" ? "SMBIOS Desktop · Direct AC" : "Laptop + ACPI BMS"} ·{" "}
                    {profile === "compile" ? "76°C Peak" : "Healthy Band"}
                  </span>
                </div>

                {/* Desktop Canvas Content: Simulated Active App Window OR Floating Capsule */}
                {placement === "floating" ? (
                  <div className="relative z-10 my-auto flex flex-col items-center justify-center gap-2 py-5">
                    <motion.div
                      layout
                      transition={{ type: "spring", stiffness: 380, damping: 30 }}
                      className={
                        isSeparate
                          ? "flex flex-wrap items-center justify-center gap-2"
                          : `flex flex-wrap items-center gap-3 border px-3 py-1.5 font-mono shadow-2xl tnum ${pillRadiusClass} ${th.bg} ${th.border} ${th.text}`
                      }
                    >
                      {visibleChips.map((k, idx) => renderChip(k, idx))}
                    </motion.div>
                    <span
                      className={`font-mono text-[10px] ${
                        theme === "light" ? "text-[#1e293b]/75" : "text-[#98a0ad]"
                      }`}
                    >
                      Snaps across multi-monitor edges · Auto-hides behind fullscreen apps
                    </span>
                  </div>
                ) : (
                  <div className="relative z-10 my-3 grid gap-2.5 sm:grid-cols-12">
                    {/* Simulated active workspace window so the desktop mockup never feels empty */}
                    <div
                      className={`min-w-0 sm:col-span-7 rounded-xl border p-3 font-mono text-[10.5px] ${
                        theme === "light"
                          ? "border-black/10 bg-white/75 text-[#0f172a]"
                          : "border-white/10 bg-[#0b0d13]/85 text-[#cfd6e3]"
                      }`}
                    >
                      <div className="mb-2 flex items-center justify-between border-b border-current/10 pb-1.5">
                        <span className="inline-flex items-center gap-1.5 font-semibold">
                          <Terminal className="h-3 w-3 text-[#f87171]" />
                          {profile === "compile"
                            ? "cargo build --release"
                            : profile === "idle"
                              ? "OmniMeter Background Service"
                              : "Workspace · Active Stream"}
                        </span>
                        <span className="text-[9.5px] opacity-65">Foreground</span>
                      </div>
                      <div className="space-y-1 text-[10px] opacity-85 tnum">
                        <div>
                          Active App:{" "}
                          <span className="font-semibold">
                            {profile === "compile"
                              ? "rustc.exe · 84% CPU"
                              : profile === "idle"
                                ? "Explorer · 6% CPU"
                                : "brave.exe (YouTube) · ↓46.8 MB/s"}
                          </span>
                        </div>
                        <div className="opacity-70">
                          Taskbar probe keeps pinned icons unobstructed beside clock
                        </div>
                      </div>
                    </div>

                    {/* Mini hardware spark card on desktop */}
                    <div
                      className={`sm:col-span-5 rounded-xl border p-3 font-mono text-[10.5px] tnum ${
                        theme === "light"
                          ? "border-black/10 bg-white/70 text-[#0f172a]"
                          : "border-white/10 bg-[#0b0d13]/80 text-[#cfd6e3]"
                      }`}
                    >
                      <div className="mb-1.5 flex items-center justify-between text-[9.5px] opacity-70">
                        <span>DIRECT2D LOOP</span>
                        <span>1.0 HZ</span>
                      </div>
                      <div className="flex items-baseline justify-between">
                        <span className="text-xs font-semibold">
                          {profile === "compile" ? "76°C Package" : `${base.temp}°C Package`}
                        </span>
                        <span className="text-[10px] text-[#34d399]">0 Resets</span>
                      </div>
                      <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-current/10">
                        <div
                          className="h-full rounded-full transition-all duration-500"
                          style={{
                            width: `${cpuPct}%`,
                            backgroundColor: cpuPct >= 75 ? "#fbbf24" : th.accent,
                          }}
                        />
                      </div>
                    </div>
                  </div>
                )}

                {/* Windows 11 Taskbar Surface */}
                <div
                  className={`relative z-10 flex flex-wrap items-center justify-between gap-3 rounded-xl border px-3 py-2 backdrop-blur-xl ${
                    theme === "light"
                      ? "border-black/10 bg-white/80 text-[#111827]"
                      : "border-white/10 bg-[#0b0c10]/90 text-white"
                  }`}
                >
                  <div className="hidden items-center gap-2 sm:flex">
                    <span className="h-6 w-6 rounded-md border border-current/15 bg-current/10" />
                    <span className="h-6 w-16 rounded-md border border-current/15 bg-current/10" />
                  </div>

                  {placement === "docked" ? (
                    <motion.div
                      layout
                      transition={{ type: "spring", stiffness: 380, damping: 30 }}
                      className={
                        isSeparate
                          ? "ml-auto flex flex-wrap items-center gap-1.5"
                          : `ml-auto flex flex-wrap items-center gap-3 border px-3 py-1.5 font-mono shadow-lg tnum ${pillRadiusClass} ${th.bg} ${th.border} ${th.text}`
                      }
                    >
                      {visibleChips.map((k, idx) => renderChip(k, idx))}
                    </motion.div>
                  ) : (
                    <span className="ml-auto font-mono text-[10px] opacity-60">
                      Pill detached to floating layer
                    </span>
                  )}

                  {/* Windows Tray Clock */}
                  <div className="hidden items-center gap-2 border-l border-current/10 pl-3 font-mono text-[11px] sm:flex">
                    <Wifi className="h-3.5 w-3.5 opacity-75" />
                    <div className="text-right leading-tight opacity-80">
                      <div>14:22</div>
                      <div className="text-[9px]">Dec 10</div>
                    </div>
                  </div>
                </div>
              </div>

              {/* Actual Captured Desktop Pill Previews (8 cards, uniform spacing & crisp contrast) */}
              <div>
                <div className="mb-2 flex items-center justify-between font-mono text-[11px] text-[#98a0ad]">
                  <span>Actual Windows 11 Direct2D Captures from Pill Studio:</span>
                  <span className="hidden text-white/60 sm:inline">Click card to audition preset</span>
                </div>
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                  {REAL_PILL_GALLERY.map((item) => {
                    const isMatched =
                      layout === item.preset.layout && theme === item.preset.theme;
                    return (
                      <button
                        key={item.label}
                        type="button"
                        onClick={() => {
                          setLayout(item.preset.layout);
                          setTheme(item.preset.theme);
                        }}
                        className={`flex flex-col justify-between gap-2 rounded-xl border bg-[#0d0e13] p-2.5 text-center transition ${
                          isMatched
                            ? "border-[#f87171]/70 ring-1 ring-[#f87171]/40"
                            : "border-white/[0.08] hover:border-white/25"
                        }`}
                      >
                        <div
                          className={`flex h-11 w-full items-center justify-center rounded-lg px-2 ${
                            item.lightWell
                              ? "bg-gradient-to-r from-[#dbe4f0] to-[#cbd5e1]"
                              : "bg-black/50"
                          }`}
                        >
                          <Image
                            src={item.src}
                            alt={item.label}
                            width={item.w}
                            height={52}
                            className="max-h-9 w-auto object-contain"
                          />
                        </div>
                        <div className="space-y-0.5">
                          <div className="truncate font-mono text-[10.5px] font-medium text-white">
                            {item.label}
                          </div>
                          <div className="truncate text-[9.5px] text-[#98a0ad]">
                            {item.hint}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
        </SpotlightCard>
      </div>
    </section>
  );
}
