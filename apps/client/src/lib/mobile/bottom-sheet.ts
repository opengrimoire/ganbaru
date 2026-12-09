/** Resting positions of a bottom sheet, from lowest to highest: `peek` shows the sheet's summary and `full` the whole sheet. */
export type BottomSheetDetent = "peek" | "full";

/** Visible heights of a bottom sheet in CSS pixels, measured from the bottom of its area. */
export interface BottomSheetHeights {
  /** Summary strip only, used while the user edits what the sheet covers or after a sheet collapses. */
  dip: number;
  peek: number;
  full: number;
}

/** A pointer position at a moment, used to measure release velocity. */
export interface BottomSheetSample {
  y: number;
  time: number;
}

/** How far ahead the release velocity carries the sheet before it picks a detent, in milliseconds. */
export const BOTTOM_SHEET_PROJECTION_MS = 200;
/** Share of the peek height below which a released sheet closes or collapses instead of settling. */
export const BOTTOM_SHEET_CLOSE_RATIO = 0.55;
/** Only samples this recent count toward release velocity, in milliseconds. */
export const BOTTOM_SHEET_VELOCITY_WINDOW_MS = 100;

const DETENT_ORDER: readonly BottomSheetDetent[] = ["peek", "full"];

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * Return the detent heights of a sheet whose full visible height is `fullHeight`, whose summary strip is `dipHeight`
 * tall, and whose summary ends `peekHeight` below its top. Every height stays within the sheet, and the detents never
 * cross: dip, peek, and full only grow.
 */
export function bottomSheetHeights(
  fullHeight: number,
  dipHeight: number,
  peekHeight: number,
): BottomSheetHeights {
  const full = Math.max(0, Math.round(fullHeight));
  const dip = clamp(Math.round(dipHeight), 0, full);
  const peek = clamp(Math.round(peekHeight), dip, full);
  return { dip, peek, full };
}

/** Return the visible height of `detent`. */
export function bottomSheetDetentHeight(detent: BottomSheetDetent, heights: BottomSheetHeights): number {
  return heights[detent];
}

/**
 * Return the visible height while a finger that started at `startVisible` has moved `deltaY` (down is positive). When
 * the sheet's area grew by `areaGrowth` since the drag began, as when the keyboard hides mid-drag, the height grows by
 * as much, so the sheet's top edge stays under the finger instead of dropping with the area's bottom edge.
 */
export function bottomSheetDragHeight(
  startVisible: number,
  deltaY: number,
  heights: BottomSheetHeights,
  areaGrowth = 0,
): number {
  return clamp(startVisible + areaGrowth - deltaY, 0, heights.full);
}

/**
 * Return the release velocity in CSS pixels per millisecond from recent samples, positive when the finger moves up
 * and the sheet opens. Samples older than {@link BOTTOM_SHEET_VELOCITY_WINDOW_MS} before the last one are ignored.
 */
export function bottomSheetReleaseVelocity(samples: readonly BottomSheetSample[]): number {
  const last = samples.at(-1);
  if (!last) return 0;
  const first = samples.find((sample) => last.time - sample.time <= BOTTOM_SHEET_VELOCITY_WINDOW_MS) ?? last;
  const elapsed = last.time - first.time;
  if (elapsed <= 0) return 0;
  return (first.y - last.y) / elapsed;
}

/**
 * What a sheet released well below its peek does: `close` dismisses it, `collapse` lowers it to its summary strip, and
 * `peek` returns it to the peek.
 */
export type BottomSheetLowRelease = "close" | "collapse" | "peek";

/**
 * Return where a sheet released at `visible` with `velocity` (pixels per millisecond, positive opens) comes to rest:
 * the detent nearest to where the velocity carries it, or `low` when it ends well below the peek. A sheet that closes
 * passes `closeFlingVelocity` so a downward flick at least that fast closes it from any height instead of stopping at
 * the peek.
 */
export function settleBottomSheet(
  visible: number,
  velocity: number,
  heights: BottomSheetHeights,
  low: BottomSheetLowRelease,
  closeFlingVelocity = Number.POSITIVE_INFINITY,
): BottomSheetDetent | "close" | "collapse" {
  if (low === "close" && velocity <= -closeFlingVelocity) return "close";
  const projected = visible + velocity * BOTTOM_SHEET_PROJECTION_MS;
  if (low !== "peek" && projected < heights.peek * BOTTOM_SHEET_CLOSE_RATIO) return low;
  let nearest: BottomSheetDetent = "peek";
  for (const detent of DETENT_ORDER) {
    if (Math.abs(heights[detent] - projected) < Math.abs(heights[nearest] - projected)) nearest = detent;
  }
  return nearest;
}

/** Return the higher of two detents. */
export function higherBottomSheetDetent(a: BottomSheetDetent, b: BottomSheetDetent): BottomSheetDetent {
  return DETENT_ORDER.indexOf(a) >= DETENT_ORDER.indexOf(b) ? a : b;
}

/** Vertical span on screen, in CSS pixels. */
export interface VerticalSpan {
  top: number;
  bottom: number;
}

/**
 * Return how far to scroll content so `target` sits inside `area` with `margin` around it, in CSS pixels; positive
 * scrolls the content up. A target taller than the area keeps its top visible.
 */
export function revealScrollDelta(target: VerticalSpan, area: VerticalSpan, margin: number): number {
  const top = area.top + margin;
  const bottom = area.bottom - margin;
  if (bottom <= top) return 0;
  if (target.top < top) return target.top - top;
  if (target.bottom > bottom) return Math.min(target.bottom - bottom, target.top - top);
  return 0;
}

/** Shortest and longest time a closing sheet takes to leave the screen, in milliseconds. */
export const BOTTOM_SHEET_EXIT_MIN_MS = 140;
export const BOTTOM_SHEET_EXIT_MAX_MS = 260;

/** How a closing sheet travels its remaining distance off screen. */
export interface BottomSheetExitMotion {
  /** Duration in milliseconds. */
  duration: number;
  /** Progress along the distance at time `t`, both from 0 to 1. */
  easing: (t: number) => number;
}

/**
 * Return the motion that carries a sheet `distance` pixels off screen after a release at `speed` pixels per
 * millisecond downward. The sheet leaves at the finger's speed and keeps it, or speeds up when the finger was slow, so
 * the close never pauses between the release and the exit. A close with no fling, as from a button, speeds up from
 * rest.
 */
export function bottomSheetExitMotion(distance: number, speed: number): BottomSheetExitMotion {
  const travel = Math.max(0, distance);
  const fling = Math.max(0, speed);
  const natural = fling > 0 ? travel / fling : BOTTOM_SHEET_EXIT_MAX_MS;
  const duration = clamp(natural, BOTTOM_SHEET_EXIT_MIN_MS, BOTTOM_SHEET_EXIT_MAX_MS);
  // Starting slope of the progress curve that matches the release speed; a quadratic with this slope stays monotonic up to 2.
  const slope = travel > 0 ? clamp((fling * duration) / travel, 0, 2) : 0;
  return { duration, easing: (t) => slope * t + (1 - slope) * t * t };
}
