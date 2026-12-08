import { describe, expect, it } from "vitest";
import {
  cubicBezierProgress,
  swipeNowDotPlacement,
  swipeNowDotSettleFrames,
  type SwipeNowDotInput,
} from "./mobile-swipe-now-dot";

/** A 300 px day column resting beside a 50 px gutter, with a 10 px dot on a 2.5 px line. */
function input(overrides: Partial<SwipeNowDotInput> = {}): SwipeNowDotInput {
  return {
    columnLeft: 50,
    columnRight: 350,
    lineY: 400,
    areaLeft: 50,
    areaRight: 350,
    viewTop: 100,
    viewBottom: 800,
    dotSize: 10,
    lineThickness: 2.5,
    ...overrides,
  };
}

describe("swipeNowDotPlacement", () => {
  it("keeps the dot whole on the column edge while the column rests", () => {
    expect(swipeNowDotPlacement(input())).toEqual({ x: 50, y: 400, scale: 1 });
  });

  it("follows the column edge, whole, while the column moves away from the gutter", () => {
    expect(swipeNowDotPlacement(input({ columnLeft: 170, columnRight: 470 }))).toEqual({ x: 170, y: 400, scale: 1 });
  });

  it("stays on the gutter edge and shrinks as the column slides under the gutter", () => {
    const half = swipeNowDotPlacement(input({ columnLeft: -100, columnRight: 200 }));
    expect(half?.x).toBe(50);
    expect(half?.scale).toBeCloseTo(0.25 + 0.75 * 0.5);
  });

  it("reaches the line's thickness as the column disappears under the gutter", () => {
    const placement = swipeNowDotPlacement(input({ columnLeft: -249, columnRight: 51 }));
    expect(placement?.scale).toBeCloseTo(0.25 + 0.75 / 300);
    expect(swipeNowDotPlacement(input({ columnLeft: -250, columnRight: 50 }))).toBeNull();
  });

  it("keeps the dot whole while the column leaves past the far edge", () => {
    expect(swipeNowDotPlacement(input({ columnLeft: 300, columnRight: 600 }))?.scale).toBe(1);
    expect(swipeNowDotPlacement(input({ columnLeft: 350, columnRight: 650 }))).toBeNull();
  });

  it("hides the dot when the line is scrolled out of view", () => {
    expect(swipeNowDotPlacement(input({ lineY: 90 }))).toBeNull();
    expect(swipeNowDotPlacement(input({ lineY: 810 }))).toBeNull();
  });

  it("never grows the dot when the line is thicker than the dot", () => {
    expect(swipeNowDotPlacement(input({ columnLeft: -100, columnRight: 200, lineThickness: 20 }))?.scale).toBe(1);
  });
});

describe("cubicBezierProgress", () => {
  it("starts at zero, ends at one, and clamps outside the duration", () => {
    const points = [0.25, 0.6, 0.3, 1] as const;
    expect(cubicBezierProgress(points, 0)).toBe(0);
    expect(cubicBezierProgress(points, 1)).toBe(1);
    expect(cubicBezierProgress(points, -0.5)).toBe(0);
    expect(cubicBezierProgress(points, 2)).toBe(1);
  });

  it("follows a straight line for linear control points", () => {
    expect(cubicBezierProgress([0, 0, 1, 1], 0.3)).toBeCloseTo(0.3, 5);
  });

  it("runs ahead of time on a decelerating curve", () => {
    const points = [0.25, 0.6, 0.3, 1] as const;
    expect(cubicBezierProgress(points, 0.5)).toBeGreaterThan(0.5);
    expect(cubicBezierProgress(points, 0.25)).toBeLessThan(cubicBezierProgress(points, 0.5));
  });
});

describe("swipeNowDotSettleFrames", () => {
  const linear = [0, 0, 1, 1] as const;
  const roundedX = (x: number | undefined): number | undefined => (x === undefined ? x : Math.round(x * 1000) / 1000);

  it("moves the dot from where it is now to where the column comes to rest", () => {
    const frames = swipeNowDotSettleFrames(input(), { fromOffset: 0, toOffset: 120, duration: 200 }, linear, 0, 4);
    expect(frames.map((frame) => frame.offset)).toEqual([0, 0.25, 0.5, 0.75, 1]);
    expect(frames.map((frame) => roundedX(frame.placement?.x))).toEqual([50, 80, 110, 140, 170]);
  });

  it("covers only the remaining glide when measured partway through it", () => {
    const now = input({ columnLeft: 110, columnRight: 410 });
    const frames = swipeNowDotSettleFrames(now, { fromOffset: 0, toOffset: 120, duration: 200 }, linear, 100, 2);
    expect(frames.map((frame) => roundedX(frame.placement?.x))).toEqual([110, 140, 170]);
  });

  it("hides the dot once the column leaves the day area and shrinks it under the gutter", () => {
    const frames = swipeNowDotSettleFrames(input(), { fromOffset: 0, toOffset: -300, duration: 200 }, linear, 0, 2);
    expect(frames[1].placement?.x).toBe(50);
    expect(frames[1].placement?.scale).toBeCloseTo(0.25 + 0.75 * 0.5);
    expect(frames[2].placement).toBeNull();
  });

  it("brings in a column that starts out of sight", () => {
    const now = input({ columnLeft: 350, columnRight: 650 });
    const frames = swipeNowDotSettleFrames(now, { fromOffset: 0, toOffset: -300, duration: 200 }, linear, 0, 2);
    expect(frames[0].placement).toBeNull();
    expect(frames[2].placement).toEqual({ x: 50, y: 400, scale: 1 });
  });

  it("places the dot at rest when the glide has no length", () => {
    const frames = swipeNowDotSettleFrames(input(), { fromOffset: 0, toOffset: 120, duration: 0 }, linear, 0, 2);
    expect(frames.every((frame) => frame.placement?.x === 50)).toBe(true);
  });
});
