/**
 * Keeps the current-time dot of the mobile Calendar above the time gutter while the day columns
 * slide beneath it. The dot rides the left end of the visible part of today's line and shrinks
 * toward the line's thickness as today's column slides under the gutter, so it never pops in or
 * out at the gutter edge.
 */
import type { Attachment } from "svelte/attachments";

export interface SwipeNowDotInput {
  /** Left and right edges of today's column where it is painted now. */
  columnLeft: number;
  columnRight: number;
  /** Vertical position of the current-time line. */
  lineY: number;
  /** Left and right edges of the day area the columns are seen through, beside the gutter. */
  areaLeft: number;
  areaRight: number;
  /** Vertical range in which the line can be seen. */
  viewTop: number;
  viewBottom: number;
  /** Diameter of the resting dot and thickness of the line. */
  dotSize: number;
  lineThickness: number;
}

export interface SwipeNowDotPlacement {
  /** Center of the dot. */
  x: number;
  y: number;
  /** Size relative to the resting dot. */
  scale: number;
}

/**
 * Places the dot for today's column, or returns null when no part of its line can be seen. Only
 * the part hidden under the gutter shrinks the dot; a column leaving past the far edge keeps its
 * dot whole, since the dot sits on the column's near edge.
 */
export function swipeNowDotPlacement(input: SwipeNowDotInput): SwipeNowDotPlacement | null {
  const width = input.columnRight - input.columnLeft;
  if (width <= 0 || input.dotSize <= 0) return null;
  if (input.lineY < input.viewTop || input.lineY > input.viewBottom) return null;
  const x = Math.max(input.columnLeft, input.areaLeft);
  if (x >= input.areaRight || input.columnRight <= input.areaLeft) return null;
  const shown = Math.min(1, (input.columnRight - x) / width);
  const minScale = Math.min(1, input.lineThickness / input.dotSize);
  return { x, y: input.lineY, scale: minScale + (1 - minScale) * shown };
}

export interface SwipeNowDotOptions {
  /** Whether the day columns are sliding; the dot follows them only then. */
  active: () => boolean;
  /** Element that holds every sliding view, live and neighbor. */
  track: () => HTMLElement | null;
  /** Day area at rest, measured when the swipe starts. */
  dayArea: () => DOMRect | null;
}

/** Selectors of the current-time marks a day column paints. */
const NOW_LINE = "[data-now-line]";
const NOW_DOT = "[data-now-dot]";
const NOW_BAR = "[data-now-bar]";
const SCROLL_VIEW = "[data-calendar-scroll]";

function measurePlacement(track: HTMLElement, area: DOMRect): SwipeNowDotPlacement | null {
  for (const line of track.querySelectorAll<HTMLElement>(NOW_LINE)) {
    const dot = line.querySelector<HTMLElement>(NOW_DOT);
    const bar = line.querySelector<HTMLElement>(NOW_BAR);
    const view = line.closest<HTMLElement>(SCROLL_VIEW);
    if (!dot || !bar || !view) continue;
    const column = line.getBoundingClientRect();
    const viewBox = view.getBoundingClientRect();
    const placement = swipeNowDotPlacement({
      columnLeft: column.left,
      columnRight: column.right,
      lineY: column.top,
      areaLeft: area.left,
      areaRight: area.right,
      viewTop: viewBox.top,
      viewBottom: viewBox.bottom,
      dotSize: dot.offsetWidth,
      lineThickness: bar.getBoundingClientRect().height,
    });
    if (placement) return placement;
  }
  return null;
}

/**
 * Attachment for the floating dot. While the columns slide it follows today's line every frame;
 * the dots painted by the columns are hidden meanwhile, and the floating dot ends the swipe at the
 * same place and size as the one that returns, so the swap is not seen.
 */
export function swipeNowDot(options: SwipeNowDotOptions): Attachment<HTMLElement> {
  return (dot) => {
    dot.style.display = "none";
    const track = options.track();
    const area = options.dayArea();
    if (!options.active() || !track || !area) return;
    let frame = 0;
    const place = (): void => {
      const placement = measurePlacement(track, area);
      if (placement) {
        dot.style.display = "";
        const origin = dot.offsetParent?.getBoundingClientRect() ?? track.getBoundingClientRect();
        const radius = dot.offsetWidth / 2;
        dot.style.transform = `translate3d(${placement.x - origin.left - radius}px, ${placement.y - origin.top - radius}px, 0) scale(${placement.scale})`;
      } else {
        dot.style.display = "none";
      }
      frame = requestAnimationFrame(place);
    };
    place();
    return () => {
      cancelAnimationFrame(frame);
      dot.style.display = "none";
    };
  };
}
