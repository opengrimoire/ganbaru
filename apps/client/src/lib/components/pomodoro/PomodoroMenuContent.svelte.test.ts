// @vitest-environment jsdom

import { mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
import type { FocusMode } from "$lib/pomodoro/native-focus";
import PomodoroMenuContent from "./PomodoroMenuContent.svelte";

const laptopFocusing: FocusOtherDeviceActivity = {
  device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: false },
  state: "focus",
  occurrenceId: "occurrence",
  eventTitle: "Write",
  phaseStartedAtMs: 1_000,
  phaseEndsAtMs: 2_000,
  expiresAtMs: Date.now() + 3_600_000,
  updatedAtMs: 1_500,
  runId: "run",
  segment: null,
  mode: "running",
  released: false,
  control: null,
};
const laptopPaused: FocusOtherDeviceActivity = { ...laptopFocusing, state: "paused", phaseEndsAtMs: null, mode: "manual_pause" };

/** The store keeps its values between menus, so the local run has to be reactive here too. */
const pomodoro = $state({
  isActive: false,
  phase: "focus" as "focus" | "short_break",
  canAddFocusTime: true,
  remainingSeconds: 1_470,
  totalSecondsForPhase: 1_500,
  pausedPulseAmount: 0,
  nativeSnapshot: { mode: "running" as FocusMode },
  vaultContext: { vaultId: "vault", vaultGeneration: 1 },
  pause: vi.fn(),
  start: vi.fn(),
  addFocusTime: vi.fn(),
  skip: vi.fn(),
  stop: vi.fn(),
  takeOver: vi.fn(async (_runId: string, _step: string): Promise<void> => undefined),
});

const musicPlayer = vi.hoisted(() => ({
  currentSource: null,
  loadedTitle: "",
  snapshot: { status: "idle" as const },
  isBusy: false,
  isPlaying: false,
  volumeMax: 1,
  volumeControlValue: 1,
}));

const focusActivity = vi.hoisted(() => ({
  read: vi.fn(async (): Promise<FocusOtherDeviceActivity[]> => []),
  request: vi.fn(async (_request: unknown): Promise<void> => undefined),
  applied: new Set<(tables: string[]) => void>(),
}));

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...await importOriginal<typeof import("@tauri-apps/api/core")>(),
  invoke: vi.fn(async (command: string, args: { request?: unknown }) => {
    if (command === "focus_device_activity") return focusActivity.read();
    if (command === "focus_request_remote_control") return focusActivity.request(args.request);
    throw new Error(`Unexpected command ${command}`);
  }),
}));
vi.mock("$lib/api/db", () => ({ ensureDbUrl: async () => "sqlite:test" }));
vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/sync")>(),
  listenSyncApplied: vi.fn(async (onApplied: (tables: string[]) => void) => {
    focusActivity.applied.add(onApplied);
    return () => { focusActivity.applied.delete(onApplied); };
  }),
}));
vi.mock("$lib/stores/pomodoro.svelte", () => ({ getPomodoro: () => pomodoro }));
vi.mock("$lib/stores/music-player.svelte", () => ({ getMusicPlayer: () => musicPlayer }));

