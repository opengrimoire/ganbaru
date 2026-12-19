import { hexToRgb, rgbToHex } from "$lib/color/math";
import { BOTTOM_SHEET_PROJECTION_MS, BOTTOM_SHEET_SETTLE_MS, bottomSheetReleaseVelocity } from "$lib/mobile/bottom-sheet";

/** The screen edge a side drawer rests at: the sidebar at the start, the tabs at the end. */
export type SideDrawerSide = "start" | "end";

/** Where a side drawer rests: past the screen edge beside the page, or on screen with the page pushed aside. */
export type SideDrawerRest = "open" | "closed";

/**
 * A finger position at a moment, used to measure release velocity. Positions and offsets below are measured along the
 * direction that reveals the drawer, so the same math serves both sides.
 */
export interface SideDrawerSample {
  x: number;
  time: number;
}

/** Duration of the drawer settling open or closed after a release, in milliseconds. */
export const SIDE_DRAWER_SETTLE_MS = BOTTOM_SHEET_SETTLE_MS;
/** Curve of that settle, which carries on from the finger's speed and eases into place. */
export const SIDE_DRAWER_SETTLE_EASING = "cubic-bezier(0.2, 0.8, 0.2, 1)";
/** Duration of the drawer opening or closing from a button, a tap on the page, or Back, in milliseconds. */
export const SIDE_DRAWER_TRAVEL_MS = 400;
/** Curve of that travel, which starts from a standstill, so it eases in as well as out. */
export const SIDE_DRAWER_TRAVEL_EASING = "cubic-bezier(0.4, 0, 0.2, 1)";
/** Release speed, in CSS pixels per millisecond, past which a flick decides the rest by its direction alone. */
export const SIDE_DRAWER_FLING_VELOCITY = 0.4;
/** Strength of the shade over the pushed page once the drawer is open. */
export const SIDE_DRAWER_PAGE_SHADE = 0.3;
/** How much a drag must favor the horizontal axis before the drawer takes it from vertical scrolling. */
const SIDE_DRAWER_AXIS_RATIO = 1.2;

/** Return the screen direction that reveals the drawer at `side`: right for the start side, left for the end side. */
export function sideDrawerDirection(side: SideDrawerSide): 1 | -1 {
  return side === "start" ? 1 : -1;
}

/**
 * Return which closed drawer a touch that has moved past the slop opens: a mostly horizontal drag to the right reveals
 * the start side and one to the left reveals the end side. Mostly vertical drags stay with scrolling.
 */
export function sideDrawerClosedDragSide(deltaX: number, deltaY: number): SideDrawerSide | null {
  if (Math.abs(deltaX) <= Math.abs(deltaY) * SIDE_DRAWER_AXIS_RATIO) return null;
  return deltaX > 0 ? "start" : "end";
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/** Return how far the page sits pushed aside while a drag that began at `startOffset` has moved `deltaX`. */
export function sideDrawerDragOffset(startOffset: number, deltaX: number, width: number): number {
  return clamp(startOffset + deltaX, 0, Math.max(0, width));
}

/**
 * Return whether a touch that has moved past the slop is a drag the drawer takes: mostly horizontal, and toward the
 * rest the drawer is not in, so a closed drawer takes drags that reveal it and an open one drags that hide it.
 */
export function sideDrawerClaimsDrag(deltaX: number, deltaY: number, rest: SideDrawerRest): boolean {
  if (Math.abs(deltaX) <= Math.abs(deltaY) * SIDE_DRAWER_AXIS_RATIO) return false;
  return rest === "closed" ? deltaX > 0 : deltaX < 0;
}

/** Return the release velocity in CSS pixels per millisecond, positive while the finger moves toward revealing. */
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

/**
 * Return the shade color that, at `SIDE_DRAWER_PAGE_SHADE` over `page`, gives `drawer`. The page and the drawer beside it
 * then keep one shared background all the way between the two colors. A drawer color the shade cannot reach gets the
 * nearest one, and colors that are not hex get black.
 */
export function sideDrawerPageShadeColor(page: string, drawer: string): string {
  const from = hexToRgb(page);
  const to = hexToRgb(drawer);
  if (!from || !to) return "#000000";
  const channel = (start: number, end: number) =>
    clamp(Math.round((end - start * (1 - SIDE_DRAWER_PAGE_SHADE)) / SIDE_DRAWER_PAGE_SHADE), 0, 255);
  return rgbToHex(channel(from.r, to.r), channel(from.g, to.g), channel(from.b, to.b));
}

/** Return the page shade color for the theme now on screen. */
export function themedSideDrawerPageShadeColor(): string {
  const theme = getComputedStyle(document.documentElement);
  return sideDrawerPageShadeColor(theme.getPropertyValue("--cal-bg").trim(), theme.getPropertyValue("--sidebar").trim());
}

/** Return how open the drawer is from its offset, from 0 closed to 1 open. */
export function sideDrawerProgress(offset: number, width: number): number {
  return width > 0 ? clamp(offset / width, 0, 1) : 0;
}
