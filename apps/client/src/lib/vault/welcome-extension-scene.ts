/**
 * Timing for the welcome scene about the browser extension, which plays the whole setup: from an empty new tab, the
 * pointer reaches the extensions page through the browser's menu, turns on developer mode, loads the extension's
 * folder, and turns Ganbaru on in the list. Every moment is derived from the milliseconds elapsed since the scene
 * started, so a frame is a pure function of time and the reduced-motion still is simply the last frame.
 */

import { cursorClick, cursorRest, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, FILM_TAP_MS, filmPress, filmSpan } from "./welcome-film";

/** When each click lands, and when the pointer reaches the menu's row that opens its submenu on hover. */
const MENU_TAP = 1300;
const SUBMENU_HOVER = 2200;
const MANAGE_TAP = 3300;
const DEVELOPER_TAP = 4800;
const LOAD_TAP = 6200;
const PICK_TAP = 7600;
const SELECT_TAP = 8800;
const ENABLE_TAP = 10600;
/** How long a switch, a menu, the revealed buttons, the folder dialog, and the new card take to change. */
const SWITCH_MS = 160;
const MENU_MS = 120;
const REVEAL_MS = 260;
const DIALOG_MS = 180;
const CARD_MS = 360;
const ADDED = SELECT_TAP + DIALOG_MS;
/** How long the enabled extension rests before the scene's own hold, which every looping scene adds. */
const END_REST_MS = 700;

/** Moments of the scene, in milliseconds from its start. */
export const EXTENSION_BEATS = {
  menuTap: MENU_TAP,
  submenuHover: SUBMENU_HOVER,
  manageTap: MANAGE_TAP,
  developerTap: DEVELOPER_TAP,
  loadTap: LOAD_TAP,
  pickTap: PICK_TAP,
  selectTap: SELECT_TAP,
  added: ADDED,
  enableTap: ENABLE_TAP,
  end: ENABLE_TAP + SWITCH_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. */
export const EXTENSION_CURSOR_TARGETS = {
  page: "extension-page",
  menu: "extension-menu",
  submenu: "extension-submenu",
  manage: "extension-manage",
  developer: "extension-developer",
  load: "extension-load",
  folder: "extension-folder",
  select: "extension-select",
  enable: "extension-enable",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const EXTENSION_CURSOR: WelcomeCursorScript = [
  cursorRest(EXTENSION_CURSOR_TARGETS.page, 0, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.menu, MENU_TAP, { stays: true }),
  cursorRest(EXTENSION_CURSOR_TARGETS.submenu, SUBMENU_HOVER, { stays: true, after: MENU_TAP + MENU_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.manage, MANAGE_TAP, { stays: true, after: SUBMENU_HOVER + MENU_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.developer, DEVELOPER_TAP, { glyph: "pointer", stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.load, LOAD_TAP, { glyph: "pointer", stays: true, after: DEVELOPER_TAP + REVEAL_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.folder, PICK_TAP, { stays: true, after: LOAD_TAP + DIALOG_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.select, SELECT_TAP, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.enable, ENABLE_TAP, { glyph: "pointer", stays: true, after: ADDED + CARD_MS }),
];

/** What the browser shows: an empty new tab, or the extensions page in that tab. */
export type ExtensionScenePage = "newTab" | "extensions";

/** One frame of the scene, each number from 0 to 1. */
export interface ExtensionSceneFrame {
  page: ExtensionScenePage;
  /** How far the browser's menu shows, and the submenu of its extensions row. */
  menu: number;
  submenu: number;
  /** How far the developer mode switch is on. */
  developer: number;
  /** How far the row with the load button has opened under the page's title. */
  actions: number;
  /** How far the folder dialog shows. */
  dialog: number;
  /** Whether the extension folder is picked in the dialog. */
  picked: boolean;
  /** How far Ganbaru's card shows in the list, and how far its switch is on. */
  card: number;
  enabled: number;
  /** How far the load button, and the dialog's select button, are pressed in. */
  loadPress: number;
  selectPress: number;
}

/** The scene at `elapsed`. */
export function extensionSceneFrame(elapsed: number): ExtensionSceneFrame {
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  const menuOpen = 1 - eased(MANAGE_TAP, MENU_MS);
  return {
    page: elapsed >= MANAGE_TAP ? "extensions" : "newTab",
    menu: eased(MENU_TAP, MENU_MS) * menuOpen,
    submenu: eased(SUBMENU_HOVER, MENU_MS) * menuOpen,
    developer: eased(DEVELOPER_TAP, SWITCH_MS),
    actions: eased(DEVELOPER_TAP, REVEAL_MS),
    dialog: eased(LOAD_TAP, DIALOG_MS) * (1 - eased(SELECT_TAP, DIALOG_MS)),
    picked: elapsed >= PICK_TAP,
    card: eased(ADDED, CARD_MS),
    enabled: eased(ENABLE_TAP, SWITCH_MS),
    loadPress: filmPress(elapsed, LOAD_TAP - FILM_TAP_MS, LOAD_TAP),
    selectPress: filmPress(elapsed, SELECT_TAP - FILM_TAP_MS, SELECT_TAP),
  };
}