describe("PomodoroMenuContent", () => {
  let host: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;
  const onDismiss = vi.fn();

  beforeEach(() => {
    host = document.createElement("div");
    document.body.append(host);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    host.remove();
    Object.assign(pomodoro, { isActive: false, phase: "focus", remainingSeconds: 1_470, nativeSnapshot: { mode: "running" } });
    focusActivity.read.mockReset().mockResolvedValue([]);
    focusActivity.request.mockReset().mockResolvedValue(undefined);
    for (const mock of [onDismiss, pomodoro.pause, pomodoro.start, pomodoro.stop, pomodoro.skip, pomodoro.takeOver]) mock.mockClear();
  });

  function mountMenu(): void {
    component = mount(PomodoroMenuContent, { target: host, props: { onDismiss } });
  }

  function status(): string {
    return host.querySelector("[data-focus-session-status]")?.textContent.replace(/\s+/g, " ").trim() ?? "";
  }

  function button(label: string): HTMLButtonElement {
    const found = [...host.querySelectorAll("button")].find((candidate) => candidate.textContent.trim() === label);
    if (!found) throw new Error(`No ${label} button`);
    return found;
  }

  function enabledLabels(): string[] {
    return [...host.querySelectorAll("button")].filter(({ disabled }) => !disabled).map((item) => item.textContent.trim());
  }

  function applyFocusChanges(): void {
    for (const onApplied of focusActivity.applied) onApplied(["focus"]);
  }

  it("shows the run of another device with the same four controls, and follows its changes", async () => {
    focusActivity.read.mockResolvedValueOnce([laptopFocusing]).mockResolvedValueOnce([]);
    mountMenu();
    await vi.waitFor(() => expect(status()).toBe("00:00 left · Laptop"));
    expect(enabledLabels()).toEqual(["Pause focus", "Extend focus 3 minutes", "Go to break now", "Stop session"]);

    for (const onApplied of focusActivity.applied) onApplied(["calendar_events"]);
    expect(focusActivity.read).toHaveBeenCalledOnce();
    applyFocusChanges();
    await vi.waitFor(() => expect(status()).toBe("No active session"));
    expect(host.querySelectorAll("button")).toHaveLength(4);
    expect(enabledLabels()).toEqual([]);
  });

  it("shows only the local run while one is open", async () => {
    pomodoro.isActive = true;
    focusActivity.read.mockResolvedValue([laptopFocusing]);
    mountMenu();
    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalled());
    expect(status()).toBe("24:30 left");
    expect(host.querySelectorAll("button")).toHaveLength(4);
    button("Pause focus").click();
    expect(pomodoro.pause).toHaveBeenCalledOnce();
    expect(focusActivity.request).not.toHaveBeenCalled();
    expect(onDismiss).toHaveBeenCalledOnce();
  });

  it("says that a break is over and starts focus from it", () => {
    Object.assign(pomodoro, { isActive: true, phase: "short_break", remainingSeconds: 0, nativeSnapshot: { mode: "return_wait" } });
    mountMenu();
    expect(status()).toBe("Ready to return");
    button("Start focus now").click();
    expect(pomodoro.skip).toHaveBeenCalledOnce();
  });

  it("keeps the newest activity read when an older read resolves later", async () => {
    let resolveFirst: (activity: FocusOtherDeviceActivity[]) => void = () => {};
    focusActivity.read.mockImplementationOnce(() => new Promise((resolve) => { resolveFirst = resolve; }));
    mountMenu();
    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalledOnce());
    applyFocusChanges();
    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalledTimes(2));
    resolveFirst([laptopFocusing]);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(status()).toBe("No active session");
  });

  it("asks the other device and waits in the status line", async () => {
    const pending: FocusOtherDeviceActivity = {
      ...laptopFocusing,
      control: { state: "pending", intent: "pause", requestId: "request", expiresAtMs: Date.now() + 60_000 },
    };
    focusActivity.read.mockResolvedValueOnce([laptopFocusing]).mockResolvedValueOnce([pending]).mockResolvedValueOnce([laptopPaused]);
    mountMenu();
    await vi.waitFor(() => expect(enabledLabels()).toContain("Pause focus"));

    button("Pause focus").click();
    await vi.waitFor(() => expect(status()).toContain("Waiting for Laptop"));
    expect(focusActivity.request).toHaveBeenCalledExactlyOnceWith({
      targetDeviceId: "laptop", runId: "run", intent: "pause", seenUpdatedAtMs: 1_500,
    });
    expect(enabledLabels()).toEqual([]);
    expect(pomodoro.pause).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();

    await vi.waitFor(() => expect(focusActivity.read).toHaveBeenCalledTimes(2));
    applyFocusChanges();
    await vi.waitFor(() => expect(enabledLabels()).toEqual(["Resume focus", "Extend focus 3 minutes", "Stop session"]));
    expect(host.querySelector("[role=alert]")).toBeNull();
  });

  it("continues here the run of a device that quit, and reads the activity again", async () => {
    focusActivity.read.mockResolvedValueOnce([{ ...laptopPaused, released: true }]).mockResolvedValue([]);
    mountMenu();
    await vi.waitFor(() => expect(enabledLabels()).toEqual(["Resume focus", "Stop session"]));
    button("Resume focus").click();
    expect(pomodoro.takeOver).toHaveBeenCalledExactlyOnceWith("run", "resume");
    expect(focusActivity.request).not.toHaveBeenCalled();
    expect(onDismiss).toHaveBeenCalledOnce();
    await vi.waitFor(() => expect(status()).toBe("No active session"));
  });

  it("shows a request that could not be sent and repeats it on retry", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    focusActivity.read.mockResolvedValue([laptopFocusing]);
    focusActivity.request.mockRejectedValueOnce({ code: "invalid_state" });
    mountMenu();
    await vi.waitFor(() => expect(enabledLabels()).toContain("Stop session"));
    button("Stop session").click();
    await vi.waitFor(() => expect(host.querySelector("[role=alert]")?.textContent).toBe("The request to Laptop could not be sent"));

    button("Retry").click();
    await vi.waitFor(() => expect(status()).toBe("00:00 left · Laptop"));
    expect(focusActivity.request).toHaveBeenCalledTimes(2);
    expect(focusActivity.request).toHaveBeenLastCalledWith(expect.objectContaining({ intent: "stop" }));
  });

  it("drops a failure once the session no longer accepts the same request", async () => {
    focusActivity.read.mockResolvedValue([{ ...laptopPaused, control: { state: "timed_out", intent: "pause" } }]);
    mountMenu();
    await vi.waitFor(() => expect(status()).toBe("00:00 left · Laptop"));
    expect(host.querySelector("[role=alert]")).toBeNull();
  });

  it("reads the outcome when a request runs out of time", async () => {
    focusActivity.read.mockResolvedValueOnce([{
      ...laptopFocusing,
      control: { state: "pending", intent: "pause", requestId: "request", expiresAtMs: Date.now() + 20 },
    }]).mockResolvedValueOnce([{ ...laptopFocusing, control: { state: "timed_out", intent: "pause" } }]);
    mountMenu();
    await vi.waitFor(() => expect(host.querySelector("[role=alert]")?.textContent).toBe("Laptop did not answer"));
    expect(enabledLabels()).toContain("Retry");
  });

  it("stops the local run", () => {
    pomodoro.isActive = true;
    mountMenu();
    button("Stop session").click();
    expect(pomodoro.stop).toHaveBeenCalledOnce();
    expect(onDismiss).toHaveBeenCalledOnce();
  });

  it("offers no explicit start while idle, since due sessions start on their own", () => {
    mountMenu();
    expect(status()).toBe("No active session");
    expect(host.querySelectorAll("button")).toHaveLength(4);
    expect(enabledLabels()).toEqual([]);
  });
});
