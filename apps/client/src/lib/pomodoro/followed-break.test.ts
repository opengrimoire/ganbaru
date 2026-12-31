import { describe, expect, it } from "vitest";
import type { FocusActivitySegment, FocusControlStatus, FocusOtherDeviceActivity } from "./device-activity";
import { followedBreak } from "./followed-break";
import { focusSessionView } from "./session-view";

const NOW = 1_900_000_000_000;

function activity(overrides: Partial<FocusOtherDeviceActivity> = {}): FocusOtherDeviceActivity {
  return {
    device: { deviceId: "desktop", deviceLabel: "Desktop", ownDevice: true },
    state: "short_break",
    occurrenceId: "event::2030-03-17",
    eventTitle: "Study",
    phaseStartedAtMs: NOW - 60_000,
    phaseEndsAtMs: NOW + 240_000,
    expiresAtMs: NOW + 600_000,
    updatedAtMs: NOW - 60_000,
    runId: "run",
    segment: null,
    mode: "running",
    released: false,
    control: null,
    ...overrides,
  };
}

const segment: FocusActivitySegment = {
  id: "segment", eventDate: "2030-03-17", rhythmPosition: 1, phase: "short_break", status: "active",
  plannedStartMs: NOW - 60_000, plannedEndMs: NOW + 240_000, actualStartMs: NOW - 60_000, actualEndMs: null,
  chosenDurationMs: 300_000, pauses: [],
};
/** The way a device publishes a break whose time is over. */
const FINISHED = {
  state: "paused", mode: "return_wait", phaseEndsAtMs: null, updatedAtMs: NOW,
  segment: { ...segment, status: "completed", actualEndMs: NOW - 5_000 },
} satisfies Partial<FocusOtherDeviceActivity>;

function follow(activities: FocusOtherDeviceActivity[], nowMs = NOW) {
  return followedBreak(focusSessionView(null, activities, nowMs), nowMs);
}

describe("followedBreak", () => {
  it("shows a running break until its accepted end", () => {
    expect(follow([activity()])).toMatchObject({ kind: "running", phase: "short_break", endsAtMs: NOW + 240_000 });
    expect(follow([activity()], NOW + 240_000)).toBeNull();
  });

  it("shows a finished break while the other device waits for the return", () => {
    expect(follow([activity(FINISHED)])).toMatchObject({ kind: "finished", phase: "short_break", endedAtMs: NOW - 5_000 });
    expect(follow([activity({ ...FINISHED, segment })])).toMatchObject({ kind: "finished", endedAtMs: NOW });
  });

  it("shows a break of a device that quit as finished from its accepted end", () => {
    const released = activity({ released: true, segment });
    expect(follow([released])).toMatchObject({ kind: "running", endsAtMs: NOW + 240_000 });
    expect(follow([released], NOW + 300_000)).toMatchObject({ kind: "finished", endedAtMs: NOW + 240_000 });
  });

  it.each([
    ["a focus phase", { state: "focus" }],
    ["a focus phase that waits for the return", { ...FINISHED, segment: { ...segment, phase: "focus" } }],
    ["a paused run", { state: "paused", mode: "manual_pause" }],
    ["a break of a suspended device", { state: "paused", mode: "suspended", segment }],
    ["a device that answers no requests", { mode: null }],
    ["an activity out of date", { ...FINISHED, expiresAtMs: NOW }],
  ] satisfies [string, Partial<FocusOtherDeviceActivity>][])("shows nothing for %s", (_, overrides) => {
    expect(follow([activity(overrides)])).toBeNull();
  });

  it("shows nothing while a run is open here", () => {
    const local = { phase: "focus", mode: "running", remainingSeconds: 60, totalSeconds: 60, canExtend: true } as const;
    expect(followedBreak(focusSessionView(local, [activity()], NOW), NOW)).toBeNull();
  });

  it.each([["running", {}], ["finished", FINISHED]] satisfies [string, Partial<FocusOtherDeviceActivity>][])(
    "leaves a %s break at once when this device ends it, and returns when the request is refused",
    (_, state) => {
      const shown = (control: FocusControlStatus) => follow([activity({ ...state, control })]) !== null;
      const intent = "skip_break";
      expect(shown({ intent, state: "pending", requestId: "r", expiresAtMs: NOW + 1 })).toBe(false);
      expect(shown({ intent, state: "timed_out" })).toBe(false);
      expect(shown({ intent, state: "rejected", code: "state_changed" })).toBe(true);
    },
  );

  it("still shows the break that this device asked to start", () => {
    const control = { state: "pending", intent: "advance", requestId: "r", expiresAtMs: NOW + 1 } as const;
    expect(follow([activity({ control })])).not.toBeNull();
  });

  it("follows only the newest run", () => {
    const newer = activity({
      device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: true }, state: "focus", updatedAtMs: NOW,
    });
    expect(follow([activity(), newer])).toBeNull();
  });
});
