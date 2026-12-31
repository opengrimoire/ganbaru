// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installAvailableAppUpdate, startAppUpdateChecks } from "./device-updates.mobile";

const { manager, notice, openSettings } = vi.hoisted(() => ({
  manager: {
    installAvailable: true,
    installInFlight: false,
    offeredVersion: null as string | null,
    status: "idle",
    loadInstallAvailability: vi.fn(async () => undefined),
    checkForUpdates: vi.fn(async () => undefined),
    installOffered: vi.fn(async () => undefined),
  },
  notice: { sync: vi.fn(async () => undefined), takeTap: vi.fn(async () => false) },
  openSettings: vi.fn(),
}));

vi.mock("$lib/stores/mobile-updates.svelte", () => ({ getMobileUpdateManager: () => manager }));
vi.mock("$lib/stores/settings-launcher.svelte", () => ({ getSettingsLauncher: () => ({ open: openSettings }) }));
vi.mock("$lib/api/mobile-updates", () => ({
  MOBILE_UPDATE_NOTICE_TAPPED_EVENT: "ganbaru:update-notice-tapped",
  syncMobileUpdateNotice: notice.sync,
  takeMobileUpdateNoticeTap: notice.takeTap,
}));

/** Makes the next checks end with `status`, offering `version`. */
function checksFind(status: "available" | "current" | "error", version: string | null): void {
  manager.checkForUpdates.mockImplementation(async () => {
    manager.status = status;
    manager.offeredVersion = version;
    return undefined;
  });
}

describe("Android update checks", () => {
  let stop = (): void => undefined;

  beforeEach(() => {
    vi.stubEnv("DEV", false);
    vi.clearAllMocks();
    Object.assign(manager, { installAvailable: true, installInFlight: false, offeredVersion: null, status: "idle" });
    notice.takeTap.mockResolvedValue(false);
  });

  afterEach(() => {
    stop();
    vi.unstubAllEnvs();
  });

  it("posts the notification for the version a check finds", async () => {
    checksFind("available", "0.2.0");
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(notice.sync).toHaveBeenCalledWith(expect.objectContaining({ version: "0.2.0" })));
    expect(manager.installOffered).not.toHaveBeenCalled();
  });

  it("removes the notification when nothing newer is out, but not when the check fails", async () => {
    checksFind("current", null);
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(notice.sync).toHaveBeenCalledWith(null));
    stop();

    notice.sync.mockClear();
    checksFind("error", null);
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(manager.status).toBe("error"));
    await Promise.resolve();
    expect(notice.sync).not.toHaveBeenCalled();
  });

  it("does not check in a build that cannot install", async () => {
    manager.installAvailable = false;
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(manager.loadInstallAvailability).toHaveBeenCalled());
    await Promise.resolve();
    expect(manager.checkForUpdates).not.toHaveBeenCalled();
  });

  it("offers the install when a tap on the notification started the app, after checking", async () => {
    checksFind("available", "0.2.0");
    notice.takeTap.mockResolvedValueOnce(true);
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(manager.installOffered).toHaveBeenCalledOnce());
    expect(openSettings).not.toHaveBeenCalled();
  });

  it("shows About after a tap when the check fails", async () => {
    checksFind("error", null);
    notice.takeTap.mockResolvedValueOnce(true);
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(openSettings).toHaveBeenCalledWith("about"));
    expect(manager.installOffered).not.toHaveBeenCalled();
  });

  it("follows a tap while the app runs", async () => {
    checksFind("available", "0.2.0");
    stop = startAppUpdateChecks();
    await vi.waitFor(() => expect(manager.offeredVersion).toBe("0.2.0"));
    notice.takeTap.mockResolvedValueOnce(true);
    window.dispatchEvent(new Event("ganbaru:update-notice-tapped"));
    await vi.waitFor(() => expect(manager.installOffered).toHaveBeenCalledOnce());
  });

  it("installs from the notifications list while a later check has failed", async () => {
    Object.assign(manager, { status: "error", offeredVersion: "0.2.0" });
    await expect(installAvailableAppUpdate()).resolves.toBe(true);
    expect(manager.installOffered).toHaveBeenCalledOnce();
  });
});
