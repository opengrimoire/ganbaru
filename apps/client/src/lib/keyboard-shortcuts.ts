export const SHORTCUT_MODIFIER_TOKEN = "Mod";

export interface KeyboardModifierState {
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
}

interface ShortcutModifierOptions {
  shift?: boolean;
}

function currentPlatform(): string {
  return typeof navigator === "undefined" ? "" : navigator.platform;
}

export function isApplePlatform(platform: string = currentPlatform()): boolean {
  return /^(Mac|iPhone|iPad|iPod)/i.test(platform);
}

export function shortcutModifierLabel(platform: string = currentPlatform()): "Ctrl" | "Cmd" {
  return isApplePlatform(platform) ? "Cmd" : "Ctrl";
}

export function shortcutParts(
  shortcut: string,
  platform: string = currentPlatform(),
): string[] {
  const modLabel = shortcutModifierLabel(platform);
  return shortcut.split(" + ").map((part) =>
    part === SHORTCUT_MODIFIER_TOKEN ? modLabel : part,
  );
}

export function formatShortcut(
  shortcut: string,
  platform: string = currentPlatform(),
): string {
  return shortcutParts(shortcut, platform).join(" + ");
}

export function hasShortcutModifier(
  event: Pick<KeyboardModifierState, "ctrlKey" | "metaKey">,
  platform: string = currentPlatform(),
): boolean {
  return isApplePlatform(platform)
    ? event.metaKey && !event.ctrlKey
    : event.ctrlKey && !event.metaKey;
}

export function hasOnlyShortcutModifier(
  event: KeyboardModifierState,
  options: ShortcutModifierOptions = {},
  platform: string = currentPlatform(),
): boolean {
  return hasShortcutModifier(event, platform)
    && !event.altKey
    && event.shiftKey === (options.shift ?? false);
}

export type AppNavigationShortcut =
  | { type: "settings" }
  | { type: "relative-tab"; direction: -1 | 1 }
  /** Zero-based position; the ninth position means the last tab. */
  | { type: "tab"; index: number }
  | { type: "new-tab" }
  /** Give the active tab's address field the keyboard, as F6 and Mod+L do in a browser. */
  | { type: "address" }
  /** Reload the active tab, as F5 and Mod+R do in a browser. */
  | { type: "reload-tab" }
  | { type: "reopen-tab" }
  | { type: "close-tab" };

/** Resolve app and workspace tab navigation independently of focus inside a document or input. */
export function appNavigationShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "code" | "isComposing">,
): AppNavigationShortcut | null {
  if (event.isComposing) return null;
  const key = event.key.toLowerCase();
  if (hasOnlyShortcutModifier(event) && key === ",") return { type: "settings" };
  if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && /^[1-9]$/.test(key)) {
    return { type: "tab", index: Number(key) - 1 };
  }
  if (hasShortcutModifier(event) && !event.altKey && (event.key === "Tab" || event.code === "Tab")) {
    return { type: "relative-tab", direction: event.shiftKey ? -1 : 1 };
  }
  if (hasOnlyShortcutModifier(event) && (event.key === "PageUp" || event.key === "PageDown")) {
    return { type: "relative-tab", direction: event.key === "PageUp" ? -1 : 1 };
  }
  const bare = !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
  if (event.key === "F6" && bare) return { type: "address" };
  if (event.key === "F5" && bare) return { type: "reload-tab" };
  if (hasOnlyShortcutModifier(event, { shift: true }) && key === "t") return { type: "reopen-tab" };
  if (!hasOnlyShortcutModifier(event)) return null;
  if (key === "t") return { type: "new-tab" };
  if (key === "l") return { type: "address" };
  if (key === "r") return { type: "reload-tab" };
  if (key === "w") return { type: "close-tab" };
  return null;
}

/**
 * Zero-based row a bare digit key picks in a numbered menu: 1 to 9 pick the first nine rows and 0 the tenth. The
 * physical key counts too, so layouts that type digits with Shift still work; any other modifier, or a key in an
 * active composition, picks nothing.
 */
