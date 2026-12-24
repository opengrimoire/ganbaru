import {
  notesRetainedHeight,
  notesRetainedItemHeight,
  type NotesMeasuredRangeItem,
  type NotesScrollAnchor,
  type NotesVisibleRange,
  type NotesVisibleRangeOptions,
} from "./visible-range";

/**
 * Retained heights of an outline in a Fenwick tree, so a scroll frame finds its range, anchor, and offsets in
 * logarithmic time and a measured height updates one item. It answers as `notesVisibleRange`,
 * `notesScrollAnchor`, and `notesScrollOffsetForAnchor` do over the same items and heights. Block IDs are unique in
 * an outline; a repeated ID resolves to its first item.
 */
export class NotesHeightIndex {
  private readonly ids: string[];
  private readonly estimates: number[];
  private readonly indexById = new Map<string, number>();
  private readonly heights: Float64Array;
  /** One-based Fenwick tree over `heights`. */
  private readonly tree: Float64Array;
  private readonly topStep: number;

  constructor(items: readonly NotesMeasuredRangeItem[], measuredHeights: ReadonlyMap<string, number>) {
    const count = items.length;
    this.ids = items.map((item) => item.id);
    this.estimates = items.map((item) => item.estimatedHeight);
    this.heights = new Float64Array(count);
    this.tree = new Float64Array(count + 1);
    items.forEach((item, index) => {
      if (!this.indexById.has(item.id)) this.indexById.set(item.id, index);
      const height = notesRetainedItemHeight(item, measuredHeights);
      this.heights[index] = height;
      this.tree[index + 1] += height;
      const parent = index + 1 + ((index + 1) & -(index + 1));
      if (parent <= count) this.tree[parent] += this.tree[index + 1];
    });
    let step = 1;
    while (step * 2 <= count) step *= 2;
    this.topStep = count > 0 ? step : 0;
  }

  get count(): number {
    return this.ids.length;
  }

  get totalHeight(): number {
    return this.prefix(this.ids.length);
  }

  /** Record a measured height for a block; returns false when the block is not in the outline. */
  setMeasuredHeight(id: string, measured: number): boolean {
    const index = this.indexById.get(id);
    if (index === undefined) return false;
    const height = notesRetainedHeight(measured, this.estimates[index] ?? 0);
    const delta = height - (this.heights[index] ?? 0);
    if (delta === 0) return true;
    this.heights[index] = height;
    for (let node = index + 1; node <= this.ids.length; node += node & -node) this.tree[node] += delta;
    return true;
  }

  /** Summed height of the first `count` items. */
  prefix(count: number): number {
    let total = 0;
    for (let node = Math.min(count, this.ids.length); node > 0; node -= node & -node) total += this.tree[node] ?? 0;
    return total;
  }

  /** Top offset of a block, or null when it is not in the outline. */
  offsetOf(id: string): number | null {
    const index = this.indexById.get(id);
    return index === undefined ? null : this.prefix(index);
  }

  /** The bounded render range `notesVisibleRange` returns. */
  visibleRange(options: NotesVisibleRangeOptions): NotesVisibleRange {
    const count = this.ids.length;
    const totalHeight = this.totalHeight;
    if (count < options.minimumVirtualizedCount) {
      return { start: 0, end: count, topHeight: 0, bottomHeight: 0, totalHeight };
    }
    const startBoundary = Math.max(0, options.viewportStart - options.overscanPx);
    const endBoundary = Math.max(startBoundary, options.viewportEnd + options.overscanPx);
    const start = this.leadingCount(startBoundary, true);
    let end = Math.max(start, Math.min(count, this.leadingCount(endBoundary, false) + 1));
    if (end === start && end < count) end += 1;
    return {
      start,
      end,
      topHeight: this.prefix(start),
      bottomHeight: Math.max(0, totalHeight - this.prefix(end)),
      totalHeight,
    };
  }

  /** The first item reaching past `scrollOffset`, as `notesScrollAnchor` finds it. */
  scrollAnchor(scrollOffset: number): NotesScrollAnchor | null {
    const count = this.ids.length;
    if (count === 0) return null;
    const index = this.leadingCount(scrollOffset, true);
    if (index >= count) return { id: this.ids[count - 1] ?? "", offset: 0 };
    return { id: this.ids[index] ?? "", offset: scrollOffset - this.prefix(index) };
  }

  /** The scroll offset that keeps `anchor` in place, as `notesScrollOffsetForAnchor` computes it. */
  scrollOffsetForAnchor(anchor: NotesScrollAnchor | null): number | null {
    if (!anchor) return null;
    const offset = this.offsetOf(anchor.id);
    return offset === null ? null : Math.max(0, offset + anchor.offset);
  }

  /** The largest count of leading items whose summed height is at most (or below) `boundary`. */
  private leadingCount(boundary: number, inclusive: boolean): number {
    let position = 0;
    let remaining = boundary;
    for (let step = this.topStep; step > 0; step >>= 1) {
      const next = position + step;
      if (next > this.ids.length) continue;
      const height = this.tree[next] ?? 0;
      if (inclusive ? height <= remaining : height < remaining) {
        position = next;
        remaining -= height;
      }
    }
    return position;
  }
}
