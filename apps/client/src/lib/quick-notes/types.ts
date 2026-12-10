import type { EventColor } from "$lib/calendar/types";
import type { SyncDeviceRef } from "$lib/api/sync";

export const QUICK_NOTE_TITLE_MAX_CHARS = 200;
export const QUICK_NOTE_BODY_MAX_CHARS = 65_536;
/** Local create limit; synchronized devices can hold more tags. */
export const QUICK_NOTE_TAG_LIMIT = 9;
export const QUICK_NOTE_TAG_NAME_MAX_CHARS = 40;
export const QUICK_NOTE_ORDER_KEY_MAX_CHARS = 128;
export const QUICK_NOTE_IMAGE_LIMIT = 24;
/** Checklist items one note may hold, matching the native limit. */
export const QUICK_NOTE_CHECKLIST_LIMIT = 500;
/** Characters in one checklist item, matching the native limit. */
export const QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS = 2_000;
export const QUICK_NOTE_IMAGE_MAX_BYTES = 25 * 1024 * 1024;
/** Designs a note may draw behind its content, in the order the picker offers them. */
export const QUICK_NOTE_BACKGROUNDS = Object.freeze([
  "clouds",
  "leaves",
  "stars",
  "mountains",
  "beach",
  "city",
  "food",
  "groceries",
  "study",
  "science",
  "mind",
  "art",
  "music",
  "confetti",
] as const);

export type QuickNoteBackground = (typeof QUICK_NOTE_BACKGROUNDS)[number];

export const QUICK_NOTE_IMAGE_CONTENT_TYPES = Object.freeze([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
] as const);

export type QuickNoteImageContentType = (typeof QUICK_NOTE_IMAGE_CONTENT_TYPES)[number];

/** Voice recordings one note may hold, matching the native limit. */
export const QUICK_NOTE_RECORDING_LIMIT = 10;
/** Bytes of one recording file, matching the native limit. */
export const QUICK_NOTE_RECORDING_MAX_BYTES = 24 * 1024 * 1024;
/** Length of one recording in milliseconds, matching the native limit. */
export const QUICK_NOTE_RECORDING_MAX_DURATION_MS = 30 * 60 * 1000;
/** Reminders one note may hold, matching the native limit. */
export const QUICK_NOTE_MAX_REMINDERS = 32;
/** The latest reminder time in Unix milliseconds, the last millisecond of the year 9999 UTC. */
export const QUICK_NOTE_MAX_REMINDER_MS = 253_402_300_799_999;

export const QUICK_NOTE_RECORDING_CONTENT_TYPES = Object.freeze([
  "audio/webm",
  "audio/ogg",
  "audio/mp4",
] as const);

export type QuickNoteRecordingContentType = (typeof QUICK_NOTE_RECORDING_CONTENT_TYPES)[number];

/** A stored recording file, before the note adds the length the recorder measured. */
export interface QuickNoteRecordingFile {
  /** Lowercase hex SHA-256 of the file bytes. */
  sha256: string;
  contentType: QuickNoteRecordingContentType;
  byteSize: number;
}

/** A note's reference to a content-addressed voice recording in the vault. */
export interface QuickNoteRecording extends QuickNoteRecordingFile {
  /** Length of the audio in milliseconds. */
  durationMs: number;
}

export type QuickNoteRecordingErrorCode = "unsupported" | "too_large" | "unavailable" | "failed";

/** A note's reference to a content-addressed image file in the vault. */
export interface QuickNoteImage {
  /** Lowercase hex SHA-256 of the file bytes. */
  sha256: string;
  contentType: QuickNoteImageContentType;
  byteSize: number;
  /** Displayed width in pixels, after the image orientation is applied. */
  width: number;
  /** Displayed height in pixels, after the image orientation is applied. */
  height: number;
}

/** Images a picker imported, and the picked files that were left out. */
export interface QuickNoteImagePick {
  images: QuickNoteImage[];
  rejected: { fileName: string; code: QuickNoteImageErrorCode }[];
  /** Picked files past the limit that were not imported. */
  skipped: number;
}

export type QuickNoteImageErrorCode = "unsupported" | "too_large" | "unavailable" | "failed";

/** A line's text style: 0 is normal text, and 1 and 2 are the large and small headings. */
export type QuickNoteHeading = 0 | 1 | 2;

export interface QuickNoteTextRun {
  content: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  /**
   * The heading of the line the run sits on, absent for normal text. Every run of a line, its ending line break
   * included, carries the heading of the line's first character.
   */
  heading?: 1 | 2;
}

