import type { MetadataRoute } from "next";
import { SITE_META } from "@/data/release";

export default function robots(): MetadataRoute.Robots {
  const base = SITE_META.defaultWebsiteUrl.replace(/\/$/, "");
  return {
    rules: [
      {
        userAgent: "*",
        allow: "/",
        disallow: ["/api/"],
      },
    ],
    sitemap: `${base}/sitemap.xml`,
  };
}
