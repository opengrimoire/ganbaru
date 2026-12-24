/**
 * Pure math for the two-finger pinch that zooms the Calendar's hours: the hour height follows the
 * vertical distance between the fingers, resists past the first and last zoom levels, and settles
 * on a zoom level when the fingers lift.
 */
import { CALENDAR_ZOOM_PERCENT_LEVELS, calendarZoomHourHeightForPercent } from "./zoom-levels";

/** Hour heights of the Calendar's zoom levels, smallest first. */
export const CALENDAR_ZOOM_HOUR_HEIGHTS: readonly number[] = CALENDAR_ZOOM_PERCENT_LEVELS.map(
  (percent) => calendarZoomHourHeightForPercent(percent),
);

/**
 * Smallest vertical finger distance the pinch measures from, in pixels. Fingers placed side by side
 * have almost no vertical distance, and dividing by it would make a tiny movement zoom wildly.
 */
export const PINCH_MIN_SPAN_PX = 60;

/** How strongly the hour height resists past the first and last zoom levels; smaller resists more. */
const PINCH_OVERSHOOT_EXPONENT = 0.3;

/** How far ahead the release speed carries the pinch when choosing the zoom level it settles on. */
const PINCH_SETTLE_PROJECTION_MS = 120;

/** The vertical finger distance a pinch measures, never below {@link PINCH_MIN_SPAN_PX}. */
export function pinchSpan(firstY: number, secondY: number): number {
  return Math.max(PINCH_MIN_SPAN_PX, Math.abs(firstY - secondY));
}

/**
 * The hour height while pinching: the starting height scaled by how much the finger distance grew,
 * with growing resistance past the first and last zoom levels so the edge is felt, not hit.
 *
 * @param startHeight Hour height when the second finger landed.
 * @param startSpan Finger distance then, from {@link pinchSpan}.
 * @param span Finger distance now, from {@link pinchSpan}.
 * @param levels Zoom level hour heights, smallest first.
 */
export function pinchHourHeight(
  startHeight: number,
  startSpan: number,
  span: number,
  levels: readonly number[] = CALENDAR_ZOOM_HOUR_HEIGHTS,
): number {
  const raw = startHeight * (span / startSpan);
  const min = levels[0];
  const max = levels[levels.length - 1];
  if (raw > max) return max * Math.pow(raw / max, PINCH_OVERSHOOT_EXPONENT);
  if (raw < min) return min * Math.pow(raw / min, PINCH_OVERSHOOT_EXPONENT);
  return raw;
}

/**
 * The zoom level a released pinch settles on: of the two levels around the height, the one nearest
 * the height the pinch was heading to, measured in ratios so 50% to 75% weighs as much as 200% to
 * 300%. A quick release carries on to the next level but never skips one.
 *
 * @param height Hour height when the fingers lifted.
 * @param growthPerMs Release speed as the change of the height's natural logarithm per millisecond,
 *   positive while the fingers were spreading.
 * @param levels Zoom level hour heights, smallest first.
 * @returns The index of the level in `levels`.
 */
export function pinchSettleLevelIndex(
  height: number,
  growthPerMs: number,
  levels: readonly number[] = CALENDAR_ZOOM_HOUR_HEIGHTS,
): number {
  const projected = Math.log(height) + growthPerMs * PINCH_SETTLE_PROJECTION_MS;
  const above = levels.findIndex((level) => level >= height);
  if (above === -1) return levels.length - 1;
  if (above === 0) return 0;
  let best = above;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (const index of [above - 1, above]) {
    const distance = Math.abs(Math.log(levels[index]) - projected);
    if (distance < bestDistance) {
      best = index;
      bestDistance = distance;
    }
  }
  return best;
}

/** Where the hours sit in a scrolling Calendar view, for keeping one time under a point. */
export interface PinchScrollFrame {
  /** Distance from the top of the scrolled content to midnight, such as an all-day area above it. */
  hoursTop: number;
  /** Visible height of the scroll view. */
  viewportHeight: number;
}

/** The minute of the day under a point `pointY` pixels below the top of the scroll view. */
export function minuteAtViewportPoint(
  scrollTop: number,
  pointY: number,
  hourHeight: number,
  frame: PinchScrollFrame,
): number {
  return ((scrollTop + pointY - frame.hoursTop) / hourHeight) * 60;
}

/**
 * The scroll position that puts `minute` at `pointY` pixels below the top of the scroll view when an
 * hour is `hourHeight` pixels tall, kept within the scrollable range.
 */
export function scrollTopKeepingMinuteAt(
  minute: number,
  pointY: number,
  hourHeight: number,
  frame: PinchScrollFrame,
): number {
  const target = frame.hoursTop + (minute / 60) * hourHeight - pointY;
  const maxScroll = Math.max(0, frame.hoursTop + 24 * hourHeight - frame.viewportHeight);
  return Math.max(0, Math.min(target, maxScroll));
}
