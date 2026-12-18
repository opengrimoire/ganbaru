/**
 * Timing for the welcome scene about the browser extension: on a browser's extensions page, the pointer turns on
 * developer mode, clicks the button that loads an extension, picks its folder, and Ganbaru joins the list. Every moment
 * is derived from the milliseconds elapsed since the scene started, so a frame is a pure function of time and the
 * reduced-motion still is simply the last frame.
 */

import { cursorClick, cursorRest, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, FILM_TAP_MS, filmPress, filmSpan } from "./welcome-film";

/** When each click lands. */
const DEVELOPER_TAP = 1500;
const LOAD_TAP = 3000;
const OPEN_TAP = 4700;
/** How long a switch, the revealed buttons, the folder dialog, and the new card take to change. */
const SWITCH_MS = 160;
const REVEAL_MS = 260;
const DIALOG_MS = 180;
const CARD_MS = 360;
const ADDED = OPEN_TAP + DIALOG_MS;
const END_REST_MS = 1800;

/** Moments of the scene, in milliseconds from its start. */
export const EXTENSION_BEATS = {
  developerTap: DEVELOPER_TAP,
  loadTap: LOAD_TAP,
  openTap: OPEN_TAP,
  added: ADDED,
  end: ADDED + CARD_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. */
export const EXTENSION_CURSOR_TARGETS = {
  page: "extension-page",
  developer: "extension-developer",
  load: "extension-load",
  open: "extension-open",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const EXTENSION_CURSOR: WelcomeCursorScript = [
  cursorRest(EXTENSION_CURSOR_TARGETS.page, 0, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.developer, DEVELOPER_TAP, { glyph: "pointer", stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.load, LOAD_TAP, { glyph: "pointer", stays: true, after: DEVELOPER_TAP + REVEAL_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.open, OPEN_TAP, { glyph: "pointer", after: LOAD_TAP + DIALOG_MS }),
];

/** One frame of the scene, each value from 0 to 1. */
export interface ExtensionSceneFrame {
  /** How far the developer mode switch is on. */
  developer: number;
  /** How far the row with the load button has opened under the page's title. */
  actions: number;
  /** How far the folder dialog shows. */
  dialog: number;
  /** How far Ganbaru's card shows in the list. */
  card: number;
  /** How far the load button, and the dialog's open button, are pressed in. */
  loadPress: number;
  openPress: number;
}

/** The scene at `elapsed`. */
export function extensionSceneFrame(elapsed: number): ExtensionSceneFrame {
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  return {
    developer: eased(DEVELOPER_TAP, SWITCH_MS),
    actions: eased(DEVELOPER_TAP, REVEAL_MS),
    dialog: eased(LOAD_TAP, DIALOG_MS) * (1 - eased(OPEN_TAP, DIALOG_MS)),
    card: eased(ADDED, CARD_MS),
    loadPress: filmPress(elapsed, LOAD_TAP - FILM_TAP_MS, LOAD_TAP),
    openPress: filmPress(elapsed, OPEN_TAP - FILM_TAP_MS, OPEN_TAP),
  };
}
