import { list } from "@vercel/blob";
import { connection, NextResponse } from "next/server";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

export async function GET(request: Request) {
  await connection();
  const assetKind = new URL(request.url).searchParams.get("asset");
  const isPortable = assetKind === "portable" || assetKind === "zip";
  const targetName =
    isPortable && LATEST_RELEASE.portableName
      ? LATEST_RELEASE.portableName
      : LATEST_RELEASE.installerName;

  if (process.env.BLOB_READ_WRITE_TOKEN) {
    try {
      const res = await list({ prefix: "OmniMeter-", limit: 25 });
      const exact = res.blobs.find((b) => b.pathname === targetName);
      if (exact?.downloadUrl || exact?.url) {
        return NextResponse.redirect(exact.downloadUrl ?? exact.url, 307);
      }
    } catch {
      // Fall through cleanly to GitHub release asset fallback.
    }
  }

  return NextResponse.redirect(
    `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${targetName}`,
    307
  );
}
