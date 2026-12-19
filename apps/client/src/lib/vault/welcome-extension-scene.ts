/**
 * Timing for the welcome scene about the browser extension, which plays the whole setup: from an empty new tab, the
 * pointer opens the address bar's context menu and pastes the extensions page's address to go there, turns on developer
 * mode, drags the extension's folder in from the file manager, closes that window, and turns Ganbaru on in the list. Every moment is
 * derived from the milliseconds elapsed since the scene started, so a frame is a pure function of time and the
 * reduced-motion still is simply the last frame.
 */

import { cursorClick, cursorRest, WELCOME_CURSOR_REST_MS, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, filmSpan } from "./welcome-film";

/** When each click lands, the first of them a right click on the address bar, and when the folder is taken and dropped. */
const ADDRESS_TAP = 1300;
const PASTE_TAP = 2900;
const DEVELOPER_TAP = 4400;
const FILES_OPEN = 5100;
const GRAB = 6500;
const DRAG_START = 6650;
const DRAG_END = 7750;
const DROP = 8100;
const CLOSE_TAP = 9500;
const ENABLE_TAP = 11000;
/** How long a switch, the context menu, the revealed buttons, the file manager, and the new card take to change. */
const SWITCH_MS = 160;
const MENU_MS = 120;
const REVEAL_MS = 260;
const FILES_MS = 220;
const CARD_MS = 360;
/** When the browser lists the dropped extension, a moment after the drop. */
const ADDED = DROP + 220;
/** How long the enabled extension rests before the scene's own hold, which every looping scene adds. */
const END_REST_MS = 700;

/** Moments of the scene, in milliseconds from its start. */
export const EXTENSION_BEATS = {
  addressTap: ADDRESS_TAP,
  pasteTap: PASTE_TAP,
  developerTap: DEVELOPER_TAP,
  filesOpen: FILES_OPEN,
  grab: GRAB,
  drop: DROP,
  added: ADDED,
  closeTap: CLOSE_TAP,
  enableTap: ENABLE_TAP,
  end: ENABLE_TAP + SWITCH_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. */
export const EXTENSION_CURSOR_TARGETS = {
  page: "extension-page",
  address: "extension-address",
  paste: "extension-paste",
  developer: "extension-developer",
  folder: "extension-folder",
  drop: "extension-drop",
  close: "extension-files-close",
  enable: "extension-enable",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const EXTENSION_CURSOR: WelcomeCursorScript = [
  cursorRest(EXTENSION_CURSOR_TARGETS.page, 0, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.address, ADDRESS_TAP, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.paste, PASTE_TAP, { stays: true, after: ADDRESS_TAP + MENU_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.developer, DEVELOPER_TAP, { glyph: "pointer", stays: true, after: PASTE_TAP }),
  cursorRest(EXTENSION_CURSOR_TARGETS.folder, GRAB - WELCOME_CURSOR_REST_MS, { stays: true, after: FILES_OPEN + FILES_MS }),
  {
    target: EXTENSION_CURSOR_TARGETS.drop,
    depart: DRAG_START,
    arrive: DRAG_END,
    press: { start: GRAB, end: DROP },
    stays: true,
  },
  cursorClick(EXTENSION_CURSOR_TARGETS.close, CLOSE_TAP, { stays: true, after: ADDED + CARD_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.enable, ENABLE_TAP, { glyph: "pointer", stays: true, after: CLOSE_TAP + FILES_MS }),
];

/** What the browser shows: an empty new tab, or the extensions page in that tab. */
export type ExtensionScenePage = "newTab" | "extensions";

/** One frame of the scene, each number from 0 to 1. */
export interface ExtensionSceneFrame {
  page: ExtensionScenePage;
  /** How far the address bar's context menu shows. */
  menu: number;
  /** How far the developer mode switch is on. */
  developer: number;
  /** How far the row of developer buttons has opened under the page's title. */
  actions: number;
  /** How far the file manager's window shows over the browser. */
  files: number;
  /** Whether the pointer holds the extension folder, and whether it has carried it over the page. */
  dragging: boolean;
  over: boolean;
  /** How far Ganbaru's card shows in the list, and how far its switch is on. */
  card: number;
  enabled: number;
}

/** The scene at `elapsed`. */
export function extensionSceneFrame(elapsed: number): ExtensionSceneFrame {
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  return {
    page: elapsed >= PASTE_TAP ? "extensions" : "newTab",
    menu: eased(ADDRESS_TAP, MENU_MS) * (1 - eased(PASTE_TAP, MENU_MS)),
    developer: eased(DEVELOPER_TAP, SWITCH_MS),
    actions: eased(DEVELOPER_TAP, REVEAL_MS),
    files: eased(FILES_OPEN, FILES_MS) * (1 - eased(CLOSE_TAP, FILES_MS)),
    dragging: elapsed >= DRAG_START && elapsed < DROP,
    over: elapsed >= (DRAG_START + DRAG_END) / 2 && elapsed < DROP,
    card: eased(ADDED, CARD_MS),
    enabled: eased(ENABLE_TAP, SWITCH_MS),
  };
}
