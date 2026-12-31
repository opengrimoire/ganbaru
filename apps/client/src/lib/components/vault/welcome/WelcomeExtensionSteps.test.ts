// @vitest-environment jsdom

import { flushSync, mount, tick, unmount, type Component } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
import WelcomeExtensionStep from "./WelcomeExtensionStep.svelte";
import WelcomeMusicTabStep from "./WelcomeMusicTabStep.svelte";

const native = vi.hoisted(() => ({ connected: true, youtubeAccess: true, spotifyAccess: true }));

vi.mock("$lib/api/distractions", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/distractions")>(),
  getDistractionsExtensionStatus: vi.fn(async (): Promise<DistractionsExtensionStatus> => ({
    connected: native.connected,
    lastSeenAt: "2026-12-25T12:00:00Z",
    lastMessageType: "get_state",
    youtubeAccess: native.youtubeAccess,
    spotifyAccess: native.spotifyAccess,
    checkedAt: "2026-12-25T12:00:01Z",
    staleSeconds: 120,
    reason: null,
  })),
}));

/** An observer that never reports, for the scenes that jsdom cannot lay out. */
class InertObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

describe("welcome screens of the browser extension", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.useFakeTimers();
    native.connected = true;
    native.youtubeAccess = true;
    native.spotifyAccess = true;
    vi.stubGlobal("ResizeObserver", InertObserver);
    vi.stubGlobal("IntersectionObserver", InertObserver);
    vi.stubGlobal("matchMedia", vi.fn(() => ({
      matches: true,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })));
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  /** Opens a screen after the app read the status once, and returns before the screen's own read can end. */
  async function open(step: Component): Promise<void> {
    await getDistractionsExtensionConnection().refresh();
    component = mount(step, { target });
    flushSync();
  }

  const notice = (): HTMLElement | null => target.querySelector<HTMLElement>(".notice");
  const notices = (): string[] => [...target.querySelectorAll(".notice")].map((row) => row.textContent?.trim() ?? "");
  const retry = (): HTMLElement | null => target.querySelector<HTMLElement>("[data-notice-retry]");

  it("shows the known music state in the first frame and keeps the same row after its own read", async () => {
    await open(WelcomeMusicTabStep);
    const first = notice();
    expect(first?.textContent).toContain("YouTube and Spotify music are on");
    expect(target.querySelector("[data-loading='inline']")).toBeNull();

    await vi.advanceTimersByTimeAsync(100);
    expect(notice()).toBe(first);
  });

  it("asks for either service in one row while both are off", async () => {
    native.youtubeAccess = false;
    native.spotifyAccess = false;
    await open(WelcomeMusicTabStep);

    expect(notices()).toHaveLength(1);
    expect(notices()[0]).toContain("YouTube or Spotify");
    expect(target.querySelectorAll("[data-notice-retry]")).toHaveLength(1);
  });

  it("confirms the service that is on and offers the other in the same row", async () => {
    native.spotifyAccess = false;
    await open(WelcomeMusicTabStep);

    expect(notices()).toHaveLength(1);
    expect(notices()[0]).toContain("YouTube music is on");
    expect(notices()[0]).toContain("turn on Spotify music");
    expect(target.querySelectorAll("[data-notice-retry]")).toHaveLength(1);
  });

  it("offers to check again only while a service is off, and follows the switch both ways", async () => {
    native.youtubeAccess = false;
    await open(WelcomeMusicTabStep);
    expect(retry()).not.toBeNull();

    native.youtubeAccess = true;
    await vi.advanceTimersByTimeAsync(2_100);
    await tick();
    expect(notice()?.textContent).toContain("YouTube and Spotify music are on");
    expect(retry()).toBeNull();

    native.youtubeAccess = false;
    await vi.advanceTimersByTimeAsync(2_100);
    await tick();
    expect(retry()).not.toBeNull();
  });

  it("offers to check again only while the extension is not connected", async () => {
    await open(WelcomeExtensionStep);
    expect(notice()?.textContent).toContain("installed and connected");
    expect(retry()).toBeNull();

    native.connected = false;
    await vi.advanceTimersByTimeAsync(15_100);
    await tick();
    expect(retry()).not.toBeNull();
  });
});
