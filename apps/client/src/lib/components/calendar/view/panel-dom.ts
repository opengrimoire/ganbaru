import type { PanelAnchor } from "$lib/components/calendar/edit-session.svelte";
import { touchMovedBeyondSlop } from "$lib/utils/touch-hold";

interface OutsideCloseOptions {
  closeGuardMs: number;
  getConfirmOpen: () => boolean;
  getLastDragEndTime: () => number;
  isPanelCommitHidden: () => boolean;
  isSessionClosed: () => boolean;
  /** Whether a press on `target` leaves the session open and reaches the grid, such as a touch layout moving a draft. */
  keepsOpenFor?: (target: Element) => boolean;
  onClose: () => void;
}

export function fallbackPanelAnchor(): PanelAnchor {
  return { x: window.innerWidth / 2, y: window.innerHeight / 3, width: 0, height: 0 };
}

export function panelAnchorFromRect(rect: DOMRect | undefined): PanelAnchor {
  return rect
    ? { x: rect.right, y: rect.top, width: rect.width, height: rect.height }
    : fallbackPanelAnchor();
}

export function findRenderedEventElement(
  containerEl: HTMLElement | undefined,
  eventId: string,
): HTMLElement | undefined {
  if (!containerEl) return undefined;
  for (const el of containerEl.querySelectorAll<HTMLElement>("[data-event-id]")) {
    if (el.dataset.eventId === eventId) return el;
  }
  return undefined;
}

export function panelAnchorFromRenderedEvent(
  containerEl: HTMLElement | undefined,
  eventId: string,
): PanelAnchor {
  const el = findRenderedEventElement(containerEl, eventId);
  if (!el) return fallbackPanelAnchor();

  const eventRect = el.getBoundingClientRect();
  const columnRect = el.closest("[data-day-column]")?.getBoundingClientRect();
  if (columnRect) {
    return {
      x: columnRect.right,
      y: eventRect.top,
      width: columnRect.width,
      height: eventRect.height,
    };
  }

  return {
    x: eventRect.right,
    y: eventRect.top,
    width: eventRect.width,
    height: eventRect.height,
  };
}

function isPanelOrEventTarget(target: EventTarget | null): boolean {
  return target instanceof Element
    && (
      target.closest("[data-event-id]") !== null
      || target.closest("[data-create-preview]") !== null
      || target.closest(".panel-root") !== null
    );
}

function isConfirmDialogPanelTarget(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(".confirm-dialog") !== null;
}

function isInteractiveControlTarget(target: EventTarget | null): boolean {
  return target instanceof Element
    && target.closest(
      "button, a[href], input, textarea, select, [contenteditable='true'], [role='button'], [role='menuitem'], [role='checkbox'], [role='switch'], [role='combobox']",
    ) !== null;
}

function isCalendarEditCloseTarget(target: EventTarget | null): boolean {
  return target instanceof Element
    && target.closest("[data-calendar-edit-close-ignore]") === null
    && target.closest("[data-calendar-edit-close-zone]") !== null;
}

export function createCalendarOutsideCloseAction({
  closeGuardMs,
  getConfirmOpen,
  getLastDragEndTime,
  isPanelCommitHidden,
  isSessionClosed,
  keepsOpenFor,
  onClose,
}: OutsideCloseOptions) {
  let suppressOutsideClickUntil = 0;
  /** A touch that closes the session if it lifts as a tap; it is dropped once the finger moves or the page scrolls. */
  let pendingTouchClose: { pointerId: number; x: number; y: number } | null = null;

  function close(): void {
    suppressOutsideClickUntil = performance.now() + 750;
    if (Date.now() - getLastDragEndTime() < closeGuardMs) return;
    onClose();
  }

  function handleOutsidePointerDown(e: PointerEvent): void {
    if (getConfirmOpen()) return;
    if (isPanelCommitHidden()) return;
    if (isSessionClosed()) return;
    if (isPanelOrEventTarget(e.target)) return;
    if (isInteractiveControlTarget(e.target)) return;
    if (!isCalendarEditCloseTarget(e.target)) return;
    if (e.target instanceof Element && keepsOpenFor?.(e.target)) return;

    e.preventDefault();
    e.stopPropagation();
    // A touch may be the start of a scroll, so it closes only when it ends as a tap.
    if (e.pointerType === "touch") {
      pendingTouchClose = { pointerId: e.pointerId, x: e.clientX, y: e.clientY };
      return;
    }
    close();
  }

  function handlePendingTouchMove(e: PointerEvent): void {
    if (pendingTouchClose?.pointerId !== e.pointerId) return;
    if (touchMovedBeyondSlop(e.clientX - pendingTouchClose.x, e.clientY - pendingTouchClose.y)) pendingTouchClose = null;
  }

  function handlePendingTouchEnd(e: PointerEvent): void {
    if (pendingTouchClose?.pointerId !== e.pointerId) return;
    pendingTouchClose = null;
    if (e.type === "pointerup" && !isSessionClosed()) close();
  }

  function handleOutsideClick(e: MouseEvent): void {
    if (getConfirmOpen() && isConfirmDialogPanelTarget(e.target)) return;
    if (performance.now() > suppressOutsideClickUntil) {
      suppressOutsideClickUntil = 0;
      return;
    }
    suppressOutsideClickUntil = 0;
    e.preventDefault();
    e.stopPropagation();
  }

  return function outsideClose(node: HTMLElement) {
    node.addEventListener("pointerdown", handleOutsidePointerDown, true);
    node.addEventListener("click", handleOutsideClick, true);
    node.addEventListener("pointermove", handlePendingTouchMove, true);
    node.addEventListener("pointerup", handlePendingTouchEnd, true);
    node.addEventListener("pointercancel", handlePendingTouchEnd, true);
    return {
      destroy() {
        node.removeEventListener("pointerdown", handleOutsidePointerDown, true);
        node.removeEventListener("click", handleOutsideClick, true);
        node.removeEventListener("pointermove", handlePendingTouchMove, true);
        node.removeEventListener("pointerup", handlePendingTouchEnd, true);
        node.removeEventListener("pointercancel", handlePendingTouchEnd, true);
      },
    };
  };
}
