"use client";

import Image from "next/image";
import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Check, ChevronLeft, ChevronRight, Maximize2, X } from "lucide-react";
import { STUDIO_SCREENS } from "@/data/release";
import { SpotlightCard } from "@/components/SpotlightCard";

export function StudioAtlasStage() {
  const [activeId, setActiveId] = useState(STUDIO_SCREENS[0].id);
  const [zoomed, setZoomed] = useState(false);

  const activeIdx = Math.max(
    0,
    STUDIO_SCREENS.findIndex((s) => s.id === activeId)
  );
  const active = STUDIO_SCREENS[activeIdx] ?? STUDIO_SCREENS[0];

  const stepScreen = (delta: number) => {
    const next =
      STUDIO_SCREENS[(activeIdx + delta + STUDIO_SCREENS.length) % STUDIO_SCREENS.length];
    if (next) setActiveId(next.id);
  };

  useEffect(() => {
    if (!zoomed) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setZoomed(false);
      else if (e.key === "ArrowLeft")
        setActiveId(
          STUDIO_SCREENS[
            (activeIdx - 1 + STUDIO_SCREENS.length) % STUDIO_SCREENS.length
          ].id
        );
      else if (e.key === "ArrowRight")
        setActiveId(
          STUDIO_SCREENS[(activeIdx + 1) % STUDIO_SCREENS.length].id
        );
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [zoomed, activeIdx]);

  return (
    <section
      id="studio-atlas"
      className="border-b border-white/[0.08] bg-[#070709] py-16 sm:py-24"
    >
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-8 flex flex-col justify-between gap-4 sm:flex-row sm:items-end">
          <div className="space-y-2">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#38bdf8]">
              [02 // GPUI Studio Feature Atlas]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Nine Purpose-Built Surfaces. Instant Navigation.
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              Real screenshots captured directly from <span className="text-white">omnimeter-studio.exe</span> on
              Windows 11 — click any view below to inspect its telemetry workflow.
            </p>
          </div>
          <div className="font-mono text-xs text-[#98a0ad]">
            Use <span className="text-white">Ctrl+1..Ctrl+9</span> in desktop app
          </div>
        </div>

        {/* Selector Tab Rail */}
        <div className="mb-6 flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-white/[0.08] bg-[#111216] p-1.5">
          <div className="flex flex-wrap gap-1.5">
            {STUDIO_SCREENS.map((screen) => {
              const isActive = screen.id === active.id;
              return (
                <button
                  key={screen.id}
                  type="button"
                  onClick={() => setActiveId(screen.id)}
                  className={`relative flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-[11px] font-medium transition sm:gap-2 sm:px-3 sm:py-2 sm:text-xs ${
                    isActive ? "text-white" : "text-[#98a0ad] hover:text-white"
                  }`}
                >
                  {isActive && (
                    <motion.span
                      layoutId="atlas-active-tab"
                      className="absolute inset-0 rounded-xl border border-white/15 bg-white/[0.08]"
                      transition={{ type: "spring", stiffness: 440, damping: 34 }}
                    />
                  )}
                  <span
                    className="relative z-10 h-1.5 w-1.5 rounded-full"
                    style={{ backgroundColor: screen.accent }}
                  />
                  <span className="relative z-10">{screen.title}</span>
                  <span className="relative z-10 hidden font-mono text-[10px] text-[#98a0ad] sm:inline">
                    {screen.shortcut}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="hidden items-center gap-1 pr-1 xl:flex">
            <button
              type="button"
              onClick={() => stepScreen(-1)}
              className="rounded-lg border border-white/10 bg-black/40 p-1.5 text-[#98a0ad] transition hover:border-white/25 hover:text-white"
              aria-label="Previous surface"
            >
              <ChevronLeft className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => stepScreen(1)}
              className="rounded-lg border border-white/10 bg-black/40 p-1.5 text-[#98a0ad] transition hover:border-white/25 hover:text-white"
              aria-label="Next surface"
            >
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {/* Main Showcase Panel (constant locked height across all 9 views) */}
        <SpotlightCard
          className="p-4 sm:p-6"
          spotlightColor={`${active.accent}22`}
        >
          <div className="grid items-stretch gap-6 lg:grid-cols-12">
            <div className="flex min-w-0 flex-col justify-between gap-4 lg:min-h-[468px] lg:col-span-4">
              <div className="space-y-3">
                <div className="inline-flex items-center gap-2 rounded-full border border-white/10 bg-black/50 px-2.5 py-1 font-mono text-[11px] text-[#98a0ad]">
                  <span
                    className="h-2 w-2 rounded-full"
                    style={{ backgroundColor: active.accent }}
                  />
                  <span>{active.shortcut}</span>
                  <span className="text-white/25">·</span>
                  <span className="text-white/60">
                    {activeIdx + 1} / {STUDIO_SCREENS.length}
                  </span>
                </div>
                <h3 className="text-xl font-semibold text-white sm:text-2xl">
                  {active.title}
                </h3>
                <p className="min-h-[44px] text-sm leading-relaxed text-[#98a0ad]">
                  {active.subtitle}
                </p>
              </div>

              <div className="space-y-2.5 rounded-xl border border-white/[0.07] bg-black/45 p-4 lg:flex-1">
                {active.bullets.map((line) => (
                  <div
                    key={line}
                    className="flex items-start gap-2.5 text-xs leading-relaxed text-[#c6ccd6]"
                  >
                    <Check
                      className="mt-0.5 h-3.5 w-3.5 shrink-0"
                      style={{ color: active.accent }}
                    />
                    <span>{line}</span>
                  </div>
                ))}
              </div>

              <div className="flex items-center justify-between gap-2">
                <button
                  type="button"
                  onClick={() => setZoomed(true)}
                  className="inline-flex w-fit items-center gap-2 rounded-lg border border-white/10 bg-white/[0.04] px-3 py-1.5 text-xs text-white transition hover:bg-white/[0.09]"
                >
                  <Maximize2 className="h-3.5 w-3.5" />
                  <span>Inspect full resolution</span>
                </button>
                <div className="flex items-center gap-1 xl:hidden">
                  <button
                    type="button"
                    onClick={() => stepScreen(-1)}
                    className="rounded-lg border border-white/10 bg-white/[0.04] p-1.5 text-[#98a0ad] hover:text-white"
                    aria-label="Previous view"
                  >
                    <ChevronLeft className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => stepScreen(1)}
                    className="rounded-lg border border-white/10 bg-white/[0.04] p-1.5 text-[#98a0ad] hover:text-white"
                    aria-label="Next view"
                  >
                    <ChevronRight className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            </div>

            <div className="min-w-0 lg:col-span-8">
              <div
                onClick={() => setZoomed(true)}
                className="group relative h-[260px] w-full cursor-zoom-in overflow-hidden rounded-xl border border-white/10 bg-[#070709] sm:h-[400px] lg:h-[468px]"
              >
                {STUDIO_SCREENS.map((screen) => {
                  const isCurrent = screen.id === active.id;
                  const isOverlayBar = screen.id === "osd";
                  const isPalette = screen.id === "hud";
                  return (
                    <div
                      key={screen.id}
                      aria-hidden={!isCurrent}
                      className={`absolute inset-0 flex flex-col items-center justify-center p-2.5 transition-all duration-300 ease-out sm:p-4 ${
                        isCurrent
                          ? "z-10 scale-100 opacity-100"
                          : "pointer-events-none z-0 scale-[0.985] opacity-0"
                      }`}
                    >
                      {isOverlayBar ? (
                        <div className="relative flex h-full w-full flex-col justify-between gap-3 overflow-hidden rounded-xl border border-white/10 bg-[radial-gradient(ellipse_at_top_right,rgba(52,211,153,0.14),rgba(10,12,18,0.96)_60%)] p-4 sm:p-6">
                          <div className="flex flex-col gap-3">
                            <span className="w-fit rounded-md border border-white/10 bg-black/60 px-2.5 py-1 font-mono text-[10px] text-[#98a0ad]">
                              BORDERLESS DX12 VIEWPORT · CLICK-THROUGH OVERLAY (WS_EX_TRANSPARENT)
                            </span>
                            <div className="w-fit max-w-full rounded-xl border border-[#34d399]/30 bg-black/75 p-2 shadow-2xl">
                              <Image
                                src={screen.image}
                                alt={`${screen.title} inside OmniMeter Studio`}
                                width={1777}
                                height={60}
                                loading="eager"
                                className="h-auto max-h-10 w-auto max-w-full object-contain"
                              />
                            </div>
                          </div>
                          <div className="grid gap-3 sm:grid-cols-3">
                            <div className="rounded-xl border border-white/[0.08] bg-black/55 p-3">
                              <div className="font-mono text-[10px] text-[#34d399]">PRESENT/S HOOKLESS</div>
                              <div className="mt-1 text-xs text-[#d1d5db]">
                                Reads DXGI Present telemetry out-of-process without injecting game DLLs or anti-cheat triggers.
                              </div>
                            </div>
                            <div className="rounded-xl border border-white/[0.08] bg-black/55 p-3">
                              <div className="font-mono text-[10px] text-[#38bdf8]">4 CORNER ANCHORS</div>
                              <div className="mt-1 text-xs text-[#d1d5db]">
                                Pin top-left, top-right, bottom-left, or bottom-right with customizable translucency &amp; hotkey toggle.
                              </div>
                            </div>
                            <div className="rounded-xl border border-white/[0.08] bg-black/55 p-3">
                              <div className="font-mono text-[10px] text-[#fbbf24]">SHARED METRIC CHIPS</div>
                              <div className="mt-1 text-xs text-[#d1d5db]">
                                Show Present FPS, frametime ms, CPU/GPU temps, VRAM, Ping, Disk, or Battery charge cleanly.
                              </div>
                            </div>
                          </div>
                        </div>
                      ) : (
                        <Image
                          src={screen.image}
                          alt={`${screen.title} inside OmniMeter Studio`}
                          width={1280}
                          height={800}
                          loading="eager"
                          className={`h-full w-full rounded-lg object-contain ${
                            isPalette ? "max-h-[390px] max-w-[760px]" : ""
                          }`}
                        />
                      )}
                    </div>
                  );
                })}
                <span className="pointer-events-none absolute bottom-3 right-3 z-20 inline-flex items-center gap-1.5 rounded-full border border-white/15 bg-black/75 px-2.5 py-1 font-mono text-[10px] text-[#c6ccd6] opacity-0 backdrop-blur-md transition group-hover:opacity-100">
                  <Maximize2 className="h-3 w-3 text-white" />
                  <span>Zoom view</span>
                </span>
              </div>
            </div>
          </div>
        </SpotlightCard>
      </div>

      {/* Lightbox Modal */}
      {zoomed && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/85 p-4 backdrop-blur-md"
          onClick={() => setZoomed(false)}
        >
          <div
            className="relative max-h-[92vh] max-w-6xl overflow-hidden rounded-2xl border border-white/15 bg-[#111216] p-3"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="mb-2 flex items-center justify-between gap-3 px-2">
              <div className="text-xs font-medium text-white">
                {active.title} <span className="font-mono text-[#98a0ad]">({active.shortcut})</span>
              </div>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => stepScreen(-1)}
                  className="rounded-lg border border-white/10 p-1.5 text-[#98a0ad] hover:bg-white/10 hover:text-white"
                  aria-label="Previous Studio view"
                >
                  <ChevronLeft className="h-4 w-4" />
                </button>
                <button
                  type="button"
                  onClick={() => stepScreen(1)}
                  className="rounded-lg border border-white/10 p-1.5 text-[#98a0ad] hover:bg-white/10 hover:text-white"
                  aria-label="Next Studio view"
                >
                  <ChevronRight className="h-4 w-4" />
                </button>
                <button
                  type="button"
                  onClick={() => setZoomed(false)}
                  className="rounded-lg p-1.5 text-[#98a0ad] hover:bg-white/10 hover:text-white"
                  aria-label="Close zoom modal"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>
            <Image
              src={active.image}
              alt={active.title}
              width={1600}
              height={1000}
              className="max-h-[82vh] w-auto rounded-xl object-contain"
            />
          </div>
        </div>
      )}
    </section>
  );
}
