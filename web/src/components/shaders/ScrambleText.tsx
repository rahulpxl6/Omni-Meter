"use client";

import { useCallback, useEffect, useRef, useState } from "react";

const LOWER_GLYPHS = "abcdefghijklmnopqrstuvwxyz";
const UPPER_GLYPHS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGIT_GLYPHS = "0123456789";

function pickMatchingGlyph(char: string, seed: number): string {
  if (char >= "A" && char <= "Z") {
    return UPPER_GLYPHS[seed % UPPER_GLYPHS.length];
  }
  if (char >= "a" && char <= "z") {
    return LOWER_GLYPHS[seed % LOWER_GLYPHS.length];
  }
  if (char >= "0" && char <= "9") {
    return DIGIT_GLYPHS[seed % DIGIT_GLYPHS.length];
  }
  return char;
}

function scrambleFrame(target: string, step: number): string {
  return target
    .split("")
    .map((char, idx) => {
      if (char === " " || char === "/" || char === "·" || char === "." || char === ",") {
        return char;
      }
      if (idx < step) return char;
      return pickMatchingGlyph(char, Math.floor(idx * 7 + step * 5));
    })
    .join("");
}

interface ScrambleTextProps {
  text: string;
  className?: string;
  triggerOnHover?: boolean;
  animateOnMount?: boolean;
}

export function ScrambleText({
  text,
  className = "",
  triggerOnHover = true,
  animateOnMount = false,
}: ScrambleTextProps) {
  const [scrambled, setScrambled] = useState<string | null>(null);
  const timerRef = useRef<number | null>(null);

  const beginAnimation = useCallback(() => {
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
      step += 0.9;
      if (step >= total) {
        if (timerRef.current) window.clearInterval(timerRef.current);
        timerRef.current = null;
        setScrambled(null);
      } else {
        setScrambled(scrambleFrame(text, step));
      }
    }, 22);
  }, [text]);

  useEffect(() => {
    if (!animateOnMount) return;
    beginAnimation();
    return () => {
      if (timerRef.current) {
        window.clearInterval(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [animateOnMount, beginAnimation]);

  return (
    <span
      className={className}
      onMouseEnter={triggerOnHover ? beginAnimation : undefined}
    >
      {scrambled ?? text}
    </span>
  );
}
