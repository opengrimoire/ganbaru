import { describe, expect, it } from "vitest";
import {
  breakScreenShown,
  breakScreenView,
  countBreakEndTap,
  type BreakScreenProjection,
} from "./break-screen";
import type { FocusMode } from "./native-focus";

const NOW_MS = 1_000_000;

function breakProjection(overrides: Partial<BreakScreenProjection> = {}): BreakScreenProjection {
  return {
    phase: "short_break",
    mode: "running",
    phaseDeadlineMs: NOW_MS + 90_000,
    runDeadlineMs: NOW_MS + 3_600_000,
    remainingSeconds: 90,
    overtimeSeconds: 0,
    breakExtensionMs: 0,
    extensionLimitMinutes: 3,
    endPresses: 10,
    ...overrides,
  };
}

function canExtend(overrides: Partial<BreakScreenProjection>): boolean {
  const view = breakScreenView(breakProjection(overrides));
  if (view?.kind !== "countdown") throw new Error("Expected a countdown");
  return view.canExtend;
}

describe("break screen visibility", () => {
  it("shows for running short and long breaks and the return wait after them", () => {
    for (const phase of ["short_break", "long_break"] as const) {
      expect(breakScreenShown({ phase, mode: "running" })).toBe(true);
      expect(breakScreenShown({ phase, mode: "return_wait" })).toBe(true);
    }
  });

  it("stays away from focus phases, including the return wait after one", () => {
    expect(breakScreenShown({ phase: "focus", mode: "running" })).toBe(false);
    expect(breakScreenShown({ phase: "focus", mode: "return_wait" })).toBe(false);
    expect(breakScreenView(breakProjection({ phase: "focus", mode: "return_wait", overtimeSeconds: 12 }))).toBeNull();
  });

  it("stays away while a break is paused, suspended, or over", () => {
    const hidden: FocusMode[] = ["manual_pause", "idle_pause", "idle_failed", "suspended", "stopped", "expired"];
    for (const mode of hidden) {
      expect(breakScreenShown({ phase: "short_break", mode })).toBe(false);
      expect(breakScreenView(breakProjection({ mode }))).toBeNull();
    }
  });
});

describe("break screen countdown", () => {
  it("shows the break with its remaining time and allowances", () => {
    expect(breakScreenView(breakProjection({ phase: "long_break" }))).toEqual({
      kind: "countdown", phase: "long_break", remainingSeconds: 90, canExtend: true, endTaps: 10,
    });
  });

  it("stays a countdown at zero until the end of the break is accepted", () => {
    expect(breakScreenView(breakProjection({ remainingSeconds: 0, phaseDeadlineMs: NOW_MS }))).toEqual({
      kind: "countdown", phase: "short_break", remainingSeconds: 0, canExtend: false, endTaps: 10,
    });
  });

  it("offers extensions until the setting is used up", () => {
    expect(canExtend({ extensionLimitMinutes: 1, breakExtensionMs: 0 })).toBe(true);
    expect(canExtend({ extensionLimitMinutes: 1, breakExtensionMs: 60_000 })).toBe(false);
    expect(canExtend({ extensionLimitMinutes: 3, breakExtensionMs: 120_000 })).toBe(true);
    expect(canExtend({ extensionLimitMinutes: 3, breakExtensionMs: 180_000 })).toBe(false);
    expect(canExtend({ extensionLimitMinutes: null })).toBe(false);
  });

  it("stops at the native cap when the setting allows more", () => {
    expect(canExtend({ extensionLimitMinutes: 15, breakExtensionMs: 120_000 })).toBe(true);
    expect(canExtend({ extensionLimitMinutes: 15, breakExtensionMs: 180_000 })).toBe(false);
  });

  it("offers no extension when the break already reaches the end of the event", () => {
    expect(canExtend({ runDeadlineMs: NOW_MS + 90_000 })).toBe(false);
    expect(canExtend({ runDeadlineMs: NOW_MS + 100_000 })).toBe(true);
  });

  it("offers no early end when the setting disables it", () => {
    expect(breakScreenView(breakProjection({ endPresses: null }))).toMatchObject({ endTaps: null });
  });
});

describe("break screen after the break", () => {
  it("counts overtime and leaves the break controls out", () => {
    expect(breakScreenView(breakProjection({
      mode: "return_wait", phaseDeadlineMs: null, remainingSeconds: 0, overtimeSeconds: 12,
    }))).toEqual({ kind: "finished", overtimeSeconds: 12 });
  });

  it("never shows negative time", () => {
    expect(breakScreenView(breakProjection({ remainingSeconds: -3 }))).toMatchObject({ remainingSeconds: 0 });
    expect(breakScreenView(breakProjection({ mode: "return_wait", overtimeSeconds: -3 }))).toMatchObject({ overtimeSeconds: 0 });
  });
});

describe("ending a break early", () => {
  it("ends the break on the last required tap only", () => {
    let count = 0;
    const ends: boolean[] = [];
    for (let tap = 0; tap < 3; tap += 1) {
      const result = countBreakEndTap(count, 3);
      count = result.count;
      ends.push(result.ends);
    }
    expect(ends).toEqual([false, false, true]);
    expect(count).toBe(3);
  });

  it("ends at once when one tap is enough or the requirement drops below the count", () => {
    expect(countBreakEndTap(0, 1)).toEqual({ count: 1, ends: true });
    expect(countBreakEndTap(7, 3)).toEqual({ count: 3, ends: true });
  });
});
