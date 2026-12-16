import { describe, expect, it } from "vitest";
import { median, medianTime } from "./timer";

describe("median", () => {
  it("takes the middle value of an odd count and the mean of the middle pair of an even count", () => {
    expect(median([5, 1, 3])).toBe(3);
    expect(median([4, 1, 3, 2])).toBe(2.5);
  });

  it("rejects an empty sample list", () => {
    expect(() => median([])).toThrow("at least one sample");
  });
});

describe("medianTime", () => {
  it("runs warmups first and records one sample per measured run", async () => {
    const indexes: number[] = [];
    const timing = await medianTime("bench", (index) => indexes.push(index), { runs: 3, warmup: 2 });
    expect(indexes).toEqual([0, 1, 2, 3, 4]);
    expect(timing.samplesMs).toHaveLength(3);
    expect(timing.medianMs).toBeGreaterThanOrEqual(0);
  });

  it("awaits asynchronous runs", async () => {
    let finished = 0;
    await medianTime("async", async () => {
      await Promise.resolve();
      finished += 1;
    }, { runs: 2, warmup: 0 });
    expect(finished).toBe(2);
  });
});
