// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { ComposerMotion, composerTextOffset, type ComposerRest } from "./composer-motion";

const row: ComposerRest = { height: 54, textLeft: 57, textTop: 38 };
const full: ComposerRest = { height: 94, textLeft: 21, textTop: 77 };

afterEach(() => vi.unstubAllGlobals());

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
  const animations: { playState: string; cancel: ReturnType<typeof vi.fn> }[] = [];
  const animate = vi.fn(() => {
    const animation = { playState: "running", cancel: vi.fn() };
    animations.push(animation);
    return animation as unknown as Animation;
  });
  box.animate = animate;
  text.animate = animate;
  box.getBoundingClientRect = () => new DOMRect(8, 600 - rest.height, 344, rest.height);
  text.getBoundingClientRect = () => new DOMRect(8 + rest.textLeft, 600 - rest.textTop, 200, 21);
  return {
    motion: new ComposerMotion(box, text),
    animate,
    animations,
    resize(next: ComposerRest) { rest = next; },
    observe: () => observed(),
  };
}

describe("composerTextOffset", () => {
  it("starts the text where it was, measured from the bottom edge that stays in place", () => {
    expect(composerTextOffset(row, full)).toBe("36px 39px");
    expect(composerTextOffset(full, row)).toBe("-36px -39px");
  });
});

describe("ComposerMotion", () => {
  it("grows the surface and carries the text from the last resting layout", () => {
    const composer = composerAt(row);
    composer.observe();
    composer.resize(full);
    composer.motion.play();
    expect(composer.animate.mock.calls).toEqual([
      [{ height: ["54px", "94px"] }, expect.objectContaining({ pseudoElement: "::before" })],
      [{ translate: ["36px 39px", "0px 0px"] }, expect.any(Object)],
    ]);
  });

  it("does not move before it knows a resting layout or when the height stays the same", () => {
    const composer = composerAt(row);
    composer.motion.play();
    composer.observe();
    composer.motion.play();
    expect(composer.animate).not.toHaveBeenCalled();
  });

  it("replaces a motion that is still running", () => {
    const composer = composerAt(row);
    composer.observe();
    composer.resize(full);
    composer.motion.play();
    composer.resize(row);
    composer.motion.play();
    expect(composer.animations.slice(0, 2).every(({ cancel }) => cancel.mock.calls.length === 1)).toBe(true);
    expect(composer.animate).toHaveBeenLastCalledWith({ translate: ["-36px -39px", "0px 0px"] }, expect.any(Object));
  });
});
