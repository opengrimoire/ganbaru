import { describe, expect, it } from "vitest";
import {
  CALENDAR_ZOOM_HOUR_HEIGHTS,
  PINCH_MIN_SPAN_PX,
  minuteAtViewportPoint,
  pinchHourHeight,
  pinchSettleLevelIndex,
  pinchSpan,
  scrollTopKeepingMinuteAt,
} from "./pinch-zoom";

const levels = CALENDAR_ZOOM_HOUR_HEIGHTS;
const min = levels[0];
const max = levels[levels.length - 1];

describe("pinchSpan", () => {
  it("measures the vertical distance between the fingers", () => {
    expect(pinchSpan(100, 300)).toBe(200);
    expect(pinchSpan(300, 100)).toBe(200);
  });

  it("never drops below the minimum, so side-by-side fingers do not zoom wildly", () => {
    expect(pinchSpan(200, 205)).toBe(PINCH_MIN_SPAN_PX);
  });
});

describe("pinchHourHeight", () => {
  it("scales the starting height with the finger distance", () => {
    expect(pinchHourHeight(50, 100, 200)).toBe(100);
    expect(pinchHourHeight(50, 200, 100)).toBe(25);
  });

  it("resists past the last level without stopping dead", () => {
    const beyond = pinchHourHeight(max, 100, 200);
    expect(beyond).toBeGreaterThan(max);
    expect(beyond).toBeLessThan(max * 2);
    expect(pinchHourHeight(max, 100, 300)).toBeGreaterThan(beyond);
  });

  it("resists below the first level without stopping dead", () => {
    const beyond = pinchHourHeight(min, 200, 100);
    expect(beyond).toBeLessThan(min);
    expect(beyond).toBeGreaterThan(min / 2);
  });

  it("is continuous at the edges", () => {
    expect(pinchHourHeight(max, 100, 100.0001)).toBeCloseTo(max, 2);
    expect(pinchHourHeight(min, 100, 99.9999)).toBeCloseTo(min, 2);
  });
});

describe("pinchSettleLevelIndex", () => {
  it("settles a resting pinch on the nearest level by ratio", () => {
    expect(levels[pinchSettleLevelIndex(50, 0)]).toBe(50);
    // 61 is nearer 62.5 than 50 by ratio; 55 is nearer 50.
    expect(levels[pinchSettleLevelIndex(61, 0)]).toBe(62.5);
    expect(levels[pinchSettleLevelIndex(55, 0)]).toBe(50);
  });

  it("carries a moving pinch toward the level it was heading to", () => {
    expect(levels[pinchSettleLevelIndex(53, 0.002)]).toBe(62.5);
    expect(levels[pinchSettleLevelIndex(53, 0.05)]).toBe(62.5);
    expect(levels[pinchSettleLevelIndex(60, -0.003)]).toBe(50);
  });

  it("settles a pinch past either edge on that edge", () => {
    expect(pinchSettleLevelIndex(max * 1.3, 0.01)).toBe(levels.length - 1);
    expect(pinchSettleLevelIndex(min * 0.7, -0.01)).toBe(0);
  });
});

describe("pinch scroll anchoring", () => {
  const frame = { hoursTop: 40, viewportHeight: 600 };

  it("reads the time under a point and puts it back after the hours grow", () => {
    const minute = minuteAtViewportPoint(500, 300, 50, frame);
    expect(minute).toBe(912);
    const scrollTop = scrollTopKeepingMinuteAt(minute, 300, 100, frame);
    expect(minuteAtViewportPoint(scrollTop, 300, 100, frame)).toBeCloseTo(minute);
  });

  it("follows the point as the fingers move", () => {
    const at200 = scrollTopKeepingMinuteAt(600, 200, 50, frame);
    const at300 = scrollTopKeepingMinuteAt(600, 300, 50, frame);
    expect(at200 - at300).toBe(100);
  });

  it("stays within the scrollable range", () => {
    expect(scrollTopKeepingMinuteAt(10, 300, 50, frame)).toBe(0);
    expect(scrollTopKeepingMinuteAt(1430, 0, 50, frame)).toBe(40 + 24 * 50 - 600);
    expect(scrollTopKeepingMinuteAt(600, 0, 20, { hoursTop: 0, viewportHeight: 600 })).toBe(0);
  });
});
