import { focusFromKeyboard } from "$lib/modal-focus";

/** Menu rows a key can move to: every `menuitem` that is not disabled. */
const MENU_ITEM_SELECTOR = '[role="menuitem"]:not([disabled]):not([aria-disabled="true"])';

/**
 * The row a menu key moves to. ArrowDown and ArrowUp wrap, Home and End jump to the ends, and a menu with no focused
 * row starts from the first row (or the last for ArrowUp).
 *
 * @param key The pressed key.
 * @param current The index of the focused row, or -1 when none is focused.
 * @param count How many rows the menu has.
 * @returns The index to focus, or null when the key does not move focus.
 */
export function menuFocusIndex(key: string, current: number, count: number): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowDown":
      return current < 0 ? 0 : (current + 1) % count;
    case "ArrowUp":
      return current < 0 ? count - 1 : (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** The enabled rows of a menu, in order. */
export function menuItems(menu: HTMLElement): HTMLElement[] {
  return [...menu.querySelectorAll<HTMLElement>(MENU_ITEM_SELECTOR)];
}

/** Focuses the first enabled row, so a menu opened from its button takes the keyboard. */
export function focusFirstMenuItem(menu: HTMLElement): void {
  menuItems(menu)[0]?.focus();
}

/**
 * Moves focus between a menu's rows for an arrow, Home, or End key.
 *
 * @returns True when the key moved focus, so the caller prevents its default.
 */
export function moveMenuFocus(menu: HTMLElement, key: string): boolean {
  const items = menuItems(menu);
  const active = document.activeElement;
  const next = menuFocusIndex(key, items.findIndex((item) => item === active), items.length);
  if (next === null) return false;
  focusFromKeyboard(items[next]);
  return true;
}
