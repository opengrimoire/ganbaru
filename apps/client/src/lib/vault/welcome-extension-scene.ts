/**
 * Timing for the welcome scene about the browser extension, which plays the whole setup: the pointer leaves the empty
 * new tab for the copy button of the steps above the drawing, pastes the address from the address bar's context menu to
 * go there, turns on developer mode, leaves again for the button that shows the folder, drags the extension's folder in
 * from the file manager, closes that window, and turns Ganbaru on in the list. Every moment is derived from the
 * milliseconds elapsed since the scene started, so a frame is a pure function of time and the reduced-motion still is
 * simply the last frame.
 */

import { cursorClick, cursorRest, WELCOME_CURSOR_REST_MS, type WelcomeCursorScript } from "./welcome-cursor";
import { easeInOutCubic, filmSpan } from "./welcome-film";

/**
 * When each click lands, and when the folder is taken and dropped. The copy and show folder clicks are out of the
 * drawing's view, and the address bar's is a right click.
 */
const COPY_TAP = 1300;
const ADDRESS_TAP = 2700;
const PASTE_TAP = 4200;
const DEVELOPER_TAP = 5700;
const SHOW_FOLDER_TAP = 7100;
const FILES_OPEN = 7300;
const GRAB = 8700;
const DRAG_START = 8850;
const DRAG_END = 9950;
const DROP = 10300;
const CLOSE_TAP = 11700;
const ENABLE_TAP = 13200;
/** How long the pointer travels to the buttons above the drawing, which are farther than its own controls. */
const OUTSIDE_TRAVEL_MS = 700;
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
  copyTap: COPY_TAP,
  addressTap: ADDRESS_TAP,
  pasteTap: PASTE_TAP,
  developerTap: DEVELOPER_TAP,
  showFolderTap: SHOW_FOLDER_TAP,
  filesOpen: FILES_OPEN,
  grab: GRAB,
  drop: DROP,
  added: ADDED,
  closeTap: CLOSE_TAP,
  enableTap: ENABLE_TAP,
  end: ENABLE_TAP + SWITCH_MS + END_REST_MS,
} as const;

/** The `data-cursor` names of the places the pointer goes. The steps above the drawing carry `copy` and `showFolder`. */
export const EXTENSION_CURSOR_TARGETS = {
  page: "extension-page",
  copy: "extension-copy",
  address: "extension-address",
  paste: "extension-paste",
  developer: "extension-developer",
  showFolder: "extension-show-folder",
  folder: "extension-folder",
  drop: "extension-drop",
  close: "extension-files-close",
  enable: "extension-enable",
} as const;

/** The mouse pointer, drawn on every build since the browser is a desktop one. */
export const EXTENSION_CURSOR: WelcomeCursorScript = [
  cursorRest(EXTENSION_CURSOR_TARGETS.page, 0, { stays: true }),
  { ...cursorClick(EXTENSION_CURSOR_TARGETS.copy, COPY_TAP, { travel: OUTSIDE_TRAVEL_MS }), outside: true },
  cursorClick(EXTENSION_CURSOR_TARGETS.address, ADDRESS_TAP, { stays: true, after: COPY_TAP }),
  cursorClick(EXTENSION_CURSOR_TARGETS.paste, PASTE_TAP, { stays: true, after: ADDRESS_TAP + MENU_MS }),
  cursorClick(EXTENSION_CURSOR_TARGETS.developer, DEVELOPER_TAP, { glyph: "pointer", stays: true, after: PASTE_TAP }),
  { ...cursorClick(EXTENSION_CURSOR_TARGETS.showFolder, SHOW_FOLDER_TAP, { travel: OUTSIDE_TRAVEL_MS, after: DEVELOPER_TAP }), outside: true },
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
