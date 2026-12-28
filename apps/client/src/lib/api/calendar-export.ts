/** Bridge for the iCalendar file export of one calendar. */

import { invoke } from "@tauri-apps/api/core";
import { dbUrl } from "$lib/api/db";
import { readBoolean, readRecord } from "$lib/utils/readers";

/** The outcome of one export. */
export interface CalendarFileExport {
  /** False when the user cancels the save dialog. */
  readonly saved: boolean;
  /** The calendar holds imports with different `METHOD` values, so the file says `PUBLISH`. */
  readonly mixedMethods: boolean;
}

/** Validates the outcome of one export. */
export function mapCalendarFileExport(value: unknown): CalendarFileExport {
  const label = "calendar file export";
  const row = readRecord(value, label);
  return {
    saved: readBoolean(row.saved, `${label}.saved`),
    mixedMethods: readBoolean(row.mixedMethods, `${label}.mixedMethods`),
  };
}

/** The suggested file name of a calendar, without characters that a file system can refuse. */
export function calendarFileName(displayName: string): string {
  return `${displayName.replace(/[^\w.-]+/g, "_")}.ics`;
}

/** Writes a calendar to an `.ics` file through the native save dialog, or to Downloads on Android. */
export async function exportCalendarFile(calendarId: string, displayName: string): Promise<CalendarFileExport> {
  return mapCalendarFileExport(await invoke<unknown>("calendar_export_ics", {
    dbUrl: dbUrl(),
    calendarId,
    defaultName: calendarFileName(displayName),
    deviceZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
  }));
}
