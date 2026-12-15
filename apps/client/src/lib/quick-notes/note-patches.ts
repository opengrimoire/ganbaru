import type { QuickNotesResidentPatch } from "$lib/quick-notes/initial-snapshot";
import type { QuickNote, QuickNotesCollection } from "$lib/quick-notes/types";

/**
 * Whether a saved change that keeps a note's pin and collection also keeps its place in a view. All orders by the
 * stored order and Trash by the time a note was trashed, so neither moves an edited note; Archive orders by the last
 * change, and a search can gain or lose an edited note.
 *
 * @param collection - The collection the view shows.
 * @param searchText - The view's search text.
 */
export function savedChangeKeepsPlace(collection: QuickNotesCollection, searchText: string): boolean {
  return collection !== "archive" && searchText.trim() === "";
}

function patchById(
  saved: ReadonlyMap<string, (note: QuickNote) => QuickNote>,
  effects: Omit<QuickNotesResidentPatch, "apply">,
): QuickNotesResidentPatch {
  return {
    ...effects,
    apply: (notes) => notes.map((note) => saved.get(note.id)?.(note) ?? note),
  };
}

/**
 * Copies the saved color, background, and tag of notes onto the loaded ones, keeping each loaded preview.
 *
 * @param saved - The notes as saved.
 * @param movesBetweenTags - Whether the change set a tag.
 */
export function appearancePatch(saved: readonly QuickNote[], movesBetweenTags: boolean): QuickNotesResidentPatch {
  return patchById(new Map(saved.map((after) => [after.id, (note: QuickNote): QuickNote => ({
    ...note,
    color: after.color,
    background: after.background,
    tagId: after.tagId,
    revision: after.revision,
    updatedAt: after.updatedAt,
    hasConflict: after.hasConflict,
  })])), { movesBetweenTags, reordersArchive: true });
}

/**
 * Sets the reminder times a note holds after a reminder change, which leaves the note itself unchanged.
 *
 * @param noteId - The note.
 * @param reminders - The times it holds afterwards.
 */
export function remindersPatch(noteId: string, reminders: readonly number[]): QuickNotesResidentPatch {
  return patchById(new Map([[noteId, (note: QuickNote): QuickNote => ({ ...note, reminders: [...reminders] })]]), {
    movesBetweenTags: false,
    reordersArchive: false,
  });
}
