"use client";

import { createContext, useContext, useState } from "react";

export type ViewDensity = "technical" | "simple";

interface ViewDensityContextValue {
  density: ViewDensity;
  isSimple: boolean;
  setDensity: (mode: ViewDensity) => void;
  toggleDensity: () => void;
}

const ViewDensityContext = createContext<ViewDensityContextValue>({
  density: "technical",
  isSimple: false,
  setDensity: () => {},
  toggleDensity: () => {},
});

export function ViewDensityProvider({ children }: { children: React.ReactNode }) {
  const [density, setDensity] = useState<ViewDensity>("technical");

  return (
    <ViewDensityContext.Provider
      value={{
        density,
        isSimple: density === "simple",
        setDensity,
        toggleDensity: () =>
          setDensity((prev) => (prev === "technical" ? "simple" : "technical")),
      }}
    >
      {children}
    </ViewDensityContext.Provider>
  );
}

export function useViewDensity() {
  return useContext(ViewDensityContext);
}
