// @vitest-environment jsdom

import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { vi } from "vitest";

type MobileUpdatesModule = typeof import("./mobile-updates.svelte");

let module: MobileUpdatesModule | null = null;

function getModule(): MobileUpdatesModule {
  if (!module) {
    throw new Error("Mobile updates module is not loaded");
  }
  return module;
}

beforeAll(async () => {
  vi.stubGlobal("__GANBARU_BUILD_REF__", "0.1.5+abc123");
  vi.stubGlobal("__GANBARU_GITHUB_REPOSITORY__", "opengrimoire/ganbaru");
  module = await import("./mobile-updates.svelte");
});

describe("mobile version parsing", () => {
  it("extracts the build version from a build reference", () => {
    const mobileUpdates = getModule();
    expect(mobileUpdates.parseInstalledVersion("0.1.5+abc123")).toBe("0.1.5");
    expect(mobileUpdates.parseInstalledVersion("1.2.3")).toBe("1.2.3");
  });

  it("rejects an invalid build reference", () => {
    expect(getModule().parseInstalledVersion("build")).toBeNull();
  });

  it("parses a GitHub release tag", () => {
    expect(getModule().parseReleaseTag("app-v0.2.0")).toBe("0.2.0");
    expect(getModule().parseReleaseTag("release-0.2.0")).toBeNull();
  });

  it("accepts only the expected universal APK asset URL", () => {
    const release = getModule().parseReleasePayload(
      {
        tag_name: "app-v0.2.0",
        html_url: "https://github.com/opengrimoire/ganbaru/releases/tag/app-v0.2.0",
        published_at: "2026-09-12T12:00:00Z",
        assets: [
          {
            name: "Ganbaru_0.2.0_android_universal.apk",
            browser_download_url:
              "https://github.com/opengrimoire/ganbaru/releases/download/app-v0.2.0/Ganbaru_0.2.0_android_universal.apk",
          },
        ],
      },
      "opengrimoire/ganbaru",
    );

    expect(release?.apkDownloadUrl).toBe(
      "https://github.com/opengrimoire/ganbaru/releases/download/app-v0.2.0/Ganbaru_0.2.0_android_universal.apk",
    );
  });

  it("rejects an APK URL outside the expected release asset path", () => {
    const release = getModule().parseReleasePayload(
      {
        tag_name: "app-v0.2.0",
        assets: [
          {
            name: "Ganbaru_0.2.0_android_universal.apk",
            browser_download_url: "https://example.com/update.apk",
          },
        ],
      },
      "opengrimoire/ganbaru",
    );

    expect(release?.apkDownloadUrl).toBeNull();
  });

  it("parses semver with prerelease and build metadata", () => {
    const parsed = getModule().parseVersion("0.1.0-beta.1+build.45");
    expect(parsed).not.toBeNull();
    expect(parsed?.major).toBe(0);
    expect(parsed?.minor).toBe(1);
    expect(parsed?.patch).toBe(0);
    expect(parsed?.prerelease).toEqual(["beta", "1"]);
  });

  it("compares versions semantically", () => {
    expect(getModule().compareVersions("1.2.4", "1.2.3")).toBeGreaterThan(0);
    expect(getModule().compareVersions("1.2.3", "1.2.4")).toBeLessThan(0);
    expect(getModule().compareVersions("1.2.3", "1.2.3")).toBe(0);
    expect(getModule().compareVersions("1.2.3-alpha", "1.2.3")).toBeLessThan(0);
    expect(getModule().compareVersions("1.2.3-alpha.1", "1.2.3-alpha")).toBeGreaterThan(0);
    expect(getModule().compareVersions("1.2.3-alpha", "1.2.3-alpha.1")).toBeLessThan(0);
  });
});

describe("the offered release", () => {
  type Store = InstanceType<MobileUpdatesModule["MobileUpdateStore"]>;

  beforeEach(() => localStorage.clear());

  function storeOffering(version: string): Store {
    const store = new (getModule().MobileUpdateStore)();
    store.installAvailable = true;
    store.installedVersion = "0.1.5";
    store.latestVersion = version;
    store.status = "available";
    return store;
  }

  it("stays offered while a later check runs or fails", () => {
    const store = storeOffering("0.2.0");
    for (const status of ["checking", "error"] as const) {
      store.status = status;
      expect(store.offeredVersion).toBe("0.2.0");
    }
  });

  it("offers nothing the build cannot install or already has", () => {
    const store = storeOffering("0.1.5");
    expect(store.offeredVersion).toBeNull();
    store.latestVersion = "0.2.0";
    store.installAvailable = false;
    expect(store.offeredVersion).toBeNull();
  });

  it("keeps a closed prompt closed for that version and shows it for a newer one", () => {
    const store = storeOffering("0.2.0");
    expect(store.promptVersion).toBe("0.2.0");

    store.dismissPrompt();
    expect(store.promptVersion).toBeNull();
    expect(store.offeredVersion).toBe("0.2.0");
    expect(storeOffering("0.2.0").promptVersion).toBeNull();
    expect(storeOffering("0.3.0").promptVersion).toBe("0.3.0");
  });

  it("closes a failed install and its offer together", () => {
    const store = storeOffering("0.2.0");
    store.install = { phase: "failed", version: "0.2.0", code: "installFailed" };
    store.dismissPrompt();
    expect(store.install.phase).toBe("idle");
    expect(store.promptVersion).toBeNull();
  });

  it("counts the views that show the install", () => {
    const store = storeOffering("0.2.0");
    const release = store.claimInstallDetails();
    expect(store.installDetailsShown).toBe(true);
    release();
    release();
    expect(store.installDetailsShown).toBe(false);
  });
});
