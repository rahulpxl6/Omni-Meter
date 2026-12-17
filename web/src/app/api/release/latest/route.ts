import { list } from "@vercel/blob";
import { connection, NextResponse } from "next/server";
import { LATEST_RELEASE, SITE_META } from "@/data/release";

interface GitHubAsset {
  name?: string;
  size?: number;
  browser_download_url?: string;
  digest?: string | null;
}

interface GitHubReleaseResponse {
  tag_name?: string;
  name?: string;
  html_url?: string;
  published_at?: string;
  prerelease?: boolean;
  draft?: boolean;
  body?: string;
  assets?: GitHubAsset[];
}

function normalizeSha256(raw?: string | null): string | null {
  if (!raw) return null;
  const cleaned = raw.trim().replace(/^sha256:/i, "").toUpperCase();
  return /^[0-9A-F]{64}$/.test(cleaned) ? cleaned : null;
}

async function fetchPublishedGitHubRelease(tag: string) {
  try {
    const res = await fetch(
      `https://api.github.com/repos/${SITE_META.githubRepo}/releases/tags/${encodeURIComponent(tag)}`,
      {
        headers: {
          Accept: "application/vnd.github+json",
          "X-GitHub-Api-Version": "2022-11-28",
          "User-Agent": "OmniMeter-Web/1.0",
        },
        next: { revalidate: 300 },
        signal: AbortSignal.timeout(3000),
      }
    );
    if (!res.ok) return null;
    const data = (await res.json()) as GitHubReleaseResponse;
    if (data.draft) return null;
    const assets = Array.isArray(data.assets) ? data.assets : [];
    const exeAsset =
      assets.find((a) => /^OmniMeter-Setup-.*\.exe$/i.test(a.name ?? "")) ??
      assets.find((a) => /\.exe$/i.test(a.name ?? ""));
    if (!exeAsset) return null;
    const sha256 = normalizeSha256(exeAsset.digest);
    const sizeBytes =
      typeof exeAsset.size === "number" && exeAsset.size > 0
        ? exeAsset.size
        : null;
    if (!sha256 || !sizeBytes || !exeAsset.browser_download_url) return null;
    const zipAsset = assets.find((a) =>
      /^OmniMeter-.*-portable-x64\.zip$/i.test(a.name ?? "")
    );
    return {
      installerName: exeAsset.name ?? LATEST_RELEASE.installerName,
      sizeBytes,
      sha256,
      downloadUrl: exeAsset.browser_download_url,
      portableName: zipAsset?.name ?? LATEST_RELEASE.portableName ?? null,
      portableSizeBytes:
        typeof zipAsset?.size === "number" && zipAsset.size > 0
          ? zipAsset.size
          : LATEST_RELEASE.portableSizeBytes ?? null,
      portableSha256:
        normalizeSha256(zipAsset?.digest) ?? LATEST_RELEASE.portableSha256 ?? null,
      portableUrl: zipAsset?.browser_download_url ?? null,
      publishedAt: data.published_at || LATEST_RELEASE.publishedAt,
    };
  } catch {
    return null;
  }
}

async function findBlobDownloadUrl(fileName: string): Promise<string | null> {
  if (!process.env.BLOB_READ_WRITE_TOKEN) return null;
  try {
    const res = await list({ prefix: "OmniMeter-", limit: 25 });
    const match = res.blobs.find((b) => b.pathname === fileName);
    return match?.downloadUrl ?? match?.url ?? null;
  } catch {
    return null;
  }
}

export async function GET(request: Request) {
  await connection();
  const origin = new URL(request.url).origin || SITE_META.defaultWebsiteUrl;
  const ghMeta = await fetchPublishedGitHubRelease(LATEST_RELEASE.tag);
  const installerName = ghMeta?.installerName ?? LATEST_RELEASE.installerName;
  const portableName = ghMeta?.portableName ?? LATEST_RELEASE.portableName ?? null;
  const [blobUrl, portableBlobUrl] = await Promise.all([
    findBlobDownloadUrl(installerName),
    portableName ? findBlobDownloadUrl(portableName) : Promise.resolve(null),
  ]);
  const downloadUrl =
    blobUrl ??
    ghMeta?.downloadUrl ??
    `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${installerName}`;
  const portableUrl = portableName
    ? portableBlobUrl ??
      ghMeta?.portableUrl ??
      `${SITE_META.githubUrl}/releases/download/${LATEST_RELEASE.tag}/${portableName}`
    : null;

  return NextResponse.json(
    {
      tag_name: LATEST_RELEASE.tag,
      version: LATEST_RELEASE.version,
      name: LATEST_RELEASE.name,
      html_url: `${origin}/changelog`,
      website_url: origin,
      download_url: downloadUrl,
      installer_name: installerName,
      size_bytes: ghMeta?.sizeBytes ?? LATEST_RELEASE.sizeBytes,
      sha256: ghMeta?.sha256 ?? LATEST_RELEASE.sha256,
      portable_name: portableName,
      portable_url: portableUrl,
      portable_size_bytes:
        ghMeta?.portableSizeBytes ?? LATEST_RELEASE.portableSizeBytes ?? null,
      portable_sha256: ghMeta?.portableSha256 ?? LATEST_RELEASE.portableSha256 ?? null,
      published_at: ghMeta?.publishedAt ?? LATEST_RELEASE.publishedAt,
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
