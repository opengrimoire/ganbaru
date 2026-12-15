import { describe, expect, it } from "vitest";
import { MAX_DESCRIPTORS, StabilityTracker, countDescriptors, type ElementBox, type FrameBoxes } from "./frames";

function box(descriptor: string, x = 0, width = 10): ElementBox {
  return { descriptor, x, y: 0, width, height: 10 };
}

function track(...frames: Record<number, ElementBox>[]) {
  const tracker = new StabilityTracker();
  for (const frame of frames) {
    const boxes: FrameBoxes = new Map(Object.entries(frame).map(([id, value]) => [Number(id), value]));
    tracker.add(boxes);
  }
  return tracker.result();
}

describe("StabilityTracker", () => {
  it("reports zero counts for a surface that is complete in its first frame", () => {
    const still = { 1: box("div"), 2: box("span", 20) };
    expect(track(still, still, still)).toMatchObject({
      elementsInFirstFrame: 2, appeared: 0, movedOrResized: 0, disappeared: 0, settledFrame: 0, settled: true,
    });
  });

  it("counts an element once when it appears late, and names it", () => {
    const result = track({ 1: box("div") }, { 1: box("div") }, { 1: box("div"), 2: box("img") }, { 1: box("div"), 2: box("img") });
    expect(result).toMatchObject({ appeared: 1, movedOrResized: 0, settledFrame: 2, settled: true });
    expect(result.appearedElements).toEqual([{ descriptor: "img", count: 1 }]);
  });

  it("counts moves and resizes, even when the element returns to its first box", () => {
    const result = track(
      { 1: box("a"), 2: box("b") },
      { 1: box("a", 5), 2: box("b", 0, 30) },
      { 1: box("a"), 2: box("b") },
      { 1: box("a"), 2: box("b") },
    );
    expect(result).toMatchObject({ movedOrResized: 2, appeared: 0, settledFrame: 2 });
  });

  it("counts a late element that then moves as both", () => {
    expect(track({}, { 1: box("a") }, { 1: box("a", 9) }, { 1: box("a", 9) }))
      .toMatchObject({ appeared: 1, movedOrResized: 1, settledFrame: 2 });
  });

  it("ignores subpixel rounding", () => {
    expect(track({ 1: box("a") }, { 1: box("a", 0.4) })).toMatchObject({ movedOrResized: 0, settledFrame: 0 });
  });

  it("counts a replaced element as gone and as appeared", () => {
    const result = track({ 1: box("a") }, { 2: box("a") }, { 2: box("a") });
    expect(result).toMatchObject({ appeared: 1, disappeared: 1, settledFrame: 1 });
  });

  it("marks a surface that still changes in the last frame as not settled", () => {
    expect(track({ 1: box("a") }, { 1: box("a", 5) })).toMatchObject({ settledFrame: 1, settled: false });
  });

  it("refuses a result without a compared frame", () => {
    expect(() => track({ 1: box("a") })).toThrow("compared no frames");
  });
});

describe("countDescriptors", () => {
  it("orders by count and then by name, and bounds the list", () => {
    expect(countDescriptors(["b", "a", "c", "c"])).toEqual([
      { descriptor: "c", count: 2 }, { descriptor: "a", count: 1 }, { descriptor: "b", count: 1 },
    ]);
    expect(countDescriptors(Array.from({ length: MAX_DESCRIPTORS + 5 }, (_, index) => `d${index}`))).toHaveLength(MAX_DESCRIPTORS);
  });
});
