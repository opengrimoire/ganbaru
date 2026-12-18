import { spawnSync } from "node:child_process";
import { copyFile, mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Generates every app icon from the images in `src-tauri/icons/sources`: the desktop, iOS, and Android launcher icons
 * through the Tauri CLI, then the Android notification icon, the browser extension icons, and the static copies.
 */

const scriptDirectory = path.dirname(fileURLToPath(import.meta.url));
const clientDirectory = path.resolve(scriptDirectory, "..", "..");
const repositoryDirectory = path.resolve(clientDirectory, "..", "..");
const iconsDirectory = path.join(clientDirectory, "src-tauri", "icons");
const sourcesDirectory = path.join(iconsDirectory, "sources");
const androidResources = path.join(clientDirectory, "src-tauri", "gen", "android", "app", "src", "main", "res");
const extensionIcons = path.join(repositoryDirectory, "extensions", "chromium", "icons");
const staticDirectory = path.join(clientDirectory, "static");
const tauriCli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");

const EXTENSION_ICON_SIZES = [16, 24, 32, 48, 64, 128];

/** Notification icon pixels per density, from the 24 dp status bar icon. */
const NOTIFICATION_ICON_SIZES = new Map([
  ["mdpi", 24],
  ["hdpi", 36],
  ["xhdpi", 48],
  ["xxhdpi", 72],
  ["xxxhdpi", 96],
]);

/**
 * Runs `tauri icon` and fails when it does.
 *
 * @param {string[]} args Arguments after `icon`.
 */
function runTauriIcon(args) {
  const result = spawnSync(process.execPath, [tauriCli, "icon", ...args], { cwd: clientDirectory, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`tauri icon exited with status ${result.status}`);
}

/**
 * Resizes one source image and copies each size to its destination.
 *
 * @param {string} sourceName File name in the sources directory.
 * @param {Array<{ size: number, destination: string }>} outputs Sizes in pixels and where they go.
 */
async function generateSizes(sourceName, outputs) {
  const temporaryDirectory = await mkdtemp(path.join(tmpdir(), "ganbaru-icons-"));
  try {
    const sizes = outputs.map(({ size }) => size).join(",");
    runTauriIcon([path.join(sourcesDirectory, sourceName), "--output", temporaryDirectory, "--png", sizes]);
    for (const { size, destination } of outputs) {
      await copyFile(path.join(temporaryDirectory, `${size}x${size}.png`), destination);
    }
  } finally {
    await rm(temporaryDirectory, { recursive: true, force: true });
  }
}

runTauriIcon([path.join(iconsDirectory, "icon-manifest.json")]);

// The manifest names a round icon too, and the Tauri CLI writes the adaptive version of the regular one only.
const adaptiveIcons = path.join(androidResources, "mipmap-anydpi-v26");
await copyFile(path.join(adaptiveIcons, "ic_launcher.xml"), path.join(adaptiveIcons, "ic_launcher_round.xml"));

await generateSizes("android-notification.png", [...NOTIFICATION_ICON_SIZES].map(([density, size]) => ({
  size,
  destination: path.join(androidResources, `drawable-${density}`, "ic_notification_app.png"),
})));
await generateSizes("app-icon.png", EXTENSION_ICON_SIZES.map((size) => ({
  size,
  destination: path.join(extensionIcons, `icon-${size}.png`),
})));
await copyFile(path.join(iconsDirectory, "64x64.png"), path.join(staticDirectory, "favicon.png"));
await copyFile(path.join(sourcesDirectory, "app-icon.png"), path.join(staticDirectory, "icon.png"));
