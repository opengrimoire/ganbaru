import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

/**
 * Whether opening a surface, restoring a caret, or loading data may focus a text field. On a phone shell the soft
 * keyboard opens only when the user asks to type, so these focus moves are skipped there.
 */
export const OPENING_MAY_FOCUS_TEXT = BUILD_PLATFORM_PROFILE.shell !== "mobile";

/** Space kept between a revealed caret and the edge of its visible area, in CSS pixels. */
export const KEYBOARD_REVEAL_MARGIN_PX = 16;

/** Input types that open the soft keyboard. */
const TEXT_INPUT_TYPES = new Set(["", "text", "search", "email", "url", "tel", "password", "number"]);

export interface VerticalSpan {
  top: number;
  bottom: number;
}

const EVEN_REVEAL_MARGINS: VerticalSpan = { top: KEYBOARD_REVEAL_MARGIN_PX, bottom: KEYBOARD_REVEAL_MARGIN_PX };

/** Return whether `element` is a text the user can type in. */
export function isTextEntryElement(element: Element | null): element is HTMLElement {
  if (!(element instanceof HTMLElement)) return false;
  if (element instanceof HTMLTextAreaElement) return !element.readOnly && !element.disabled;
  if (element instanceof HTMLInputElement) {
    return TEXT_INPUT_TYPES.has(element.type.toLowerCase()) && !element.readOnly && !element.disabled;
  }
  return element.isContentEditable === true;
}

/**
 * Return whether focusing `element` opens the soft keyboard for typing. A text that takes dictated words keeps the
 * keyboard closed with `inputmode="none"`.
 */
export function opensSoftKeyboard(element: Element | null): element is HTMLElement {
  return isTextEntryElement(element) && element.getAttribute("inputmode") !== "none";
}

/**
 * Return how far to scroll so `target` sits inside `visible` with `margins` to spare: positive scrolls content up,
 * negative scrolls it down, and zero leaves a target that already fits. A target taller than the visible area keeps
 * its top in view.
 */
export function revealScrollDelta(target: VerticalSpan, visible: VerticalSpan, margins: VerticalSpan): number {
  const top = visible.top + margins.top;
  const bottom = visible.bottom - margins.bottom;
  if (bottom <= top) return 0;
  if (target.top < top) return target.top - top;
  if (target.bottom > bottom) return Math.min(target.bottom - bottom, target.top - top);
  return 0;
}

/**
 * Return where the caret of the focused `element` is. A caret on an empty line has no rectangle of its own, so it takes
 * the line's. A text field only tells its caret's line when the caret is at the end, so elsewhere it is the whole field.
 */
function caretSpan(element: HTMLElement): VerticalSpan {
  const field = element.getBoundingClientRect();
  if (element instanceof HTMLTextAreaElement) {
    const lineHeight = Number.parseFloat(getComputedStyle(element).lineHeight);
    const atEnd = element.selectionStart === element.value.length;
    return atEnd && lineHeight > 0 ? { top: Math.max(field.top, field.bottom - lineHeight), bottom: field.bottom } : field;
  }
  if (element instanceof HTMLInputElement) return field;
  const selection = element.ownerDocument.getSelection();
  if (!selection || selection.rangeCount === 0 || !element.contains(selection.focusNode)) return field;
  const range = selection.getRangeAt(0);
  const rect = range.getBoundingClientRect();
  if (rect.height > 0) return rect;
  const { startContainer } = range;
  const holder = startContainer.childNodes[range.startOffset] ?? startContainer.lastChild ?? startContainer;
  let line = holder instanceof Element ? holder : holder.parentElement;
  while (line && line !== element) {
    const lineRect = line.getBoundingClientRect();
    if (lineRect.height > 0) return lineRect;
    line = line.parentElement;
  }
  return field;
}

/** Return the nearest ancestor of `element` that scrolls vertically and has something to scroll. */
export function scrollContainerOf(element: HTMLElement): HTMLElement | null {
  for (let current = element.parentElement; current; current = current.parentElement) {
    const { overflowY } = getComputedStyle(current);
    if ((overflowY === "auto" || overflowY === "scroll") && current.scrollHeight > current.clientHeight) return current;
  }
  return null;
}

/**
 * Attribute that marks the surface following the soft keyboard. Its value is a {@link KeyboardSurfaceMode}.
 */
