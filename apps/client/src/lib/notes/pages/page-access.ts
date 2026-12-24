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

/**
 * The read of a page's shared roots. A reread keeps the roots it last read for the same page, so reopening a page or a
 * change elsewhere does not flash it read-only; a page's read is only ever looked up by its own id.
 */
export type NotesPageRootsRead =
  | {
      phase: "loading";
      token: number;
      previous: readonly ScopeRef[] | null;
      /** Whether an earlier read of the page answered, even with a failure, so a retry never hides a page already shown. */
      answered: boolean;
    }
  | { phase: "ready"; roots: readonly ScopeRef[] }
  | { phase: "failed"; failure: NotesFailure };

/** The roots a read knows: the read ones, or the last ones while a reread runs, or null while none are known. */
export function notesPageKnownRoots(read: NotesPageRootsRead | null): readonly ScopeRef[] | null {
  if (read === null || read.phase === "failed") return null;
  return read.phase === "ready" ? read.roots : read.previous;
}

/** Full access, for a page of the person's own space and for block renderers that no editor owns. */
export const FULL_NOTES_PAGE_ACCESS: NotesPageAccess = { edit: true, comment: true };
const NO_NOTES_PAGE_ACCESS: NotesPageAccess = { edit: false, comment: false };

/** The keys a read-only page still answers: moving around, selecting, copying, and leaving. */
const READ_ONLY_NAVIGATION_KEYS: ReadonlySet<string> = new Set([
  "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "Tab", "Escape",
  "Shift", "Control", "Alt", "Meta", "CapsLock",
]);
/** The keys that activate a focused button or link. */
const READ_ONLY_ACTIVATION_KEYS: ReadonlySet<string> = new Set(["Enter", " "]);
/** The shortcuts a read-only page still answers with the command or control key: copy and select all. */
const READ_ONLY_SHORTCUT_KEYS: ReadonlySet<string> = new Set(["c", "a"]);

/**
 * Whether a key press only reads a page, so a read-only page lets it through to the editor's handlers. Enter and Space
 * also pass when `onControl` says the press lands on a button or link outside editable text, so keyboard users can
 * open, expand, and follow what a read-only page shows.
 */
export function notesReadOnlyKeyAllowed(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">,
  onControl = false,
): boolean {
  if (READ_ONLY_NAVIGATION_KEYS.has(event.key)) return true;
  if (onControl && !event.ctrlKey && !event.metaKey && !event.altKey && READ_ONLY_ACTIVATION_KEYS.has(event.key)) return true;
  if ((event.ctrlKey || event.metaKey) && !event.altKey) return READ_ONLY_SHORTCUT_KEYS.has(event.key.toLowerCase());
  return false;
}

/**
 * The access on a page, given the read of its shared roots and the capability guard. A page whose roots are not known,
 * because no read has answered or the last one failed, gets nothing, so the editor fails closed. A page of the personal
 * space has no roots and gets full access. A page under a shared root gets what the guard allows, and the guard answers
 * unknown, which refuses, until the shared roots list is current.
 */
export function notesPageAccess(
  read: NotesPageRootsRead | null,
  can: (chain: ScopeChain, capability: CollaborationCapability) => CapabilityAnswer,
): NotesPageAccess {
  const roots = notesPageKnownRoots(read);
  if (roots === null) return NO_NOTES_PAGE_ACCESS;
  const [first, ...rest] = roots;
  if (first === undefined) return FULL_NOTES_PAGE_ACCESS;
  const chain: ScopeChain = [first, ...rest];
  return {
    edit: can(chain, "edit_notes").state === "allowed",
    comment: can(chain, "comment").state === "allowed",
  };
}

/**
 * Whether a page may be shown with what its roots read knows: once a read has answered, or with no read to wait for,
 * so the title actions land with the page instead of after it, and a failed or dropped read never holds the page back.
 */
export function notesPageRootsSettled(read: NotesPageRootsRead | null): boolean {
  return read === null || read.phase !== "loading" || read.previous !== null || read.answered;
}
