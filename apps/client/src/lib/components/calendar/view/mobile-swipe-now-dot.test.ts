import { describe, expect, it } from "vitest";
import { swipeNowDotPlacement, type SwipeNowDotInput } from "./mobile-swipe-now-dot";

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
