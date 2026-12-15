import { describe, expect, it } from "vitest";
import { NotesHeightIndex } from "./height-index";
import {
  notesScrollAnchor,
  notesScrollOffsetForAnchor,
  notesVisibleRange,
  type NotesMeasuredRangeItem,
} from "./visible-range";

let seed = 11;
function next(limit: number): number {
  seed = (seed * 48_271) % 2_147_483_647;
  return seed % limit;
}

/** Heights in quarter pixels, as layout reports them, with some below the retained minimum. */
function randomItems(count: number): NotesMeasuredRangeItem[] {
  return Array.from({ length: count }, (_, index) => ({ id: `block-${index}`, estimatedHeight: 8 + next(400) / 4 }));
}

describe("NotesHeightIndex", () => {
  it("answers ranges, anchors, and anchor offsets as the linear scans do", () => {
    for (const count of [0, 1, 2, 7, 119, 120, 121, 333, 1_024]) {
      const items = randomItems(count);
      const measured = new Map<string, number>();
      for (const item of items) if (next(3) === 0) measured.set(item.id, 10 + next(600) / 4);
      const heights = new NotesHeightIndex(items, measured);
      const total = notesVisibleRange(items, measured, {
        viewportStart: 0, viewportEnd: 0, overscanPx: 0, minimumVirtualizedCount: 0,
      }).totalHeight;
      expect(heights.totalHeight).toBe(total);
      for (let probe = 0; probe < 40; probe += 1) {
        const viewportStart = probe === 0 ? 0 : probe === 1 ? total : next(Math.ceil(total) + 200);
        const options = { viewportStart, viewportEnd: viewportStart + next(900), overscanPx: next(3) * 240, minimumVirtualizedCount: 120 };
        expect(heights.visibleRange(options)).toEqual(notesVisibleRange(items, measured, options));
        const anchor = notesScrollAnchor(items, measured, viewportStart);
        expect(heights.scrollAnchor(viewportStart)).toEqual(anchor);
        expect(heights.scrollOffsetForAnchor(anchor)).toBe(notesScrollOffsetForAnchor(items, measured, anchor));
      }
    }
  });

  it("keeps answering as the linear scans do after measured heights change", () => {
    const items = randomItems(500);
    const measured = new Map<string, number>();
    const heights = new NotesHeightIndex(items, measured);
    for (let step = 0; step < 200; step += 1) {
      const id = `block-${next(500)}`;
      const height = 5 + next(800) / 4;
      measured.set(id, height);
      expect(heights.setMeasuredHeight(id, height)).toBe(true);
      const viewportStart = next(20_000);
      const options = { viewportStart, viewportEnd: viewportStart + 800, overscanPx: 480, minimumVirtualizedCount: 120 };
      expect(heights.visibleRange(options)).toEqual(notesVisibleRange(items, measured, options));
    }
    expect(heights.setMeasuredHeight("missing", 40)).toBe(false);
  });

  it("finds the offset of a block and of an anchor past the end", () => {
    const heights = new NotesHeightIndex([{ id: "a", estimatedHeight: 30 }, { id: "b", estimatedHeight: 50 }], new Map());
    expect(heights.offsetOf("b")).toBe(30);
    expect(heights.offsetOf("missing")).toBeNull();
    expect(heights.scrollAnchor(500)).toEqual({ id: "b", offset: 0 });
    expect(heights.scrollOffsetForAnchor({ id: "missing", offset: 4 })).toBeNull();
  });
});
