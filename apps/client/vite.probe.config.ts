import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, mergeConfig } from "vite";
import appConfig from "./vite.config";

const probeFolder = path.join(path.dirname(fileURLToPath(import.meta.url)), "src/lib/benchmark/stability");

const entry = process.env.TAURI_ENV_PLATFORM === "android" ? "mobile-entry.ts" : "desktop-entry.ts";

/**
 * The app's frontend with the stability probe around it: the same modules and chunks, the probe's
 * entry in front of the platform's own, and its driver in place of the app run driver. The probe
 * script builds it into its own working folder and serves it to a development binary.
 */
export default defineConfig(mergeConfig(appConfig, {
  resolve: {
    // A list, because Vite puts a merged list ahead of the app's aliases, whose `$lib` would win.
    alias: [
      { find: "$lib/benchmark/app-run/driver", replacement: path.join(probeFolder, "driver.ts") },
      { find: "virtual:ganbaru-platform-entry", replacement: path.join(probeFolder, entry) },
    ],
  },
}));
