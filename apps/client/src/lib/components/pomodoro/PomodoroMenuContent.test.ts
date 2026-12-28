// @vitest-environment jsdom

import { mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
import PomodoroMenuContent from "./PomodoroMenuContent.svelte";

const laptopFocusing: FocusOtherDeviceActivity = {
  device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: false },
  state: "focus",
  occurrenceId: "occurrence",
  eventTitle: "Write",
  phaseStartedAtMs: 1_000,
  phaseEndsAtMs: 2_000,
  expiresAtMs: 3_000,
  updatedAtMs: 1_500,
  runId: "run",
  segment: null,
  mode: "running",
  control: null,
};

const pomodoro = vi.hoisted(() => ({
  isActive: true,
  isRunning: true,
  phase: "focus" as const,
  canPauseResume: true,
  canAddFocusTime: true,
  formattedTime: "24:30",
  pause: vi.fn(),
  start: vi.fn(),
  addFocusTime: vi.fn(),
  skip: vi.fn(),
  stop: vi.fn(),
}));

const musicPlayer = vi.hoisted(() => ({
  currentSource: null,
  loadedTitle: "",
  snapshot: { status: "idle" as const },
  isBusy: false,
  isPlaying: false,
  volumeMax: 1,
  volumeControlValue: 1,
  contextPlayback: null,
  canPlayPreviousTrack: false,
  canPlayNextTrack: false,
  setVolume: vi.fn(async () => undefined),
  togglePlay: vi.fn(async () => undefined),
  playPreviousTrack: vi.fn(async () => undefined),
  playNextTrack: vi.fn(async () => undefined),
  inspectContextAssignment: vi.fn(),
}));

const focusActivity = vi.hoisted(() => ({
  read: vi.fn(async (): Promise<FocusOtherDeviceActivity[]> => []),
  request: vi.fn(async (): Promise<void> => undefined),
  applied: [] as ((tables: string[]) => void)[],
}));

vi.mock("$lib/api/focus-device-activity", () => ({
  readFocusDeviceActivity: focusActivity.read,
  requestRemoteFocusControl: focusActivity.request,
}));

vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/sync")>(),
  listenSyncApplied: vi.fn(async (onApplied: (tables: string[]) => void) => {
    focusActivity.applied.push(onApplied);
    return () => {};
  }),
}));

vi.mock("$lib/stores/pomodoro.svelte", () => ({
  getPomodoro: () => pomodoro,
}));

vi.mock("$lib/stores/music-player.svelte", () => ({
  getMusicPlayer: () => musicPlayer,
}));