export function menuDigitIndex(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "code" | "isComposing">,
): number | null {
  if (event.isComposing || event.ctrlKey || event.altKey || event.metaKey) return null;
  const digit = /^[0-9]$/.test(event.key) ? event.key : /^(?:Digit|Numpad)([0-9])$/.exec(event.code)?.[1];
  if (digit === undefined) return null;
  return digit === "0" ? 9 : Number(digit) - 1;
}

/**
 * Whether a key is the new item shortcut, the platform modifier with N, which runs a surface's primary create action.
 * A key in an active composition never matches.
 */
export function isNewItemShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">,
  platform: string = currentPlatform(),
): boolean {
  return !event.isComposing && event.key.toLowerCase() === "n" && hasOnlyShortcutModifier(event, {}, platform);
}

/** The shortcut that starts a new Quick note from anywhere, as tooltips and Settings show it. */
export const NEW_QUICK_NOTE_SHORTCUT = `${SHORTCUT_MODIFIER_TOKEN} + Q`;

/** Whether a key starts a new Quick note. A key in an active composition never matches. */
export function isNewQuickNoteShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">,
  platform: string = currentPlatform(),
): boolean {
  return !event.isComposing && event.key.toLowerCase() === "q" && hasOnlyShortcutModifier(event, {}, platform);
}

/** The shortcut that opens the search of the current surface, as tooltips and Settings show it. */
export const FIND_SHORTCUT = `${SHORTCUT_MODIFIER_TOKEN} + F`;

/** Whether a key opens the search of the current surface. A key in an active composition never matches. */
export function isFindShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">,
  platform: string = currentPlatform(),
): boolean {
  return !event.isComposing && event.key.toLowerCase() === "f" && hasOnlyShortcutModifier(event, {}, platform);
}

/**
 * The text a key starts a search with when nothing is being typed yet, or null when the key does not start one. A dead
 * key starts an empty search, since searches ignore accents and its letter follows. Space stays with the focused button.
 */
export function typedSearchText(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">,
): string | null {
  // AltGr types symbols on many layouts and some platforms report it as Ctrl and Alt together.
  const altGr = event.ctrlKey && event.altKey && !event.metaKey;
  if (event.isComposing || event.metaKey || ((event.ctrlKey || event.altKey) && !altGr)) return null;
  if (event.key === "Dead") return "";
  return [...event.key].length === 1 && event.key.trim() !== "" ? event.key : null;
}

/** The shortcut that shows or hides the Notes or Chat sidebar, as tooltips and Settings show it. */
export const SIDEBAR_TOGGLE_SHORTCUT = `${SHORTCUT_MODIFIER_TOKEN} + Shift + B`;

/**
 * Whether a key is the sidebar toggle, the platform modifier with Shift and B. No text editor uses it, so it also works
 * while typing. A key in an active composition never matches.
 */
export function isSidebarToggleShortcut(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">,
  platform: string = currentPlatform(),
): boolean {
  return !event.isComposing && event.key.toLowerCase() === "b" && hasOnlyShortcutModifier(event, { shift: true }, platform);
}

/**
 * Shortcuts of the desktop title bar's panels and actions, as tooltips, menus, and Settings show them. They live here
 * rather than with the title bar's key handling so views shared with Android can show them.
 */
export const TITLE_BAR_SHORTCUTS = {
  diagnostics: `${SHORTCUT_MODIFIER_TOKEN} + Shift + D`,
  music: `${SHORTCUT_MODIFIER_TOKEN} + Shift + M`,
  notifications: `${SHORTCUT_MODIFIER_TOKEN} + Shift + N`,
  quickNotes: `${SHORTCUT_MODIFIER_TOKEN} + Shift + Q`,
  settings: `${SHORTCUT_MODIFIER_TOKEN} + ,`,
  themePicker: `${SHORTCUT_MODIFIER_TOKEN} + Shift + O`,
  themeToggle: `${SHORTCUT_MODIFIER_TOKEN} + Shift + L`,
} as const;

export type CloseWindowShortcutEvent = Pick<KeyboardEvent, "key"> & KeyboardModifierState;

/** Whether a key closes the window: the platform modifier and W, with or without Shift. */
export function isCloseWindowShortcut(event: CloseWindowShortcutEvent): boolean {
  const key = event.key.toLowerCase();
  if (key !== "w") return false;
  return hasOnlyShortcutModifier(event) || hasOnlyShortcutModifier(event, { shift: true });
}
