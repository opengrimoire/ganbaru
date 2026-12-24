import { describe, expect, it, vi } from "vitest";
import { DEVICE_PACKAGE_COMMANDS, DEVICE_PACKAGE_MANAGERS, deviceUpdateSteps } from "./device-update";

// Load test-only Node APIs without introducing Node globals into the browser type environment.
const { readFileSync } = await vi.importActual<{
  readFileSync: (path: string, encoding: "utf8") => string;
}>("node:fs");
const { fileURLToPath, URL: NodeUrl } = await vi.importActual<{
  URL: typeof URL;
  fileURLToPath: (url: string) => string;
}>("node:url");

/** The desktop updater, which owns the commands each install offers to copy for itself. */
const desktopUpdater = readFileSync(
  fileURLToPath(new NodeUrl("../../../../src-tauri/app/src/updates.rs", import.meta.url).href),
  "utf8",
);

describe("device update steps", () => {
  it("offers the same package commands the desktop app copies for its own install", () => {
    for (const manager of DEVICE_PACKAGE_MANAGERS) {
      expect(desktopUpdater).toContain(`Some("${DEVICE_PACKAGE_COMMANDS[manager]}")`);
    }
  });

  it("starts a desktop from its Updates panel, then the chosen package command", () => {
    const steps = deviceUpdateSteps("desktop", "zypper", "https://example.test/release");
    expect(steps).toEqual([
      { id: "openPanel" },
      { id: "packageCommand", command: "sudo zypper refresh && sudo zypper update ganbaru" },
      { id: "checkVersion" },
    ]);
  });

  it("gives a phone the release download instead of a terminal command", () => {
    expect(deviceUpdateSteps("phone", "apt", "https://example.test/release")[1]).toEqual({
      id: "downloadApk",
      url: "https://example.test/release",
    });
    expect(deviceUpdateSteps("phone", "apt", null)[1]).toEqual({ id: "downloadApk", url: null });
  });
});
