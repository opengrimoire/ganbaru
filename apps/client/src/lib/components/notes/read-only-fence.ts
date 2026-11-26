import { notesReadOnlyKeyAllowed } from "$lib/notes/pages/page-access";

/** Events that change a page's content, refused outright while the page is read-only. */
const EDITING_EVENTS = ["beforeinput", "input", "paste", "cut", "drop", "dragstart", "dragover"] as const;

/**
 * Fence a page's block list while `readOnly()` answers true: editing events and editing keys stop in the capture
 * phase at this ancestor, before the list's own delegated handlers see them, so no keyboard, clipboard, drag, or menu
 * path writes. Reading, selecting, copying, and following links keep working. The backend guard stays the authority.
 */
export function notesReadOnlyFence(node: HTMLElement, readOnly: () => boolean) {
  let current = readOnly;
  const refuse = (event: Event) => {
    if (!current()) return;
    event.preventDefault();
    event.stopPropagation();
  };
  const keydown = (event: KeyboardEvent) => {
    if (!current() || notesReadOnlyKeyAllowed(event)) return;
    event.preventDefault();
    event.stopPropagation();
  };
  // The editor's own menus offer cut, paste, and formatting; the browser's menu still offers copy.
  const contextMenu = (event: Event) => {
    if (current()) event.stopPropagation();
  };
  for (const type of EDITING_EVENTS) node.addEventListener(type, refuse, true);
  node.addEventListener("keydown", keydown, true);
  node.addEventListener("contextmenu", contextMenu, true);
  return {
    update(next: () => boolean) {
      current = next;
    },
    destroy() {
      for (const type of EDITING_EVENTS) node.removeEventListener(type, refuse, true);
      node.removeEventListener("keydown", keydown, true);
      node.removeEventListener("contextmenu", contextMenu, true);
    },
  };
}
