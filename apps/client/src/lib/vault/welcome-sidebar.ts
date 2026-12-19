/**
 * The sidebar moments the Chat and Notes welcome scenes share. On a phone a swipe pushes the page aside and uncovers
 * the sidebar under it, and on desktop the rail at the page's side opens into the explorer.
 */

import { welcomeSwipeDrags, type WelcomeSwipeDrag } from "./welcome-cursor";
import { easeInOutCubic, easeInOutSine, filmSpan } from "./welcome-film";

/** The part of the phone drawing a sideways swipe presses on, and the page column the finger then holds. */
export const WELCOME_PHONE_AREA_TARGET = "phone-page-area";
export const WELCOME_PHONE_PAGE_TARGET = "phone-page";

/** Where on the phone drawing a swipe to the right and one to the left go down, with the room each needs ahead of it. */
export const WELCOME_SWIPE_RIGHT_ANCHOR = [0.08, 0.62] as const;
export const WELCOME_SWIPE_LEFT_ANCHOR = [0.92, 0.62] as const;

/** The desktop rail's button that opens the explorer, and the explorer's button that folds it back. */
export const WELCOME_EXPLORER_EXPAND_TARGET = "explorer-expand";
export const WELCOME_EXPLORER_COLLAPSE_TARGET = "explorer-collapse";

/** How long a phone swipe moves the page for, how long the page takes to settle back after a tap, and how long the desktop explorer takes to open or fold. */
export const WELCOME_DRAWER_SWIPE_MS = 550;
export const WELCOME_DRAWER_SETTLE_MS = 300;
export const WELCOME_EXPLORER_FOLD_MS = 180;

/** The single drag that moves the phone's page by the whole drawer, whose movement starts at `moveStart`. */
export function welcomeDrawerSwipe(moveStart: number): readonly WelcomeSwipeDrag[] {
  const [drag] = welcomeSwipeDrags(0, 1, WELCOME_DRAWER_SWIPE_MS);
  return welcomeSwipeDrags(moveStart - drag.move.start, 1, WELCOME_DRAWER_SWIPE_MS);
}

/** How far a swipe has moved the phone's page, from 0 to 1. */
export function welcomeDrawerSwiped(elapsed: number, drags: readonly WelcomeSwipeDrag[]): number {
  return Math.max(0, ...drags.map((drag) => easeInOutSine(filmSpan(elapsed, drag.move.start, drag.move.end))));
}

/** How far the phone's page has settled back over the sidebar after a tap at `start`, from 0 to 1. */
export function welcomeDrawerSettled(elapsed: number, start: number): number {
  return 1 - (1 - filmSpan(elapsed, start, start + WELCOME_DRAWER_SETTLE_MS)) ** 3;
}

/** How far the desktop explorer has opened after a click at `start`, from 0 to 1. */
export function welcomeExplorerMoved(elapsed: number, start: number): number {
  return easeInOutCubic(filmSpan(elapsed, start, start + WELCOME_EXPLORER_FOLD_MS));
}
