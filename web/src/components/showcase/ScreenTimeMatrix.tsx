"use client";

import { useState } from "react";
import { Monitor, Terminal } from "lucide-react";
import { SpotlightCard } from "@/components/SpotlightCard";
import { useViewDensity } from "@/components/ViewDensityProvider";

interface Scenario {
  id: string;
  label: string;
  desc: string;
  apps: {
    name: string;
    context: string;
    state: "Focused" | "Visible Split" | "Background Work" | "Minimized";
    color: string;
    sharePct: number;
    note: string;
  }[];
}

const SCENARIOS: Scenario[] = [
  {
    id: "dev",
    label: "Coding + Split Docs",
    desc: "Building Rust in Antigravity with documentation open beside it and Spotify streaming audio.",
    apps: [
      {
        name: "Antigravity IDE",
        context: "Code & Dev · omnimeter workspace",
        state: "Focused",
        color: "#f87171",
        sharePct: 100,
        note: "Receiving keyboard & pointer focus",
      },
      {
        name: "Google Chrome",
        context: "Code & Dev · docs.rs / crates.io",
        state: "Visible Split",
        color: "#38bdf8",
        sharePct: 78,
        note: "Visible non-minimized split window",
      },
      {
        name: "cargo.exe / rustc",
        context: "System Build Job",
        state: "Background Work",
        color: "#fbbf24",
        sharePct: 64,
        note: "Active CPU & disk I/O while behind",
      },
      {
        name: "WhatsApp Desktop",
        context: "Communication",
        state: "Minimized",
        color: "#71717a",
        sharePct: 14,
        note: "Parked quietly in taskbar",
      },
    ],
  },
  {
    id: "study",
    label: "Research + Lecture",
    desc: "Watching an AI research talk on half your display while taking Markdown notes in the foreground.",
    apps: [
      {
        name: "Obsidian / Notes",
        context: "Writing & Notes",
        state: "Focused",
        color: "#f87171",
        sharePct: 100,
        note: "Active typing surface",
      },
      {
        name: "Brave Browser",
        context: "AI & Research · YouTube Lecture",
        state: "Visible Split",
        color: "#38bdf8",
        sharePct: 86,
        note: "Pinned side-by-side playback",
      },
      {
        name: "Cloud Sync Agent",
        context: "Utilities",
        state: "Background Work",
        color: "#fbbf24",
        sharePct: 35,
        note: "Uploading backup blocks in background",
      },
      {
        name: "Spotify Desktop",
        context: "Audio · Focus Instrumentals",
        state: "Minimized",
        color: "#71717a",
        sharePct: 18,
        note: "Playing quiet ambient audio in tray",
      },
    ],
  },
  {
    id: "game",
    label: "Gaming + Voice Call",
    desc: "Fullscreen match with DXGI Gaming OSD active, Discord voice channel & OBS replay buffer.",
    apps: [
      {
        name: "Game Engine x64",
        context: "Gaming · DXGI 144 Hz",
        state: "Focused",
        color: "#f87171",
        sharePct: 100,
        note: "Exclusive foreground window",
      },
      {
        name: "Discord",
        context: "Communication · Voice Channel",
        state: "Background Work",
        color: "#fbbf24",
        sharePct: 58,
        note: "Active audio stream + network sockets",
      },
      {
        name: "OBS Replay Buffer",
        context: "Recording · Background Capture",
        state: "Background Work",
        color: "#38bdf8",
        sharePct: 36,
        note: "Encoding rolling NVENC buffer quietly",
      },
      {
        name: "Steam Client",
        context: "Games & Launchers",
        state: "Minimized",
        color: "#71717a",
        sharePct: 22,
        note: "Minimized tray host",
      },
    ],
  },
];