export const KEYBOARD_SURFACE_ATTRIBUTE = "data-keyboard-surface";

/** CSS variable on a shifted surface holding how far it moves up, in CSS pixels. */
export const KEYBOARD_SHIFT_PROPERTY = "--keyboard-shift";

/**
 * How a surface follows the soft keyboard. A `lift` surface fills the screen down to its bottom edge, so its bottom
 * edge rises above the keyboard and its content shrinks with it. A `shift` surface, such as a centered dialog or an
 * anchored popover, keeps its size and moves up only as far as needed to stay clear of the keyboard.
 */
export type KeyboardSurfaceMode = "lift" | "shift";

/**
 * Return the surface that follows the soft keyboard while `element` has focus: the fixed layer of the innermost modal
 * dialog holding it, or null when focus is on the page itself. Pages and dialogs behind that surface keep their size.
 */
export function keyboardSurfaceOf(element: Element | null): HTMLElement | null {
  const dialog = element?.closest('[aria-modal="true"]');
  if (!(dialog instanceof HTMLElement)) return null;
  const view = dialog.ownerDocument.defaultView;
  if (!view) return dialog;
  for (let current: HTMLElement | null = dialog; current; current = current.parentElement) {
    if (view.getComputedStyle(current).position === "fixed") return current;
  }
  return dialog;
}

/**
 * Return whether `surface`, the layer holding `focused`, follows an open soft keyboard, where `following` is the layer
 * that already does. Only a text field makes a surface start to follow: one that opens while the keyboard hides, such as
 * a sheet opened by a button next to the field, rests at its final place under the keyboard. A surface that already
 * follows keeps doing so when focus moves to another of its controls.
 */
export function followsKeyboard(focused: Element | null, surface: HTMLElement, following: HTMLElement | null): boolean {
  return surface === following || isTextEntryElement(focused);
}

/**
 * Return how the surface holding `dialog` follows the keyboard, measured before it follows: `lift` when the dialog
 * reaches the bottom safe area of a viewport `viewportHeight` tall, and `shift` otherwise.
 */
export function keyboardSurfaceMode(dialog: Element, viewportHeight: number, safeBottom: number): KeyboardSurfaceMode {
  const reach = viewportHeight - Math.max(0, safeBottom) - 1;
  return dialog.getBoundingClientRect().bottom >= reach ? "lift" : "shift";
}

/**
 * Return how far a shifted surface moves up so `dialog`, measured at rest, ends `margin` above `keyboardTop`. It stays
 * still while the keyboard does not reach it, and never moves the dialog's top above `topLimit`.
 */
export function keyboardSurfaceShift(dialog: VerticalSpan, keyboardTop: number, topLimit: number, margin: number): number {
  const needed = dialog.bottom + margin - keyboardTop;
  if (!Number.isFinite(needed) || needed <= 0) return 0;
  return Math.max(0, Math.round(Math.min(needed, dialog.top - topLimit)));
}

/**
 * Scroll the focused text field's caret into the area above the soft keyboard, whose top edge is `visibleBottom` in
 * viewport coordinates. The surface holding the field shrinks above the keyboard, and this keeps the caret inside
 * it, including a caret inside a tall editable block.
 *
 * @param margins Space to keep between the caret and each edge, which shrinks when the area is too short for it.
 */
export function revealFocusedTextEntry(
  doc: Document = document,
  visibleBottom?: number,
  margins: VerticalSpan = EVEN_REVEAL_MARGINS,
): void {
  const element = doc.activeElement;
  if (!isTextEntryElement(element)) return;
  const container = scrollContainerOf(element);
  if (!container) return;
  const view = doc.defaultView;
  const containerRect = container.getBoundingClientRect();
  const visible = {
    top: Math.max(containerRect.top, 0),
    bottom: Math.min(
      containerRect.bottom,
      visibleBottom ?? view?.visualViewport?.height ?? view?.innerHeight ?? containerRect.bottom,
    ),
  };
  const caret = caretSpan(element);
  const room = Math.max(0, (visible.bottom - visible.top - (caret.bottom - caret.top)) / 2);
  const delta = revealScrollDelta(caret, visible, {
    top: Math.min(margins.top, room),
    bottom: Math.min(margins.bottom, room),
  });
  if (delta !== 0) container.scrollTop += delta;
}
