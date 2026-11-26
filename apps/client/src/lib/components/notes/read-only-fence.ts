import { notesReadOnlyKeyAllowed, type NotesPageAccess } from "$lib/notes/pages/page-access";

/** Events that change a page's content, refused outright while the page is read-only. */
const EDITING_EVENTS = ["beforeinput", "input", "paste", "cut", "drop", "dragstart", "dragover"] as const;

/**
 * Controls that Enter and Space activate without editing text. Plain buttons are left out: block focus buttons route
 * Enter into structural edits.
 */
const ACTIVATABLE_CONTROLS =
  "a[href], summary, [role='link'], [role='tab'], [role='menuitem'], [role='menuitemradio'], [role='menuitemcheckbox'], [role='option'], [aria-haspopup], [aria-expanded]";

/** Whether a key press lands on a link, tab, menu item, or disclosure outside editable text. */
function landsOnControl(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement) || target.isContentEditable) return false;
  return target.matches(ACTIVATABLE_CONTROLS);
}

/**
 * Fence a page's block list while `access()` refuses editing: editing events and editing keys stop in the capture
 * phase at this ancestor, before the list's own delegated handlers see them, so no keyboard, clipboard, or drag path
 * writes. Reading, selecting, copying, activating buttons and links, and following links keep working. The editor's
 * own context menus open only for a person who may comment, and then offer only copying and commenting. The backend
 * guard stays the authority.
 */
export function notesReadOnlyFence(node: HTMLElement, access: () => NotesPageAccess) {
  let current = access;
  const readOnly = () => !current().edit;
  const refuse = (event: Event) => {
    if (!readOnly()) return;
    event.preventDefault();
    event.stopPropagation();
  };
  const keydown = (event: KeyboardEvent) => {
    if (!readOnly() || notesReadOnlyKeyAllowed(event, landsOnControl(event.target))) return;
    event.preventDefault();
    event.stopPropagation();
  };
  // Without comment access the browser's own menu still offers copy.
  const contextMenu = (event: Event) => {
    if (readOnly() && !current().comment) event.stopPropagation();
  };
  for (const type of EDITING_EVENTS) node.addEventListener(type, refuse, true);
  node.addEventListener("keydown", keydown, true);
  node.addEventListener("contextmenu", contextMenu, true);
  return {
    update(next: () => NotesPageAccess) {
      current = next;
    },
    destroy() {
      for (const type of EDITING_EVENTS) node.removeEventListener(type, refuse, true);
      node.removeEventListener("keydown", keydown, true);
      node.removeEventListener("contextmenu", contextMenu, true);
    },
  };
}