export function ScreenTimeMatrix() {
  const { isSimple } = useViewDensity();
  const [selected, setSelected] = useState(SCENARIOS[0].id);
  const current = SCENARIOS.find((s) => s.id === selected) ?? SCENARIOS[0];

  return (
    <section className="border-b border-white/[0.08] bg-[#09090b] py-16 sm:py-24">
      <div className="mx-auto max-w-7xl px-4 sm:px-6">
        <div className="mb-10 grid gap-6 lg:grid-cols-12 lg:items-end">
          <div className="min-w-0 space-y-2 lg:col-span-7">
            <div className="font-mono text-[11px] uppercase tracking-widest text-[#34d399]">
              [05 // Desktop-Native Screen Time]
            </div>
            <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-4xl">
              Phones Have One App On Screen. PCs Don&apos;t.
            </h2>
            <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
              {isSimple
                ? "Phones show one app at a time; PCs run side-by-side windows, background compiles, and music together. OmniMeter tracks each state fairly while respecting Privacy Pause and InPrivate tabs."
                : "Phone wellbeing trackers fall apart on Windows because you split-screen docs, compile in background terminals, and stream voice chats simultaneously. OmniMeter separates every state cleanly — with Privacy Pause, custom exclusions, and local Site & Workspace grouping."}
            </p>
          </div>

          <div className="flex min-w-0 flex-wrap gap-1.5 lg:col-span-5 lg:justify-end">
            {SCENARIOS.map((sc) => (
              <button
                key={sc.id}
                type="button"
                onClick={() => setSelected(sc.id)}
                className={`rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                  selected === sc.id
                    ? "border-[#34d399]/50 bg-[#34d399]/15 text-white"
                    : "border-white/10 bg-[#111216] text-[#98a0ad] hover:text-white"
                }`}
              >
                {sc.label}
              </button>
            ))}
          </div>
        </div>

        <SpotlightCard className="p-5 sm:p-6" spotlightColor="rgba(52, 211, 153, 0.12)">
          <div className="mb-5 flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] pb-4">
            <div className="flex items-center gap-2.5 text-sm text-white">
              <Monitor className="h-4 w-4 text-[#34d399]" />
              <span>{current.desc}</span>
            </div>
            <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-[#98a0ad]">
              <Terminal className="h-3.5 w-3.5" />
              100% local · InPrivate &amp; Privacy Pause built-in
            </span>
          </div>

          <div className="grid gap-3 md:grid-cols-2">
            {current.apps.map((app) => (
              <div
                key={app.name}
                className="min-w-0 rounded-xl border border-white/[0.07] bg-black/50 p-4"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="text-sm font-semibold text-white">{app.name}</div>
                    <div className="font-mono text-[11px] text-[#98a0ad]">{app.context}</div>
                  </div>
                  <span
                    className="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium"
                    style={{
                      borderColor: `${app.color}55`,
                      backgroundColor: `${app.color}1a`,
                      color: app.state === "Minimized" ? "#d4d4d8" : app.color,
                    }}
                  >
                    <span
                      className="h-1.5 w-1.5 rounded-full"
                      style={{ backgroundColor: app.color }}
                    />
                    {app.state}
                  </span>
                </div>

                <div className="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
                  <div
                    className="h-full rounded-full transition-all duration-500"
                    style={{
                      width: `${app.sharePct}%`,
                      backgroundColor: app.color,
                    }}
                  />
                </div>
                <div className="mt-2 font-mono text-[10.5px] text-[#98a0ad]">{app.note}</div>
              </div>
            ))}
          </div>

          <div className="mt-4 grid gap-2 rounded-xl border border-white/[0.06] bg-black/40 p-3 font-mono text-[11px] text-[#98a0ad] sm:grid-cols-3">
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-[#34d399]" />
              <span>Sites &amp; Workspaces · GitHub, YouTube, IDE repos</span>
            </div>
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-[#38bdf8]" />
              <span>Daily App &amp; Category Caps · 12h/24h timeline</span>
            </div>
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-[#fbbf24]" />
              <span>Pomodoro Focus Timer · Opt-in Eye Break &amp; Wind-Down</span>
            </div>
          </div>
        </SpotlightCard>
      </div>
    </section>
  );
}
