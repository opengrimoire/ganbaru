// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TabStripResize, heldTabWidth } from "./tab-strip-resize";

const TIMING = { duration: 200, easing: "linear" };
const GAP = 4;
const STRIP_LEFT = 50;

interface Played {
  element: Element;
  from: Keyframe;
  to: Keyframe;
  cancel: ReturnType<typeof vi.fn>;
  finish: () => void;
}

let played: Played[] = [];
let widths: Record<string, number> = {};
/** Where the strip ends when its tabs do not reach it, or null at the last tab. */
let strayEnd: number | null = null;
let strip: HTMLDivElement;

function draw(...keys: string[]): void {
  for (const element of [...strip.querySelectorAll<HTMLElement>("[data-strip-key]")]) {
    if (!keys.includes(element.dataset.stripKey ?? "")) element.remove();
  }
  for (const key of keys) {
    if (elementOf(key)) continue;
    const element = document.createElement("div");
    element.dataset.stripKey = key;
    element.textContent = key;
    strip.append(element);
  }
}

function elementOf(key: string): HTMLElement | null {
  return strip.querySelector<HTMLElement>(`[data-strip-key="${key}"]`);
}

/** Change the strip to `keys` at `next` widths, as the component does around a change. */
function change(resize: TabStripResize, next: Record<string, number>): void {
  const keys = Object.keys(next);
  resize.capture(strip);
  draw(...keys);
  resize.pause();
  widths = next;
  const shown = keys.map((key) => ({ key, element: elementOf(key) as HTMLElement }));
  played = [];
  resize.play(shown, GAP, TIMING);
}

function motionOf(key: string): Played | undefined {
  return played.find(({ element }) => element === elementOf(key));
}

function widthsOf(key: string): [unknown, unknown] {
  const motion = motionOf(key);
  return [motion?.from.width, motion?.to.width];
}

function marginsOf(key: string): [unknown, unknown] {
  const motion = motionOf(key);
  return [motion?.from.marginLeft, motion?.to.marginLeft];
}

beforeEach(() => {
  strip = document.createElement("div");
  document.body.append(strip);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const keys = [...strip.querySelectorAll<HTMLElement>("[data-strip-key]")].map(({ dataset }) => dataset.stripKey ?? "");
    const endOf = (count: number): number => keys.slice(0, count).reduce((end, key) => end + widths[key] + GAP, 0);
    if (this === strip) return new DOMRect(STRIP_LEFT, 0, strayEnd ?? endOf(keys.length) - GAP, 28);
    const key = (this as HTMLElement).dataset.stripKey ?? "";
    return new DOMRect(STRIP_LEFT + endOf(keys.indexOf(key)), 0, widths[key], 28);
  });
  Object.assign(Element.prototype, {
    animate(this: Element, [from, to]: Keyframe[]) {
      let finish = (): void => undefined;
      let fail = (): void => undefined;
      const finished = new Promise<void>((resolve, reject) => {
        finish = resolve;
        fail = () => reject(new Error("cancelled"));
      });
      finished.catch(() => undefined);
      const cancel = vi.fn(fail);
      played.push({ element: this, from, to, cancel, finish });
      return { finished, cancel };
    },
  });
  strayEnd = null;
  widths = { a: 100, b: 100, c: 100 };
  draw("a", "b", "c");
});

afterEach(() => {
  strip.remove();
  vi.restoreAllMocks();
});

describe("tab strip resizing", () => {
  it("grows an opened tab from nothing while the others shrink to make room", () => {
    change(new TabStripResize(), { a: 74, b: 74, c: 74, d: 74 });
    expect(widthsOf("a")).toEqual(["100px", "74px"]);
    expect(widthsOf("d")).toEqual(["0px", "74px"]);
  });

  it("opens the gap before a new tab, never past the end of the strip", () => {
    change(new TabStripResize(), { a: 74, b: 74, c: 74, d: 74 });
    expect(marginsOf("d")).toEqual(["-4px", "0px"]);
    expect(motionOf("d")?.from.marginRight).toBe("0px");
  });

  it("removes a closed tab at once and moves the others from where they were", () => {
    change(new TabStripResize(), { a: 152, c: 152 });
    expect(strip.children).toHaveLength(2);
    expect(widthsOf("c")).toEqual(["100px", "152px"]);
    expect(marginsOf("a")).toEqual(["0px", "0px"]);
    expect(marginsOf("c")).toEqual(["104px", "0px"]);
  });

  it("keeps the room of closed tabs at either end of the strip, then takes it back", () => {
    change(new TabStripResize(), { b: 200 });
    expect(marginsOf("b")).toEqual(["104px", "0px"]);
    expect([motionOf("b")?.from.marginRight, motionOf("b")?.to.marginRight]).toEqual(["104px", "0px"]);
  });

  it("plays changes captured in a row as one, from what was first drawn", () => {
    const resize = new TabStripResize();
    resize.capture(strip);
    draw("a", "b", "c", "d");
    widths = { a: 74, b: 74, c: 74, d: 74 };
    change(resize, { a: 74, b: 74, c: 74, e: 74 });
    expect(widthsOf("a")).toEqual(["100px", "74px"]);
    expect(widthsOf("e")).toEqual(["0px", "74px"]);
  });

  it("goes on from what is drawn when the strip changes again midway", () => {
    const resize = new TabStripResize();
    change(resize, { a: 74, b: 74, c: 74, d: 74 });
    const first = played;
    widths = { a: 90, b: 90, c: 90, d: 30 };
    strayEnd = 320;
    change(resize, { a: 100, b: 100, c: 100 });
    expect(first.every(({ cancel }) => cancel.mock.calls.length === 1)).toBe(true);
    expect(widthsOf("a")).toEqual(["90px", "100px"]);
    expect(motionOf("c")?.from.marginRight).toBe("42px");
  });

  it("eases only widths when tabs change order", () => {
    const resize = new TabStripResize();
    resize.capture(strip);
    strip.prepend(elementOf("c") as HTMLElement);
    change(resize, { c: 28, a: 100, b: 100 });
    expect(widthsOf("c")).toEqual(["100px", "28px"]);
    expect(marginsOf("c")).toEqual(["0px", "0px"]);
    expect(marginsOf("a")).toEqual(["0px", "0px"]);
  });

  it("plays nothing when nothing moves or no drawn tab stays", () => {
    const resize = new TabStripResize();
    change(resize, { a: 100, b: 100, c: 100 });
    expect(played).toEqual([]);
    change(resize, { x: 100, y: 100 });
    expect(played).toEqual([]);
  });
});

describe("held tab width", () => {
  it("keeps the width when another tab follows the closed one", () => {
    expect(heldTabWidth({ width: 80, gap: 4, closesLast: false, remaining: 5 })).toBe(80);
  });

  it("keeps the end of the strip in place when the last tab closes", () => {
    const width = heldTabWidth({ width: 80, gap: 4, closesLast: true, remaining: 4 });
    expect(width).toBe(101);
    expect(4 * 101 + 3 * 4).toBe(5 * 80 + 4 * 4);
  });

  it("holds nothing when no flexible tab remains", () => {
    expect(heldTabWidth({ width: 80, gap: 4, closesLast: true, remaining: 0 })).toBeNull();
  });
});
