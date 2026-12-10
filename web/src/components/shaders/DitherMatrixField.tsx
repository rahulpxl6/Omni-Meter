"use client";

import { useEffect, useRef } from "react";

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

interface DitherMatrixFieldProps {
  /** Normalized focal X coordinate (0..1) highlighted by the ordered dither field. */
  focalX?: number;
  /** Normalized focal Y coordinate (0..1) highlighted by the ordered dither field. */
  focalY?: number;
  /** Comma-separated RGB triplet, e.g. "248, 113, 113". */
  accentRgb?: string;
  /** Secondary RGB triplet for cool contour harmonic contrast. */
  secondaryRgb?: string;
  /** Peak opacity multiplier (0..1). */
  intensity?: number;
  className?: string;
}

/**
 * Interactive Bayer 8x8 ordered-dither shader field inspired by dithercn.dev & shaders.paper.design.
 * Reacts to both pointer proximity and active architecture subsystem coordinates.
 */
export function DitherMatrixField({
  focalX = 0.5,
  focalY = 0.45,
  accentRgb = "248, 113, 113",
  secondaryRgb = "56, 189, 248",
  intensity = 0.42,
  className = "",
}: DitherMatrixFieldProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const focalRef = useRef({ x: focalX, y: focalY, accentRgb, secondaryRgb, intensity });

  useEffect(() => {
    focalRef.current = { x: focalX, y: focalY, accentRgb, secondaryRgb, intensity };
  }, [focalX, focalY, accentRgb, secondaryRgb, intensity]);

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
    let pointerX = -1;
    let pointerY = -1;

    const resize = () => {
      const parent = canvas.parentElement;
      if (!parent) return;
      const rect = parent.getBoundingClientRect();
      canvas.width = Math.max(220, Math.floor(rect.width / 2));
      canvas.height = Math.max(140, Math.floor(rect.height / 2));
    };

    resize();

    const onPointerMove = (e: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      if (
        e.clientX >= rect.left &&
        e.clientX <= rect.right &&
        e.clientY >= rect.top &&
        e.clientY <= rect.bottom
      ) {
        pointerX = (e.clientX - rect.left) / rect.width;
        pointerY = (e.clientY - rect.top) / rect.height;
      } else {
        pointerX = -1;
        pointerY = -1;
      }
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

    const renderFrame = (t: number) => {
      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);

      const { x: fx, y: fy, accentRgb: rgbA, secondaryRgb: rgbB, intensity: alpha } =
        focalRef.current;
      const aspect = h / Math.max(w, 1);
      const step = 4;
      const cols = Math.ceil(w / step);
      const rows = Math.ceil(h / step);

      for (let r = 0; r < rows; r++) {
        const ny = r / rows;
        for (let c = 0; c < cols; c++) {
          const nx = c / cols;
          const fDist = Math.hypot(nx - fx, (ny - fy) * aspect);
          const pDist =
            pointerX >= 0
              ? Math.hypot(nx - pointerX, (ny - pointerY) * aspect)
              : 9;

          const wave =
            Math.sin(nx * 7.2 + t * 0.8 + Math.cos(ny * 4.5 - t * 0.45)) * 0.25 +
            0.3;
          const focalHalo = Math.exp(-fDist * 3.8) * 0.72;
          const pointerHalo = pointerX >= 0 ? Math.exp(-pDist * 5.2) * 0.58 : 0;
          const energy = wave + focalHalo + pointerHalo;

          const threshold = BAYER_8X8[(r & 7) * 8 + (c & 7)] / 64;
          if (energy > threshold + 0.22) {
            const strong = focalHalo > 0.26 || pointerHalo > 0.24;
            const normAlpha = Math.min(alpha, 0.08 + (energy - threshold) * alpha);
            ctx.fillStyle = strong
              ? `rgba(${rgbA}, ${normAlpha.toFixed(3)})`
              : `rgba(${rgbB}, ${(normAlpha * 0.55).toFixed(3)})`;
            ctx.fillRect(c * step, r * step, step - 1, step - 1);
          }
        }
      }
    };

    if (prefersReduced) {
      renderFrame(0.4);
      return () => {
        io.disconnect();
        window.removeEventListener("resize", resize);
        window.removeEventListener("pointermove", onPointerMove);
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
    };
  }, []);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className={`pointer-events-none select-none ${className}`}
    />
  );
}