/** One checklist item of a note. */
export interface QuickNoteChecklistItem {
  id: string;
  text: string;
  checked: boolean;
}

export interface QuickNote {
  id: string;
  title: string;
  bodyPlainText: string;
  runs: QuickNoteTextRun[];
  previewTruncated: boolean;
  images: QuickNoteImage[];
  /** Voice recordings in note order. */
  recordings: QuickNoteRecording[];
  /** Checklist items in list order; a card preview carries only the first unchecked items. */
  checklist: QuickNoteChecklistItem[];
  /** Checklist items the note holds. */
  checklistSize: number;
  /** Checked checklist items the note holds. */
  checklistChecked: number;
  /** Distinct reminder times in Unix milliseconds, earliest first, past ones included. */
  reminders: number[];
  color: EventColor;
  /** Design drawn behind the note, or null for the note color alone. */
  background: QuickNoteBackground | null;
  tagId: string | null;
  pinned: boolean;
  archived: boolean;
  trashedAt: string | null;
  revision: number;
  createdAt: string;
  updatedAt: string;
  /** Whether an enrolled device wrote a concurrent title, body, image list, or recording list that is still unresolved. */
  hasConflict: boolean;
}

export type QuickNotesCollection = "active" | "archive" | "trash";

/** A reminder still to come, with what its notification shows. */
export interface QuickNoteUpcomingReminder {
  noteId: string;
  remindAtMs: number;
  title: string;
  /** The start of the note body. */
  preview: string;
}

export interface QuickNotesWindow {
  notes: QuickNote[];
  nextCursor: string | null;
}

export interface QuickNoteCreate {
  id: string;
  title: string;
  runs: QuickNoteTextRun[];
  images: QuickNoteImage[];
  recordings: QuickNoteRecording[];
  color: EventColor;
  background: QuickNoteBackground | null;
  tagId: string | null;
  pinned: boolean;
}

export interface QuickNoteTag {
  id: string;
  name: string;
  /** Palette slot that notes take when they are tagged. */
  color: EventColor;
  /** Background design that notes created in the tag start with, or null for none. */
  background: QuickNoteBackground | null;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

/** Result of one trash purge pass. */
export interface QuickNotesTrashPurge {
  purged: number;
  /** When the oldest remaining trashed note expires; null when nothing is due. */
  nextPurgeAt: string | null;
}

export interface QuickNoteUpdate extends QuickNoteCreate {
  expectedRevision: number;
}

export interface QuickNoteRevisionRequest {
  id: string;
  expectedRevision: number;
}

export interface QuickNoteReorderRequest {
  id: string;
  previousId: string | null;
  nextId: string | null;
  tagId: string | null;
}

export interface QuickNoteTagReorderRequest {
  id: string;
  previousId: string | null;
  nextId: string | null;
}

export interface QuickNoteFormatting {
  bold: boolean;
  italic: boolean;
  underline: boolean;
}

export type QuickNoteFormattingName = keyof QuickNoteFormatting;

export const EMPTY_QUICK_NOTE_FORMATTING: QuickNoteFormatting = Object.freeze({
  bold: false,
  italic: false,
  underline: false,
});

/** A note field that can hold a sync conflict. */
export type QuickNoteConflictField = "title" | "body" | "images" | "recordings";

/** One concurrent version of a field in conflict. */
export interface QuickNoteConflictVersion {
  /** Opaque version id for resolving. */
  version: string;
  device: SyncDeviceRef;
  editedAtMs: number;
  /** Whether this version is the one every device shows. */
  displayed: boolean;
  title: string | null;
  runs: QuickNoteTextRun[] | null;
  images: QuickNoteImage[] | null;
  recordings: QuickNoteRecording[] | null;
}

/** The versions of one field in conflict, newest first. */
export interface QuickNoteConflictGroup {
  field: QuickNoteConflictField;
  versions: QuickNoteConflictVersion[];
}

/** The conflicts of a note; `groups` is empty when it has none. */
export interface QuickNoteConflict {
  id: string;
  groups: QuickNoteConflictGroup[];
}

export type QuickNoteConflictChoice =
  | { kind: "displayed" }
  | { kind: "version"; version: string }
  | { kind: "keep_both"; version: string };

export interface QuickNoteConflictResolution {
  id: string;
  field: QuickNoteConflictField;
  choice: QuickNoteConflictChoice;
}

/** The note after a resolution, and the note created to keep both versions. */
export interface QuickNoteConflictResolved {
  note: QuickNote;
  copy: QuickNote | null;
}
