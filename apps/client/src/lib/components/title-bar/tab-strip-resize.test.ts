// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TabStripResize, heldTabWidth } from "./tab-strip-resize";

const TIMING = { duration: 200, easing: "linear" };
const GAP = 4;

interface Played {
  element: Element;
  from: Keyframe;
  to: Keyframe;
  cancel: ReturnType<typeof vi.fn>;
  finish: () => void;
}

let played: Played[] = [];
let widths: Record<string, number> = {};
let strip: HTMLDivElement;

function draw(...keys: string[]): void {
  for (const element of [...strip.querySelectorAll<HTMLElement>("[data-strip-key]")]) {
    if (!keys.includes(element.dataset.stripKey ?? "")) element.remove();
  }
  for (const key of keys) {
    if (elementOf(key)) continue;
    const element = document.createElement("div");
    element.dataset.stripKey = key;
    element.dataset.stripKind = "tab";
    element.innerHTML = `<span id="name-${key}">${key}</span><button class="titlebar-tab-close"></button>`;
    strip.append(element);
  }
}

function elementOf(key: string): HTMLElement | null {
  return strip.querySelector<HTMLElement>(`[data-strip-key="${key}"]`);
}

/** Change the strip to `keys` at `next` widths, as the component does around a change. */
function change(resize: TabStripResize, next: Record<string, number>): void {
  const keys = Object.keys(next);
  resize.capture(strip, new Set(keys));
  draw(...keys);
  resize.pause();
  widths = next;
  const shown = keys.map((key) => ({ key, element: elementOf(key) as HTMLElement }));
  played = [];
  resize.play(strip, shown, GAP, TIMING);
}

function motionOf(element: Element | null): [unknown, unknown] | undefined {
  const motion = played.find((candidate) => candidate.element === element);
  return motion && [motion.from.width, motion.to.width];
}

beforeEach(() => {
  strip = document.createElement("div");
  document.body.append(strip);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return new DOMRect(0, 0, widths[(this as HTMLElement).dataset.stripKey ?? ""] ?? 0, 28);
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
    expect(motionOf(elementOf("a"))).toEqual(["100px", "74px"]);
    expect(motionOf(elementOf("d"))).toEqual(["0px", "74px"]);
    expect(played.find(({ element }) => element === elementOf("d"))?.from.marginRight).toBe("-4px");
  });

  it("shrinks an inert copy of a closed tab in its old slot, then removes it", async () => {
    const resize = new TabStripResize();
    change(resize, { a: 152, c: 152 });
    const copy = elementOf("a")?.nextElementSibling as HTMLElement;
    expect(copy.nextElementSibling).toBe(elementOf("c"));
    expect(copy.inert).toBe(true);
    expect(copy.textContent).toBe("b");
    expect(copy.querySelector("[id]")).toBeNull();
    expect(motionOf(copy)).toEqual(["100px", "0px"]);
    expect(motionOf(elementOf("c"))).toEqual(["100px", "152px"]);

    played.find(({ element }) => element === copy)?.finish();
    await vi.waitFor(() => expect(copy.isConnected).toBe(false));
    expect(resize.leaving).toEqual([]);
  });

  it("closes several tabs at the end of the strip in their order", () => {
    change(new TabStripResize(), { a: 200 });
    expect([...strip.children].map((element) => element.textContent)).toEqual(["a", "b", "c"]);
  });

  it("plays changes captured in a row as one, from what was first drawn", () => {
    const resize = new TabStripResize();
    resize.capture(strip, new Set(["a", "b", "c", "d"]));
    draw("a", "b", "c", "d");
    widths = { a: 74, b: 74, c: 74, d: 74 };
    change(resize, { a: 74, b: 74, c: 74, e: 74 });
    expect(motionOf(elementOf("a"))).toEqual(["100px", "74px"]);
    expect(motionOf(elementOf("e"))).toEqual(["0px", "74px"]);
  });

  it("goes on from the drawn widths when the strip changes again midway", () => {
    const resize = new TabStripResize();
    change(resize, { a: 74, b: 74, c: 74, d: 74 });
    const first = played;
    widths = { a: 90, b: 90, c: 90, d: 30 };
    change(resize, { a: 100, b: 100, c: 100 });
    expect(first.every(({ cancel }) => cancel.mock.calls.length === 1)).toBe(true);
    expect(motionOf(elementOf("a"))).toEqual(["90px", "100px"]);
    expect(motionOf(strip.lastElementChild)).toEqual(["30px", "0px"]);
  });

  it("plays nothing when no width changes or no drawn tab stays", () => {
    const resize = new TabStripResize();
    change(resize, { c: 100, a: 100, b: 100 });
    expect(played).toEqual([]);
    change(resize, { x: 100, y: 100 });
    expect(played).toEqual([]);
    expect(strip.children).toHaveLength(2);
  });

  it("removes the shrinking copies when stopped", () => {
    const resize = new TabStripResize();
    change(resize, { a: 100, b: 100 });
    expect(strip.children).toHaveLength(3);
    resize.stop();
    expect(strip.children).toHaveLength(2);
    expect(resize.leaving).toEqual([]);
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
