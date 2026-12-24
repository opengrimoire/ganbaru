/**
 * Bridge for Notes sync conflicts: page titles, block text, property values, discussion status, and comment bodies.
 */

import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import { mapNotesPersonLabel, type NotesPersonLabel } from "$lib/notes/people";
import { mapSyncDeviceRef, type SyncDeviceRef } from "$lib/api/sync";
import type { NotesBlockUpdate, NotesRichText } from "$lib/notes/types";
import { parseNotesRichTextArray } from "$lib/notes/validation/rich-text";
import {
  readArray,
  readBoolean,
  readEnum,
  readNonNegativeSafeInteger,
  readRecord,
  readString,
  type UnknownRecord,
} from "$lib/utils/readers";

/**
 * Fields of a page that can hold a conflict. The id of a conflict is the page id for a title, the block id for block
 * text, the property id for a value, the thread id for a discussion status, and the comment id for a comment body.
 */
export const NOTES_CONFLICT_TARGETS = [
  "page_title",
  "block_text",
  "property_value",
  "thread_status",
  "comment_body",
] as const;
export type NotesConflictTarget = (typeof NOTES_CONFLICT_TARGETS)[number];

/** One concurrent version of a field. */
export interface NotesConflictVersion {
  /** Opaque id for choosing this version. */
  version: string;
  device: SyncDeviceRef;
  /** The person the space's authorization chain names for the device. */
  person: NotesPersonLabel;
  editedAtMs: number;
  /** Whether every device shows this version now. */
  displayed: boolean;
  /** Plain text of the version; for a discussion status, `open` or `resolved`. */
  text: string;
  /** For block text, the version's stored text group; null for other fields. */
  blockText: NotesBlockText | null;
}

/** The parts of a block's text group the view renders as formatted text. */
export interface NotesBlockTextView {
  richText: NotesRichText[] | null;
  /** Table row cells, each a run of rich text. */
  cells: NotesRichText[][] | null;
  caption: NotesRichText[] | null;
}

/** A block's stored text group as the native side holds it, with the parts the view renders. */
export interface NotesBlockText {
  /** The stored group exactly as read, sent back unchanged to keep or restore it. */
  stored: UnknownRecord;
  /** The rendered parts, or null when a part is not valid rich text, so the view shows the plain text instead. */
  view: NotesBlockTextView | null;
}

/** The versions of one field in conflict. */
export interface NotesFieldConflict {
  target: NotesConflictTarget;
  id: string;
  versions: NotesConflictVersion[];
  /** Whether every version can be kept, the others as new blocks after the block. */
  keepBoth: boolean;
}

/** A block a block text resolution or change added after the block, with the stored text group it was added with. */
export interface NotesAddedBlock {
  blockId: string;
  text: UnknownRecord;
}

/** What a block text resolution or change did: the block's stored text group before and after, and the blocks it added. */
export interface NotesBlockTextOutcome {
  blockId: string;
  before: UnknownRecord;
  after: UnknownRecord;
  inserted: NotesAddedBlock[];
}

/**
 * A direct change of a block's text, to undo a resolution or choose again; refused with `changed` when the block no
 * longer holds `expected`, or a block to trash no longer holds its text or gained child blocks.
 */
export interface NotesBlockTextChange {
  pageId: string;
  blockId: string;
  expected: UnknownRecord;
  text: UnknownRecord;
  /** Text groups added as new blocks after the block, in order. */
  insert: UnknownRecord[];
  /** Blocks an earlier outcome added, moved to the trash. */
  trash: NotesAddedBlock[];
}

/** The conflicts of a page; empty when it has none. */
export interface NotesPageConflicts {
  pageId: string;
  conflicts: NotesFieldConflict[];
}

/** Keep the version every device shows, use another one, or, for block text, keep every version. */
export type NotesConflictChoice = { kind: "displayed" } | { kind: "version"; version: string } | { kind: "both" };

export interface NotesConflictResolution {
  pageId: string;
  target: NotesConflictTarget;
  id: string;
  choice: NotesConflictChoice;
}

/**
 * A conflict read or resolution failure. `resolved` means the conflict, version, or block is gone; `unfit` means the
 * chosen block version no longer fits the block's type, so only the shown version can be kept; `changed` means the
 * block was edited after the choice being undone.
 */
