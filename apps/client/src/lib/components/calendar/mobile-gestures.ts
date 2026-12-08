import { touchMovedBeyondSlop } from "$lib/utils/touch-hold";

export type CalendarSwipeAxis = "horizontal" | "vertical" | null;
export type CalendarSwipeDirection = "back" | "forward";

/** How much a stroke must favor the horizontal before it moves the view instead of scrolling. */
const SWIPE_AXIS_RATIO = 1.7;
/** Share of the view width the finger must carry the neighbor period past to keep it on release. */
const SWIPE_COMMIT_FRACTION = 0.5;
/** Release speed, in pixels per millisecond, that reads as a fling. */
const SWIPE_FLING_VELOCITY = 0.7;
/** Travel a fling needs, so a twitch at the start of a vertical scroll never turns the page. */
const SWIPE_FLING_MIN_PX = 56;
/** Settle duration bounds: short hops stay quick, full-width settles stay readable. */
const SWIPE_SETTLE_MIN_MS = 180;
const SWIPE_SETTLE_MAX_MS = 340;
/** Settle speed floor for a fling, in pixels per millisecond, so a fast flick keeps its momentum. */
const SWIPE_SETTLE_FLING_FACTOR = 2.2;

export interface CalendarSwipeReleaseInput {
  /** Finger travel from the press, positive to the right. */
  deltaX: number;
  /** Finger speed at release, in pixels per millisecond, positive to the right. */
  velocityX: number;
  viewportWidth: number;
}

export interface CalendarSwipeSettleInput {
  /** Current offset of the view, in pixels. */
  fromOffset: number;
  /** Offset the view settles at, in pixels. */
  toOffset: number;
  velocityX: number;
  viewportWidth: number;
}

export function calendarSwipeAxis(deltaX: number, deltaY: number): CalendarSwipeAxis {
  if (!touchMovedBeyondSlop(deltaX, deltaY)) return null;
  return Math.abs(deltaX) > Math.abs(deltaY) * SWIPE_AXIS_RATIO ? "horizontal" : "vertical";
}

export function calendarSwipeDirection(deltaX: number): CalendarSwipeDirection | null {
  if (deltaX === 0) return null;
  return deltaX < 0 ? "forward" : "back";
}

/**
 * Decides where a released swipe settles. A fling turns the page toward the finger's motion, a fling
 * against the drag returns it, and a slow release keeps whichever period fills most of the view.
 *
 * @returns The period to move to, or null to return to the current one.
 */
export function calendarSwipeRelease(input: CalendarSwipeReleaseInput): CalendarSwipeDirection | null {
  const direction = calendarSwipeDirection(input.deltaX);
  if (!direction) return null;
  if (Math.abs(input.velocityX) >= SWIPE_FLING_VELOCITY) {
    const sameWay = Math.sign(input.velocityX) === Math.sign(input.deltaX);
    return sameWay && Math.abs(input.deltaX) >= SWIPE_FLING_MIN_PX ? direction : null;
  }
  return Math.abs(input.deltaX) >= input.viewportWidth * SWIPE_COMMIT_FRACTION ? direction : null;
}

/**
 * Milliseconds the view takes to glide from where the finger left it to its resting offset: longer
 * for a longer way, and shorter when a fast release would otherwise slow down.
 */
export function calendarSwipeSettleDuration(input: CalendarSwipeSettleInput): number {
  const distance = Math.abs(input.toOffset - input.fromOffset);
  if (distance === 0) return 0;
  const width = Math.max(1, input.viewportWidth);
  const byDistance = SWIPE_SETTLE_MIN_MS + (SWIPE_SETTLE_MAX_MS - SWIPE_SETTLE_MIN_MS) * Math.min(1, distance / width);
  const speed = Math.abs(input.velocityX);
  const byMomentum = speed > 0 ? (distance / speed) * SWIPE_SETTLE_FLING_FACTOR : Number.POSITIVE_INFINITY;
  return Math.round(Math.max(SWIPE_SETTLE_MIN_MS, Math.min(byDistance, byMomentum)));
}
