"use client";

import Link from "next/link";
import { useState } from "react";
import { ArrowDownToLine, Check, Copy, ExternalLink, ShieldCheck } from "lucide-react";
import { LATEST_RELEASE, SITE_META } from "@/data/release";
import { BorderBeam } from "@/components/shaders/BorderBeam";
import { DitherMatrixField } from "@/components/shaders/DitherMatrixField";
import { SpotlightCard } from "@/components/SpotlightCard";

export function DownloadBanner() {
  const [copiedHash, setCopiedHash] = useState(false);
  const mb = (LATEST_RELEASE.sizeBytes / (1024 * 1024)).toFixed(2);
  const portableMb = LATEST_RELEASE.portableSizeBytes
    ? (LATEST_RELEASE.portableSizeBytes / (1024 * 1024)).toFixed(2)
    : null;

  const copyChecksum = () => {
    navigator.clipboard?.writeText(LATEST_RELEASE.sha256);
    setCopiedHash(true);
    window.setTimeout(() => setCopiedHash(false), 1800);
  };

  return (
    <section id="download" className="bg-[#09090b] py-16 sm:py-24">
      <div className="mx-auto max-w-5xl px-4 sm:px-6">
        <SpotlightCard
          className="relative overflow-hidden border-white/15"
          spotlightColor="rgba(248, 113, 113, 0.16)"
        >
          <DitherMatrixField
            focalX={0.8}
            focalY={0.45}
            accentRgb="248, 113, 113"
            secondaryRgb="52, 211, 153"
            intensity={0.28}
            className="pointer-events-none absolute inset-0 h-full w-full opacity-70"
          />
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_at_center,rgba(12,13,17,0.22)_0%,rgba(12,13,17,0.78)_100%)]"
          />
          <BorderBeam colorFrom="#f87171" colorTo="#34d399" durationSecs={9} />
          <div className="relative z-10 p-6 sm:p-10">
          <div className="flex flex-col justify-between gap-8 lg:flex-row lg:items-center">
            <div className="min-w-0 space-y-3">
              <div className="inline-flex max-w-full items-center gap-2 rounded-xl border border-[#34d399]/30 bg-[#34d399]/10 px-3 py-1 font-mono text-[10px] text-[#34d399] sm:rounded-full sm:text-[11px]">
                <ShieldCheck className="h-3.5 w-3.5" />
                <span>LATEST RELEASE · {LATEST_RELEASE.tag} · WINDOWS 11 / 10 x64</span>
              </div>
              <h2 className="text-2xl font-semibold tracking-tight text-white sm:text-3xl">
                Ready for Quiet, Exact Windows Telemetry?
              </h2>
              <p className="max-w-xl text-sm leading-relaxed text-[#98a0ad]">
                Install once via Inno Setup ({mb} MB). Existing OmniMeter setups upgrade smoothly
                while preserving your SQLite history database and configuration.
              </p>
            </div>

            <div className="flex w-full flex-col gap-3 lg:w-auto lg:min-w-[300px] lg:shrink-0">
              <a
                href="/api/download/latest"
                className="inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-xl bg-[#f87171] px-4 py-3 text-xs font-semibold text-[#09090b] transition hover:bg-[#fca5a5] sm:px-5 sm:text-sm"
              >
                <ArrowDownToLine className="h-4 w-4 shrink-0" />
                <span>Download {LATEST_RELEASE.installerName}</span>
              </a>

              {LATEST_RELEASE.portableName && (
                <a
                  href="/api/download/latest?asset=portable"
                  className="inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-xl border border-white/15 bg-black/55 px-4 py-2 text-xs font-medium text-white transition hover:border-white/30 hover:bg-white/[0.06]"
                >
                  <ArrowDownToLine className="h-3.5 w-3.5 shrink-0 text-[#38bdf8]" />
                  <span>
                    Portable ZIP{portableMb ? ` (${portableMb} MB · Zero Install)` : ""}
                  </span>
                </a>
              )}

              <div className="flex items-center gap-2">
                <Link
                  href="/changelog"
                  className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl border border-white/10 bg-black/50 px-3 py-2 text-xs text-white transition hover:border-white/25"
                >
                  <span>Release Notes</span>
                </Link>
                <a
                  href={SITE_META.githubUrl}
                  target="_blank"
                  rel="noreferrer"
                  className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl border border-white/10 bg-black/50 px-3 py-2 text-xs text-[#98a0ad] transition hover:border-white/25 hover:text-white"
                >
                  <span>GitHub</span>
                  <ExternalLink className="h-3 w-3" />
                </a>
              </div>
            </div>
          </div>

          <div className="mt-6 flex w-full min-w-0 items-center justify-between gap-2 rounded-xl border border-white/[0.08] bg-black/60 px-3.5 py-2.5 font-mono text-[11px] text-[#98a0ad]">
            <div className="min-w-0 flex-1 truncate">
              <span className="text-white/60">SHA-256: </span>
              <span className="text-white/90">{LATEST_RELEASE.sha256}</span>
            </div>
            <button
              type="button"
              onClick={copyChecksum}
              className="inline-flex shrink-0 items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[10px] text-white hover:bg-white/[0.1]"
            >
              {copiedHash ? (
                <>
                  <Check className="h-3 w-3 text-[#34d399]" />
                  <span>Copied</span>
                </>
              ) : (
                <>
                  <Copy className="h-3 w-3" />
                  <span>Copy Hash</span>
                </>
              )}
            </button>
          </div>
          </div>
        </SpotlightCard>
      </div>
    </section>
  );
}
