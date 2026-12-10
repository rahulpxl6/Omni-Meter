"use client";

import { useEffect, useRef, useState } from "react";

const GLYPHS = "0123456789ABCDEF░▒▓█#%";

function scrambleFrame(target: string, step: number): string {
  return target
    .split("")
    .map((char, idx) => {
      if (char === " " || char === "/" || char === "·") return char;
      if (idx < step) return char;
      return GLYPHS[Math.floor((idx * 7 + step * 5) % GLYPHS.length)];
    })
    .join("");
}

interface ScrambleTextProps {
  text: string;
  className?: string;
  triggerOnHover?: boolean;
}

export function ScrambleText({
  text,
  className = "",
  triggerOnHover = true,
}: ScrambleTextProps) {
  const [display, setDisplay] = useState(text);
  const timerRef = useRef<number | null>(null);

  const beginAnimation = () => {
    if (
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      return;
    }
    if (timerRef.current) window.clearInterval(timerRef.current);
    let step = 0;
    const total = Math.max(10, text.length);
    timerRef.current = window.setInterval(() => {
      step += 0.65;
      if (step >= total) {
        if (timerRef.current) window.clearInterval(timerRef.current);
        timerRef.current = null;
        setDisplay(text);
      } else {
        setDisplay(scrambleFrame(text, step));
      }
    }, 24);
  };

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      return;
    }
    let step = 0;
    const total = Math.max(10, text.length);
    const id = window.setInterval(() => {
      step += 0.65;
      if (step >= total) {
        window.clearInterval(id);
        setDisplay(text);
      } else {
        setDisplay(scrambleFrame(text, step));
      }
    }, 24);
    return () => window.clearInterval(id);
  }, [text]);

  return (
    <span
      className={className}
      onMouseEnter={triggerOnHover ? beginAnimation : undefined}
    >
      {display}
    </span>
  );
}
