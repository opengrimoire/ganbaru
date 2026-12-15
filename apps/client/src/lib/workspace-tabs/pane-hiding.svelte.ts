import { setPanePortalsHidden } from "./pane-portals";

/** Where focus and the text selection were inside a pane when it was hidden. */
interface LeftFocus {
  element: HTMLElement;
  range: Range | null;
}

/**
 * Keeps what a hidden pane holds from reaching the screen or the keyboard: before the pane hides, focus leaves it,
 * so keys never reach a hidden view; the menus and dialogs it portaled out hide with it; and when it shows again,
 * focus and the text selection go back where they were unless something else took focus meanwhile. Call during
 * component initialization of the element that hides.
 * @param readRoot The pane element, once mounted.
 * @param readHidden Whether the pane is hidden now.
 */
export function trackPaneHiding(readRoot: () => HTMLElement | undefined, readHidden: () => boolean): void {
  let leftFocus: LeftFocus | null = null;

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
