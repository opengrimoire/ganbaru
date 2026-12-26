// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";
import { appSessionStartedAt } from "$lib/stores/app-session";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
import DistractionsBrowserConnectionStatus from "./DistractionsBrowserConnectionStatus.svelte";

const native = vi.hoisted(() => ({ read: vi.fn<() => Promise<DistractionsExtensionStatus>>() }));

vi.mock("$lib/api/distractions", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/distractions")>(),
  getDistractionsExtensionStatus: native.read,
}));

/** The status that a read gives this long after the app started. */
function statusAfter(elapsedMs: number, connected: boolean): DistractionsExtensionStatus {
  return {
    connected,
    lastSeenAt: null,
    lastMessageType: null,
    youtubeAccess: null,
    spotifyAccess: null,
    checkedAt: new Date(Date.parse(appSessionStartedAt) + elapsedMs).toISOString(),
    staleSeconds: 120,
    reason: connected ? null : "no extension connection has been recorded",
  };
}

describe("browser extension status in Settings", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  /** Reads the status again and draws what it gave. */
  async function refresh(): Promise<void> {
    await getDistractionsExtensionConnection().refresh();
    flushSync();
  }

  // The store keeps its last status, so the read that fails without one comes first.
  it("shows nothing until the first read ends, and then its failure with a retry", async () => {
    native.read.mockRejectedValue(new Error("no store"));
    component = mount(DistractionsBrowserConnectionStatus, { target });
    flushSync();
    expect(target.textContent?.trim()).toBe("");

    await refresh();
    expect(target.textContent).toContain("Browser extension status unavailable");
    expect(target.querySelector("[data-notice-retry]")).not.toBeNull();
  });

  it("shows only an extension that is still not connected after the app had time to hear from it", async () => {
    native.read.mockResolvedValue(statusAfter(5_000, false));
    component = mount(DistractionsBrowserConnectionStatus, { target });
    await refresh();
    expect(target.textContent?.trim()).toBe("");

    native.read.mockResolvedValue(statusAfter(60_000, false));
    await refresh();
    expect(target.textContent).toContain("Browser extension not connected");

    native.read.mockResolvedValue(statusAfter(75_000, true));
    await refresh();
    expect(target.textContent?.trim()).toBe("");
  });
});
