import { setPanePortalsHidden } from "./pane-portals";

/** Where focus and the text selection were inside a pane when it was hidden. */
interface LeftFocus {
  element: HTMLElement;
  range: Range | null;
}

/** An element inside a pane that was scrolled when the pane was hidden, and where to. */
interface LeftScroll {
  element: Element;
  top: number;
  left: number;
}

/** The scrolled elements of a pane, the pane included. */
function readScrolled(root: HTMLElement): LeftScroll[] {
  const scrolled: LeftScroll[] = [];
  for (const element of [root, ...root.querySelectorAll("*")]) {
    if (element.scrollTop !== 0 || element.scrollLeft !== 0) {
      scrolled.push({ element, top: element.scrollTop, left: element.scrollLeft });
    }
  }
  return scrolled;
}

/**
 * Scrolls elements back where they were. Some engines, WebKitGTK among them, drop the scroll position of a
 * `display: none` box; an element that is not back at the start was kept by the engine or scrolled on purpose by its
 * view as it showed, so it stays where it is.
 */
function restoreScrolled(scrolled: readonly LeftScroll[]): void {
  for (const { element, top, left } of scrolled) {
    if (!element.isConnected || element.scrollTop !== 0 || element.scrollLeft !== 0) continue;
    element.scrollTop = top;
    element.scrollLeft = left;
  }
}

/**
 * Keeps what a hidden pane holds from reaching the screen or the keyboard: before the pane hides, focus leaves it,
 * so keys never reach a hidden view; the menus and dialogs it portaled out hide with it; and when it shows again,
 * its scroll positions, focus, and the text selection go back where they were unless something else moved them
 * meanwhile. Call during component initialization of the element that hides.
 * @param readRoot The pane element, once mounted.
 * @param readHidden Whether the pane is hidden now.
 */
export function trackPaneHiding(readRoot: () => HTMLElement | undefined, readHidden: () => boolean): void {
  let leftFocus: LeftFocus | null = null;
  let leftScroll: LeftScroll[] = [];

  $effect.pre(() => {
    const root = readRoot();
    if (!readHidden() || !root) return;
    leftScroll = readScrolled(root);
  });

  $effect(() => {
    if (readHidden()) return;
    const scrolled = leftScroll;
    leftScroll = [];
    restoreScrolled(scrolled);
  });

  $effect.pre(() => {
    const root = readRoot();
    if (!readHidden() || !root) return;
    const active = document.activeElement;
    if (!(active instanceof HTMLElement) || !root.contains(active)) return;
    const selection = document.getSelection();
    const range = selection && selection.rangeCount > 0 && root.contains(selection.getRangeAt(0).startContainer)
      ? selection.getRangeAt(0).cloneRange()
      : null;
    leftFocus = { element: active, range };
    active.blur();
  });

  $effect(() => {
    if (readHidden()) return;
    const restore = leftFocus;
    leftFocus = null;
    if (!restore?.element.isConnected) return;
    const active = document.activeElement;
    if (active && active !== document.body && active !== document.documentElement) return;
    restore.element.focus({ preventScroll: true });
    if (!restore.range) return;
    const selection = document.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(restore.range);
  });

  $effect(() => {
    const root = readRoot();
    if (root) setPanePortalsHidden(root, readHidden());
  });
}
