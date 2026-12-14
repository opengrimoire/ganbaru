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
 * - `layouts`: calls of `quickNoteMasonryLayout`. The `measure` action runs `applyLayout` once per card as it mounts,
 *   plus `onMount` and the order effect once each: 302 at the pin.
 * - `forcedReflows`: `getBoundingClientRect` reads of card wrappers, one per card as `measure` mounts it.
 * - `observers`: `ResizeObserver` instances, one per card plus one for the list.
 * "Done when" (mounting 300 cards calls layout once and no forced reflow) expects `layouts` 1, `forcedReflows` 0,
 * and, from the plan's change (one shared observer), `observers` 2 or fewer.
 */
import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createQuickNotesFixture } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { mapQuickNote, mapQuickNoteTag } from "$lib/api/quick-notes";
import QuickNotesMasonry from "$lib/components/quick-notes/QuickNotesMasonry.svelte";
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

/** A `ResizeObserver` that never fires, counting how many the masonry creates. */
class CountingResizeObserver {
  constructor(_callback: ResizeObserverCallback) {
    counted.observers += 1;
  }

  observe(): void {}

  unobserve(): void {}

  disconnect(): void {}
}

const NOTE_COUNT = 300;

const noop = (): void => undefined;

function masonryProps() {
  const fixture = createQuickNotesFixture({ count: NOTE_COUNT, tags: 4 });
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
    onRestore: noop,
    onDelete: noop,
    onReorder: noop,
  };
}

describe("MQ6: Quick notes masonry layout", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("lays out and reads a card's size once per card on mount", async () => {
    vi.stubGlobal("ResizeObserver", CountingResizeObserver);
    const props = masonryProps();
    let cardRectReads = 0;
    const originalRect = Element.prototype.getBoundingClientRect;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (this.hasAttribute("data-quick-note-id")) cardRectReads += 1;
      return originalRect.call(this);
    });

    async function mountOnce(): Promise<{ target: HTMLDivElement; component: ReturnType<typeof mount> }> {
      const target = document.createElement("div");
      document.body.append(target);
      const component = mount(QuickNotesMasonry, { target, props });
      await tick();
      return { target, component };
    }

    let layouts = 0;
    let observers = 0;
    let forcedReflows = 0;
    let renderedCards = 0;
    // One jsdom mount of 300 real cards takes seconds, so the counted mount is also the single timed sample.
    const timing = await medianTime("MQ6 mount of 300 masonry cards", async () => {
      counted.layouts = 0;
      counted.observers = 0;
      cardRectReads = 0;
      const mounted = await mountOnce();
      layouts = counted.layouts;
      observers = counted.observers;
      forcedReflows = cardRectReads;
      renderedCards = mounted.target.querySelectorAll("[data-quick-note-id]").length;
      await unmount(mounted.component);
      mounted.target.remove();
    }, { runs: 1, warmup: 0 });
    expect(renderedCards).toBe(NOTE_COUNT);
    reportTiming(timing, { cards: NOTE_COUNT });
    reportCount("MQ6 masonry work on mount", { layouts, forcedReflows, observers });

    expect({ layouts, forcedReflows, observers }).toEqual({
      layouts: NOTE_COUNT + 2,
      forcedReflows: NOTE_COUNT,
      observers: NOTE_COUNT + 1,
    });
  }, 15_000);
});
