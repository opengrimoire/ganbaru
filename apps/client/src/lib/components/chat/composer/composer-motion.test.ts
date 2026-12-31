// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { ComposerMotion, composerTextPath, type ComposerRest } from "./composer-motion";

const row: ComposerRest = { height: 54, textLeft: 57, textTop: 38 };
const full: ComposerRest = { height: 94, textLeft: 21, textTop: 77 };

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

/** Return the horizontal and vertical offsets of a path, in CSS pixels. */
function offsets(path: readonly string[]): { x: number; y: number }[] {
  return path.map((point) => {
    const [x = Number.NaN, y = Number.NaN] = point.split(" ").map(Number.parseFloat);
    return { x, y };
  });
}

/** A composer box on a page whose bottom edge is at 600, with the observer callback in the hands of the test. */
function composerAt(start: ComposerRest) {
  let rest = start;
  let observed: () => void = () => undefined;
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback: () => void) { observed = callback; }
    observe(): void {}
    disconnect(): void {}
  });
  const box = document.createElement("section");
  const text = document.createElement("div");
  const surface = document.createElement("div");
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => frames.push(callback));
  vi.stubGlobal("cancelAnimationFrame", () => { frames.length = 0; });
  const animations: { playState: string; cancel: ReturnType<typeof vi.fn> }[] = [];
  const animate = () => vi.fn(() => {
    const animation = {
      playState: "running",
      play() { animation.playState = "running"; },
      pause() { animation.playState = "paused"; },
      cancel: vi.fn(() => { animation.playState = "idle"; }),
    };
    animations.push(animation);
    return animation as unknown as Animation;
  });
  const animateSurface = animate();
  const animateText = animate();
  surface.animate = animateSurface;
  text.animate = animateText;
  box.getBoundingClientRect = () => new DOMRect(8, 600 - rest.height, 344, rest.height);
  // The text element spans the box in both layouts, and only its padding moves the text.
  const placeText = () => { text.style.padding = `10px 0 0 ${rest.textLeft}px`; };
  placeText();
  document.body.append(text);
  text.getBoundingClientRect = () => new DOMRect(8, 590 - rest.textTop, 344, 31);
  return {
    motion: new ComposerMotion(box, text, surface),
    surface,
    animateSurface,
    animateText,
    animations,
    onStart: vi.fn(),
    /** Run the callbacks of the next frame. */
    paint() { for (const callback of frames.splice(0)) callback(0); },
    resize(next: ComposerRest) { rest = next; placeText(); },
    observe: () => observed(),
  };
}

describe("composerTextPath", () => {
  it("starts where the text was, measured from the bottom edge that stays in place, and ends at its new place", () => {
    expect(offsets(composerTextPath(row, full)).at(0)).toEqual({ x: 36, y: 39 });
    expect(offsets(composerTextPath(row, full)).at(-1)).toEqual({ x: 0, y: 0 });
    expect(offsets(composerTextPath(full, row)).at(0)).toEqual({ x: -36, y: -39 });
    expect(offsets(composerTextPath(full, row)).at(-1)).toEqual({ x: 0, y: 0 });
  });

  it("leaves the row away from the first control before it turns up and back over it", () => {
    const path = offsets(composerTextPath(row, full));
    const widest = path.reduce((most, point) => (point.x > most.x ? point : most));
    expect(widest.x - 36).toBeGreaterThan(10);
    // Most of the climb is still ahead at the widest point, so the curve goes around the control and not across it.
    expect(widest.y).toBeGreaterThan(39 * 0.7);
    expect(path.every((point, index) => index === 0 || point.y < (path[index - 1]?.y ?? 0))).toBe(true);
  });

  it("returns to the row over the same curve", () => {
    const opening = offsets(composerTextPath(row, full)).map(({ x, y }) => ({ x: x + full.textLeft, y: full.textTop - y }));
    const closing = offsets(composerTextPath(full, row)).map(({ x, y }) => ({ x: x + row.textLeft, y: row.textTop - y }));
    closing.reverse().forEach((point, index) => {
      expect(point.x).toBeCloseTo(opening[index]?.x ?? Number.NaN, 1);
      expect(point.y).toBeCloseTo(opening[index]?.y ?? Number.NaN, 1);
    });
  });
});

describe("ComposerMotion", () => {
  it("raises the surface and carries the text from the last resting layout in the same time", () => {
    const composer = composerAt(row);
    composer.observe();
    composer.resize(full);
    composer.motion.play(composer.onStart);
    expect(composer.animateSurface).toHaveBeenCalledWith({ translate: ["0px 40px", "0px 0px"] }, expect.any(Object));
    expect(composer.animateText).toHaveBeenCalledWith({ translate: composerTextPath(row, full) }, expect.any(Object));
    const timings = [composer.animateSurface, composer.animateText].map((animate) => (animate.mock.calls[0] as unknown[])[1]);
    expect(timings[0]).toEqual(timings[1]);
    expect(composer.surface.style.getPropertyValue("--composer-surface-reach")).toBe("0px");
  });

  it("extends the surface downwards while it sinks to the row, so no gap opens under it", () => {
    const composer = composerAt(full);
    composer.observe();
    composer.resize(row);
    composer.motion.play(composer.onStart);
    expect(composer.animateSurface).toHaveBeenCalledWith({ translate: ["0px -40px", "0px 0px"] }, expect.any(Object));
    expect(composer.surface.style.getPropertyValue("--composer-surface-reach")).toBe("40px");
  });

  it("does not move before it knows a resting layout or when the height stays the same", () => {
    const composer = composerAt(row);
    composer.motion.play(composer.onStart);
    composer.observe();
    composer.motion.play(composer.onStart);
    expect(composer.animateSurface).not.toHaveBeenCalled();
    expect(composer.animateText).not.toHaveBeenCalled();
    expect(composer.onStart).toHaveBeenCalledTimes(2);
  });

  it("holds the old layout until the page has painted the new one, then starts everything together", () => {
    const composer = composerAt(row);
    composer.observe();
    composer.resize(full);
    composer.motion.play(composer.onStart);
    composer.paint();
    expect(composer.animations.map(({ playState }) => playState)).toEqual(["paused", "paused"]);
    expect(composer.onStart).not.toHaveBeenCalled();
    composer.paint();
    expect(composer.animations.map(({ playState }) => playState)).toEqual(["running", "running"]);
    expect(composer.onStart).toHaveBeenCalledOnce();
  });

  it("replaces a motion that is still running", () => {
    const composer = composerAt(row);
    composer.observe();
    composer.resize(full);
    composer.motion.play(composer.onStart);
    composer.resize(row);
    composer.motion.play(composer.onStart);
    expect(composer.animations.slice(0, 2).every(({ cancel }) => cancel.mock.calls.length === 1)).toBe(true);
    expect(composer.animateText).toHaveBeenLastCalledWith({ translate: composerTextPath(full, row) }, expect.any(Object));
    composer.paint();
    composer.paint();
    expect(composer.onStart).toHaveBeenCalledOnce();
  });
});
