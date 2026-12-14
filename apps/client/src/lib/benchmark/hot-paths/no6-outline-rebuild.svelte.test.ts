// @vitest-environment jsdom

/**
 * NO6 (M3, `interaction.md`): the Notes outline updates incrementally.
 *
 * Drives the real `NotesTreeProjectionController`: the page loads through `applyPostMutation({ loadedPage })`, the
 * call the editor session makes when a page opens, and then one paragraph is inserted after the first child of a
 * section in the middle of the page through `insertBlockAfter`, the call behind Enter at the end of a block. Every
 * structural edit (insert, remove, undo of structure, post-mutation placements) ends in `syncHydratedOutlines`.
 *
 * Counted units, from a spy on `Array.prototype.filter` that sums each call's array length during the one insert:
 * - `outlineScanVisits`: visits by filters over outline arrays. `syncHydratedOutlines` copies and filters every
 *   outline once per parent in `childIdsByParentId`, so the visits are parents times blocks. Parents run in insertion
 *   order (the page, then each section), and the new outline joins the scanned map while its own section runs, so the
 *   page, the sections before the edited one, and the edited section see N outlines, and later sections see N + 1.
 *   The 2,000-block outline has 401 parents with the edit in section 201: 202 x 2,000 + 199 x 2,001 = 802,199. The
 *   20-block outline has 5 parents with the edit in section 3: 4 x 20 + 1 x 21 = 101. That is a ratio of 7,943 for a
 *   page 100 times larger.
 * - `otherFilterVisits`: every other filter, reported only. It is linear, about 15 per block: Svelte's state proxy
 *   filters an object's keys whenever a proxied block or outline is spread, and `insertBlockAfter` filters the
 *   section's 4 child IDs.
 * The load is counted the same way and reported, not asserted.
 *
 * "Done when" (outline rebuild is linear in the bench) expects the outline scan ratio to fall to about 100, that is, a
 * constant number of visits per block: flip the ratio assertion to `toBeLessThanOrEqual(110)` and the exact counts to
 * the fixed visits. A fix that only swaps `filter` for loops lowers this count without lowering the work, so check
 * the reported time ratio as well; it should fall from thousands to about 100.
 */
import { describe, expect, it } from "vitest";
import { reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createNotesPageFixture, type NotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import type { NotesBlock } from "$lib/notes/types";
import { NotesTreeProjectionController } from "$lib/stores/notes/tree-projection.svelte";

/** 5,000 blocks take several seconds per insert at the pin, so the large page is 2,000 blocks. */
const LARGE_PAGE = 2_000;
const SMALL_PAGE = 20;

interface FilterVisits {
  outlineScanVisits: number;
  otherFilterVisits: number;
}

interface OutlineWork extends FilterVisits {
  loadOutlineScanVisits: number;
  outlines: number;
  ms: number;
}

/** Whether `array` holds block outlines, judged by its first element. */
function holdsOutlines(array: readonly unknown[]): boolean {
  const first = array[0];
  return typeof first === "object" && first !== null && "sort_order" in first && "retained_height" in first;
}

/** Sum the length of every array `filter` runs on while `run` executes, split by whether it holds outlines. */
function countFilterVisits(run: () => void): FilterVisits {
  const original = Array.prototype.filter;
  const visits: FilterVisits = { outlineScanVisits: 0, otherFilterVisits: 0 };
  // A spy on the global keeps the counted code unchanged; the original runs for every call.
  Object.defineProperty(Array.prototype, "filter", {
    value: function countedFilter(this: unknown[], ...args: unknown[]): unknown {
      if (holdsOutlines(this)) visits.outlineScanVisits += this.length;
      else visits.otherFilterVisits += this.length;
      return Reflect.apply(original, this, args);
    },
  });
  try {
    run();
  } finally {
    Object.defineProperty(Array.prototype, "filter", { value: original });
  }
  return visits;
}

function firstChild(fixture: NotesPageFixture, rootId: string): NotesBlock {
  const child = fixture.blocks.find((block) => block.parent.type === "block_id" && block.parent.block_id === rootId);
  if (!child) throw new Error("Notes bench section has no child paragraph");
  return child;
}

/**
 * Load the page, then count and time one insert. One insert at the large size takes over a second at the pin, so the
 * time is a single run rather than a median.
 */
function measurePage(fixture: NotesPageFixture): OutlineWork {
  const label = `NO6 insert, ${fixture.blocks.length}-block outline`;
  const projection = new NotesTreeProjectionController({ readSelectedPageId: () => fixture.pageId });
  const load = countFilterVisits(() => projection.applyPostMutation({ loadedPage: fixture.loaded }));
  const rootId = fixture.rootIds[Math.floor(fixture.rootIds.length / 2)];
  const after = firstChild(fixture, rootId);
  const block: NotesBlock = { ...after, id: "00000000-0000-4000-8fff-000000000001" };
  const started = performance.now();
  const insert = countFilterVisits(() => projection.insertBlockAfter(block, after.id));
  const ms = performance.now() - started;
  const work = { ...insert, loadOutlineScanVisits: load.outlineScanVisits, outlines: projection.flatBlockOutlines.length, ms };
  reportTiming({ label: `${label} (one run)`, medianMs: ms, samplesMs: [ms] }, { blocks: fixture.blocks.length });
  reportCount(label, {
    blocks: fixture.blocks.length,
    parents: fixture.parentCount,
    ...insert,
    loadOutlineScanVisits: load.outlineScanVisits,
    loadOtherFilterVisits: load.otherFilterVisits,
  });
  return work;
}

describe("NO6: Notes outline rebuild", () => {
  it("scans every outline once per parent on one insert", () => {
    const largeFixture = createNotesPageFixture({ blockCount: LARGE_PAGE });
    const smallFixture = createNotesPageFixture({ blockCount: SMALL_PAGE });
    const large = measurePage(largeFixture);
    const small = measurePage(smallFixture);
    const ratio = large.outlineScanVisits / small.outlineScanVisits;
    reportCount(`NO6 insert ratio ${LARGE_PAGE}/${SMALL_PAGE}`, {
      outlineScanVisits: ratio.toFixed(2),
      time: (large.ms / small.ms).toFixed(2),
    });

    expect(largeFixture.parentCount).toBe(401);
    expect(smallFixture.parentCount).toBe(5);
    expect(large.outlines).toBe(LARGE_PAGE + 1);
    expect(small.outlines).toBe(SMALL_PAGE + 1);
    expect(large.outlineScanVisits).toBe(202 * LARGE_PAGE + 199 * (LARGE_PAGE + 1));
    expect(small.outlineScanVisits).toBe(4 * SMALL_PAGE + 1 * (SMALL_PAGE + 1));
    expect(large.outlineScanVisits).toBe(802_199);
    expect(small.outlineScanVisits).toBe(101);
    expect(Math.round(ratio)).toBe(7_943);
  });
});
