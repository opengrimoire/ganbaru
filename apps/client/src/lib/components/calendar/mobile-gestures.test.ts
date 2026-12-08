import { describe, expect, it } from "vitest";
import {
  calendarSwipeAxis,
  calendarSwipeDirection,
  calendarSwipeRelease,
  calendarSwipeSettleDuration,
} from "./mobile-gestures";

describe("mobile calendar gestures", () => {
  it("reserves dominant horizontal movement for view navigation", () => {
    expect(calendarSwipeAxis(30, 8)).toBe("horizontal");
    expect(calendarSwipeAxis(8, 30)).toBe("vertical");
    expect(calendarSwipeAxis(20, 14)).toBe("vertical");
    expect(calendarSwipeAxis(4, 2)).toBeNull();
  });

  it("maps finger direction to the period it reveals", () => {
    expect(calendarSwipeDirection(-12)).toBe("forward");
    expect(calendarSwipeDirection(12)).toBe("back");
    expect(calendarSwipeDirection(0)).toBeNull();
  });

  it("keeps the period that fills most of the view after a slow release", () => {
    expect(calendarSwipeRelease({ deltaX: -190, velocityX: -0.05, viewportWidth: 360 })).toBe("forward");
    expect(calendarSwipeRelease({ deltaX: 200, velocityX: 0, viewportWidth: 360 })).toBe("back");
    expect(calendarSwipeRelease({ deltaX: -170, velocityX: -0.1, viewportWidth: 360 })).toBeNull();
    expect(calendarSwipeRelease({ deltaX: 0, velocityX: 0, viewportWidth: 360 })).toBeNull();
  });

  it("turns the page on a fling toward the drag and returns on a fling against it", () => {
    expect(calendarSwipeRelease({ deltaX: -70, velocityX: -0.9, viewportWidth: 360 })).toBe("forward");
    expect(calendarSwipeRelease({ deltaX: 60, velocityX: 0.8, viewportWidth: 360 })).toBe("back");
    expect(calendarSwipeRelease({ deltaX: -250, velocityX: 0.9, viewportWidth: 360 })).toBeNull();
    expect(calendarSwipeRelease({ deltaX: -40, velocityX: -1.2, viewportWidth: 360 })).toBeNull();
    expect(calendarSwipeRelease({ deltaX: -80, velocityX: -0.5, viewportWidth: 360 })).toBeNull();
  });

  it("glides longer over a longer way and keeps a fast release from slowing down", () => {
    const short = calendarSwipeSettleDuration({ fromOffset: -340, toOffset: -360, velocityX: 0, viewportWidth: 360 });
    const long = calendarSwipeSettleDuration({ fromOffset: -20, toOffset: -360, velocityX: 0, viewportWidth: 360 });
    const flung = calendarSwipeSettleDuration({ fromOffset: -60, toOffset: -360, velocityX: -2, viewportWidth: 360 });
    expect(short).toBeGreaterThanOrEqual(180);
    expect(long).toBeLessThanOrEqual(340);
    expect(long).toBeGreaterThan(short);
    expect(flung).toBeLessThan(long);
    expect(flung).toBeGreaterThanOrEqual(180);
    expect(calendarSwipeSettleDuration({ fromOffset: 0, toOffset: 0, velocityX: 0, viewportWidth: 360 })).toBe(0);
  });
});
