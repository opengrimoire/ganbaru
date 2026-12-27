// @vitest-environment jsdom

/**
 * MQ6 (M3, `interaction.md`): masonry lays out once per frame.
 *
 * Mounts the real `QuickNotesMasonry` with 300 notes from the Quick notes bench fixture, mapped by the real
 * `mapQuickNote`, and real `QuickNoteCard` children. `quickNoteMasonryLayout` is wrapped in a counting passthrough
 * with `vi.mock`, `ResizeObserver` is a counting stand-in (jsdom has none), and `getBoundingClientRect` is spied on
 * for reads of card wrappers, each of which forces a reflow in a browser that has pending style changes.
 *
 * Counted units for one mount of 300 cards:
 * - `layouts`: calls of `quickNoteMasonryLayout`. Before MQ6 the `measure` action ran a layout once per card as it
 *   mounted, plus `onMount` and the order effect once each: 302. Now every mount step schedules one shared layout.
 * - `forcedReflows`: `getBoundingClientRect` reads of card wrappers: 300 before (one per card as `measure` mounted
 *   it), none now, since card heights arrive in the shared observer's entries.
 * - `observers`: `ResizeObserver` instances: 301 before (one per card plus one for the list), 2 now.
 * "Done when" (mounting 300 cards calls layout once and no forced reflow) expects `layouts` 1, `forcedReflows` 0,
 * and `observers` 2 or fewer.
 *
 * "Must not change" (card positions and the drag preview) has one test each: positions follow the measured heights
 * through the same layout function, and a dragged card still follows the pointer in a fixed preview.
 */
import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createQuickNotesFixture } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { mapQuickNote, mapQuickNoteTag } from "$lib/api/quick-notes";
import QuickNotesMasonry from "$lib/components/quick-notes/QuickNotesMasonry.svelte";
import {
  QUICK_NOTE_DESKTOP_MASONRY_DENSITY,
  QUICK_NOTE_MASONRY_MIN_CARD_WIDTH,
  quickNoteMasonryLayout,
} from "$lib/quick-notes/masonry";
import { darkTheme } from "$lib/themes/definitions";

const counted = vi.hoisted(() => ({ layouts: 0, observers: 0 }));

vi.mock("$lib/quick-notes/masonry", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/quick-notes/masonry")>();
  return {
    ...original,
    quickNoteMasonryLayout: (...args: Parameters<typeof original.quickNoteMasonryLayout>) => {
      counted.layouts += 1;
      return original.quickNoteMasonryLayout(...args);
    },
  };
});

/** A `ResizeObserver` that fires only when a test calls `report`, counting how many the masonry creates. */
class CountingResizeObserver {
  static instances: CountingResizeObserver[] = [];
  readonly observed = new Set<Element>();

  constructor(private readonly callback: ResizeObserverCallback) {
    counted.observers += 1;
    CountingResizeObserver.instances.push(this);
  }

  observe(target: Element): void {
    this.observed.add(target);
  }

  unobserve(target: Element): void {
    this.observed.delete(target);
  }

  disconnect(): void {
    this.observed.clear();
  }

  /** Delivers one batch of entries, as a browser does after layout and before paint. */
  report(heights: ReadonlyMap<Element, number>): void {
    const entries = [...heights].map(([target, height]) => ({
      target,
      borderBoxSize: [{ blockSize: height, inlineSize: QUICK_NOTE_MASONRY_MIN_CARD_WIDTH }],
      contentRect: { height },
    }) as unknown as ResizeObserverEntry);
    this.callback(entries, this as unknown as ResizeObserver);
  }
}

const NOTE_COUNT = 300;

const noop = (): void => undefined;

function masonryProps(count = NOTE_COUNT) {
  const fixture = createQuickNotesFixture({ count, tags: 4 });
  return {
    notes: fixture.notes.map((row) => mapQuickNote(structuredClone(row))),
    collection: "active" as const,
    theme: darkTheme,
    tags: fixture.tags.map((row) => mapQuickNoteTag(structuredClone(row))),
    untaggedColor: 0,
    onOpen: noop,
    onPin: noop,
    onColor: noop,
    onBackground: noop,
    onTag: noop,
    onCreateTag: () => Promise.reject(new Error("The bench creates no tags.")),
    onAddReminder: noop,
    onRemoveReminder: noop,
    onArchive: noop,
    onUnarchive: noop,
    onTrash: noop,
    onCopyText: () => Promise.resolve(true),
    onRestore: noop,
    onDelete: noop,
    onReorder: noop,
  };
}

async function mountMasonry(props: ReturnType<typeof masonryProps> & { reorderable?: boolean }) {
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(QuickNotesMasonry, { target, props });
  await tick();
  // The scheduled layout runs in a microtask; a macrotask boundary lets every pending one finish.
  await new Promise((resolve) => setTimeout(resolve, 0));
  return { target, component };
}

