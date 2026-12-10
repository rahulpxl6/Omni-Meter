import { HeroSection } from "@/components/HeroSection";
import { PillPlayground } from "@/components/showcase/PillPlayground";
import { StudioAtlasStage } from "@/components/showcase/StudioAtlasStage";
import { ScreenTimeMatrix } from "@/components/showcase/ScreenTimeMatrix";
import { AsciiArchitecture } from "@/components/showcase/AsciiArchitecture";
import { DownloadBanner } from "@/components/DownloadBanner";

export default function HomePage() {
  return (
    <>
      <HeroSection />
      <PillPlayground />
      <StudioAtlasStage />
      <ScreenTimeMatrix />
      <AsciiArchitecture />
      <DownloadBanner />
    </>
  );
}
