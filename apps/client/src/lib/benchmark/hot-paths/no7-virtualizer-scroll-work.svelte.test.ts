// @vitest-environment jsdom

/**
 * NO7 (M3, `interaction.md`): the Notes block virtualizer does constant work per scroll frame.
 *
 * Runs the real `createNotesBlockVirtualizer` inside an effect root, as `NotesBlockList.svelte` does, over the flat
 * outline of a fixture page (built with the product's `notesBlockOutlineFromBlock` and `flattenNotesBlockOutlines`).
 * The scroll viewport and list are jsdom elements with a stubbed layout: an 800 px viewport, and a list whose top
 * moves with `scrollTop`. jsdom has no `ResizeObserver`, so a stub records each observer's callback for the bench to
 * call. Each scroll is one `scroll` event followed by `flushSync`, which stands for one frame: browsers already
 * dispatch at most one scroll event per frame, so per event here equals per frame there.
 *
 * Counted units:
 * - `heightLookups`: `Map.prototype.get` calls whose key is a fixture block ID, that is, measured-height lookups.
 *   The virtualizer keeps heights in a `NotesHeightIndex` built when the outline changes, so a scroll frame walks
 *   the index instead of looking up every block.
 * - `layoutReads`: `getBoundingClientRect` calls, two per scroll event.
 * - `hydrateCalls`: `hydrateBlockRange` calls, one per frame that changes the rendered bounds.
 * - `measureLookups`: height lookups for one measured block height, with its scroll anchor correction.
 *
 * Before NO7, every scroll frame looked up every block height: 5,000 lookups per frame on the 5,000-block page
 * against 500 on the 500-block page, and one measured height scanned the outline three times. Now neither a frame
 * nor a measurement looks up more heights on the larger page.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createNotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import { createNotesBlockVirtualizer } from "$lib/components/notes/blocks/virtualizer.svelte";
import { flattenNotesBlockOutlines, notesBlockOutlineFromBlock, type NotesBlockOutlineItem } from "$lib/notes/blocks/outline";

const LARGE_PAGE = 5_000;
const SMALL_PAGE = 500;
const FRAMES = 10;
const VIEWPORT_HEIGHT = 800;
const SCROLL_STEP_PX = 120;
/** Every fixture block ID starts with this, so height lookups can be told apart from other `Map` reads. */
const FIXTURE_ID_PREFIX = "00000000-0000-4000-8";

interface ScrollWork {
  heightLookups: number;
  lookupsPerFrame: number;
  layoutReads: number;
  hydrateCalls: number;
  measureLookups: number;
}

type ResizeCallback = (entries: { contentRect: { height: number }; borderBoxSize?: { blockSize: number }[] }[]) => void;

let resizeCallbacks: ResizeCallback[] = [];

