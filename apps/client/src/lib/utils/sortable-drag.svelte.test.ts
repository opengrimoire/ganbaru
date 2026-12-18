// @vitest-environment jsdom

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSortableDrag, type SortableAxis } from "./sortable-drag.svelte";
import { TOUCH_LONG_PRESS_MS } from "./touch-hold";

const ITEM_SIZE = 60;
const CROSS_SIZE = 40;
const SCROLLER_SIZE = 150;

let list: HTMLElement;
let commits: [string, number][];
let cleanups: (() => void)[];

/** Render one evenly spaced item per id along `axis`, each pressed directly, and return the drag. */
function mountList(ids: string[], axis: SortableAxis, onHoldRelease?: (id: string) => void, scroller?: HTMLElement) {
  const drag = createSortableDrag({
    getIds: () => ids,
    commit: (id, targetIndex) => {
      commits.push([id, targetIndex]);
    },
    touchHold: true,
    onHoldRelease,
    axis,
    scroller: scroller && (() => scroller),
  });
  for (const id of ids) {
    const item = document.createElement("button");
    item.dataset.testId = id;
    item.addEventListener("pointerdown", (event) => drag.pointerDown(event, id));
    list.append(item);
    cleanups.push($effect.root(() => {
      $effect(() => drag.item(id)(item) ?? undefined);
    }));
  }
  flushSync();
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this === scroller) return DOMRect.fromRect({ x: 0, y: 0, width: SCROLLER_SIZE, height: CROSS_SIZE });
    const index = [...list.children].indexOf(this);
    const start = (index < 0 ? 0 : index * ITEM_SIZE) - (scroller?.scrollLeft ?? 0);
    const size = index < 0 ? ITEM_SIZE * ids.length : ITEM_SIZE;
    return axis === "x"
      ? DOMRect.fromRect({ x: start, y: 0, width: size, height: CROSS_SIZE })
      : DOMRect.fromRect({ x: 0, y: start, width: CROSS_SIZE, height: size });
  });
  return drag;
}

function item(id: string): HTMLElement {
  const element = list.querySelector<HTMLElement>(`[data-test-id="${id}"]`);
  if (!element) throw new Error(`No item for ${id}`);
  return element;
}

function pointer(target: EventTarget, type: string, clientX: number, clientY: number, pointerType = "mouse"): void {
  target.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 1, pointerType, clientX, clientY }));
}

async function settle(): Promise<void> {
  await vi.advanceTimersByTimeAsync(200);
  flushSync();
}

beforeEach(() => {
  vi.useFakeTimers();
  list = document.createElement("div");
  document.body.append(list);
  commits = [];
  cleanups = [];
});

afterEach(() => {
  for (const cleanup of cleanups) cleanup();
  list.remove();
  vi.restoreAllMocks();
  vi.useRealTimers();
  document.documentElement.classList.remove("sortable-dragging");
});

describe("sortable drag along a row", () => {
  it("follows the pointer sideways, slides the passed items back, and commits the slot it lands in", async () => {
    mountList(["a", "b", "c", "d"], "x");

    pointer(item("a"), "pointerdown", 20, 20);
    pointer(window, "pointermove", 150, 20);
    flushSync();

    expect(item("a").dataset.sortablePhase).toBe("lifted");
    expect(item("a").style.translate).toBe("130px 0");
    expect(item("b").style.translate).toBe(`-${ITEM_SIZE}px 0`);
    expect(item("c").style.translate).toBe(`-${ITEM_SIZE}px 0`);
    expect(item("d").style.translate).toBe("");

    pointer(window, "pointerup", 150, 20);
    await settle();

    expect(commits).toEqual([["a", 2]]);
    expect(item("a").style.translate).toBe("");
  });

  it("ignores vertical movement in a row and lifts a touch only after a hold", async () => {
    mountList(["a", "b", "c"], "x");

    pointer(item("c"), "pointerdown", 140, 20, "touch");
    await vi.advanceTimersByTimeAsync(TOUCH_LONG_PRESS_MS);
    flushSync();
    expect(item("c").dataset.sortablePhase).toBe("lifted");

    pointer(window, "pointermove", 140, 400, "touch");
    flushSync();
    expect(item("c").style.translate).toBe("");

    pointer(window, "pointermove", 20, 400, "touch");
    pointer(window, "pointerup", 20, 400, "touch");
    await settle();

    expect(commits).toEqual([["c", 0]]);
  });

  it("moves a column vertically", async () => {
    mountList(["a", "b"], "y");

    pointer(item("a"), "pointerdown", 20, 20);
    pointer(window, "pointermove", 20, 90);
    flushSync();

    expect(item("a").style.translate).toBe("0 60px");
    pointer(window, "pointerup", 20, 90);
    await settle();

    expect(commits).toEqual([["a", 1]]);
  });
});

describe("sortable drag in a scrolling row", () => {
  it("scrolls the row while the finger holds an item at its edge, so the item reaches slots out of view", async () => {
    const scroller = document.createElement("div");
    mountList(["a", "b", "c", "d", "e"], "x", undefined, scroller);

    pointer(item("b"), "pointerdown", 110, 20, "touch");
    await vi.advanceTimersByTimeAsync(TOUCH_LONG_PRESS_MS + 100);
    expect(scroller.scrollLeft).toBe(0);

    pointer(window, "pointermove", 148, 20, "touch");
    await vi.advanceTimersByTimeAsync(400);
    expect(scroller.scrollLeft).toBeGreaterThan(ITEM_SIZE * 2);

    pointer(window, "pointerup", 148, 20, "touch");
    const released = scroller.scrollLeft;
    await settle();
    await vi.advanceTimersByTimeAsync(200);

    expect(scroller.scrollLeft).toBe(released);
    expect(commits).toEqual([["b", 4]]);
  });
});

describe("sortable drag touch hold release", () => {
  it("hands a still hold back as a release instead of a drop, while a moving hold still drags", async () => {
    const released: string[] = [];
    mountList(["a", "b", "c"], "y", (id) => released.push(id));

    pointer(item("b"), "pointerdown", 20, 80, "touch");
    await vi.advanceTimersByTimeAsync(TOUCH_LONG_PRESS_MS);
    pointer(window, "pointermove", 22, 84, "touch");
    pointer(window, "pointerup", 22, 84, "touch");
    await settle();

    expect(released).toEqual(["b"]);
    expect(commits).toEqual([]);

    pointer(item("b"), "pointerdown", 20, 80, "touch");
    await vi.advanceTimersByTimeAsync(TOUCH_LONG_PRESS_MS);
    pointer(window, "pointermove", 20, 20, "touch");
    pointer(window, "pointerup", 20, 20, "touch");
    await settle();

    expect(released).toEqual(["b"]);
    expect(commits).toEqual([["b", 0]]);
  });
});
