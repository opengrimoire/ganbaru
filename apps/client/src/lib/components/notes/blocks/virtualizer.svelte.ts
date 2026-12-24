import { untrack } from "svelte";
import { notesHydratedItemsByOutline, type NotesBlockOutlineItem } from "$lib/notes/blocks/outline";
import type { NotesBlockTreeItem } from "$lib/notes/types";
import { NotesHeightIndex } from "$lib/notes/editor/height-index";

export interface NotesBlockVirtualizerOptions {
  /** Whether the editor is on screen; a kept hidden pane reads a zero viewport, which would shrink the rendered range. */
  readShown?: () => boolean;
  readScrollViewport: () => HTMLDivElement | null;
  readListElement: () => HTMLDivElement | null;
  readOutlines: () => readonly NotesBlockOutlineItem[];
  readItems: () => readonly NotesBlockTreeItem[];
  readPinnedBlockIds: () => readonly string[];
  readFocusRequest: () => { blockId: string | null; requestId: number; preventScroll?: boolean };
  hydrateBlockRange: (blockIds: readonly string[]) => Promise<void>;
}

/** Calculate the estimated top offset only when a focused block is not rendered. */
export function notesFocusedBlockEstimatedOffset(
  heights: NotesHeightIndex,
  blockId: string,
  isTargetRendered: boolean,
  preventScroll = false,
): number | null {
  if (isTargetRendered || preventScroll) return null;
  return heights.offsetOf(blockId);
}

/**
 * Own Notes outline virtualization, hydration, and estimated focus scrolling. Heights live in a {@link NotesHeightIndex}
 * rebuilt only when the outline changes, so a scroll frame or a measured height costs logarithmic time in the page.
 */
export function createNotesBlockVirtualizer(options: NotesBlockVirtualizerOptions) {
  let viewportStart = $state(0);
  let viewportHeight = $state(0);
  /** Measured heights outlive outline changes; the index reads them when it is rebuilt. */
  const measuredBlockHeights = new Map<string, number>();
  let measuredVersion = $state(0);
  let handledFocusRequestId = 0;
  const heights = $derived(new NotesHeightIndex(options.readOutlines().map((item) => ({
    id: item.outline.id,
    estimatedHeight: item.outline.retained_height,
  })), measuredBlockHeights));
  const visibleRange = $derived.by(() => {
    void measuredVersion;
    return heights.visibleRange({
      viewportStart,
      viewportEnd: viewportStart + viewportHeight,
      overscanPx: 480,
      minimumVirtualizedCount: 120,
    });
  });
  // The bounds are compared by value, so a frame that keeps the same blocks rebuilds and hydrates nothing.
  const visibleStart = $derived(visibleRange.start);
  const visibleEnd = $derived(visibleRange.end);
  const visibleOutlines = $derived(options.readOutlines().slice(visibleStart, visibleEnd));
  const hydratedItemsById = $derived(notesHydratedItemsByOutline(options.readOutlines(), options.readItems()));

  function updateViewportRange(): void {
    if (!isShown()) return;
    const scrollViewport = options.readScrollViewport();
    const listElement = options.readListElement();
    if (!scrollViewport || !listElement) return;
    const viewportRect = scrollViewport.getBoundingClientRect();
    const listRect = listElement.getBoundingClientRect();
    const listStart = scrollViewport.scrollTop + listRect.top - viewportRect.top;
    viewportStart = Math.max(0, scrollViewport.scrollTop - listStart);
    viewportHeight = scrollViewport.clientHeight;
  }

  function isShown(): boolean {
    return options.readShown?.() ?? true;
  }

  // A kept pane coming back on screen reads its scroll again, which the browser restored without a scroll event.
  $effect(() => {
    if (isShown()) untrack(updateViewportRange);
  });

  $effect(() => {
    const viewport = options.readScrollViewport();
    if (!viewport) return;
    const observer = new ResizeObserver(updateViewportRange);
    observer.observe(viewport);
    viewport.addEventListener("scroll", updateViewportRange, { passive: true });
    updateViewportRange();
    return () => {
      observer.disconnect();
      viewport.removeEventListener("scroll", updateViewportRange);
    };
  });

  $effect(() => {
    const retainedIds = visibleOutlines.map((item) => item.outline.id);
    retainedIds.push(...options.readPinnedBlockIds());
    untrack(() => { void options.hydrateBlockRange(retainedIds); });
  });

  $effect(() => {
    const { blockId, requestId, preventScroll } = options.readFocusRequest();
    const scrollViewport = options.readScrollViewport();
    if (!blockId || requestId === handledFocusRequestId || !scrollViewport) return;
    const isTargetRendered = Array.from(
      options.readListElement()?.querySelectorAll<HTMLElement>("[data-notes-virtual-block]") ?? [],
    ).some((element) => element.dataset.notesVirtualBlock === blockId);
    const targetOffset = notesFocusedBlockEstimatedOffset(heights, blockId, isTargetRendered, preventScroll);
    if (targetOffset === null) {
      if (isTargetRendered || preventScroll) handledFocusRequestId = requestId;
      return;
    }
    handledFocusRequestId = requestId;
    scrollViewport.scrollTop += targetOffset - viewportStart;
    updateViewportRange();
  });

  function measureBlock(
    node: HTMLElement,
    blockId: string,
  ): { update: (nextId: string) => void; destroy: () => void } {
    let currentId = blockId;
    const observer = new ResizeObserver(([entry]) => {
      const nextHeight = entry?.borderBoxSize?.[0]?.blockSize ?? entry?.contentRect.height;
      if (!nextHeight || Math.abs((measuredBlockHeights.get(currentId) ?? 0) - nextHeight) < 0.5) return;
      const anchor = heights.scrollAnchor(viewportStart);
      measuredBlockHeights.set(currentId, nextHeight);
      heights.setMeasuredHeight(currentId, nextHeight);
      measuredVersion += 1;
      const corrected = heights.scrollOffsetForAnchor(anchor);
      const scrollViewport = options.readScrollViewport();
      if (corrected !== null && scrollViewport && Math.abs(corrected - viewportStart) >= 0.5) {
        scrollViewport.scrollTop += corrected - viewportStart;
      }
    });
    observer.observe(node);
    return {
      update(nextId) {
        currentId = nextId;
      },
      destroy() {
        observer.disconnect();
      },
    };
  }

  return {
    get visibleRange() {
      return visibleRange;
    },
    get visibleOutlines() {
      return visibleOutlines;
    },
    get hydratedItemsById() {
      return hydratedItemsById;
    },
    measureBlock,
  };
}
