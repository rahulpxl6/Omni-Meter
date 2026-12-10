"use client";

interface BorderBeamProps {
  className?: string;
  colorFrom?: string;
  colorTo?: string;
  durationSecs?: number;
}

/**
 * Animated conic border beam inspired by Aceternity / 21st.dev.
 * Traces only the 1px outer perimeter using CSS mask compositing.
 */
export function BorderBeam({
  className = "",
  colorFrom = "#f87171",
  colorTo = "#38bdf8",
  durationSecs = 7,
}: BorderBeamProps) {
  return (
    <div
      aria-hidden="true"
      className={`pointer-events-none absolute inset-0 overflow-hidden rounded-[inherit] p-[1px] ${className}`}
      style={{
        WebkitMask:
          "linear-gradient(#fff 0 0) content-box, linear-gradient(#fff 0 0)",
        WebkitMaskComposite: "xor",
        maskComposite: "exclude",
      }}
    >
      <div
        className="omni-border-beam absolute left-1/2 top-1/2 aspect-square w-[180%] -translate-x-1/2 -translate-y-1/2"
        style={{
          background: `conic-gradient(from 0deg, transparent 0deg, transparent 275deg, ${colorFrom} 318deg, ${colorTo} 348deg, transparent 360deg)`,
          animationDuration: `${durationSecs}s`,
        }}
      />
    </div>
  );
}
