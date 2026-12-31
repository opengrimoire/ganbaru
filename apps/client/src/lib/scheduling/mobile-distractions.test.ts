import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listMobileDistractionsApps, publishMobileDistractionsConfig } from "./mobile-distractions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("$lib/i18n/translator.svelte", () => ({ translate: (key: string) => key }));

describe("Android native policy publication boundary", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "android");
  });
  afterEach(() => { vi.unstubAllGlobals(); });

  it("sends only localized copy, never a frontend rule snapshot", async () => {
    await publishMobileDistractionsConfig();
    expect(invoke).toHaveBeenCalledExactlyOnceWith("distractions_mobile_update_copy", {
      copy: {
        channelName: "settings.distractions.mobile.channelName",
        channelDescription: "settings.distractions.mobile.channelDescription",
        blockedMessage: "settings.distractions.mobile.blockedMessage",
        limitMessage: "settings.distractions.mobile.limitMessage",
      },
    });
  });

  it("propagates a failed copy update", async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new Error("copy update failed"));
    await expect(publishMobileDistractionsConfig()).rejects.toThrow("copy update failed");
  });

  it("does not invoke the Android policy owner on another platform", async () => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    await publishMobileDistractionsConfig();
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("Phone apps a rule can name", () => {
  const apps = [{ name: "Video", packageName: "com.example.video", category: "streaming" }];

  beforeEach(() => { vi.clearAllMocks(); });
  afterEach(() => { vi.unstubAllGlobals(); });

  it.each(["android", "linux", "windows"])("are read on %s with their category", async (platform) => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", platform);
    vi.mocked(invoke).mockResolvedValueOnce(apps);
    await expect(listMobileDistractionsApps()).resolves.toEqual(apps);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("distractions_device_apps_list");
  });

  it("have no category when a newer app names one this build does not know", async () => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.mocked(invoke).mockResolvedValueOnce([{ ...apps[0], category: "gardening" }]);
    await expect(listMobileDistractionsApps()).resolves.toEqual([{ ...apps[0], category: null }]);
  });

  it.each([
    ["no list", null],
    ["an app without a package", [{ name: "Video" }]],
    ["an app whose name is not text", [{ name: 1, packageName: "com.example.video" }]],
  ])("refuse %s from the shared lists", async (_label, value) => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.mocked(invoke).mockResolvedValueOnce(value);
    await expect(listMobileDistractionsApps()).rejects.toThrow();
  });
});