function cardWrappers(target: HTMLElement): HTMLElement[] {
  return [...target.querySelectorAll<HTMLElement>("[data-quick-note-id]")];
}

/** The observer that measures cards: the one observing card wrappers. */
function cardObserver(): CountingResizeObserver {
  const observer = CountingResizeObserver.instances.find((instance) =>
    [...instance.observed].some((element) => element.hasAttribute("data-quick-note-id")));
  if (!observer) throw new Error("no observer measures the cards");
  return observer;
}

describe("MQ6: Quick notes masonry layout", () => {
  afterEach(() => {
    CountingResizeObserver.instances = [];
    document.body.replaceChildren();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("lays out once on mount and reads no card's size", async () => {
    vi.stubGlobal("ResizeObserver", CountingResizeObserver);
    const props = masonryProps();
    let cardRectReads = 0;
    const originalRect = Element.prototype.getBoundingClientRect;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (this.hasAttribute("data-quick-note-id")) cardRectReads += 1;
      return originalRect.call(this);
    });

    let layouts = 0;
    let observers = 0;
    let forcedReflows = 0;
    let renderedCards = 0;
    // One jsdom mount of 300 real cards takes seconds, so the counted mount is also the single timed sample.
    const timing = await medianTime("MQ6 mount of 300 masonry cards", async () => {
      counted.layouts = 0;
      counted.observers = 0;
      cardRectReads = 0;
      const mounted = await mountMasonry(props);
      layouts = counted.layouts;
      observers = counted.observers;
      forcedReflows = cardRectReads;
      renderedCards = cardWrappers(mounted.target).length;
      await unmount(mounted.component);
      mounted.target.remove();
    }, { runs: 1, warmup: 0 });
    expect(renderedCards).toBe(NOTE_COUNT);
    reportTiming(timing, { cards: NOTE_COUNT });
    reportCount("MQ6 masonry work on mount", { layouts, forcedReflows, observers });

    expect({ layouts, forcedReflows, observers }).toEqual({ layouts: 1, forcedReflows: 0, observers: 2 });
  }, 15_000);

  it("places every card where the layout of the measured heights puts it, with one layout per batch", async () => {
    vi.stubGlobal("ResizeObserver", CountingResizeObserver);
    const mounted = await mountMasonry(masonryProps(24));
    const cards = cardWrappers(mounted.target);
    const heights = cards.map((_, index) => 80 + ((index * 37) % 140));

    counted.layouts = 0;
    cardObserver().report(new Map(cards.map((card, index) => [card, heights[index] ?? 0])));
    await tick();

    expect(counted.layouts).toBe(1);
    const expected = quickNoteMasonryLayout(
      QUICK_NOTE_MASONRY_MIN_CARD_WIDTH,
      heights,
      QUICK_NOTE_DESKTOP_MASONRY_DENSITY.minimumCardWidth,
      undefined,
      QUICK_NOTE_DESKTOP_MASONRY_DENSITY.maximumColumns,
    );
    cards.forEach((card, index) => {
      const position = expected.positions[index];
      expect(card.style.transform).toBe(`translate(${position?.left}px, ${position?.top}px)`);
      expect(card.style.width).toBe(`${position?.width}px`);
    });
    expect(mounted.target.querySelector<HTMLElement>("[role=list]")?.style.height).toBe(`${expected.height}px`);

    counted.layouts = 0;
    cardObserver().report(new Map(cards.map((card, index) => [card, heights[index] ?? 0])));
    await tick();
    expect(counted.layouts).toBe(0);
    await unmount(mounted.component);
  });

  it("shows a dragged card as a fixed preview under the pointer", async () => {
    vi.stubGlobal("ResizeObserver", CountingResizeObserver);
    vi.stubGlobal("requestAnimationFrame", () => 1);
    vi.stubGlobal("cancelAnimationFrame", noop);
    const mounted = await mountMasonry({ ...masonryProps(6), reorderable: true });
    const [card] = cardWrappers(mounted.target);
    if (!card) throw new Error("no card mounted");
    card.setPointerCapture = vi.fn();
    card.hasPointerCapture = () => false;
    card.releasePointerCapture = vi.fn();
    vi.spyOn(card, "getBoundingClientRect").mockReturnValue(DOMRect.fromRect({ x: 10, y: 20, width: 210, height: 90 }));

    const pointer = (type: string, clientX: number, clientY: number) => card.dispatchEvent(new PointerEvent(type, {
      bubbles: true, cancelable: true, button: 0, buttons: 1, isPrimary: true, pointerId: 1, pointerType: "mouse", clientX, clientY,
    }));
    pointer("pointerdown", 30, 40);
    pointer("pointermove", 60, 90);
    await tick();

    expect(card.style.position).toBe("fixed");
    expect(card.style.left).toBe("40px");
    expect(card.style.top).toBe("70px");
    expect(card.style.width).toBe("210px");
    expect(card.style.height).toBe("90px");
    expect(card.style.zIndex).toBe("70");
    await unmount(mounted.component);
  });
});
