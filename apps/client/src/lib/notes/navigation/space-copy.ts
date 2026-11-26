import type { ScopeRef } from "$lib/api/collaboration";
import type { NotesMoveSpaces } from "$lib/api/notes/knowledge";
import type { SharedScopeIndex } from "$lib/components/sharing/shared-scopes-model";
import { sharedScopeOf } from "$lib/components/sharing/shared-scopes-model";
import type { NotesFailure } from "$lib/notes/failure";
import type { NotesMovePageRequest } from "$lib/notes/types";

/**
 * A page dropped into another space cannot move there, since a move never changes who sees a row. It is copied to the
 * destination and the original goes to Trash once the person confirms. The flow is one value with one owner, and every
 * phase keeps the page and the destination it was started for, so a late answer lands only on its own flow.
 */
export type NotesSpaceCopy =
  | { phase: "idle" }
  | { phase: "confirming"; token: number; pageId: string; title: string; destination: NotesMovePageRequest; spaces: NotesMoveSpaces }
  | { phase: "copying"; token: number; pageId: string; title: string; destination: NotesMovePageRequest; spaces: NotesMoveSpaces }
  | {
    phase: "copyFailed";
    token: number;
    pageId: string;
    title: string;
    destination: NotesMovePageRequest;
    spaces: NotesMoveSpaces;
    failure: NotesFailure;
  }
  | { phase: "trashing"; token: number; pageId: string; title: string; copyId: string }
  | { phase: "trashFailed"; token: number; pageId: string; title: string; copyId: string; failure: NotesFailure };

/** No copy in flight. */
export const IDLE_SPACE_COPY: NotesSpaceCopy = { phase: "idle" };

/** Asks the person to confirm a copy of `pageId` into the other space `spaces` names. */
export function confirmSpaceCopy(
  token: number,
  pageId: string,
  title: string,
  destination: NotesMovePageRequest,
  spaces: NotesMoveSpaces,
): NotesSpaceCopy {
  return { phase: "confirming", token, pageId, title, destination, spaces };
}

/** Starts the copy from a confirmation or retries a failed one; any other phase stays as it is. */
export function startSpaceCopy(copy: NotesSpaceCopy): NotesSpaceCopy {
  if (copy.phase !== "confirming" && copy.phase !== "copyFailed") return copy;
  const { token, pageId, title, destination, spaces } = copy;
  return { phase: "copying", token, pageId, title, destination, spaces };
}

/** The outcome of one step: the copy's id after a copy, nothing after the original went to Trash. */
export type SpaceCopyOutcome<Value> = { ok: true; value: Value } | { ok: false; failure: NotesFailure };

/**
 * Lands the copy's outcome when it belongs to the copy in flight: a copy that landed moves on to Trash the original,
 * a failed copy waits for a retry with nothing changed.
 */
export function settleSpaceCopy(copy: NotesSpaceCopy, token: number, outcome: SpaceCopyOutcome<string>): NotesSpaceCopy {
  if (copy.phase !== "copying" || copy.token !== token) return copy;
  if (!outcome.ok) return { ...copy, phase: "copyFailed", failure: outcome.failure };
  return { phase: "trashing", token, pageId: copy.pageId, title: copy.title, copyId: outcome.value };
}

/** Retries sending the original to Trash after the copy landed; any other phase stays as it is. */
export function retrySpaceCopyTrash(copy: NotesSpaceCopy): NotesSpaceCopy {
  if (copy.phase !== "trashFailed") return copy;
  const { token, pageId, title, copyId } = copy;
  return { phase: "trashing", token, pageId, title, copyId };
}

/** Lands the Trash outcome: done when the original is in Trash, or a retry that keeps the copy when it is not. */
export function settleSpaceCopyTrash(copy: NotesSpaceCopy, token: number, outcome: SpaceCopyOutcome<void>): NotesSpaceCopy {
  if (copy.phase !== "trashing" || copy.token !== token) return copy;
  if (outcome.ok) return IDLE_SPACE_COPY;
  return { ...copy, phase: "trashFailed", failure: outcome.failure };
}

/** One side of a copy across spaces: the shared root's title and how many other people hold access, or the personal space. */
export type SpaceCopySide =
  | { kind: "personal" }
  | { kind: "shared"; title: string | null; otherPeople: number };

function spaceSide(index: SharedScopeIndex, roots: readonly ScopeRef[]): SpaceCopySide {
  if (roots.length === 0) return { kind: "personal" };
  let title: string | null = null;
  let otherPeople = 0;
  for (const root of roots) {
    const shared = sharedScopeOf(index, root);
    if (!shared) continue;
    title ??= shared.title;
    otherPeople = Math.max(otherPeople, shared.otherPeople);
  }
  return { kind: "shared", title, otherPeople };
}

/** Who loses access with the original and who gains it with the copy, read from the shared roots the person holds. */
export function spaceCopyAudience(
  index: SharedScopeIndex,
  spaces: NotesMoveSpaces,
): { leaving: SpaceCopySide; entering: SpaceCopySide } {
  return { leaving: spaceSide(index, spaces.from), entering: spaceSide(index, spaces.to) };
}
