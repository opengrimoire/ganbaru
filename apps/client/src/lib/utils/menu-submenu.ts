/**
 * Key forwarding for menu submenus inside a surface whose keyboard layer keeps keys from reaching its controls, such
 * as the Share dialog. The surface hands a key pressed on a submenu trigger or inside a submenu panel to that element,
 * which handles it as its own keydown. Controls inside the panel with keys of their own, such as a date picker, still
 * answer only to the pointer, Tab, Enter, and Space there.
 */

/** The event a submenu trigger or panel listens for to receive a forwarded key. */
export const MENU_SUBMENU_KEY_EVENT = "menu-submenu-key";

/**
 * Marks a floating surface whose keys arrive through the surface it opened from rather than a keyboard layer of its
 * own, so that surface still handles Escape for it.
 */
export const PARENT_ROUTED_KEYS_SELECTOR = "[data-parent-routed-keys]";

const SUBMENU_SELECTOR = "[data-menu-submenu], [data-menu-submenu-trigger]";

/** The submenu panel or trigger holding `target`, if any. */
export function submenuElementOf(target: EventTarget | null): HTMLElement | null {
  return target instanceof Element ? target.closest<HTMLElement>(SUBMENU_SELECTOR) : null;
}

/**
 * Hands `event` to the submenu trigger or panel it was pressed in.
 *
 * @returns True when the surface should leave the key alone: it was pressed inside a submenu panel, or a trigger took
 * it. A key a trigger does not take, such as an arrow to the next row, stays with the surrounding menu.
 */
export function forwardMenuSubmenuKey(event: KeyboardEvent): boolean {
  const element = submenuElementOf(event.target);
  if (element === null) return false;
  element.dispatchEvent(new CustomEvent<KeyboardEvent>(MENU_SUBMENU_KEY_EVENT, { detail: event }));
  return element.hasAttribute("data-menu-submenu") || event.defaultPrevented;
}

/** The key a forwarded event carries, or null for any other event. */
export function readForwardedMenuKey(event: Event): KeyboardEvent | null {
  return event instanceof CustomEvent && event.detail instanceof KeyboardEvent ? event.detail : null;
}

/**
 * Closes the submenu panel holding `focused` for a surface that handles Escape without its event.
 *
 * @returns True when a submenu panel took the Escape, so the surface keeps its own menu open.
 */
export function escapeMenuSubmenu(focused: Element | null): boolean {
  const panel = focused?.closest<HTMLElement>("[data-menu-submenu]") ?? null;
  if (panel === null) return false;
  panel.dispatchEvent(new CustomEvent<KeyboardEvent>(MENU_SUBMENU_KEY_EVENT, { detail: new KeyboardEvent("keydown", { key: "Escape" }) }));
  return true;
}
