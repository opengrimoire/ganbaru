import { describe, expect, it } from "vitest";
import { translate } from "$lib/i18n/translator.svelte";
import type { FocusControlStatus, FocusOtherDeviceActivity } from "./device-activity";
import {
  remoteFocusBusy,
  remoteFocusDeadline,
  remoteFocusError,
  remoteFocusIntents,
  remoteFocusLabel,
  remoteFocusProgress,
  remoteFocusRequest,
  type RemoteFocusSend,
} from "./remote-control";

const IDLE: RemoteFocusSend = { phase: "idle" };

function activity(overrides: Partial<FocusOtherDeviceActivity> = {}): FocusOtherDeviceActivity {
  return {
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
    ...overrides,
  };
}

function press(overrides: Partial<FocusOtherDeviceActivity> = {}) {
  const request = remoteFocusRequest(activity(overrides), "pause");
  if (request === null) throw new Error("The row names a run");
  return request;
}

describe("remoteFocusIntents", () => {
  it("offers only what the state of the run accepts", () => {
    expect(remoteFocusIntents(activity())).toEqual(["pause", "stop"]);
    expect(remoteFocusIntents(activity({ state: "short_break" }))).toEqual(["skip_break", "stop"]);
    expect(remoteFocusIntents(activity({ state: "long_break", mode: "return_wait" }))).toEqual(["skip_break", "stop"]);
    expect(remoteFocusIntents(activity({ state: "paused", mode: "manual_pause" }))).toEqual(["resume", "stop"]);
    for (const mode of ["idle_pause", "idle_failed", "suspended"] as const) {
      expect(remoteFocusIntents(activity({ state: "paused", mode }))).toEqual(["stop"]);
    }
  });

  it("offers nothing without a run or on a device that does not answer", () => {
    expect(remoteFocusIntents(activity({ mode: null }))).toEqual([]);
    expect(remoteFocusIntents(activity({ mode: undefined }))).toEqual([]);
    expect(remoteFocusIntents(activity({ runId: null }))).toEqual([]);
    expect(remoteFocusRequest(activity({ runId: null }), "stop")).toBeNull();
  });
});

describe("remoteFocusProgress", () => {
  it("carries the state that the user saw", () => {
    expect(press()).toEqual({ targetDeviceId: "laptop", runId: "run", intent: "pause", seenUpdatedAtMs: 1_500 });
  });

  it("shows the hand-over only on the run that was pressed", () => {
    const send: RemoteFocusSend = { phase: "sending", request: press() };
    expect(remoteFocusProgress(activity(), send)).toEqual({ phase: "pending", intent: "pause" });
    expect(remoteFocusProgress(activity({ runId: "later" }), send)).toEqual({ phase: "none" });
    expect(remoteFocusProgress(activity(), { phase: "failed", request: press() }))
      .toEqual({ phase: "failed", intent: "pause", reason: "not_sent" });
    expect(remoteFocusProgress(activity({ runId: "later" }), { phase: "failed", request: press() }))
      .toEqual({ phase: "none" });
  });

  it("explains each way a request can fail", () => {
    const message = (control: FocusControlStatus) => {
      const row = activity({ control });
      return remoteFocusError(translate, row, remoteFocusProgress(row, IDLE));
    };
    expect(message({ state: "timed_out", intent: "pause" })).toBe("Laptop did not answer");
    expect(message({ state: "rejected", intent: "pause", code: "state_changed" }))
      .toBe("The session on Laptop had already changed");
    expect(message({ state: "rejected", intent: "pause", code: "wrong_run" }))
      .toBe("The session on Laptop had already changed");
    expect(message({ state: "rejected", intent: "pause", code: "not_allowed" }))
      .toBe("Laptop cannot do that right now");
    expect(message({ state: "pending", intent: "pause", requestId: "request", expiresAtMs: 1 })).toBeNull();
    expect(remoteFocusError(translate, activity(), { phase: "failed", intent: "pause", reason: "not_sent" }))
      .toBe("The request to Laptop could not be sent");
  });
});

describe("remoteFocusBusy", () => {
  it("holds every control while one request waits", () => {
    const pending = activity({ control: { state: "pending", intent: "stop", requestId: "request", expiresAtMs: 61_000 } });
    const timedOut = activity({ control: { state: "timed_out", intent: "stop" } });
    expect(remoteFocusBusy([activity(), pending], IDLE)).toBe(true);
    expect(remoteFocusBusy([], { phase: "sending", request: press() })).toBe(true);
    expect(remoteFocusBusy([timedOut], IDLE)).toBe(false);
    expect(remoteFocusBusy([timedOut], { phase: "failed", request: press() })).toBe(false);
    expect(remoteFocusDeadline([activity(), pending])).toBe(61_000);
    expect(remoteFocusDeadline([timedOut])).toBeNull();
  });
});

describe("remoteFocusLabel", () => {
  it("uses the words of the local controls", () => {
    expect((["pause", "resume", "skip_break", "stop"] as const).map((intent) => remoteFocusLabel(translate, intent)))
      .toEqual(["Pause focus", "Resume focus", "Start focus now", "Stop session"]);
  });
});
