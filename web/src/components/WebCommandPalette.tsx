"use client";

import { useEffect, useMemo, useState } from "react";
import { useRouter } from "next/navigation";
import {
  Activity,
  ArrowRight,
  BookOpen,
  Copy,
  Download,
  History,
  Palette,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import { LATEST_RELEASE } from "@/data/release";
import { useViewDensity } from "@/components/ViewDensityProvider";
import type { ShaderMode } from "@/components/shaders/ThermalDitherCanvas";

interface PaletteCommand {
  id: string;
  group: string;
  label: string;
  hint: string;
  keywords: string;
  icon: React.ReactNode;
  run: () => void;
}

export function WebCommandPalette() {
  const router = useRouter();
  const { isSimple, toggleDensity } = useViewDensity();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((v) => !v);
      } else if (e.key === "Escape") {
        setOpen(false);
      }
    };
    const onCustomOpen = () => setOpen(true);

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("omnimeter:open-palette", onCustomOpen);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("omnimeter:open-palette", onCustomOpen);
    };
  }, []);

  const setShader = (mode: ShaderMode) => {
    window.dispatchEvent(new CustomEvent("omnimeter:shader-mode", { detail: mode }));
    setOpen(false);
  };

  const commands: PaletteCommand[] = useMemo(
    () => [
      {
        id: "download",
        group: "Release",
        label: `Download ${LATEST_RELEASE.installerName}`,
        hint: "Windows 11 / 10 x64",
        keywords: "download installer setup exe release windows",
        icon: <Download className="h-4 w-4 text-[#f87171]" />,
        run: () => {
          setOpen(false);
          router.push("/changelog#download");
        },
      },
      {
        id: "copy-hash",
        group: "Release",
        label: "Copy SHA-256 Verification Command",
        hint: "PowerShell",
        keywords: "checksum sha256 verify hash powershell",
        icon: <Copy className="h-4 w-4 text-[#38bdf8]" />,
        run: () => {
          navigator.clipboard?.writeText(
            `Get-FileHash .\\${LATEST_RELEASE.installerName} -Algorithm SHA256`
          );
          setCopied(true);
          window.setTimeout(() => setCopied(false), 1600);
        },
      },
      {
        id: "pill-sandbox",
        group: "Sections",
        label: "Jump to Taskbar Pill Sandbox",
        hint: "Interactive",
        keywords: "pill designer taskbar floating stacked capsule",
        icon: <Palette className="h-4 w-4 text-[#fbbf24]" />,
        run: () => {
          setOpen(false);
          router.push("/#pill-sandbox");
        },
      },
      {
        id: "studio-atlas",
        group: "Sections",
        label: "Jump to Studio Visual Atlas",
        hint: "9 Views",
        keywords: "atlas screenshots gpu hardware screen time ping",
        icon: <Activity className="h-4 w-4 text-[#34d399]" />,
        run: () => {
          setOpen(false);
          router.push("/#studio-atlas");
        },
      },
      {
        id: "capabilities",
        group: "Sections",
        label: "Jump to Capabilities & Working-Set Trim Bento",
        hint: "Interactive",
        keywords: "bento ram trim working set smbios desktop laptop etw ping",
        icon: <Sparkles className="h-4 w-4 text-[#38bdf8]" />,
        run: () => {
          setOpen(false);
          router.push("/#capabilities");
        },
      },
      {
        id: "command-hud",
        group: "Sections",
        label: "Jump to Command HUD & Native Footprint",
        hint: "Ctrl+Alt+Space",
        keywords: "hud command palette footprint electron rust",
        icon: <Sparkles className="h-4 w-4 text-[#f87171]" />,
        run: () => {
          setOpen(false);
          router.push("/#command-hud");
        },
      },
      {
        id: "docs",
        group: "Navigation",
        label: "Open Visual User Guide & Docs",
        hint: "/docs",
        keywords: "docs manual setup etw pawnio shortcuts glossary",
        icon: <BookOpen className="h-4 w-4 text-[#38bdf8]" />,
        run: () => {
          setOpen(false);
          router.push("/docs");
        },
      },
      {
        id: "changelog",
        group: "Navigation",
        label: "Open Release History & Changelog",
        hint: "/changelog",
        keywords: "changelog version notes 2.4.0 2.3.0 2.2.0 2.0.5 2.0.4",
        icon: <History className="h-4 w-4 text-[#f87171]" />,
        run: () => {
          setOpen(false);
          router.push("/changelog");
        },
      },
      {
        id: "density-toggle",
        group: "Preferences",
        label: isSimple
          ? "Switch to Technical View Density"
          : "Switch to Simple View Density",
        hint: isSimple ? "Currently Simple" : "Currently Technical",
        keywords: "density simple technical view jargon plain mode",
        icon: <Palette className="h-4 w-4 text-[#34d399]" />,
        run: () => {
          toggleDensity();
          setOpen(false);
        },
      },
      {
        id: "shader-bayer",
        group: "Hero Shader Engine",
        label: "Shader Mode: Bayer 8x8 Dither Field",
        hint: "dithercn",
        keywords: "shader bayer dither matrix canvas",
        icon: <Sparkles className="h-4 w-4 text-[#f87171]" />,
        run: () => setShader("bayer"),
      },
      {
        id: "shader-ascii",
        group: "Hero Shader Engine",
        label: "Shader Mode: ASCII Telemetry Matrix",
        hint: "asciicn",
        keywords: "shader ascii glyph matrix terminal",
        icon: <Sparkles className="h-4 w-4 text-[#38bdf8]" />,
        run: () => setShader("ascii"),
      },
      {
        id: "shader-paper",
        group: "Hero Shader Engine",
        label: "Shader Mode: Thermal Paper Horizon",
        hint: "paper-shaders",
        keywords: "shader paper fluid contour wave",
        icon: <Sparkles className="h-4 w-4 text-[#fbbf24]" />,
        run: () => setShader("paper"),
      },
    ],
    [router, isSimple, toggleDensity]
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(q) ||
        c.keywords.includes(q) ||
        c.group.toLowerCase().includes(q)
    );
  }, [commands, query]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/70 px-4 pt-20 backdrop-blur-sm"
      onClick={() => setOpen(false)}
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-2xl border border-white/15 bg-[#111216] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="beam-hairline h-[1px] w-full" />
        <div className="flex items-center gap-3 border-b border-white/[0.08] px-4 py-3">
          <Search className="h-4 w-4 text-[#98a0ad]" />
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Jump to Studio docs, switch hero shader, or verify release..."
            className="w-full bg-transparent text-sm text-white placeholder-[#98a0ad] focus:outline-none"
          />
          <button
            type="button"
            onClick={() => setOpen(false)}
            className="rounded-md p-1 text-[#98a0ad] hover:bg-white/5 hover:text-white"
            aria-label="Close command palette"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="max-h-80 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="px-4 py-8 text-center text-xs text-[#98a0ad]">
              No matching commands. Try &ldquo;shader&rdquo;, &ldquo;docs&rdquo;, or &ldquo;download&rdquo;.
            </div>
          ) : (
            <div className="space-y-1">
              {filtered.map((cmd) => (
                <button
                  key={cmd.id}
                  type="button"
                  onClick={cmd.run}
                  className="flex w-full items-center justify-between rounded-xl px-3 py-2.5 text-left transition-colors hover:bg-white/[0.06]"
                >
                  <div className="flex items-center gap-3">
                    <span className="flex h-8 w-8 items-center justify-center rounded-lg border border-white/[0.08] bg-black/40">
                      {cmd.icon}
                    </span>
                    <div>
                      <div className="text-xs font-medium text-white">
                        {cmd.label}
                      </div>
                      <div className="text-[11px] text-[#98a0ad]">{cmd.group}</div>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 font-mono text-[11px] text-[#98a0ad]">
                    <span>{cmd.id === "copy-hash" && copied ? "Copied!" : cmd.hint}</span>
                    <ArrowRight className="h-3.5 w-3.5 opacity-60" />
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="flex items-center justify-between border-t border-white/[0.08] bg-black/30 px-4 py-2 font-mono text-[10px] text-[#98a0ad]">
          <span>Inspired by OmniMeter Studio Ctrl+K HUD</span>
          <span>ESC to close</span>
        </div>
      </div>
    </div>
  );
}
