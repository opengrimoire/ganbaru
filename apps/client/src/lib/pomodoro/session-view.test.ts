import { describe, expect, it } from "vitest";
import type { FocusActivitySegment, FocusOtherDeviceActivity } from "./device-activity";
import {
  focusSessionBreakFinished,
  focusSessionPaused,
  focusSessionView,
  formatFocusSessionTime,
  type FocusSessionAction,
  type FocusSessionView,
  type LocalFocusSession,
} from "./session-view";

const NOW = 1_900_000_000_000;
const MINUTE = 60_000;

const segment: FocusActivitySegment = {
  id: "segment", eventDate: "2030-03-17", rhythmPosition: 0, phase: "focus", status: "active",
  plannedStartMs: NOW - 10 * MINUTE, plannedEndMs: NOW + 15 * MINUTE, actualStartMs: NOW - 10 * MINUTE, actualEndMs: null,
  chosenDurationMs: 25 * MINUTE, pauses: [],
};

function activity(overrides: Partial<FocusOtherDeviceActivity> = {}): FocusOtherDeviceActivity {
  return {
    device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: true },
    state: "focus",
    occurrenceId: "occurrence",
    eventTitle: "Write",
    phaseStartedAtMs: NOW - 10 * MINUTE,
    phaseEndsAtMs: NOW + 15 * MINUTE,
    expiresAtMs: NOW + 60 * MINUTE,
    updatedAtMs: NOW - 10 * MINUTE,
    runId: "run",
    segment,
    mode: "running",
    released: false,
    control: null,
    ...overrides,
  };
}

/** A phase that stands still, which the other device publishes as paused and without an end. */
function standing(
  mode: FocusOtherDeviceActivity["mode"], phase: FocusActivitySegment["phase"] = "focus",
): FocusOtherDeviceActivity {
  const reason = "manual" as const;
  return activity({
    state: "paused", mode, phaseEndsAtMs: null, updatedAtMs: NOW - 4 * MINUTE,
    segment: { ...segment, phase, pauses: [{ startedAtMs: NOW - 4 * MINUTE, endedAtMs: null, reason }] },
  });
}

const local: LocalFocusSession = {
  phase: "focus", mode: "running", remainingSeconds: 90, totalSeconds: 1_500, canExtend: true,
};

function sessionOf(view: FocusSessionView): Extract<FocusSessionView, { kind: "session" }> {
  if (view.kind === "none") throw new Error("A session is expected");
  return view;
}

/** What each action does, in menu order, with null for an unavailable one. */
function actionsOf(view: FocusSessionView): (string | null)[] {
  const { pauseResume, extendFocus, changePhase, stop } = sessionOf(view).actions;
  const name = (action: FocusSessionAction) => {
    switch (action.kind) {
      case "unavailable": return null;
      case "local": return `local ${action.command}`;
      case "remote": return `remote ${action.intent}`;
      case "take_over": return `take over ${action.runId} ${action.step}`;
    }
  };
  return [pauseResume, extendFocus, changePhase, stop].map(name);
}

const remoteView = (row: FocusOtherDeviceActivity, nowMs = NOW) => focusSessionView(null, [row], nowMs);

describe("focusSessionView", () => {
  it("shows no session without a run anywhere", () => {
    expect(focusSessionView(null, [], NOW)).toEqual({ kind: "none" });
  });

  it("prefers the open run of this device over a newer one elsewhere", () => {
    const view = focusSessionView(local, [activity({ updatedAtMs: NOW })], NOW);
    expect(view).toMatchObject({ source: { kind: "local" }, phase: "focus", remainingSeconds: 90, totalSeconds: 1_500 });
    expect(actionsOf(view)).toEqual(["local pause", "local extend_focus", "local advance", "local stop"]);
  });

  it("shows the newest run of the other devices", () => {
    const newer = activity({ runId: "newer", updatedAtMs: NOW });
    expect(sessionOf(focusSessionView(null, [activity(), newer, activity()], NOW)).source)
      .toEqual({ kind: "remote", activity: newer });
  });

  it.each([
    ["ended", { mode: "stopped" }],
    ["expired in its event", { mode: "expired" }],
    ["failed to pause for idle time", { mode: "idle_failed" }],
    ["belongs to a device that answers no requests", { mode: null }],
    ["has no mode", { mode: undefined }],
    ["names no run", { runId: null }],
    ["is out of date", { expiresAtMs: NOW }],
  ] satisfies [string, Partial<FocusOtherDeviceActivity>][])("skips a newer activity that %s", (_, overrides) => {
    const row = activity({ ...overrides, updatedAtMs: NOW });
    expect(remoteView(row)).toEqual({ kind: "none" });
    expect(sessionOf(focusSessionView(null, [row, activity()], NOW)).source).toEqual({ kind: "remote", activity: activity() });
  });

  it("counts a running phase down to its published end", () => {
    expect(remoteView(activity())).toMatchObject({ remainingSeconds: 900, totalSeconds: 1_500 });
    expect(remoteView(activity(), NOW + 1_500)).toMatchObject({ remainingSeconds: 899 });
    expect(remoteView(activity(), NOW + 20 * MINUTE)).toMatchObject({ remainingSeconds: 0 });
  });

  it("measures a phase without a segment by its published bounds", () => {
    expect(remoteView(activity({ segment: null }))).toMatchObject({ remainingSeconds: 900, totalSeconds: 1_500 });
    expect(remoteView(activity({ segment: null, phaseStartedAtMs: null }))).toMatchObject({ totalSeconds: 0 });
  });

  it.each(["manual_pause", "idle_pause", "suspended"] as const)("holds the time of a phase in %s", (mode) => {
    const row = standing(mode);
    expect(remoteView(row)).toMatchObject({ phase: "focus", mode, remainingSeconds: 19 * 60 });
    expect(remoteView(row, NOW + 5 * MINUTE)).toMatchObject({ remainingSeconds: 19 * 60 });
  });

  it("takes the phase of a standing run from its segment", () => {
    expect(remoteView(standing("return_wait", "long_break"))).toMatchObject({ phase: "long_break", remainingSeconds: 0 });
    expect(remoteView(activity({ state: "paused", mode: "manual_pause", segment: null })))
      .toMatchObject({ phase: "focus", remainingSeconds: 0 });
  });
});

