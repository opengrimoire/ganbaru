import type { CollaborationCapability, ScopeRef } from "$lib/api/collaboration";
import type { CapabilityAnswer, ScopeChain } from "$lib/components/sharing/shared-scopes-model";
import type { NotesFailure } from "$lib/notes/failure";

/**
 * What the person may do on an open page: edit its content, and comment. Both are false while the page's space is not
 * confirmed, so the editor opens read-only rather than accept edits the backend would refuse.
 */
export interface NotesPageAccess {
  edit: boolean;
  comment: boolean;
}

/** The read of a page's shared roots, kept with the page it was made for so a late answer never lands on another page. */
export type NotesPageRootsState =
  | { phase: "loading"; pageId: string; token: number }
  | { phase: "ready"; pageId: string; roots: readonly ScopeRef[] }
  | { phase: "failed"; pageId: string; failure: NotesFailure };

/** Full access, for a page of the person's own space and for block renderers that no editor owns. */
export const FULL_NOTES_PAGE_ACCESS: NotesPageAccess = { edit: true, comment: true };
const NO_NOTES_PAGE_ACCESS: NotesPageAccess = { edit: false, comment: false };

/** The keys a read-only page still answers: moving around, selecting, copying, and leaving. */
const READ_ONLY_NAVIGATION_KEYS: ReadonlySet<string> = new Set([
  "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "Tab", "Escape",
  "Shift", "Control", "Alt", "Meta", "CapsLock",
]);
/** The shortcuts a read-only page still answers with the command or control key: copy and select all. */
const READ_ONLY_SHORTCUT_KEYS: ReadonlySet<string> = new Set(["c", "a"]);

/** Whether a key press only reads a page, so a read-only page lets it through to the editor's handlers. */
export function notesReadOnlyKeyAllowed(event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  if (READ_ONLY_NAVIGATION_KEYS.has(event.key)) return true;
  if ((event.ctrlKey || event.metaKey) && !event.altKey) return READ_ONLY_SHORTCUT_KEYS.has(event.key.toLowerCase());
  return false;
}

/**
 * The access on page `pageId`, given the read of its shared roots and the capability guard. A page whose roots are
 * not read yet, failed to read, or were read for another page gets nothing, so the editor fails closed. A page of the
 * personal space has no roots and gets full access. A page under a shared root gets what the guard allows, and the
 * guard answers unknown, which refuses, until the shared roots list is current.
 */
export function notesPageAccess(
  state: NotesPageRootsState | null,
  pageId: string,
  can: (chain: ScopeChain, capability: CollaborationCapability) => CapabilityAnswer,
): NotesPageAccess {
  if (state === null || state.pageId !== pageId || state.phase !== "ready") return NO_NOTES_PAGE_ACCESS;
  const [first, ...rest] = state.roots;
  if (first === undefined) return FULL_NOTES_PAGE_ACCESS;
  const chain: ScopeChain = [first, ...rest];
  return {
    edit: can(chain, "edit_notes").state === "allowed",
    comment: can(chain, "comment").state === "allowed",
  };
}