describe("PomodoroMenuContent", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    target = undefined;
    component = undefined;
    pomodoro.pause.mockClear();
    pomodoro.isActive = true;
    focusActivity.read.mockReset();
    focusActivity.read.mockResolvedValue([]);
    focusActivity.request.mockReset();
    focusActivity.request.mockResolvedValue(undefined);
    pomodoro.stop.mockClear();
    focusActivity.applied.length = 0;
  });

  function mountMenu(onDismiss = vi.fn()): HTMLDivElement {
    const host = document.createElement("div");
    document.body.append(host);
    target = host;
    component = mount(PomodoroMenuContent, { target: host, props: { onDismiss } });
    return host;
  }

  function activityLines(host: HTMLElement): string[] {
    return [...host.querySelectorAll("[data-focus-activity]")].map((line) => line.textContent.trim());
  }

  it("shows what other devices are focusing on and follows applied Focus notices", async () => {
    focusActivity.read.mockResolvedValueOnce([laptopFocusing]);
    const host = mountMenu();
    await vi.waitFor(() => expect(activityLines(host)).toEqual(["Laptop is focusing on Write"]));

    focusActivity.read.mockResolvedValueOnce([]);
    for (const onApplied of focusActivity.applied) onApplied(["calendar_events"]);
    expect(focusActivity.read).toHaveBeenCalledOnce();
    for (const onApplied of focusActivity.applied) onApplied(["focus"]);
    await vi.waitFor(() => expect(activityLines(host)).toEqual([]));
    expect(focusActivity.read).toHaveBeenCalledTimes(2);
  });

  it("keeps the newest activity read when an older read resolves later", async () => {
    let resolveFirst: (activity: FocusOtherDeviceActivity[]) => void = () => {};
    focusActivity.read.mockImplementationOnce(() => new Promise((resolve) => { resolveFirst = resolve; }));
    focusActivity.read.mockResolvedValueOnce([]);
    const host = mountMenu();
    await vi.waitFor(() => expect(focusActivity.applied).toHaveLength(1));

    for (const onApplied of focusActivity.applied) onApplied(["focus"]);
    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalledTimes(2));
    await Promise.resolve();
    resolveFirst([laptopFocusing]);
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(activityLines(host)).toEqual([]);
  });

  function remote(host: HTMLElement, intent: string): HTMLButtonElement | null {
    return host.querySelector<HTMLButtonElement>(`[data-remote-focus="${intent}"]`);
  }

  it("asks the other device and waits on the pressed control", async () => {
    const pending: FocusOtherDeviceActivity = {
      ...laptopFocusing,
      control: { state: "pending", intent: "pause", requestId: "request", expiresAtMs: Date.now() + 60_000 },
    };
    focusActivity.read.mockResolvedValueOnce([laptopFocusing]).mockResolvedValueOnce([pending])
      .mockResolvedValueOnce([{ ...laptopFocusing, state: "paused", mode: "manual_pause" }]);
    const onDismiss = vi.fn();
    const host = mountMenu(onDismiss);
    await vi.waitFor(() => expect(remote(host, "pause")).not.toBeNull());

    remote(host, "pause")?.click();
    expect(focusActivity.request).toHaveBeenCalledExactlyOnceWith({
      targetDeviceId: "laptop", runId: "run", intent: "pause", seenUpdatedAtMs: 1_500,
    });
    await vi.waitFor(() => expect(remote(host, "pause")?.textContent).toContain("Waiting for Laptop"));
    expect(remote(host, "pause")?.disabled).toBe(true);
    expect(remote(host, "stop")?.disabled).toBe(true);
    expect(pomodoro.pause).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();

    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalledTimes(2));
    for (const onApplied of focusActivity.applied) onApplied(["focus"]);
    await vi.waitFor(() => expect(remote(host, "resume")?.disabled).toBe(false));
    expect(host.querySelector("[role=alert]")).toBeNull();
  });

  it("shows a request that could not be sent and repeats it on retry", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    focusActivity.read.mockResolvedValue([laptopFocusing]);
    focusActivity.request.mockRejectedValueOnce({ code: "invalid_state" });
    const host = mountMenu();
    await vi.waitFor(() => expect(remote(host, "stop")).not.toBeNull());
    remote(host, "stop")?.click();
    await vi.waitFor(() => expect(host.querySelector("[role=alert]")?.textContent)
      .toBe("The request to Laptop could not be sent"));

    host.querySelector<HTMLButtonElement>("[data-remote-focus-retry]")?.click();
    await vi.waitFor(() => expect(host.querySelector("[role=alert]")).toBeNull());
    expect(focusActivity.request).toHaveBeenCalledTimes(2);
    expect(focusActivity.request).toHaveBeenLastCalledWith(expect.objectContaining({ intent: "stop" }));
  });

  it("reads the outcome when a request runs out of time", async () => {
    focusActivity.read.mockResolvedValueOnce([{
      ...laptopFocusing,
      control: { state: "pending", intent: "pause", requestId: "request", expiresAtMs: Date.now() + 20 },
    }]).mockResolvedValueOnce([{ ...laptopFocusing, control: { state: "timed_out", intent: "pause" } }]);
    const host = mountMenu();
    await vi.waitFor(() => expect(host.querySelector("[role=alert]")?.textContent).toBe("Laptop did not answer"));
    expect(host.querySelector("[data-remote-focus-retry]")).not.toBeNull();
  });

  it("stops the local run", () => {
    const onDismiss = vi.fn();
    const host = mountMenu(onDismiss);
    [...host.querySelectorAll("button")].find((button) => button.textContent.includes("Stop session"))?.click();
    expect(pomodoro.stop).toHaveBeenCalledOnce();
    expect(onDismiss).toHaveBeenCalledOnce();
  });

  it("offers no explicit start while idle, since due sessions start on their own", () => {
    pomodoro.isActive = false;
    const host = mountMenu();
    expect(host.textContent).not.toContain("Start scheduled session");
    expect(host.querySelectorAll("button")).toHaveLength(4);
    expect(host.querySelector<HTMLButtonElement>("button")?.textContent).toContain("Pause focus");
  });

  it("uses the shared Pomodoro actions in touch presentation", () => {
    target = document.createElement("div");
    document.body.append(target);
    const onDismiss = vi.fn();
    component = mount(PomodoroMenuContent, {
      target,
      props: {
        touch: true,
        onDismiss,
      },
    });

    const actions = target.querySelectorAll<HTMLButtonElement>("button");
    expect(actions).toHaveLength(4);
    expect(actions.item(0).classList.contains("menu-item")).toBe(true);
    actions.item(0).click();
    expect(pomodoro.pause).toHaveBeenCalledOnce();
    expect(onDismiss).toHaveBeenCalledOnce();
  });
});
