// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { revealInScroller, scrollRevealTop, type ScrollRevealMetrics } from "./scroll-reveal";

/** A container 400 pixels tall at the top of the window, scrolled to 200 in content 1000 pixels tall. */
function metrics(changes: Partial<ScrollRevealMetrics>): ScrollRevealMetrics {
  return {
    scrollTop: 200,
    scrollHeight: 1000,
    clientHeight: 400,
    viewTop: 0,
    viewBottom: 400,
    top: 100,
    bottom: 200,
    fades: { top: 24, bottom: 24 },
    ...changes,
  };
}

describe("scrollRevealTop", () => {
  it("stays put when the content is visible clear of the fades", () => {
    expect(scrollRevealTop(metrics({}))).toBe(200);
    expect(scrollRevealTop(metrics({ top: 24, bottom: 376 }))).toBe(200);
  });

  it("scrolls only as far as the content needs to clear a fade", () => {
    expect(scrollRevealTop(metrics({ top: 340, bottom: 440 }))).toBe(264);
    expect(scrollRevealTop(metrics({ top: 10, bottom: 60 }))).toBe(186);
  });

  it("stops at both ends of the content", () => {
    expect(scrollRevealTop(metrics({ scrollTop: 590, top: 300, bottom: 400 }))).toBe(600);
    expect(scrollRevealTop(metrics({ scrollTop: 10, top: 5, bottom: 50 }))).toBe(0);
  });

  it("keeps the top visible when the content is taller than the view", () => {
    expect(scrollRevealTop(metrics({ top: 300, bottom: 900 }))).toBe(476);
  });

  it("clears a soft keyboard over the container", () => {
    expect(scrollRevealTop(metrics({ viewBottom: 150, fades: { top: 24, bottom: 0 } }))).toBe(250);
  });
});

describe("revealInScroller", () => {
  let scroller: HTMLElement;
  let item: HTMLElement;

  /** A container 400 pixels tall whose last item ends 100 pixels below it. */
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
    scroller = document.createElement("div");
    item = scroller.appendChild(document.createElement("div"));
    Object.defineProperties(scroller, { scrollHeight: { value: 1000 }, clientHeight: { value: 400 } });
    scroller.getBoundingClientRect = () => new DOMRect(0, 0, 300, 400);
    item.getBoundingClientRect = () => new DOMRect(0, 450 - scroller.scrollTop, 300, 50);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  const arrival = () => {
    revealInScroller(scroller, item, item, { visibleBottom: 400, instant: true });
    const top = scroller.scrollTop;
    scroller.scrollTop = 0;
    return top;
  };

  it("moves over several frames until it arrives", () => {
    const top = arrival();
    expect(top).toBeGreaterThanOrEqual(100);

    revealInScroller(scroller, item, item, { visibleBottom: 400 });
    expect(scroller.scrollTop).toBe(0);
    vi.advanceTimersByTime(100);
    expect(scroller.scrollTop).toBeGreaterThan(0);
    expect(scroller.scrollTop).toBeLessThan(top);
    vi.advanceTimersByTime(400);
    expect(scroller.scrollTop).toBe(top);
  });

  it("stops where it is when the person scrolls", () => {
    revealInScroller(scroller, item, item, { visibleBottom: 400 });
    vi.advanceTimersByTime(100);
    scroller.dispatchEvent(new Event("wheel"));
    scroller.scrollTop = 20;
    vi.advanceTimersByTime(400);
    expect(scroller.scrollTop).toBe(20);
  });

  it("jumps when the person prefers less motion", () => {
    const top = arrival();
    vi.stubGlobal("matchMedia", () => ({ matches: true }));
    revealInScroller(scroller, item, item, { visibleBottom: 400 });
    expect(scroller.scrollTop).toBe(top);
  });
});
