import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { SPOTIFY_ACCESS, YOUTUBE_ACCESS } from "../../../../extensions/chromium/music-access.js";

const MANIFEST_PATH = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "..",
  "extensions",
  "chromium",
  "manifest.json",
);

/**
 * Permissions the extension uses. Tab URLs come from `tabs`, navigation events from
 * `webNavigation`, and the block page favicon from `favicon`; none of them need site access.
 * `scripting` reaches only YouTube and Spotify, the sites that the user can allow.
 */
const ALLOWED_PERMISSIONS = [
  "alarms",
  "favicon",
  "idle",
  "nativeMessaging",
  "scripting",
  "storage",
  "tabs",
  "webNavigation",
];

describe("Chromium extension manifest", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, "utf8"));

  it("reaches page content only on the music sites that the user allows, and runs nothing there by itself", () => {
    expect(manifest.host_permissions).toBeUndefined();
    expect(manifest.optional_host_permissions).toEqual([
      ...YOUTUBE_ACCESS.origins,
      ...SPOTIFY_ACCESS.origins,
    ]);
    expect(manifest.content_scripts).toBeUndefined();
  });

  it("has a description that the Chrome Web Store accepts", () => {
    expect(manifest.description.length).toBeLessThanOrEqual(132);
  });

  it("requires a browser whose open native port keeps the worker alive while music plays", () => {
    expect(Number(manifest.minimum_chrome_version)).toBeGreaterThanOrEqual(105);
  });

  it("requests only the permissions that blocking and music playback use", () => {
    expect([...manifest.permissions].sort()).toEqual(ALLOWED_PERMISSIONS);
    expect(manifest.optional_permissions).toBeUndefined();
  });
});
