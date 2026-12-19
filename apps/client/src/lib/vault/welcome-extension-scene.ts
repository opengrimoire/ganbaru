/**
 * Timing for the welcome scene about the browser extension, which plays the whole setup: the extensions page's address
 * is pasted into an empty new tab and opened, then the pointer turns on developer mode, drags the extension's folder in
 * from the file manager, and turns Ganbaru on in the list. Every moment is derived from the milliseconds elapsed since
 * the scene started, so a frame is a pure function of time and the reduced-motion still is simply the last frame.
 */

import { cursorClick, cursorRest, WELCOME_CURSOR_REST_MS, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, filmSpan } from "./welcome-film";

/** When the address is pasted and opened, when each click lands, and when the folder is taken and dropped. */
const PASTE = 1000;
const OPEN = 2000;
const DEVELOPER_TAP = 3500;
const FILES_OPEN = 4200;
const GRAB = 5600;
const DRAG_START = 5750;
const DRAG_END = 6850;
const DROP = 7200;
const ENABLE_TAP = 9000;
/** How long a switch, the revealed buttons, the file manager, and the new card take to change. */
const SWITCH_MS = 160;
const REVEAL_MS = 260;
const FILES_MS = 220;
const CARD_MS = 360;
const ADDED = DROP + FILES_MS;
/** How long the enabled extension rests before the scene's own hold, which every looping scene adds. */
const END_REST_MS = 700;

/** Moments of the scene, in milliseconds from its start. */
export const EXTENSION_BEATS = {
  paste: PASTE,
  open: OPEN,
  developerTap: DEVELOPER_TAP,
  filesOpen: FILES_OPEN,
  grab: GRAB,
  drop: DROP,
  added: ADDED,
  enableTap: ENABLE_TAP,
  end: ENABLE_TAP + SWITCH_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. */
export const EXTENSION_CURSOR_TARGETS = {
  page: "extension-page",
  developer: "extension-developer",
  folder: "extension-folder",
  drop: "extension-drop",
  enable: "extension-enable",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const EXTENSION_CURSOR: WelcomeCursorScript = [
  cursorRest(EXTENSION_CURSOR_TARGETS.page, 0, { stays: true }),
  cursorClick(EXTENSION_CURSOR_TARGETS.developer, DEVELOPER_TAP, { glyph: "pointer", stays: true, after: OPEN }),
  cursorRest(EXTENSION_CURSOR_TARGETS.folder, GRAB - WELCOME_CURSOR_REST_MS, { stays: true, after: FILES_OPEN + FILES_MS }),
  {
    target: EXTENSION_CURSOR_TARGETS.drop,
    depart: DRAG_START,
    arrive: DRAG_END,
    press: { start: GRAB, end: DROP },
    stays: true,
  },
  cursorClick(EXTENSION_CURSOR_TARGETS.enable, ENABLE_TAP, { glyph: "pointer", stays: true, after: ADDED + CARD_MS }),
];

/** What the browser shows: an empty new tab, or the extensions page in that tab. */
export type ExtensionScenePage = "newTab" | "extensions";

/** One frame of the scene, each number from 0 to 1. */
export interface ExtensionSceneFrame {
  page: ExtensionScenePage;
  /** Whether the address bar holds the extensions page's address. */
  pasted: boolean;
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
    page: elapsed >= OPEN ? "extensions" : "newTab",
    pasted: elapsed >= PASTE,
    developer: eased(DEVELOPER_TAP, SWITCH_MS),
    actions: eased(DEVELOPER_TAP, REVEAL_MS),
    files: eased(FILES_OPEN, FILES_MS) * (1 - eased(DROP, FILES_MS)),
    dragging: elapsed >= DRAG_START && elapsed < DROP,
    over: elapsed >= (DRAG_START + DRAG_END) / 2 && elapsed < DROP,
    card: eased(ADDED, CARD_MS),
    enabled: eased(ENABLE_TAP, SWITCH_MS),
  };
}
