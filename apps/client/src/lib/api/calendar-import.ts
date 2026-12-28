/** Bridge for iCalendar file imports: the native picker and the import of each picked file. */

import { invoke } from "@tauri-apps/api/core";
import { dbUrl } from "$lib/api/db";
import type { Calendar } from "$lib/calendar/types";
import {
  readArray,
  readNonNegativeSafeInteger,
  readNullable,
  readRecord,
  readString,
} from "$lib/utils/readers";

/** One `.ics` file the picker read. Its contents stay in Rust. */
export interface PickedCalendarFile {
  readonly name: string;
}

/** What one import changed, with the backend's warnings. */
export interface CalendarImportSummary {
  readonly added: number;
  readonly updated: number;
  readonly skippedOlder: number;
  readonly warnings: readonly string[];
  /** Whether any event was written. */
  readonly changed: boolean;
}

/** The outcome of one file. `imported` is null when the file had nothing to import. */
export interface CalendarFileImport {
  readonly imported: { readonly calendar: Calendar; readonly summary: CalendarImportSummary } | null;
  /** Problems found while reading the file, as English diagnostic text. */
  readonly fileWarnings: readonly string[];
}

function mapPickedFile(value: unknown, label: string): PickedCalendarFile {
  return { name: readString(readRecord(value, label).name, `${label}.name`) };
}

function mapCalendar(value: unknown, label: string): Calendar {
  const row = readRecord(value, label);
  return {
    id: readString(row.id, `${label}.id`),
    name: readString(row.name, `${label}.name`),
    color: readString(row.color, `${label}.color`),
    source: readString(row.source, `${label}.source`),
    visible: row.visible === 1,
    readOnly: row.read_only === 1,
    sourceUrl: readNullable(row.source_url, `${label}.source_url`, readString) ?? undefined,
    lastSynced: readNullable(row.last_synced, `${label}.last_synced`, readString) ?? undefined,
    createdAt: readString(row.created_at, `${label}.created_at`),
    updatedAt: readString(row.updated_at, `${label}.updated_at`),
  };
}

function mapSummary(value: unknown, label: string): CalendarImportSummary {
  const row = readRecord(value, label);
  return {
    added: readNonNegativeSafeInteger(row.added, `${label}.added`),
    updated: readNonNegativeSafeInteger(row.updated, `${label}.updated`),
    skippedOlder: readNonNegativeSafeInteger(row.skippedOlder, `${label}.skippedOlder`),
    warnings: readArray(row.warnings, `${label}.warnings`, readString),
    changed: readArray(row.applied, `${label}.applied`, readRecord).length > 0,
  };
}

/** Validates the outcome of one imported file. */
export function mapCalendarFileImport(value: unknown): CalendarFileImport {
  const label = "calendar file import";
  const row = readRecord(value, label);
  const calendar = readNullable(row.calendar, `${label}.calendar`, mapCalendar);
  const summary = readNullable(row.summary, `${label}.summary`, mapSummary);
  if ((calendar === null) !== (summary === null)) {
    throw new Error(`${label} must have both a calendar and a summary, or neither`);
  }
  return {
    imported: calendar && summary ? { calendar, summary } : null,
    fileWarnings: readArray(row.fileWarnings, `${label}.fileWarnings`, (warning, warningLabel) =>
      readString(readRecord(warning, warningLabel).message, `${warningLabel}.message`)),
  };
}

/**
 * Opens the native picker and reads one `.ics` file, or every `.ics` file of a `.zip`.
 *
 * @returns The picked files in import order, or null when the user cancels.
 */
export async function pickCalendarFiles(): Promise<PickedCalendarFile[] | null> {
  return readNullable(
    await invoke<unknown>("vault_pick_and_read_ics_import"),
    "picked calendar files",
    (value, label) => readArray(value, label, mapPickedFile),
  );
}

/**
 * Imports one picked file into the calendar that carries its name. Each picked file can be imported once.
 *
 * @param position - Zero-based position in the last {@link pickCalendarFiles} result.
 */
export async function importPickedCalendarFile(position: number): Promise<CalendarFileImport> {
  return mapCalendarFileImport(await invoke<unknown>("calendar_import_picked_ics", {
    dbUrl: dbUrl(),
    position,
    deviceZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
  }));
}
