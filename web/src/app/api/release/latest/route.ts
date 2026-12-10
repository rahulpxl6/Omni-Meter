import { list } from "@vercel/blob";
import { connection, NextResponse } from "next/server";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

async function findBlobDownloadUrl(): Promise<string | null> {
  if (!process.env.BLOB_READ_WRITE_TOKEN) return null;
  try {
    const res = await list({ prefix: "OmniMeter-Setup-", limit: 25 });
    const match = res.blobs.find(
      (b) => b.pathname === LATEST_RELEASE.installerName
    );
    return match?.downloadUrl ?? match?.url ?? null;
  } catch {
    return null;
  }
}

export async function GET(request: Request) {
  await connection();
  const origin = new URL(request.url).origin || SITE_META.defaultWebsiteUrl;
  const blobUrl = await findBlobDownloadUrl();
  const downloadUrl =
    blobUrl ??
    `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${LATEST_RELEASE.installerName}`;

  return NextResponse.json(
    {
      tag_name: LATEST_RELEASE.tag,
      version: LATEST_RELEASE.version,
      name: LATEST_RELEASE.name,
      html_url: `${origin}/changelog`,
      website_url: origin,
      download_url: downloadUrl,
      installer_name: LATEST_RELEASE.installerName,
      size_bytes: LATEST_RELEASE.sizeBytes,
      sha256: LATEST_RELEASE.sha256,
      published_at: LATEST_RELEASE.publishedAt,
      prerelease: false,
      draft: false,
      highlights: LATEST_RELEASE.highlights,
    },
    {
      headers: {
        "Cache-Control": "public, s-maxage=120, stale-while-revalidate=300",
      },
    }
  );
}