export class NotesConflictError extends Error {
  constructor(readonly code: NotesConflictErrorCode, message: string) {
    super(message);
    this.name = "NotesConflictError";
  }
}

function readOptionalRichText(value: unknown, label: string): NotesRichText[] | null {
  return value === undefined ? null : parseNotesRichTextArray(value, label);
}

function readBlockTextView(stored: UnknownRecord, label: string): NotesBlockTextView | null {
  try {
    return {
      richText: readOptionalRichText(stored.rich_text, `${label}.rich_text`),
      cells:
        stored.cells === undefined
          ? null
          : readArray(stored.cells, `${label}.cells`, (cell, cellLabel) => parseNotesRichTextArray(cell, cellLabel)),
      caption: readOptionalRichText(stored.caption, `${label}.caption`),
    };
  } catch {
    return null;
  }
}

/** Validates a block's stored text group; a part that is not valid rich text leaves only the plain text to show. */
export function mapNotesBlockText(value: unknown, label: string): NotesBlockText {
  const stored = readRecord(value, label);
  return { stored, view: readBlockTextView(stored, label) };
}

function mapVersion(value: unknown, label: string): NotesConflictVersion {
  const row = readRecord(value, label);
  return {
    version: readString(row.version, `${label}.version`),
    device: mapSyncDeviceRef(row.device, `${label}.device`),
    person: mapNotesPersonLabel(row.person, `${label}.person`),
    editedAtMs: readNonNegativeSafeInteger(row.editedAtMs, `${label}.editedAtMs`),
    displayed: readBoolean(row.displayed, `${label}.displayed`),
    text: readString(row.text, `${label}.text`),
    blockText: row.blockText === undefined ? null : mapNotesBlockText(row.blockText, `${label}.blockText`),
  };
}

function mapFieldConflict(value: unknown, label: string): NotesFieldConflict {
  const row = readRecord(value, label);
  return {
    target: readEnum(row.target, NOTES_CONFLICT_TARGETS, `${label}.target`),
    id: readString(row.id, `${label}.id`),
    versions: readArray(row.versions, `${label}.versions`, mapVersion),
    keepBoth: readBoolean(row.keepBoth, `${label}.keepBoth`),
  };
}

/** Validates what a block text resolution or change did. */
export function mapNotesBlockTextOutcome(value: unknown): NotesBlockTextOutcome {
  const row = readRecord(value, "notes block text outcome");
  return {
    blockId: readString(row.blockId, "notes block text outcome.blockId"),
    before: readRecord(row.before, "notes block text outcome.before"),
    after: readRecord(row.after, "notes block text outcome.after"),
    inserted: readArray(row.inserted, "notes block text outcome.inserted", mapAddedBlock),
  };
}

function mapAddedBlock(value: unknown, label: string): NotesAddedBlock {
  const row = readRecord(value, label);
  return {
    blockId: readString(row.blockId, `${label}.blockId`),
    text: readRecord(row.text, `${label}.text`),
  };
}

/** Validates the conflicts of a page from the native side. */
export function mapNotesPageConflicts(value: unknown): NotesPageConflicts {
  const row = readRecord(value, "notes conflicts");
  return {
    pageId: readString(row.pageId, "notes conflicts.pageId"),
    conflicts: readArray(row.conflicts, "notes conflicts.conflicts", mapFieldConflict),
  };
}

const CONFLICT_ERROR_CODES = ["resolved", "unfit", "changed", "failed"] as const;
export type NotesConflictErrorCode = (typeof CONFLICT_ERROR_CODES)[number];

/** Turns a native `{ code, message }` rejection into a {@link NotesConflictError}, and passes other errors through. */
export function toNotesConflictError(error: unknown): unknown {
  if (typeof error !== "object" || error === null || !("code" in error) || !("message" in error)) return error;
  const { code, message } = error;
  if (typeof message !== "string") return error;
  const known = CONFLICT_ERROR_CODES.find((candidate) => candidate === code);
  return known ? new NotesConflictError(known, message) : error;
}

/** Reads the conflicts of a page. */
export async function loadNotesPageConflicts(pageId: string): Promise<NotesPageConflicts> {
  const dbUrl = await ensureDbUrl();
  try {
    return mapNotesPageConflicts(await invoke<unknown>("notes_conflicts", { dbUrl, pageId }));
  } catch (error: unknown) {
    throw toNotesConflictError(error);
  }
}

