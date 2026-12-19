import { describe, expect, it } from "vitest";
import { cubicBezierProgress } from "./cubic-bezier";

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
