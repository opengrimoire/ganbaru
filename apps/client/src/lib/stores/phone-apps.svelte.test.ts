import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listenSyncApplied } from "$lib/api/sync";
import { createPhoneApps } from "./phone-apps.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("$lib/api/sync", () => ({ listenSyncApplied: vi.fn() }));
vi.mock("$lib/i18n/translator.svelte", () => ({ translate: (key: string) => key }));

const VIDEO = { name: "Video", packageName: "com.example.video" };

/** Lets the pending reads and subscriptions settle. */
async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("phone apps", () => {
  const stopListening = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.mocked(listenSyncApplied).mockResolvedValue(stopListening);
  });
  afterEach(() => { vi.unstubAllGlobals(); });

  it("become available when sync brings the first list of a phone", async () => {
    vi.mocked(invoke).mockResolvedValueOnce([]);
    const apps = createPhoneApps();
    expect(apps.unavailable).toBe(false);
    const stop = apps.follow();
    await settle();
    expect(apps.unavailable).toBe(true);

    const onApplied = vi.mocked(listenSyncApplied).mock.calls[0][0];
    onApplied(["distractions_app_rules"]);
    expect(invoke).toHaveBeenCalledTimes(1);

    vi.mocked(invoke).mockResolvedValueOnce([VIDEO]);
    onApplied(["distractions_device_apps"]);
    await settle();
    expect(apps.unavailable).toBe(false);
    expect(apps.apps).toEqual([VIDEO]);

    stop();
    expect(stopListening).toHaveBeenCalledOnce();
    onApplied(["distractions_device_apps"]);
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("stop listening even when the subscription settles after the view closed", async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    createPhoneApps().follow()();
    await settle();
    expect(stopListening).toHaveBeenCalledOnce();
  });

  it("report a failed read as a failure, not as a missing phone", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.mocked(invoke).mockResolvedValueOnce([{ name: "Video" }]);
    const apps = createPhoneApps();
    await apps.load();
    expect(apps.failed).toBe(true);
    expect(apps.unavailable).toBe(false);
    vi.mocked(invoke).mockRejectedValueOnce(new Error("closed"));
    await expect(apps.retry()).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce([VIDEO]);
    await apps.retry();
    expect(apps.failed).toBe(false);
    expect(apps.apps).toEqual([VIDEO]);
  });

  it("come from Android on the phone, which follows no shared list", async () => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "android");
    vi.mocked(invoke).mockResolvedValueOnce([]);
    const apps = createPhoneApps();
    apps.follow()();
    expect(listenSyncApplied).not.toHaveBeenCalled();
    await apps.load();
    expect(invoke).toHaveBeenCalledExactlyOnceWith("plugin:ganbaru-mobile-distractions|listLaunchableApps");
    expect(apps.unavailable).toBe(false);
  });
});
