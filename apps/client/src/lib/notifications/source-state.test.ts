import { describe, expect, it } from "vitest";
import { sourceValue, transition, type SourceState } from "./source-state";

const idle: SourceState<string> = { phase: "idle" };

function loading(token: number, value: string | null = null): SourceState<string> {
  return { phase: "loading", token, value, again: false };
}

describe("notification source state", () => {
  it("keeps the last list while a new read runs and after it fails", () => {
    const reading = transition<string>({ phase: "ready", value: "old" }, { type: "start", token: 2 });
    expect(sourceValue(reading)).toBe("old");
    expect(transition(reading, { type: "failed", token: 2 })).toEqual({ phase: "failed", value: "old" });
  });

  it("asks for one more read when something changes during a read", () => {
    const once = transition(loading(1), { type: "start", token: 2 });
    expect(once).toEqual({ phase: "loading", token: 1, value: null, again: true });
    expect(transition(once, { type: "start", token: 3 })).toBe(once);
  });

  it("ignores a result of a read that is not the one in flight", () => {
    const current = loading(2);
    expect(transition(current, { type: "loaded", token: 1, value: "late" })).toBe(current);
    expect(transition(current, { type: "failed", token: 1 })).toBe(current);
  });

  it("shows a list another reader read, and lets a read in flight still land after it", () => {
    expect(transition(idle, { type: "observed", value: "shared" })).toEqual({ phase: "ready", value: "shared" });
    expect(transition<string>({ phase: "failed", value: "old" }, { type: "observed", value: "shared" }))
      .toEqual({ phase: "ready", value: "shared" });
    const reading = transition(loading(4, "old"), { type: "observed", value: "shared" });
    expect(reading).toEqual({ phase: "loading", token: 4, value: "shared", again: false });
    expect(transition(reading, { type: "loaded", token: 4, value: "newer" })).toEqual({ phase: "ready", value: "newer" });
  });

  it("drops the result of a read that a vault change left behind", () => {
    const reset = transition(loading(1, "old vault"), { type: "reset" });
    expect(reset).toEqual(idle);
    expect(transition(reset, { type: "loaded", token: 1, value: "old vault" })).toEqual(idle);
  });
});
