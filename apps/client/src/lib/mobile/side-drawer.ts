import { BOTTOM_SHEET_PROJECTION_MS, BOTTOM_SHEET_SETTLE_MS, bottomSheetReleaseVelocity } from "$lib/mobile/bottom-sheet";

/** Where a side drawer rests: hidden under the page, or revealed with the page pushed aside. */
export type SideDrawerRest = "open" | "closed";

/** A finger position at a moment, used to measure release velocity. */
export interface SideDrawerSample {
  x: number;
  time: number;
}

/** Duration of the drawer settling open or closed after a release or a button, in milliseconds. */
export const SIDE_DRAWER_SETTLE_MS = BOTTOM_SHEET_SETTLE_MS;
/** Curve of that settle, which carries on from the finger's speed and eases into place. */
export const SIDE_DRAWER_SETTLE_EASING = "cubic-bezier(0.2, 0.8, 0.2, 1)";
/** Release speed, in CSS pixels per millisecond, past which a flick decides the rest by its direction alone. */
export const SIDE_DRAWER_FLING_VELOCITY = 0.4;
/** Darkness over the sidebar while the page still covers it, fading as the drawer opens. */
export const SIDE_DRAWER_SIDEBAR_SHADE = 0.6;
/** Darkness over the pushed page once the drawer is open. */
export const SIDE_DRAWER_PAGE_SHADE = 0.3;
/** How much a drag must favor the horizontal axis before the drawer takes it from vertical scrolling. */
const SIDE_DRAWER_AXIS_RATIO = 1.2;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/** Return how far the page sits pushed aside while a drag that began at `startOffset` has moved `deltaX`. */
export function sideDrawerDragOffset(startOffset: number, deltaX: number, width: number): number {
  return clamp(startOffset + deltaX, 0, Math.max(0, width));
}

/**
 * Return whether a touch that has moved past the slop is a drag the drawer takes: mostly horizontal, and toward the
 * rest the drawer is not in, so a closed drawer takes drags to the right and an open one drags to the left.
 */
export function sideDrawerClaimsDrag(deltaX: number, deltaY: number, rest: SideDrawerRest): boolean {
  if (Math.abs(deltaX) <= Math.abs(deltaY) * SIDE_DRAWER_AXIS_RATIO) return false;
  return rest === "closed" ? deltaX > 0 : deltaX < 0;
}

/** Return the release velocity in CSS pixels per millisecond, positive while the finger moves right and opens. */
export function sideDrawerReleaseVelocity(samples: readonly SideDrawerSample[]): number {
  return bottomSheetReleaseVelocity(samples.map((sample) => ({ y: -sample.x, time: sample.time })));
}

/**
 * Return where a drawer released with the page pushed `offset` aside at `velocity` comes to rest: a flick follows its
 * direction, and a slow release goes to whichever rest its projected position is nearer to.
 */
export function settleSideDrawer(offset: number, velocity: number, width: number): SideDrawerRest {
  if (velocity >= SIDE_DRAWER_FLING_VELOCITY) return "open";
  if (velocity <= -SIDE_DRAWER_FLING_VELOCITY) return "closed";
  const projected = offset + velocity * BOTTOM_SHEET_PROJECTION_MS;
  return projected >= width / 2 ? "open" : "closed";
}

/** Return how open the drawer is from its offset, from 0 closed to 1 open. */
export function sideDrawerProgress(offset: number, width: number): number {
  return width > 0 ? clamp(offset / width, 0, 1) : 0;
}
