import Link from "next/link";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

export function Footer() {
  return (
    <footer className="border-t border-white/[0.08] bg-[#070709]">
      <div className="mx-auto flex max-w-7xl flex-col justify-between gap-6 px-4 py-10 sm:flex-row sm:items-center sm:px-6">
        <div className="space-y-1.5">
          <div className="flex items-center gap-2 text-sm font-semibold text-white">
            <span className="h-2 w-2 rounded-full bg-[#f87171]" />
            <span>{SITE_META.name}</span>
            <span className="font-mono text-xs text-[#98a0ad] tnum">
              {LATEST_RELEASE.tag}
            </span>
          </div>
          <p className="text-xs text-[#98a0ad]">
            Built in Rust, GPUI, Direct2D &amp; SQLite by {SITE_META.author}. 100% local telemetry.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-[#98a0ad]">
          <Link href="/docs" className="hover:text-white transition-colors">
            Visual Docs
          </Link>
          <Link href="/changelog" className="hover:text-white transition-colors">
            Changelog &amp; Checksums
          </Link>
          <a
            href="/api/release/latest"
            target="_blank"
            rel="noreferrer"
            className="font-mono hover:text-white transition-colors"
          >
            /api/release/latest
          </a>
          <a
            href={SITE_META.githubUrl}
            target="_blank"
            rel="noreferrer"
            className="hover:text-white transition-colors"
          >
            GitHub
          </a>
        </div>
      </div>
    </footer>
  );
}
