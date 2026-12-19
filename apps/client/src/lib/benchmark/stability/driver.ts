/** Driver of the desktop probe, which `vite.probe.config.ts` puts in place of the app run driver. */
import { runStabilityProbe } from "./run";
import { desktopSurfaces } from "./surfaces";

/** Claims and runs the probe; named like the app run's entry point because it stands in for it. */
export function runAppRun(): Promise<void> {
  return runStabilityProbe("launch", desktopSurfaces);
}
