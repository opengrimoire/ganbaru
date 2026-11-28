import type {
  NotesBlockTextChange,
  NotesBlockTextOutcome,
  NotesConflictVersion,
  NotesFieldConflict,
} from "$lib/api/notes/conflicts";
import type { UnknownRecord } from "$lib/utils/readers";

/** A choice on a block text conflict card: one version, or every version with the others as following blocks. */
export type NotesBlockTextChoice = { kind: "version"; version: string } | { kind: "both" };

/**
 * A block text conflict this window settled, kept after the native conflict closed so the choice can be undone.
 * `kept` holds the outcome of the choice, which undo reverses. `reopened` follows an undo: the card shows the
 * versions again, and the block holds `current`, which a new choice must still find there.
 */
export type NotesSettledBlockConflict =
  | { phase: "kept"; conflict: NotesFieldConflict; choice: NotesBlockTextChoice; outcome: NotesBlockTextOutcome }
  | { phase: "reopened"; conflict: NotesFieldConflict; current: UnknownRecord };

/**
 * The change that undoes a kept choice: restore the text it replaced and trash the blocks it added, each of which
 * must still hold the text it was added with.
 */
export function notesBlockTextUndoChange(pageId: string, outcome: NotesBlockTextOutcome): NotesBlockTextChange {
  return {
    pageId,
    blockId: outcome.blockId,
    expected: outcome.after,
    text: outcome.before,
    insert: [],
    trash: outcome.inserted.map((added) => ({ ...added })),
  };
}

function storedText(version: NotesConflictVersion): UnknownRecord | null {
  return version.blockText?.stored ?? null;
}

/**
 * The change a choice makes on a reopened card, or null when a version it needs has no stored text to write. One
 * version replaces the block's text; every version keeps the displayed one in the block and adds the others after it
 * in the card's order.
 */
export function notesReopenedChoiceChange(
  pageId: string,
  conflict: NotesFieldConflict,
  current: UnknownRecord,
  choice: NotesBlockTextChoice,
): NotesBlockTextChange | null {
  const base = { pageId, blockId: conflict.id, expected: current, trash: [] };
  if (choice.kind === "version") {
    const version = conflict.versions.find((candidate) => candidate.version === choice.version);
    const text = version ? storedText(version) : null;
    return text ? { ...base, text, insert: [] } : null;
  }
  const displayed = conflict.versions.find((version) => version.displayed);
  const text = displayed ? storedText(displayed) : null;
  const insert = conflict.versions.filter((version) => !version.displayed).map(storedText);
  if (!text || insert.length === 0 || insert.some((value) => value === null)) return null;
  return { ...base, text, insert: insert.filter((value): value is UnknownRecord => value !== null) };
}

/** The settled entry that follows a choice: kept with the outcome that undo reverses. */
export function notesKeptBlockConflict(
  conflict: NotesFieldConflict,
  choice: NotesBlockTextChoice,
  outcome: NotesBlockTextOutcome,
): NotesSettledBlockConflict {
  return { phase: "kept", conflict, choice, outcome };
}

/** The settled entry that follows an undo: the card offers the versions again over the restored text. */
export function notesReopenedBlockConflict(
  conflict: NotesFieldConflict,
  undone: NotesBlockTextOutcome,
): NotesSettledBlockConflict {
  return { phase: "reopened", conflict, current: undone.after };
}