/** What settling a mismatched row value would do. */
export interface NotesMismatchedValuePreview {
  /** Whether converting drops part or all of the stored value. */
  conversionLosesData: boolean;
}

/** Validates a mismatched value preview from the native side. */
export function mapNotesMismatchedValuePreview(value: unknown): NotesMismatchedValuePreview {
  const row = readRecord(value, "notes mismatched value preview");
  return {
    conversionLosesData: readBoolean(row.conversionLosesData, "notes mismatched value preview.conversionLosesData"),
  };
}

/** Reads whether converting a row value stored under another type than its property's drops data. */
export async function previewNotesMismatchedValue(pageId: string, propertyId: string): Promise<NotesMismatchedValuePreview> {
  const dbUrl = await ensureDbUrl();
  return mapNotesMismatchedValuePreview(
    await invoke<unknown>("notes_preview_mismatched_value", { dbUrl, pageId, propertyId }),
  );
}

/**
 * Converts a row value stored under another type than its property's current type, or discards it. A value the new
 * type cannot represent converts to that type's empty value; {@link previewNotesMismatchedValue} tells beforehand.
 */
export async function settleNotesMismatchedValue(pageId: string, propertyId: string, convert: boolean): Promise<void> {
  const dbUrl = await ensureDbUrl();
  await invoke<null>("notes_settle_mismatched_value", { dbUrl, pageId, propertyId, convert });
}

/** Resolves a conflict on every enrolled device; a block text resolution returns what it did, for undo. */
export async function resolveNotesConflict(resolution: NotesConflictResolution): Promise<NotesBlockTextOutcome | null> {
  const dbUrl = await ensureDbUrl();
  let value: unknown;
  try {
    value = await invoke<unknown>("notes_resolve_conflict", { dbUrl, resolution });
  } catch (error: unknown) {
    throw toNotesConflictError(error);
  }
  return value === null || value === undefined ? null : mapNotesBlockTextOutcome(value);
}

/** Changes a block's text after a block text resolution, to undo it or choose again. */
export async function changeNotesBlockText(change: NotesBlockTextChange): Promise<NotesBlockTextOutcome> {
  const dbUrl = await ensureDbUrl();
  let value: unknown;
  try {
    value = await invoke<unknown>("notes_change_block_text", { dbUrl, change });
  } catch (error: unknown) {
    throw toNotesConflictError(error);
  }
  return mapNotesBlockTextOutcome(value);
}

/**
 * Validates merged block text from the native side, which holds the same text keys as the text it merged.
 *
 * @param value The encoded text group, or `null` when the merge abstained.
 * @param keys The keys both merged sides hold.
 */
export function mapNotesMergedBlockText(value: unknown, keys: readonly string[]): UnknownRecord | null {
  if (value === null) return null;
  const label = "notes merged block text";
  const parsed: unknown = JSON.parse(readString(value, label));
  const { stored, view } = mapNotesBlockText(parsed, label);
  const merged = Object.keys(stored);
  if (!view || merged.length !== keys.length || !keys.every((key) => Object.hasOwn(stored, key))) {
    throw new Error(`${label} does not match the text it merged`);
  }
  return stored;
}

/**
 * Merges two edits of one block's text group on the native side.
 *
 * @returns The merged text group, or `null` when the edits need the user's choice.
 */
export async function mergeNotesBlockText(
  base: UnknownRecord,
  local: UnknownRecord,
  canonical: UnknownRecord,
): Promise<UnknownRecord | null> {
  const value = await invoke<unknown>("notes_merge_block_text", {
    base: JSON.stringify(base),
    left: JSON.stringify(local),
    right: JSON.stringify(canonical),
  });
  return mapNotesMergedBlockText(value, Object.keys(local));
}

/**
 * Records unsaved local text a held edit sets aside in the page's history, so it stays restorable there; resolves to
 * the snapshot id, or null when history is off or the block is no longer on the page.
 */
export async function recordNotesSetAsideEdit(pageId: string, blockId: string, update: NotesBlockUpdate): Promise<string | null> {
  const dbUrl = await ensureDbUrl();
  const value = await invoke<unknown>("notes_record_set_aside_edit", { dbUrl, pageId, blockId, update });
  return value === null || value === undefined ? null : readString(value, "notes set aside snapshot id");
}
