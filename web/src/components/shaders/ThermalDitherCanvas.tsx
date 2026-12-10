"use client";

import { useEffect, useRef } from "react";

export type ShaderMode = "bayer" | "ascii" | "paper";

const BAYER_8X8 = [
  0, 48, 12, 60, 3, 51, 15, 63,
  32, 16, 44, 28, 35, 19, 47, 31,
  8, 56, 4, 52, 11, 59, 7, 55,
  40, 24, 36, 20, 43, 27, 39, 23,
  2, 50, 14, 62, 1, 49, 13, 61,
  34, 18, 46, 30, 33, 17, 45, 29,
  10, 58, 6, 54, 9, 57, 5, 53,
  42, 26, 38, 22, 41, 25, 37, 21,
];

const ASCII_RAMP = "  .:-=+*#%@░▒▓";

interface ThermalDitherCanvasProps {
  mode: ShaderMode;
  className?: string;
}

export function ThermalDitherCanvas({
  mode,
  className = "",
}: ThermalDitherCanvasProps) {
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
    let inView = true;
    let time = 0;
    let pointerX = 0.65;
    let pointerY = 0.4;
    let scrollFactor = 0;

    const resize = () => {
      const parent = canvas.parentElement;
      if (!parent) return;
      const rect = parent.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      canvas.width = Math.max(320, Math.floor((rect.width * dpr) / 2));
      canvas.height = Math.max(240, Math.floor((rect.height * dpr) / 2));
    };

    resize();

    const onPointerMove = (e: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      pointerX = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
      pointerY = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
    };

    const onScroll = () => {
      scrollFactor = Math.min(2.5, window.scrollY / 600);
    };

    const io = new IntersectionObserver(
      (entries) => {
        inView = entries[0]?.isIntersecting ?? true;
      },
      { threshold: 0.05 }
    );
    io.observe(canvas);

    window.addEventListener("resize", resize, { passive: true });
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("scroll", onScroll, { passive: true });

    const renderFrame = (t: number) => {
      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);

      if (mode === "ascii") {
        const cellW = Math.max(9, Math.floor(w / 72));
        const cellH = Math.max(12, Math.floor(cellW * 1.4));
        const cols = Math.ceil(w / cellW);
        const rows = Math.ceil(h / cellH);
        ctx.font = `500 ${Math.floor(cellH * 0.78)}px "JetBrains Mono", monospace`;
        ctx.textBaseline = "top";

        for (let r = 0; r < rows; r++) {
          const ny = r / rows;
          for (let c = 0; c < cols; c++) {
            const nx = c / cols;
            const dx = nx - pointerX;
            const dy = ny - pointerY;
            const dist = Math.hypot(dx, dy);
            const wave =
              Math.sin(nx * 6.5 - t * 0.9 + ny * 2.2) * 0.4 +
              Math.cos(ny * 8.0 + t * 0.7 - scrollFactor * 2.0) * 0.35 +
              Math.exp(-dist * 4.2) * 0.85;
            const norm = Math.max(0, Math.min(1, (wave + 0.7) / 1.85));
            const idx = Math.floor(norm * (ASCII_RAMP.length - 1));
            const ch = ASCII_RAMP[idx];
            if (ch === " ") continue;

            if (dist < 0.24 || norm > 0.78) {
              ctx.fillStyle = `rgba(248, 113, 113, ${(0.14 + norm * 0.42).toFixed(2)})`;
            } else if (norm > 0.56) {
              ctx.fillStyle = `rgba(56, 189, 248, ${(0.08 + norm * 0.24).toFixed(2)})`;
            } else {
              ctx.fillStyle = `rgba(148, 163, 184, ${(0.04 + norm * 0.14).toFixed(2)})`;
            }
            ctx.fillText(ch, c * cellW, r * cellH);
          }
        }
      } else if (mode === "paper") {
        // Layered flowing optical thermal ribbons inspired by shaders.paper.design & scrollshaders
        const bands = 6;
        for (let b = 0; b < bands; b++) {
          const phase = t * (0.28 + b * 0.06) + b * 1.15 + scrollFactor * 1.3;
          ctx.beginPath();
          const baseY = h * (0.22 + b * 0.11);
          ctx.moveTo(0, h);
          for (let x = 0; x <= w; x += 12) {
            const nx = x / w;
            const pull =
              Math.exp(-Math.hypot(nx - pointerX, baseY / h - pointerY) * 3.8) *
              36;
            const y =
              baseY +
              Math.sin(nx * 5.2 + phase) * 26 +
              Math.cos(nx * 9.1 - phase * 0.7) * 12 -
              pull;
            ctx.lineTo(x, y);
          }
          ctx.lineTo(w, h);
          ctx.closePath();
          const isCoral = b % 2 === 0;
          ctx.fillStyle = isCoral
            ? `rgba(248, 113, 113, ${(0.032 + b * 0.009).toFixed(3)})`
            : `rgba(56, 189, 248, ${(0.025 + b * 0.008).toFixed(3)})`;
          ctx.fill();

          ctx.strokeStyle = isCoral
            ? "rgba(248, 113, 113, 0.22)"
            : "rgba(56, 189, 248, 0.18)";
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      } else {
        // Bayer 8x8 Ordered Dither thermal field inspired by dithercn.dev & OmniMeter Studio
        const step = Math.max(4, Math.floor(w / 112));
        const cols = Math.ceil(w / step);
        const rows = Math.ceil(h / step);

        for (let r = 0; r < rows; r++) {
          const ny = r / rows;
          for (let c = 0; c < cols; c++) {
            const nx = c / cols;
            const dx = nx - pointerX;
            const dy = (ny - pointerY) * (h / Math.max(w, 1));
            const dist = Math.hypot(dx, dy);

            const ridge =
              Math.sin(nx * 4.5 - t * 0.55 + Math.cos(ny * 3.2 + t * 0.3)) * 0.5 +
              0.5;
            const scrollWave =
              Math.cos((nx + ny) * 5.0 + t * 0.4 + scrollFactor * 2.2) * 0.5 +
              0.5;
            const heat =
              ridge * 0.42 +
              scrollWave * 0.28 +
              Math.exp(-dist * 4.6) * 0.62 -
              ny * 0.18;

            const threshold = BAYER_8X8[(r & 7) * 8 + (c & 7)] / 64;
            if (heat > threshold + 0.18) {
              const hot = dist < 0.28 || heat > 0.86;
              const cool = !hot && scrollWave > 0.62;
              if (hot) {
                ctx.fillStyle = `rgba(248, 113, 113, ${Math.min(
                  0.46,
                  0.14 + (heat - threshold) * 0.45
                ).toFixed(2)})`;
              } else if (cool) {
                ctx.fillStyle = "rgba(56, 189, 248, 0.20)";
              } else {
                ctx.fillStyle = "rgba(255, 255, 255, 0.085)";
              }
              ctx.fillRect(c * step, r * step, step - 1, step - 1);
            }
          }
        }
      }
    };

    if (prefersReduced) {
      renderFrame(0.6);
      return () => {
        io.disconnect();
        window.removeEventListener("resize", resize);
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("scroll", onScroll);
      };
    }

    let lastTs = performance.now();
    const tick = (now: number) => {
      const dt = Math.min(0.05, (now - lastTs) / 1000);
      lastTs = now;
      if (inView && !document.hidden) {
        time += dt;
        renderFrame(time);
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);

    return () => {
      cancelAnimationFrame(rafId);
      io.disconnect();
      window.removeEventListener("resize", resize);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("scroll", onScroll);
    };
  }, [mode]);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className={`pointer-events-none select-none ${className}`}
    />
  );
}
