import { describe, expect, it } from "vitest";
import { summarizeScenario } from "./scenario-stats";

describe("summarizeScenario", () => {
  it("takes the middle of an odd number of steps whatever their order", () => {
    expect(summarizeScenario([30, 10, 20], [0, 16, 32])).toEqual({ steps: 3, medianMs: 20, slowestMs: 30, longestFrameMs: 16 });
  });

  it("averages the two middle steps of an even number", () => {
    expect(summarizeScenario([10, 40, 20, 30], []).medianMs).toBe(25);
  });

  it("reports the longest gap between frames, not the last one", () => {
    expect(summarizeScenario([1], [0, 16, 116, 132]).longestFrameMs).toBe(100);
  });

  it("refuses a scenario that timed nothing", () => {
    expect(() => summarizeScenario([], [0, 16])).toThrow("no step");
  });
});
