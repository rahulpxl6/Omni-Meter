"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { ArrowDownToLine, Command, Menu, X } from "lucide-react";
import { useState } from "react";
import { LATEST_RELEASE } from "@/data/release";
import { useViewDensity } from "@/components/ViewDensityProvider";

const NAV_LINKS = [
  { href: "/#pill-sandbox", label: "Pill Sandbox" },
  { href: "/#studio-atlas", label: "Studio Atlas" },
  { href: "/#capabilities", label: "Capabilities" },
  { href: "/#command-hud", label: "HUD" },
  { href: "/#benchmarks", label: "Benchmarks" },
  { href: "/docs", label: "Docs" },
  { href: "/changelog", label: "Changelog" },
];

export function Navbar() {
  const pathname = usePathname();
  const [open, setOpen] = useState(false);
  const { density, setDensity } = useViewDensity();

  const openCommandPalette = () => {
    window.dispatchEvent(new CustomEvent("omnimeter:open-palette"));
  };

  return (
    <header className="sticky top-0 z-40 border-b border-white/[0.08] bg-[#09090b]/85 backdrop-blur-xl">
      <div className="mx-auto flex h-14 max-w-7xl items-center justify-between gap-4 px-4 sm:px-6">
        <div className="flex items-center gap-6">
          <Link
            href="/"
            className="flex items-center gap-2.5 text-sm font-semibold tracking-tight text-white"
          >
            <span className="relative flex h-2 w-2">
              <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-[#f87171] opacity-60" />
              <span className="relative inline-flex h-2 w-2 rounded-full bg-[#f87171]" />
            </span>
            <span>OmniMeter</span>
            <span className="hidden rounded border border-white/10 bg-white/[0.04] px-1.5 py-0.5 font-mono text-[10px] text-[#98a0ad] sm:inline-block tnum">
              v{LATEST_RELEASE.version}
            </span>
          </Link>

          <nav className="hidden items-center gap-1 md:flex" aria-label="Primary">
            {NAV_LINKS.map((item) => {
              const active =
                item.href === pathname ||
                (item.href.startsWith("/docs") && pathname === "/docs") ||
                (item.href.startsWith("/changelog") && pathname === "/changelog");
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  className={`relative rounded-lg px-2 py-1.5 text-xs font-medium transition-colors lg:px-3 ${
                    active
                      ? "bg-white/[0.08] text-white"
                      : "text-[#98a0ad] hover:bg-white/[0.04] hover:text-white"
                  }`}
                >
                  {item.label}
                  {active && (
                    <span className="absolute inset-x-2 -bottom-[1px] h-[1px] bg-gradient-to-r from-transparent via-[#f87171] to-transparent" />
                  )}
                </Link>
              );
            })}
          </nav>
        </div>

        <div className="flex items-center gap-2">
          <div
            className="hidden items-center rounded-lg border border-white/[0.1] bg-[#111216] p-0.5 font-mono text-[10px] lg:inline-flex"
            role="group"
            aria-label="Specification detail density"
          >
            <button
              type="button"
              onClick={() => setDensity("simple")}
              className={`rounded-md px-2 py-1 transition ${
                density === "simple"
                  ? "bg-[#34d399]/20 text-[#34d399] font-semibold"
                  : "text-[#98a0ad] hover:text-white"
              }`}
            >
              Simple
            </button>
            <button
              type="button"
              onClick={() => setDensity("technical")}
              className={`rounded-md px-2 py-1 transition ${
                density === "technical"
                  ? "bg-white/[0.1] text-white font-semibold"
                  : "text-[#98a0ad] hover:text-white"
              }`}
            >
              Technical
            </button>
          </div>

          <button
            type="button"
            onClick={openCommandPalette}
            className="hidden items-center gap-2 rounded-lg border border-white/[0.1] bg-[#111216] px-2.5 py-1.5 text-xs text-[#98a0ad] transition-colors hover:border-white/20 hover:text-white sm:inline-flex"
            aria-label="Open command menu (Ctrl+K)"
          >
            <Command className="h-3.5 w-3.5 text-[#f87171]" />
            <span>Search</span>
            <kbd className="rounded border border-white/10 bg-black/50 px-1.5 py-0.5 font-mono text-[10px] text-white/75">
              Ctrl K
            </kbd>
          </button>

          <Link
            href="/changelog#download"
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#f87171] px-3 py-1.5 text-xs font-semibold text-[#09090b] transition hover:bg-[#fca5a5]"
          >
            <ArrowDownToLine className="h-3.5 w-3.5" />
            <span>Download</span>
          </Link>

          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/10 bg-[#111216] text-[#98a0ad] hover:text-white md:hidden"
            aria-label="Toggle menu"
          >
            {open ? <X className="h-4 w-4" /> : <Menu className="h-4 w-4" />}
          </button>
        </div>
      </div>

      {open && (
        <div className="border-t border-white/[0.08] bg-[#0c0d11] px-4 py-3 md:hidden">
          <div className="flex flex-col gap-1">
            {NAV_LINKS.map((item) => (
              <Link
                key={item.href}
                href={item.href}
                onClick={() => setOpen(false)}
                className="rounded-lg px-3 py-2 text-sm text-[#98a0ad] hover:bg-white/[0.05] hover:text-white"
              >
                {item.label}
              </Link>
            ))}
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                openCommandPalette();
              }}
              className="mt-1 flex items-center justify-between rounded-lg border border-white/10 bg-[#111216] px-3 py-2 text-xs text-[#98a0ad] hover:text-white"
            >
              <span className="inline-flex items-center gap-2">
                <Command className="h-3.5 w-3.5 text-[#f87171]" />
                <span>Quick Search &amp; Shaders</span>
              </span>
              <span className="font-mono text-[10px]">Ctrl K</span>
            </button>
            <div className="mt-1 flex items-center justify-between rounded-lg border border-white/10 bg-[#111216] px-3 py-2 text-xs text-[#98a0ad]">
              <span>Detail Density</span>
              <div className="inline-flex gap-1 font-mono text-[10px]">
                <button
                  type="button"
                  onClick={() => setDensity("simple")}
                  className={`rounded px-2 py-0.5 ${
                    density === "simple" ? "bg-[#34d399]/20 text-[#34d399]" : "text-[#98a0ad]"
                  }`}
                >
                  Simple
                </button>
                <button
                  type="button"
                  onClick={() => setDensity("technical")}
                  className={`rounded px-2 py-0.5 ${
                    density === "technical" ? "bg-white/15 text-white" : "text-[#98a0ad]"
                  }`}
                >
                  Technical
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </header>
  );
}
