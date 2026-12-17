import { HeroSection } from "@/components/HeroSection";
import { PillPlayground } from "@/components/showcase/PillPlayground";
import { StudioAtlasStage } from "@/components/showcase/StudioAtlasStage";
import { TelemetryBento } from "@/components/showcase/TelemetryBento";
import { CommandHudShowcase } from "@/components/showcase/CommandHudShowcase";
import { ScreenTimeMatrix } from "@/components/showcase/ScreenTimeMatrix";
import { AsciiArchitecture } from "@/components/showcase/AsciiArchitecture";
import { ComparisonSection } from "@/components/showcase/ComparisonSection";
import { DownloadBanner } from "@/components/DownloadBanner";
import { ScrollShaderDivider } from "@/components/shaders/ScrollShaderDivider";

export default function HomePage() {
  return (
    <>
      <HeroSection />
      <PillPlayground />
      <ScrollShaderDivider
        label="02 // 9 PURPOSE-BUILT GPUI SURFACES · DIRECTX 11 ACCELERATED"
        accent="#38bdf8"
      />
      <StudioAtlasStage />
      <TelemetryBento />
      <CommandHudShowcase />
      <ScreenTimeMatrix />
      <ScrollShaderDivider
        label="06 // MODULAR 7-CRATE RUST WORKSPACE · 100% LOCAL SQLITE"
        accent="#fbbf24"
      />
      <AsciiArchitecture />
      <ComparisonSection />
      <DownloadBanner />
    </>
  );
}
