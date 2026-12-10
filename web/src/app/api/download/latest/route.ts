import { list } from "@vercel/blob";
import { connection, NextResponse } from "next/server";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

export async function GET(request: Request) {
  await connection();
  const origin = new URL(request.url).origin || SITE_META.defaultWebsiteUrl;

  if (process.env.BLOB_READ_WRITE_TOKEN) {
    try {
      const res = await list({ prefix: "OmniMeter-Setup-", limit: 10 });
      const exact = res.blobs.find((b) => b.pathname === LATEST_RELEASE.installerName);
      const anyExe = exact ?? res.blobs.find((b) => b.pathname.endsWith(".exe"));
      if (anyExe?.downloadUrl || anyExe?.url) {
        return NextResponse.redirect(anyExe.downloadUrl ?? anyExe.url, 307);
      }
    } catch {
      // Fall through cleanly to GitHub/changelog fallback.
    }
  }

  return NextResponse.redirect(
    `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${LATEST_RELEASE.installerName}` ||
      `${origin}/changelog#download`,
    307
  );
}
