import { list } from "@vercel/blob";
import { connection, NextResponse } from "next/server";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

export async function GET() {
  await connection();

  if (process.env.BLOB_READ_WRITE_TOKEN) {
    try {
      const res = await list({ prefix: "OmniMeter-Setup-", limit: 25 });
      const exact = res.blobs.find((b) => b.pathname === LATEST_RELEASE.installerName);
      if (exact?.downloadUrl || exact?.url) {
        return NextResponse.redirect(exact.downloadUrl ?? exact.url, 307);
      }
    } catch {
      // Fall through cleanly to GitHub release asset fallback.
    }
  }

  return NextResponse.redirect(
    `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${LATEST_RELEASE.installerName}`,
    307
  );
}
