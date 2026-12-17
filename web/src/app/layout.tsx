import type { Metadata } from "next";
import { Inter, JetBrains_Mono } from "next/font/google";
import "./globals.css";
import { Navbar } from "@/components/Navbar";
import { Footer } from "@/components/Footer";
import { WebCommandPalette } from "@/components/WebCommandPalette";
import { ViewDensityProvider } from "@/components/ViewDensityProvider";
import { SITE_META } from "@/data/release";

const inter = Inter({
  variable: "--font-inter",
  subsets: ["latin"],
  display: "swap",
});

const jetbrainsMono = JetBrains_Mono({
  variable: "--font-jetbrains-mono",
  subsets: ["latin"],
  display: "swap",
});

export const metadata: Metadata = {
  metadataBase: new URL(SITE_META.defaultWebsiteUrl),
  title: "OmniMeter — Windows System Telemetry, Kernel Network & Screen Time",
  description:
    "GPU-accelerated Windows 11 & Windows 10 (1809+) command center in Rust & GPUI. 1 Hz CPU/GPU/RAPL thermals, ETW per-app internet attribution, multitasking-aware Screen Time, and a Direct2D taskbar pill.",
  openGraph: {
    title: "OmniMeter — Precision Windows Telemetry & Taskbar Pill",
    description:
      "Local-first Windows system monitor built in Rust + GPUI + Direct2D with ETW internet attribution and PC Screen Time.",
    type: "website",
    url: SITE_META.defaultWebsiteUrl,
  },
  twitter: {
    card: "summary_large_image",
    title: "OmniMeter — Precision Windows Telemetry & Taskbar Pill",
    description:
      "Local-first Windows system monitor built in Rust + GPUI + Direct2D with ETW internet attribution and PC Screen Time.",
  },
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html
      lang="en"
      className={`${inter.variable} ${jetbrainsMono.variable} dark h-full antialiased`}
    >
      <body className="min-h-full flex flex-col bg-[#09090b] text-[#f4f4f6] selection:bg-[#f87171]/30 selection:text-white">
        <ViewDensityProvider>
          <Navbar />
          <main className="flex-1 flex flex-col overflow-x-clip">{children}</main>
          <Footer />
          <WebCommandPalette />
        </ViewDensityProvider>
      </body>
    </html>
  );
}
