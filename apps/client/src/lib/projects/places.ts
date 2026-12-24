import { hasOnlyShortcutModifier, type KeyboardModifierState } from "$lib/keyboard-shortcuts";
import type { View } from "$lib/navigation";
import { PROJECT_CONTENT_VIEW_TYPES, type ProjectContentViewType } from "./types";

/** Returns the content view types a window can show, from the views it has available. */
export function projectContentViewTypes(availableViews: readonly View[]): ProjectContentViewType[] {
  return PROJECT_CONTENT_VIEW_TYPES.filter((place) => availableViews.includes(place));
}

/**
 * Returns the entry a Ctrl (Cmd on Apple) and digit shortcut opens, by position in the sidebar list. It reads the
 * physical digit key too, so layouts whose top row types symbols without Shift still work.
 */
export function projectPlaceShortcut<T>(
  event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "code" | "isComposing">,
  places: readonly T[],
  platform?: string,
): T | null {
  if (event.isComposing || !hasOnlyShortcutModifier(event, {}, platform)) return null;
  const digit = /^[1-9]$/.test(event.key) ? event.key : /^(?:Digit|Numpad)([1-9])$/.exec(event.code)?.[1];
  if (!digit) return null;
  return places[Number(digit) - 1] ?? null;
}
