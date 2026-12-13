import { describe, expect, it } from "vitest";
import { scrollRevealTop, type ScrollRevealMetrics } from "./scroll-reveal";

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
