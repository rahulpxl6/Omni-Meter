"use client";

import { useEffect, useRef } from "react";

export type ShaderMode = "paper";

interface ThermalDitherCanvasProps {
  mode?: ShaderMode;
  className?: string;
}

export function ThermalDitherCanvas({
  mode = "paper",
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
      void mode;
      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);

      // Layered flowing optical thermal contour ribbons inspired by shaders.paper.design & scrollshaders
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
