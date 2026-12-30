import {
  hasOnlyShortcutModifier,
  SHORTCUT_MODIFIER_TOKEN,
  type KeyboardModifierState,
} from "$lib/keyboard-shortcuts";
import type { CardDirection } from "$lib/quick-notes/card-navigation";

/**
 * The Quick notes shortcuts, as tooltips and Settings show them. The same key does the same thing to the selected notes
 * of the collection and to the open note, except where the editor needs the key for its text.
 */
export const QUICK_NOTE_SHORTCUTS = {
  open: "Enter",
  selectAll: `${SHORTCUT_MODIFIER_TOKEN} + A`,
  copyText: `${SHORTCUT_MODIFIER_TOKEN} + C`,
  /** Archives, or brings a note back from the Archive or the Trash. */
  archive: `${SHORTCUT_MODIFIER_TOKEN} + D`,
  /** Moves to the Trash, or deletes for good inside it. */
  trash: "Delete",
  /** The same for the open note, where a plain Delete edits the text. */
  trashOpenNote: `${SHORTCUT_MODIFIER_TOKEN} + Shift + Delete`,
  pin: `${SHORTCUT_MODIFIER_TOKEN} + P`,
  color: `${SHORTCUT_MODIFIER_TOKEN} + K`,
  tag: `${SHORTCUT_MODIFIER_TOKEN} + G`,
  reminder: `${SHORTCUT_MODIFIER_TOKEN} + M`,
  checklist: `${SHORTCUT_MODIFIER_TOKEN} + Shift + 8`,
  bold: `${SHORTCUT_MODIFIER_TOKEN} + B`,
  italic: `${SHORTCUT_MODIFIER_TOKEN} + I`,
  underline: `${SHORTCUT_MODIFIER_TOKEN} + U`,
  undo: `${SHORTCUT_MODIFIER_TOKEN} + Z`,
  redo: `${SHORTCUT_MODIFIER_TOKEN} + Shift + Z`,
} as const;

/** An action a key runs on the selected notes or on the open one. */
export type QuickNoteKeyAction =
  | "open" | "selectAll" | "copyText" | "archive" | "trash" | "trashOpenNote"
  | "pin" | "color" | "tag" | "reminder" | "checklist";

type ShortcutKey = KeyboardModifierState & Pick<KeyboardEvent, "key" | "code" | "isComposing">;

const MODIFIER_ACTIONS: Readonly<Record<string, QuickNoteKeyAction>> = {
  a: "selectAll",
  c: "copyText",
  d: "archive",
  p: "pin",
  k: "color",
  g: "tag",
  m: "reminder",
};

const ARROW_DIRECTIONS: Readonly<Record<string, CardDirection>> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
};

function hasNoModifier(event: KeyboardModifierState): boolean {
  return !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

/** The action of a key, or `null` when it has none. A key in an active composition never matches. */
export function quickNoteKeyAction(event: ShortcutKey, platform?: string): QuickNoteKeyAction | null {
  if (event.isComposing) return null;
  if (hasNoModifier(event)) {
    if (event.key === "Enter") return "open";
    return event.key === "Delete" ? "trash" : null;
  }
  if (hasOnlyShortcutModifier(event, {}, platform)) return MODIFIER_ACTIONS[event.key.toLowerCase()] ?? null;
  if (!hasOnlyShortcutModifier(event, { shift: true }, platform)) return null;
  if (event.key === "Delete") return "trashOpenNote";
  // Shift changes the character of a digit key, and differently on each layout.
  return event.code === "Digit8" ? "checklist" : null;
}

/** The step an arrow key takes between notes, which Shift turns into a wider selection, or `null` for other keys. */
export function quickNoteArrowStep(event: ShortcutKey): { direction: CardDirection; extend: boolean } | null {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return null;
  const direction = ARROW_DIRECTIONS[event.key];
  return direction ? { direction, extend: event.shiftKey } : null;
}

/** The place an arrow key with Alt moves a note to in the order, or `null` for other keys. */
export function quickNoteReorderStep(event: ShortcutKey): -1 | 1 | null {
  if (event.isComposing || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null;
  const direction = ARROW_DIRECTIONS[event.key];
  if (!direction) return null;
  return direction === "left" || direction === "up" ? -1 : 1;
}
