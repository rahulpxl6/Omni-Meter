"use client";

import { useEffect, useRef } from "react";

interface ScrollShaderDividerProps {
  label?: string;
  accent?: string;
}

const BAYER_4X4 = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/**
 * Compact scroll-reactive ordered-dither horizon divider inspired by scrollshaders.com & dithercn.dev.
 */
export function ScrollShaderDivider({
  label = "1 HZ TELEMETRY PIPELINE · LOCK-FREE SHARED MEMORY",
  accent = "#38bdf8",
}: ScrollShaderDividerProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const prefersReduced =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    let rafId = 0;

    const draw = () => {
      const rect = canvas.getBoundingClientRect();
      const w = (canvas.width = Math.max(240, Math.floor(rect.width / 2)));
      const h = (canvas.height = 24);
      ctx.clearRect(0, 0, w, h);

      const vh = Math.max(1, window.innerHeight);
      const progress = Math.max(-1, Math.min(2, (vh - rect.top) / (vh + rect.height)));
      const step = 3;
      const cols = Math.ceil(w / step);
      const rows = Math.ceil(h / step);

      for (let r = 0; r < rows; r++) {
        const ny = r / rows;
        const centerDist = Math.abs(ny - 0.5) * 2;
        for (let c = 0; c < cols; c++) {
          const nx = c / cols;
          const wave =
            Math.sin(nx * 10 + progress * 6.0) * 0.32 +
            Math.cos(nx * 21 - progress * 4.2) * 0.18 +
            0.48 -
            centerDist * 0.72;
          const bayer = BAYER_4X4[(r & 3) * 4 + (c & 3)] / 16;
          if (wave > bayer) {
            ctx.fillStyle =
              wave > 0.7
                ? "rgba(248, 113, 113, 0.36)"
                : "rgba(56, 189, 248, 0.24)";
            ctx.fillRect(c * step, r * step, step - 1, step - 1);
          }
        }
      }
    };

    const schedule = () => {
      if (prefersReduced || rafId) return;
      rafId = requestAnimationFrame(() => {
        rafId = 0;
        draw();
      });
    };

    draw();
    window.addEventListener("scroll", schedule, { passive: true });
    window.addEventListener("resize", schedule, { passive: true });
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      window.removeEventListener("scroll", schedule);
      window.removeEventListener("resize", schedule);
    };
  }, []);

  return (
    <div className="relative overflow-hidden border-y border-white/[0.06] bg-[#070709] py-2.5">
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 h-full w-full opacity-65"
      />
      <div className="relative z-10 mx-auto flex max-w-7xl items-center justify-between gap-2 px-4 font-mono text-[10px] tracking-widest text-[#98a0ad] sm:px-6">
        <span className="inline-flex min-w-0 max-w-full items-center gap-2 rounded-full border border-white/10 bg-[#09090b]/90 px-2.5 py-0.5 backdrop-blur-sm">
          <span className="h-1.5 w-1.5 shrink-0 rounded-full" style={{ backgroundColor: accent }} />
          <span className="truncate">{label}</span>
        </span>
        <span className="hidden rounded-full border border-white/10 bg-[#09090b]/90 px-2.5 py-0.5 text-white/60 backdrop-blur-sm sm:inline-block">
          ZERO CHROMIUM · ZERO ELECTRON · DIRECT2D + DX11 GPUI
        </span>
      </div>
    </div>
  );
}
