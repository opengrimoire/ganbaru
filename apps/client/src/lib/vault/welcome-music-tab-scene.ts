/**
 * Timing for the scene that turns on a music service in the browser extension: the pointer opens the browser's extensions
 * menu, picks Ganbaru, turns the switch on, and allows the browser's question. The question closes the popup, as a real
 * browser does, so the pointer opens it once more to show the switch on. Every moment is derived from the milliseconds
 * elapsed since the scene started, so a frame is a pure function of time and the reduced-motion still is the last frame.
 */

import { cursorClick, cursorRest, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, filmSpan } from "./welcome-film";

/** When each click lands. */
const MENU_TAP = 1300;
const POPUP_TAP = 2700;
const SWITCH_TAP = 4500;
const ALLOW_TAP = 6700;
const MENU_AGAIN_TAP = 8200;
const POPUP_AGAIN_TAP = 9500;
/** How long the switch and every menu, popup, and question take to change. */
const SWITCH_MS = 160;
const SURFACE_MS = 140;
/** When the browser asks, a moment after the switch turned, which also closes the popup. */
const ASKED = SWITCH_TAP + 320;
/** How long the switch rests on before the scene's own hold, which every looping scene adds. */
const END_REST_MS = 700;

/** Moments of the scene, in milliseconds from its start. */
export const MUSIC_TAB_BEATS = {
  menuTap: MENU_TAP,
  popupTap: POPUP_TAP,
  switchTap: SWITCH_TAP,
  asked: ASKED,
  allowTap: ALLOW_TAP,
  menuAgainTap: MENU_AGAIN_TAP,
  popupAgainTap: POPUP_AGAIN_TAP,
  end: POPUP_AGAIN_TAP + SURFACE_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. */
export const MUSIC_TAB_CURSOR_TARGETS = {
  page: "music-tab-page",
  menu: "music-tab-extensions-menu",
  extension: "music-tab-extension",
  switch: "music-tab-switch",
  allow: "music-tab-allow",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const MUSIC_TAB_CURSOR: WelcomeCursorScript = [
  cursorRest(MUSIC_TAB_CURSOR_TARGETS.page, 0, { stays: true }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.menu, MENU_TAP, { stays: true }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.extension, POPUP_TAP, { stays: true, after: MENU_TAP + SURFACE_MS }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.switch, SWITCH_TAP, { glyph: "pointer", stays: true, after: POPUP_TAP + SURFACE_MS }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.allow, ALLOW_TAP, { stays: true, after: ASKED + SURFACE_MS }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.menu, MENU_AGAIN_TAP, { stays: true, after: ALLOW_TAP + SURFACE_MS }),
  cursorClick(MUSIC_TAB_CURSOR_TARGETS.extension, POPUP_AGAIN_TAP, { stays: true, after: MENU_AGAIN_TAP + SURFACE_MS }),
];

/** One frame of the scene, each number from 0 to 1. */
export interface MusicTabSceneFrame {
  /** How far the browser's extensions menu shows. */
  menu: number;
  /** How far the extension's popup shows, and how far its switch is on. */
  popup: number;
  enabled: number;
  /** How far the browser's question shows. */
  question: number;
}

/** The scene at `elapsed`. */
export function musicTabSceneFrame(elapsed: number): MusicTabSceneFrame {
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  const shown = (from: number, to: number) => eased(from, SURFACE_MS) * (1 - eased(to, SURFACE_MS));
  return {
    menu: Math.max(shown(MENU_TAP, POPUP_TAP), shown(MENU_AGAIN_TAP, POPUP_AGAIN_TAP)),
    popup: Math.max(shown(POPUP_TAP, ASKED), eased(POPUP_AGAIN_TAP, SURFACE_MS)),
    enabled: eased(SWITCH_TAP, SWITCH_MS),
    question: shown(ASKED, ALLOW_TAP),
  };
}
