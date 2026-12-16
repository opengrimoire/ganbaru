/**
 * Entry of the stability probe's desktop build, which `vite.probe.config.ts` puts in place of
 * `src/main-desktop.ts`. It fixes the clock and starts the launch probe, then starts the app's own
 * entry. No app build contains it.
 */
import { startClockAt } from "./clock";
import { loadProbeConfig, startEntry } from "./config";
import { startLaunchProbe } from "./launch";

const appPromise = startEntry(async () => {
  const { startAt } = await loadProbeConfig();
  startClockAt(startAt);
  startLaunchProbe(".app-shell");
  const { default: app } = await import("../../../main-desktop");
  return app;
});

export default appPromise;
