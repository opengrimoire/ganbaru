import { describe, expect, it } from "vitest";
import { translate } from "$lib/i18n/translator.svelte";
import type { FocusControlStatus, FocusOtherDeviceActivity } from "./device-activity";
import {
  remoteFocusBusy,
  remoteFocusDeadline,
  remoteFocusError,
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
    released: false,
    control: null,
    ...overrides,
  };
}

function press(overrides: Partial<FocusOtherDeviceActivity> = {}) {
  const request = remoteFocusRequest(activity(overrides), "pause");
  if (request === null) throw new Error("The row names a run");
  return request;
}

describe("remoteFocusRequest", () => {
  it("carries the state that the user saw", () => {
    expect(press()).toEqual({ targetDeviceId: "laptop", runId: "run", intent: "pause", seenUpdatedAtMs: 1_500 });
  });

  it("says how much time an extension adds", () => {
    expect(remoteFocusRequest(activity(), "extend_focus")).toMatchObject({ intent: "extend_focus", seconds: 180 });
  });

  it("asks nothing of a row without a run", () => {
    expect(remoteFocusRequest(activity({ runId: null }), "stop")).toBeNull();
  });
});

describe("remoteFocusProgress", () => {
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
