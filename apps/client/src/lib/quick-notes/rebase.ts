import { normalizeQuickNoteRuns } from "./rich-text";
import type { QuickNote, QuickNoteImage, QuickNoteRecording, QuickNoteTextRun } from "./types";

/** The fields the Quick notes editor writes. */
export interface QuickNoteEditableFields {
  title: string;
  runs: QuickNoteTextRun[];
  images: QuickNoteImage[];
  recordings: QuickNoteRecording[];
  color: QuickNote["color"];
  background: QuickNote["background"];
  tagId: string | null;
  pinned: boolean;
}

export type QuickNoteEditableField = keyof QuickNoteEditableFields;

const EDITABLE_FIELDS: readonly QuickNoteEditableField[] = ["title", "runs", "images", "recordings", "color", "background", "tagId", "pinned"];

/** The outcome of replaying local edits on a newer canonical note. */
export type QuickNoteRebase =
  | { kind: "rebased"; fields: QuickNoteEditableFields }
  | { kind: "conflict"; fields: QuickNoteEditableField[] };

function runsEqual(left: readonly QuickNoteTextRun[], right: readonly QuickNoteTextRun[]): boolean {
  const a = normalizeQuickNoteRuns(left);
  const b = normalizeQuickNoteRuns(right);
  return a.length === b.length && a.every((run, index) => {
    const other = b[index];
    return other !== undefined
      && run.content === other.content
      && run.bold === other.bold
      && run.italic === other.italic
      && run.underline === other.underline
      && (run.heading ?? 0) === (other.heading ?? 0);
  });
}

/** Image lists match when they name the same files in the same order. */
export function quickNoteImagesEqual(left: readonly QuickNoteImage[], right: readonly QuickNoteImage[]): boolean {
  return left.length === right.length
    && left.every((image, index) => image.sha256 === right[index]?.sha256 && image.contentType === right[index]?.contentType);
}

/** Recording lists match when they name the same files with the same lengths in the same order. */
export function quickNoteRecordingsEqual(
  left: readonly QuickNoteRecording[],
  right: readonly QuickNoteRecording[],
): boolean {
  return left.length === right.length
    && left.every((recording, index) => recording.sha256 === right[index]?.sha256
      && recording.contentType === right[index]?.contentType
      && recording.durationMs === right[index]?.durationMs);
}

function fieldEqual(field: QuickNoteEditableField, left: QuickNoteEditableFields, right: QuickNoteEditableFields): boolean {
  if (field === "runs") return runsEqual(left.runs, right.runs);
  if (field === "images") return quickNoteImagesEqual(left.images, right.images);
  if (field === "recordings") return quickNoteRecordingsEqual(left.recordings, right.recordings);
  return left[field] === right[field];
}

/** Whether two notes hold the same value in every editable field. */
export function quickNoteFieldsEqual(left: QuickNoteEditableFields, right: QuickNoteEditableFields): boolean {
  return EDITABLE_FIELDS.every((field) => fieldEqual(field, left, right));
}

/** Copies the editable fields of a note. */
export function quickNoteEditableFields(note: QuickNoteEditableFields): QuickNoteEditableFields {
  return {
    title: note.title,
    runs: note.runs.map((run) => ({ ...run })),
    images: note.images.map((image) => ({ ...image })),
    recordings: note.recordings.map((recording) => ({ ...recording })),
    color: note.color,
    background: note.background,
    tagId: note.tagId,
    pinned: note.pinned,
  };
}

/**
 * Replays the editor's unsaved changes on a canonical note that changed meanwhile.
 *
 * A field the editor did not change takes the canonical value, and a field only the editor
 * changed keeps the local value. A field both sides changed to different values is a conflict,
 * which the caller must not resolve silently.
 *
 * @param base The canonical note the editor started from.
 * @param local The editor's current values.
 * @param canonical The newer canonical note.
 */
export function rebaseQuickNoteEdits(
  base: QuickNoteEditableFields,
  local: QuickNoteEditableFields,
  canonical: QuickNoteEditableFields,
): QuickNoteRebase {
  const fields = quickNoteEditableFields(canonical);
  const conflicts: QuickNoteEditableField[] = [];
  for (const field of EDITABLE_FIELDS) {
    if (fieldEqual(field, local, base) || fieldEqual(field, local, canonical)) continue;
    if (!fieldEqual(field, canonical, base)) {
      conflicts.push(field);
      continue;
    }
    switch (field) {
      case "title": fields.title = local.title; break;
      case "runs": fields.runs = local.runs.map((run) => ({ ...run })); break;
      case "images": fields.images = local.images.map((image) => ({ ...image })); break;
      case "recordings": fields.recordings = local.recordings.map((recording) => ({ ...recording })); break;
      case "color": fields.color = local.color; break;
      case "background": fields.background = local.background; break;
      case "tagId": fields.tagId = local.tagId; break;
      case "pinned": fields.pinned = local.pinned; break;
    }
  }
  return conflicts.length > 0 ? { kind: "conflict", fields: conflicts } : { kind: "rebased", fields };
}
