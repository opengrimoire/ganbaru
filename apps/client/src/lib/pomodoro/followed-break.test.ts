import { describe, expect, it } from "vitest";
import type { FocusOtherDeviceActivity } from "./device-activity";
import { followedBreak } from "./followed-break";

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
    control: null,
    ...overrides,
  };
}

describe("followedBreak", () => {
  it("shows a running break until its accepted end", () => {
    expect(followedBreak([activity()], NOW)).toMatchObject({ phase: "short_break", endsAtMs: NOW + 240_000 });
    expect(followedBreak([activity()], NOW + 240_000)).toBeNull();
  });

  it.each([
    ["a focus phase", { state: "focus" }],
    ["a break that waits for the return", { mode: "return_wait" }],
    ["a paused run", { state: "paused", mode: "manual_pause" }],
    ["a device that answers no requests", { mode: null }],
  ] satisfies [string, Partial<FocusOtherDeviceActivity>][])("shows nothing for %s", (_, overrides) => {
    expect(followedBreak([activity(overrides)], NOW)).toBeNull();
  });

  it("leaves at once when this device ends the break, and returns when the request is refused", () => {
    const control = { intent: "skip_break" } as const;
    expect(followedBreak([activity({ control: { ...control, state: "pending", requestId: "r", expiresAtMs: NOW + 1 } })], NOW)).toBeNull();
    expect(followedBreak([activity({ control: { ...control, state: "timed_out" } })], NOW)).toBeNull();
    expect(followedBreak([activity({ control: { ...control, state: "rejected", code: "state_changed" } })], NOW)).not.toBeNull();
  });

  it("follows only the newest run", () => {
    const newer = activity({
      device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: true }, state: "focus", updatedAtMs: NOW,
    });
    expect(followedBreak([activity(), newer], NOW)).toBeNull();
  });
});
