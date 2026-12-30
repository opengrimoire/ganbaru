import {
  formatShortcut,
  hasOnlyShortcutModifier,
  SHORTCUT_MODIFIER_TOKEN,
  type KeyboardModifierState,
} from "$lib/keyboard-shortcuts";
import { isTextEntryElement } from "$lib/mobile/keyboard";

/** The shortcut that presses a shown Undo button, as tooltips and Settings show it. */
export const UNDO_SHORTCUT = `${SHORTCUT_MODIFIER_TOKEN} + Z`;

/** Events that change the text of a field. Editors that cancel `beforeinput` to edit by themselves never fire `input`. */
const TEXT_EDIT_EVENTS = ["beforeinput", "input", "paste", "cut"] as const;

interface UndoOffer {
  button: HTMLButtonElement;
  /** Whether text changed after the offer appeared, so Undo in a text field belongs to that text. */
  textEditedSince: boolean;
}

let offers: UndoOffer[] = [];
let shortcutTarget: Window | null = null;
/** Whether the keys that pressed an Undo button are still down, so their repeats do not undo anything else. */
let held = false;

function isUndoShortcut(event: KeyboardModifierState & Pick<KeyboardEvent, "key" | "isComposing">): boolean {
  return !event.isComposing && event.key.toLowerCase() === "z" && hasOnlyShortcutModifier(event);
}

/** Whether a person could press the button now: shown, enabled, and not behind a dialog. */
function isPressable(button: HTMLButtonElement): boolean {
  return button.isConnected
    && !button.disabled
    && button.closest("[inert]") === null
    && (typeof button.checkVisibility !== "function" || button.checkVisibility({ visibilityProperty: true }));
}

function handleKeydown(event: KeyboardEvent): void {
  if (!event.repeat) held = false;
  if (event.defaultPrevented || !isUndoShortcut(event)) return;
  if (event.repeat) {
    if (!held) return;
  } else {
    const offer = offers.findLast(({ button }) => isPressable(button));
    if (!offer || (offer.textEditedSince && event.target instanceof Element && isTextEntryElement(event.target))) return;
    held = true;
    offer.button.click();
  }
  event.preventDefault();
  event.stopImmediatePropagation();
}

function noteTextEdit(): void {
  for (const offer of offers) offer.textEditedSince = true;
}

/**
 * Listens for the undo shortcut. Install it after the modal keyboard router, so an open dialog keeps its keys, and
 * before the app and its views, whose own undo must not run too.
 */
export function installUndoShortcut(target: Window = window): () => void {
  if (shortcutTarget) return () => undefined;
  shortcutTarget = target;
  target.addEventListener("keydown", handleKeydown, true);
  for (const type of TEXT_EDIT_EVENTS) target.addEventListener(type, noteTextEdit, true);
  return () => {
    if (shortcutTarget !== target) return;
    shortcutTarget = null;
    held = false;
    target.removeEventListener("keydown", handleKeydown, true);
    for (const type of TEXT_EDIT_EVENTS) target.removeEventListener(type, noteTextEdit, true);
  };
}

/**
 * Lets the undo shortcut press this Undo button from anywhere while it shows, and names the shortcut in its tooltip.
 * The newest button wins. In a text field, text changed after the button appeared is undone first.
 */
export function undoShortcut(button: HTMLButtonElement, enabled = true): { update: (enabled: boolean) => void; destroy: () => void } {
  const offer: UndoOffer = { button, textEditedSince: false };
  const withdraw = (): void => {
    offers = offers.filter((candidate) => candidate !== offer);
    button.removeAttribute("title");
    button.removeAttribute("aria-keyshortcuts");
  };
  const update = (active: boolean): void => {
    if (!active) return withdraw();
    if (offers.includes(offer)) return;
    installUndoShortcut();
    offer.textEditedSince = false;
    offers = [...offers, offer];
    button.title = formatShortcut(UNDO_SHORTCUT);
    button.setAttribute("aria-keyshortcuts", "Control+Z Meta+Z");
  };
  update(enabled);
  return { update, destroy: withdraw };
}
