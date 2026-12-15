// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { drawnNowMinute, NOW_LINE_TICK_MS, startNowLineClock } from "./now-line-clock";

describe("drawnNowMinute", () => {
  it("floors the time to the last whole pixel of the timeline", () => {
    const now = new Date(2026, 11, 14, 10, 30, 59);
    // 60 pixels per hour draws one pixel per minute, so the seconds never move the line.
    expect(drawnNowMinute(now, 60)).toBe(630);
    // 120 pixels per hour draws a pixel every half minute.
    expect(drawnNowMinute(now, 120)).toBe(630.5);
  });

  it("returns the same minute for every sample inside one drawn pixel", () => {
    const first = drawnNowMinute(new Date(2026, 11, 14, 10, 30, 1), 60);
    const last = drawnNowMinute(new Date(2026, 11, 14, 10, 30, 59, 999), 60);
    expect(last).toBe(first);
    expect(drawnNowMinute(new Date(2026, 11, 14, 10, 31, 0), 60)).toBe(first + 1);
  });

  it("never runs ahead of the clock", () => {
    for (const hourHeight of [24, 48, 60, 90, 160, 320]) {
      const now = new Date(2026, 11, 14, 23, 59, 59, 999);
      const exact = 23 * 60 + 59 + 59.999 / 60;
      const drawn = drawnNowMinute(now, hourHeight);
      expect(drawn).toBeLessThanOrEqual(exact);
      expect(exact - drawn).toBeLessThan(60 / hourHeight);
    }
  });

  it("falls back to the exact minute for an unusable hour height", () => {
    const now = new Date(2026, 11, 14, 0, 0, 30);
    expect(drawnNowMinute(now, 0)).toBe(0.5);
    expect(drawnNowMinute(now, Number.NaN)).toBe(0.5);
  });
});

describe("startNowLineClock", () => {
  let hidden = false;
  let observed: ((entries: { isIntersecting: boolean }[]) => void) | null = null;

  beforeEach(() => {
    vi.useFakeTimers();
    hidden = false;
    Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
    vi.stubGlobal("IntersectionObserver", class {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        observed = callback;
      }
      observe(): void {}
      disconnect(): void {
        observed = null;
      }
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    Reflect.deleteProperty(document, "hidden");
    observed = null;
  });

  function setHidden(next: boolean): void {
    hidden = next;
    document.dispatchEvent(new Event("visibilitychange"));
  }

  it("samples at once and then once per tick", () => {
    const sample = vi.fn();
    const stop = startNowLineClock({ element: document.createElement("div"), sample });
    expect(sample).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(NOW_LINE_TICK_MS * 3);
    expect(sample).toHaveBeenCalledTimes(4);
    stop();
  });

  it("does not tick while the document is hidden and samples once on return", () => {
    const sample = vi.fn();
    const stop = startNowLineClock({ element: document.createElement("div"), sample });
    setHidden(true);
    sample.mockClear();
    vi.advanceTimersByTime(NOW_LINE_TICK_MS * 60);
    expect(sample).not.toHaveBeenCalled();
    setHidden(false);
    expect(sample).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(NOW_LINE_TICK_MS);
    expect(sample).toHaveBeenCalledTimes(2);
    stop();
  });

  it("does not tick while the timeline is off screen and samples once when it returns", () => {
    const sample = vi.fn();
    const stop = startNowLineClock({ element: document.createElement("div"), sample });
    observed?.([{ isIntersecting: false }]);
    sample.mockClear();
    vi.advanceTimersByTime(NOW_LINE_TICK_MS * 60);
    expect(sample).not.toHaveBeenCalled();
    // Becoming visible while the view stays off screen still does not tick.
    setHidden(true);
    setHidden(false);
    vi.advanceTimersByTime(NOW_LINE_TICK_MS * 5);
    expect(sample).not.toHaveBeenCalled();
    observed?.([{ isIntersecting: true }]);
    expect(sample).toHaveBeenCalledTimes(1);
    stop();
  });

  it("stops ticking and listening once stopped", () => {
    const sample = vi.fn();
    const stop = startNowLineClock({ element: document.createElement("div"), sample });
    stop();
    sample.mockClear();
    vi.advanceTimersByTime(NOW_LINE_TICK_MS * 10);
    setHidden(true);
    setHidden(false);
    expect(sample).not.toHaveBeenCalled();
    expect(observed).toBeNull();
  });
});