class RecordingResizeObserver {
  constructor(callback: ResizeCallback) {
    resizeCallbacks.push(callback);
  }
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

function pageOutlines(blockCount: number): NotesBlockOutlineItem[] {
  const fixture = createNotesPageFixture({ blockCount });
  const outlines = fixture.blocks.map((block, index) => notesBlockOutlineFromBlock(block, fixture.pageId, index));
  return flattenNotesBlockOutlines(outlines, fixture.pageId);
}

/** A scroll viewport and list whose layout follows `scrollTop`, as a scrolled block list does. */
function scrollElements(): { viewport: HTMLDivElement; list: HTMLDivElement; layoutReads: () => number } {
  const viewport = document.createElement("div");
  const list = document.createElement("div");
  viewport.append(list);
  let scrollTop = 0;
  let reads = 0;
  Object.defineProperty(viewport, "scrollTop", { get: () => scrollTop, set: (value: number) => { scrollTop = value; } });
  Object.defineProperty(viewport, "clientHeight", { get: () => VIEWPORT_HEIGHT });
  const rect = (top: number, height: number): DOMRect => DOMRect.fromRect({ x: 0, y: top, width: 600, height });
  viewport.getBoundingClientRect = () => {
    reads += 1;
    return rect(0, VIEWPORT_HEIGHT);
  };
  list.getBoundingClientRect = () => {
    reads += 1;
    return rect(-scrollTop, 0);
  };
  return { viewport, list, layoutReads: () => reads };
}

/** Count `Map.prototype.get` calls keyed by a fixture block ID while `run` executes. */
function countHeightLookups(run: () => void): number {
  const original = Map.prototype.get;
  let lookups = 0;
  Object.defineProperty(Map.prototype, "get", {
    value: function countedGet(this: Map<unknown, unknown>, key: unknown): unknown {
      if (typeof key === "string" && key.startsWith(FIXTURE_ID_PREFIX)) lookups += 1;
      return Reflect.apply(original, this, [key]);
    },
  });
  try {
    run();
  } finally {
    Object.defineProperty(Map.prototype, "get", { value: original });
  }
  return lookups;
}

async function measurePage(label: string, blockCount: number): Promise<ScrollWork> {
  const outlines = pageOutlines(blockCount);
  const { viewport, list, layoutReads } = scrollElements();
  let hydrateCalls = 0;
  const host: { virtualizer?: ReturnType<typeof createNotesBlockVirtualizer> } = {};
  resizeCallbacks = [];
  const dispose = $effect.root(() => {
    host.virtualizer = createNotesBlockVirtualizer({
      readScrollViewport: () => viewport,
      readListElement: () => list,
      readOutlines: () => outlines,
      readItems: () => [],
      readPinnedBlockIds: () => [],
      readFocusRequest: () => ({ blockId: null, requestId: 0 }),
      hydrateBlockRange: async () => {
        hydrateCalls += 1;
      },
    });
  });
  try {
    flushSync();
    const started = host.virtualizer;
    if (!started) throw new Error("Notes bench virtualizer did not start");
    const scrollFrame = (): void => {
      viewport.scrollTop += SCROLL_STEP_PX;
      viewport.dispatchEvent(new Event("scroll"));
      flushSync();
    };
    viewport.scrollTop = Math.floor((outlines.length * 36) / 2);
    scrollFrame();
    const readsBefore = layoutReads();
    hydrateCalls = 0;
    const heightLookups = countHeightLookups(() => {
      for (let frame = 0; frame < FRAMES; frame += 1) scrollFrame();
    });
    const frameReads = layoutReads() - readsBefore;
    const frameHydrations = hydrateCalls;

    const node = document.createElement("div");
    const firstVisible = started.visibleOutlines[0]?.outline.id;
    if (!firstVisible) throw new Error("Notes bench has no visible block");
    const before = resizeCallbacks.length;
    started.measureBlock(node, firstVisible);
    const measured = resizeCallbacks[before];
    if (!measured) throw new Error("Notes bench did not observe the measured block");
    const measureLookups = countHeightLookups(() => {
      measured([{ contentRect: { height: 52 } }]);
      flushSync();
    });

    const timing = await medianTime(label, scrollFrame, { runs: 15, warmup: 3 });
    reportTiming(timing, { blocks: outlines.length });
    const work: ScrollWork = {
      heightLookups,
      lookupsPerFrame: heightLookups / FRAMES,
      layoutReads: frameReads,
      hydrateCalls: frameHydrations,
      measureLookups,
    };
    reportCount(label, { blocks: outlines.length, frames: FRAMES, ...work });
    return work;
  } finally {
    dispose();
  }
}

describe("NO7: Notes block virtualizer scroll work", () => {
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", RecordingResizeObserver);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("looks up no more block heights per scroll frame or measurement on a larger page", async () => {
    const large = await measurePage("NO7 scroll frame, 5000 blocks", LARGE_PAGE);
    const small = await measurePage("NO7 scroll frame, 500 blocks", SMALL_PAGE);
    reportCount("NO7 lookups per frame 5000/500", { large: large.lookupsPerFrame, small: small.lookupsPerFrame });

    expect(large.lookupsPerFrame).toBeLessThanOrEqual(small.lookupsPerFrame);
    expect(large.lookupsPerFrame).toBeLessThanOrEqual(13);
    expect(large.measureLookups).toBeLessThanOrEqual(small.measureLookups);
    expect(large.measureLookups).toBeLessThanOrEqual(13);
    expect(large.layoutReads).toBe(2 * FRAMES);
    expect(large.hydrateCalls).toBe(FRAMES);
  });
});
