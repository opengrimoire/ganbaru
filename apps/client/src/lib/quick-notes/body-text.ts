import { checklistToText } from "$lib/quick-notes/checklist";
import { quickNotePlainText } from "$lib/quick-notes/rich-text";
import type { QuickNote } from "$lib/quick-notes/types";

/** The parts of a note that hold its body text. */
export type QuickNoteBody = Pick<QuickNote, "runs" | "checklist">;

/** Whether a listed note, which may be only a preview, holds text besides its title. */
export function quickNoteHasBodyText(note: Pick<QuickNote, "runs" | "checklistSize">): boolean {
  return note.checklistSize > 0 || quickNotePlainText(note.runs).trim().length > 0;
}

/** Whether a listed note already carries its whole body, so copying it needs no read. */
export function quickNoteBodyLoaded(
  note: Pick<QuickNote, "previewTruncated" | "checklist" | "checklistSize">,
): boolean {
  return !note.previewTruncated && note.checklist.length === note.checklistSize;
}

/**
 * The plain text of the given notes without their titles, in the given order. A note's checklist follows its text with
 * one item per line, and a blank line separates notes. Notes without text are left out.
 */
export function quickNotesBodyText(notes: readonly QuickNoteBody[]): string {
  return notes
    .map((note) => [quickNotePlainText(note.runs).trimEnd(), checklistToText(note.checklist)]
      .filter((part) => part.trim().length > 0)
      .join("\n"))
    .filter((text) => text.length > 0)
    .join("\n\n");
}