describe("session actions", () => {
  it("sends to the other device only what the state of its run accepts", () => {
    expect(actionsOf(remoteView(activity()))).toEqual(["remote pause", "remote extend_focus", "remote advance", "remote stop"]);
    expect(actionsOf(remoteView(standing("manual_pause")))).toEqual(["remote resume", "remote extend_focus", null, "remote stop"]);
    expect(actionsOf(remoteView(activity({ state: "short_break" })))).toEqual([null, null, "remote skip_break", "remote stop"]);
    expect(actionsOf(remoteView(standing("return_wait", "short_break")))).toEqual([null, null, "remote skip_break", "remote stop"]);
    expect(actionsOf(remoteView(standing("return_wait")))).toEqual([null, null, "remote advance", "remote stop"]);
    for (const mode of ["idle_pause", "suspended"] as const) {
      expect(actionsOf(remoteView(standing(mode)))).toEqual([null, null, null, "remote stop"]);
    }
  });

  it("continues here a run whose device quit, instead of asking that device", () => {
    const released = (row: FocusOtherDeviceActivity) => remoteView({ ...row, released: true });
    expect(actionsOf(released(standing("manual_pause")))).toEqual(["take over run resume", null, null, "take over run stop"]);
    const onBreak = activity({ state: "short_break" });
    expect(actionsOf(released(onBreak))).toEqual([null, null, "take over run skip_break", "take over run stop"]);
    expect(actionsOf(released(standing("return_wait", "short_break"))))
      .toEqual([null, null, "take over run skip_break", "take over run stop"]);
    // The break after a finished focus phase starts by continuing the run.
    expect(actionsOf(released(standing("return_wait")))).toEqual([null, null, "take over run resume", "take over run stop"]);
  });

  it("lets the break of a device that quit wait for the return once its time is over", () => {
    const onBreak = activity({ state: "short_break", released: true });
    expect(remoteView(onBreak)).toMatchObject({ mode: "running", remainingSeconds: 900 });
    expect(remoteView(onBreak, NOW + 15 * MINUTE)).toMatchObject({ mode: "return_wait", remainingSeconds: 0 });
    expect(remoteView({ ...onBreak, released: false }, NOW + 15 * MINUTE)).toMatchObject({ mode: "running" });
  });

  it("runs here what the state of the local run accepts", () => {
    const actions = (overrides: Partial<LocalFocusSession>) => actionsOf(focusSessionView({ ...local, ...overrides }, [], NOW));
    expect(actions({ canExtend: false })).toEqual(["local pause", null, "local advance", "local stop"]);
    expect(actions({ mode: "manual_pause" })).toEqual(["local resume", "local extend_focus", null, "local stop"]);
    expect(actions({ phase: "long_break", canExtend: false })).toEqual([null, null, "local advance", "local stop"]);
    expect(actions({ mode: "idle_failed", canExtend: false })).toEqual([null, null, null, "local stop"]);
  });
});

describe("session presentation", () => {
  it("finishes a break only when its time is over", () => {
    const finished = (overrides: Partial<LocalFocusSession>) =>
      focusSessionBreakFinished(focusSessionView({ ...local, ...overrides }, [], NOW));
    expect(finished({ phase: "short_break", remainingSeconds: 0 })).toBe(true);
    expect(finished({ phase: "short_break" })).toBe(false);
    expect(finished({ remainingSeconds: 0 })).toBe(false);
    expect(focusSessionBreakFinished({ kind: "none" })).toBe(false);
  });

  it("marks only a focus phase that the user paused", () => {
    expect(focusSessionPaused(remoteView(standing("manual_pause")))).toBe(true);
    expect(focusSessionPaused(remoteView(standing("idle_pause")))).toBe(false);
    expect(focusSessionPaused(remoteView(activity()))).toBe(false);
    expect(focusSessionPaused({ kind: "none" })).toBe(false);
  });

  it("formats minutes and seconds with two digits each", () => {
    expect([0, 65, 6_000].map(formatFocusSessionTime)).toEqual(["00:00", "01:05", "100:00"]);
  });
});
