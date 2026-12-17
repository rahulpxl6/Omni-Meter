import type { Metadata } from "next";
import { ArrowDownToLine, Check, FileCode2, ShieldCheck } from "lucide-react";
import { LATEST_RELEASE, RELEASE_HISTORY } from "@/data/release";
import { SpotlightCard } from "@/components/SpotlightCard";

export const metadata: Metadata = {
  title: "Changelog & Downloads — OmniMeter",
  description:
    "Download verified Windows 11 installers and browse versioned changelogs with SHA-256 checksums for OmniMeter.",
};

export default function ChangelogPage() {
  return (
    <div className="mx-auto w-full max-w-5xl space-y-10 px-4 py-12 sm:px-6 sm:py-16">
      <div className="space-y-2 border-b border-white/[0.08] pb-8">
        <div className="font-mono text-[11px] uppercase tracking-widest text-[#f87171]">
          Releases &amp; Integrity
        </div>
        <h1 className="text-3xl font-semibold tracking-tight text-white sm:text-4xl">
          OmniMeter Releases &amp; Checksums
        </h1>
        <p className="max-w-2xl text-sm text-[#98a0ad] sm:text-base">
          Unsigned Inno Setup 6 Windows x64 builds verified by SHA-256. Also queried automatically
          by OmniMeter Studio via <code className="font-mono text-white">/api/release/latest</code>.
        </p>
      </div>

      {/* Primary Download Hero Card */}
      <SpotlightCard
        className="border-white/15 p-6"
        spotlightColor="rgba(248, 113, 113, 0.16)"
      >
        <div id="download" className="scroll-mt-24 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="space-y-1">
              <div className="inline-flex items-center gap-2 font-mono text-xs text-[#34d399]">
                <ShieldCheck className="h-4 w-4" />
                <span>LATEST STABLE · {LATEST_RELEASE.tag}</span>
              </div>
              <h2 className="text-xl font-semibold text-white">{LATEST_RELEASE.name}</h2>
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              <a
                href="/api/download/latest"
                className="inline-flex items-center gap-2 rounded-xl bg-[#f87171] px-5 py-2.5 text-sm font-semibold text-[#09090b] transition hover:bg-[#fca5a5]"
              >
                <ArrowDownToLine className="h-4 w-4" />
                <span>Download {LATEST_RELEASE.installerName}</span>
              </a>

              {LATEST_RELEASE.portableName && (
                <a
                  href="/api/download/latest?asset=portable"
                  className="inline-flex items-center gap-2 rounded-xl border border-white/15 bg-black/55 px-4 py-2.5 text-sm font-medium text-white transition hover:border-white/30 hover:bg-white/[0.06]"
                >
                  <ArrowDownToLine className="h-4 w-4 text-[#38bdf8]" />
                  <span>Download {LATEST_RELEASE.portableName}</span>
                </a>
              )}
            </div>
          </div>

          <div className="grid gap-3 rounded-xl border border-white/[0.08] bg-black/60 p-4 font-mono text-xs sm:grid-cols-2">
            <div>
              <div className="text-[10px] text-[#98a0ad]">INSTALLER SIZE</div>
              <div className="mt-0.5 text-white tnum">
                {(LATEST_RELEASE.sizeBytes / (1024 * 1024)).toFixed(2)} MB (
                {LATEST_RELEASE.sizeBytes.toLocaleString()} bytes)
              </div>
            </div>
            <div className="min-w-0">
              <div className="text-[10px] text-[#98a0ad]">INSTALLER SHA-256</div>
              <div className="mt-0.5 truncate text-white/90">{LATEST_RELEASE.sha256}</div>
            </div>
            {LATEST_RELEASE.portableSizeBytes && LATEST_RELEASE.portableSha256 && (
              <>
                <div>
                  <div className="text-[10px] text-[#98a0ad]">PORTABLE ZIP SIZE</div>
                  <div className="mt-0.5 text-white tnum">
                    {(LATEST_RELEASE.portableSizeBytes / (1024 * 1024)).toFixed(2)} MB (
                    {LATEST_RELEASE.portableSizeBytes.toLocaleString()} bytes)
                  </div>
                </div>
                <div className="min-w-0">
                  <div className="text-[10px] text-[#98a0ad]">PORTABLE ZIP SHA-256</div>
                  <div className="mt-0.5 truncate text-white/90">
                    {LATEST_RELEASE.portableSha256}
                  </div>
                </div>
              </>
            )}
          </div>

          <div className="flex min-w-0 items-center gap-2 rounded-xl border border-white/[0.07] bg-black/40 px-3.5 py-2.5 font-mono text-[11px] text-[#98a0ad]">
            <FileCode2 className="h-3.5 w-3.5 shrink-0 text-[#38bdf8]" />
            <code className="min-w-0 flex-1 truncate">
              Get-FileHash .\{LATEST_RELEASE.installerName} -Algorithm SHA256
            </code>
          </div>
        </div>
      </SpotlightCard>

      {/* Version History */}
      <div className="space-y-6">
        {RELEASE_HISTORY.map((rel, idx) => (
          <article
            key={rel.tag}
            className="rounded-2xl border border-white/[0.08] bg-[#111216] p-6"
          >
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2 border-b border-white/[0.06] pb-3">
              <div className="flex items-center gap-3">
                <span className="rounded-lg border border-white/15 bg-black/50 px-2.5 py-1 font-mono text-xs font-semibold text-white">
                  {rel.tag}
                </span>
                <h3 className="text-base font-semibold text-white">{rel.name}</h3>
              </div>
              {idx === 0 && (
                <span className="rounded-full border border-[#34d399]/35 bg-[#34d399]/10 px-2.5 py-0.5 font-mono text-[10px] text-[#34d399]">
                  CURRENT
                </span>
              )}
            </div>

            <ul className="space-y-2">
              {rel.highlights.map((h) => (
                <li key={h} className="flex items-start gap-2.5 text-xs leading-relaxed text-[#c6ccd6] sm:text-sm">
                  <Check className="mt-0.5 h-4 w-4 shrink-0 text-[#f87171]" />
                  <span>{h}</span>
                </li>
              ))}
            </ul>

            <div className="mt-4 flex min-w-0 items-center justify-between gap-2 border-t border-white/[0.05] pt-3 font-mono text-[11px] text-[#98a0ad]">
              <span className="min-w-0 flex-1 truncate">SHA-256: {rel.sha256}</span>
              <a
                href={rel.githubReleaseUrl}
                target="_blank"
                rel="noreferrer"
                className="shrink-0 text-white/80 hover:text-white"
              >
                GitHub Release Tag
              </a>
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}
