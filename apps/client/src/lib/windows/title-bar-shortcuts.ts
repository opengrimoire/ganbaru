import { SHORTCUT_MODIFIER_TOKEN, hasOnlyShortcutModifier, type KeyboardModifierState } from "$lib/keyboard-shortcuts";

export interface ResetShortcutSequenceState {
  pressCount: number;
  lastPressAtMs: number | null;
}

export interface ResetShortcutSequenceOptions {
  requiredPresses: number;
  maxGapMs: number;
}

export interface ResetShortcutSequenceResult {
  state: ResetShortcutSequenceState;
  resetTriggered: boolean;
}

export type CloseWindowShortcutEvent = Pick<KeyboardEvent, "key"> & KeyboardModifierState;

export type TitleBarShortcutAction =
  | "close"
  | "theme-toggle"
  | "theme-switcher"
  | "zoom-in"
  | "zoom-out"
  | "zoom-reset"
  | "calendar-toggle"
  | "music-toggle"
  | "notifications-toggle"
  | "quick-notes-toggle"
  | "diagnostics-toggle"
  | "shortcut-help";

export type TitleBarShortcutEvent = Pick<KeyboardEvent, "key"> & KeyboardModifierState;

/** Shortcuts of the title bar's panels and actions, as tooltips, menus, and Settings show them. */
export const TITLE_BAR_SHORTCUTS = {
  calendar: `${SHORTCUT_MODIFIER_TOKEN} + Shift + K`,
  diagnostics: `${SHORTCUT_MODIFIER_TOKEN} + Shift + D`,
  music: `${SHORTCUT_MODIFIER_TOKEN} + Shift + M`,
  notifications: `${SHORTCUT_MODIFIER_TOKEN} + Shift + N`,
  quickNotes: `${SHORTCUT_MODIFIER_TOKEN} + Shift + Q`,
  settings: `${SHORTCUT_MODIFIER_TOKEN} + ,`,
  themePicker: `${SHORTCUT_MODIFIER_TOKEN} + Shift + O`,
  themeToggle: `${SHORTCUT_MODIFIER_TOKEN} + Shift + L`,
} as const;

/** The key each shifted shortcut ends with, and what it does. */
const SHIFTED_ACTIONS: ReadonlyMap<string, TitleBarShortcutAction> = new Map<string, TitleBarShortcutAction>([
  [shortcutKey(TITLE_BAR_SHORTCUTS.calendar), "calendar-toggle"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.diagnostics), "diagnostics-toggle"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.music), "music-toggle"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.notifications), "notifications-toggle"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.quickNotes), "quick-notes-toggle"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.themePicker), "theme-switcher"],
  [shortcutKey(TITLE_BAR_SHORTCUTS.themeToggle), "theme-toggle"],
]);

/** The lowercase key a written shortcut ends with, such as `m` for Mod + Shift + M. */
function shortcutKey(shortcut: string): string {
  return shortcut.slice(shortcut.lastIndexOf(" ") + 1).toLowerCase();
}

/**
 * Record one hidden reset shortcut press.
 *
 * The reset shortcut shares its key chord with close. Callers should only
 * consume the keyboard event when `resetTriggered` is true so earlier presses
 * can keep their normal close behavior.
 */
export function recordResetShortcutPress(
  state: ResetShortcutSequenceState,
  nowMs: number,
  options: ResetShortcutSequenceOptions,
): ResetShortcutSequenceResult {
  const sequenceIsActive =
    state.lastPressAtMs !== null
    && nowMs - state.lastPressAtMs <= options.maxGapMs;
  const pressCount = (sequenceIsActive ? state.pressCount : 0) + 1;

  if (pressCount >= options.requiredPresses) {
    return {
      state: { pressCount: 0, lastPressAtMs: null },
      resetTriggered: true,
    };
  }

  return {
    state: { pressCount, lastPressAtMs: nowMs },
    resetTriggered: false,
  };
}

export function isCloseWindowShortcut(event: CloseWindowShortcutEvent): boolean {
  const key = event.key.toLowerCase();
  if (key !== "w") return false;
  return hasOnlyShortcutModifier(event) || hasOnlyShortcutModifier(event, { shift: true });
}

/**
 * Resolve shell-wide shortcuts before view-level handlers run. The workspace tabs own Mod+W, so only Mod+Shift+W
 * closes the app here.
 */
export function titleBarShortcutAction(
  event: TitleBarShortcutEvent,
): TitleBarShortcutAction | null {
  const key = event.key.toLowerCase();
  if (key === "w" && hasOnlyShortcutModifier(event, { shift: true })) return "close";
  if (key === "f1" && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) return "shortcut-help";
  if (hasOnlyShortcutModifier(event, { shift: true })) {
    const action = SHIFTED_ACTIONS.get(key);
    if (action) return action;
  }
  if (!hasOnlyShortcutModifier(event)) return null;
  if (key === "=" || key === "+") return "zoom-in";
  if (key === "-") return "zoom-out";
  if (key === "0") return "zoom-reset";
  return null;
}
