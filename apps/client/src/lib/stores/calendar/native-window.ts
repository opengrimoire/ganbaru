import { invoke } from "@tauri-apps/api/core";
import type { Temporal } from "@js-temporal/polyfill";
import { ensureDbUrl } from "$lib/api/db";
import type { CalendarEvent } from "$lib/calendar/types";
import { mapWindowRows, type CalendarWindowRows } from "./event-hydration";
import { normalizeEventColor } from "$lib/calendar/utils";
import { isMusicOutputDevice } from "$lib/music/output-device";
import { toCalendarDate, type DbCalendarEvent, type DbOverride, type DbWindowAttendee } from "$lib/calendar/db-rows";

/**
 * One occurrence as native reads send it. The template and the override are positions in the window's `events` and
 * `overrides`, so a series is sent once however often it occurs. `original` is 1 when the occurrence keeps its
 * template's own identity instead of one derived from the recurrence date.
 */
export type NativeOccurrenceRow = [
  event: number,
  original: number,
  recurrenceDate: string,
  start: string,
  end: string,
  override: number | null,
];

export interface CalendarExpansionDiagnostic {
  event_id: string;
  message: string;
}

/** Which window text of one template native reads shortened. */
interface ShortenedWindowText {
  event_id: string;
  title: boolean;
  location: boolean;
}

interface NativeCalendarWindow extends CalendarWindowRows {
  occurrences: NativeOccurrenceRow[];
  diagnostics: CalendarExpansionDiagnostic[];
  omitted_template_count: number;
  shortened_text: ShortenedWindowText[];
}

export interface NativeCalendarWindowRequest {
  windowStartDate: string;
  windowEndDate: string;
  renderZone: string;
  includeTotalEventCount: boolean;
}

export interface MappedNativeCalendarWindow {
  sourceEvents: CalendarEvent[];
  windowEvents: CalendarEvent[];
  totalEventCount: number | null;
  diagnostics: CalendarExpansionDiagnostic[];
  omittedTemplateCount: number;
}

type Validator<T> = (value: unknown) => value is T;
type Schema<T> = { [K in keyof T]-?: Validator<T[K]> };

const MAX_RECORDS = 500_000;
const MAX_TEXT_BYTES = 64 * 1024 * 1024;

/** Filter already expanded native occurrences without recomputing recurrence or changing identity. */
export function nativeCalendarEventsInWindow(
  events: readonly CalendarEvent[],
  windowStart: Temporal.PlainDate,
  windowEnd: Temporal.PlainDate,
): CalendarEvent[] {
  const start = windowStart.toString();
  const endExclusive = windowEnd.add({ days: 1 }).toString();
  return events.filter((event) => event.start.slice(0, 10) < endExclusive
    && event.end.slice(0, 10) >= start);
}

/** The identity native expansion gives an occurrence of a template. */
function occurrenceId(templateId: string, [, original, recurrenceDate]: NativeOccurrenceRow): string {
  return original === 1 ? templateId : `${templateId}::${recurrenceDate}`;
}

/** Validate every consumed field and all native occurrence/child ownership references. */
export function parseNativeCalendarWindow(value: unknown): NativeCalendarWindow {
  let textBytes = 0;
  let records = 0;
  const text: Validator<string> = (value): value is string => {
    if (typeof value !== "string") return false;
    textBytes += value.length * 3;
    return textBytes <= MAX_TEXT_BYTES;
  };
  const number: Validator<number> = (value): value is number => typeof value === "number" && Number.isSafeInteger(value);
  const flag: Validator<number> = (value): value is number => value === 0 || value === 1;
  const boolean: Validator<boolean> = (value): value is boolean => typeof value === "boolean";
  const nullable = <T>(check: Validator<T>): Validator<T | null> => (value): value is T | null => value === null || check(value);
  const optional = <T>(check: Validator<T>): Validator<T | undefined> => (value): value is T | undefined => value === undefined || check(value);
  const nullableText = nullable(text);
  const nullableNumber = nullable(number);
  const status: Validator<string> = (value): value is string => value === "confirmed" || value === "tentative" || value === "cancelled";
  const transparency: Validator<string> = (value): value is string => value === "opaque" || value === "transparent";
  const date: Validator<string> = (value): value is string => text(value) && /^\d{4}-\d{2}-\d{2}$/u.test(value)
    && Number.isFinite(Date.parse(`${value}T00:00:00Z`)) && new Date(`${value}T00:00:00Z`).toISOString().slice(0, 10) === value;
  const instant: Validator<string> = (value): value is string => text(value) && /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/u.test(value)
    && Number.isFinite(Date.parse(value)) && new Date(value).toISOString() === value;
  function record<T>(schema: Schema<T>): Validator<T> {
    return (value): value is T => {
      if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
      records += 1;
      if (records > MAX_RECORDS) return false;
      const row = value as Record<string, unknown>;
      return (Object.keys(schema) as (keyof T)[]).every((key) => schema[key](row[String(key)]));
    };
  }
  const array = <T>(check: Validator<T>): Validator<T[]> => (value): value is T[] => Array.isArray(value)
    && value.length <= MAX_RECORDS && value.every(check);
  const index: Validator<number> = (value): value is number => number(value) && value >= 0;
  const occurrenceChecks = [index, flag, date, instant, instant, nullable(index)];
  const occurrence: Validator<NativeOccurrenceRow> = (value): value is NativeOccurrenceRow => {
    records += 1;
    return records <= MAX_RECORDS && Array.isArray(value) && value.length === occurrenceChecks.length
      && occurrenceChecks.every((check, position) => check(value[position]));
  };
  const event = record<DbCalendarEvent>({
    id: text, title: text, start_time: text, end_time: text, timezone: text, calendar_id: text,
    project_id: nullableText, project_group_id: nullableText, environment_id: nullableText,
    playlist_id: nullableText, music_output_device: nullable(isMusicOutputDevice), color: nullableNumber,
    rrule: nullableText, notifications: nullableText, exceptions: nullableText, repeat_until: nullableText,
    all_day: flag, location: text, has_call_link: optional(flag), meeting_enabled: flag,
    has_music_playlist: optional(flag), has_soundscape: optional(flag), transparency, status,
    local_rsvp_status: nullableText, created_at: text, rdate: nullableText, rhythm_kind: nullableText,
    rhythm_source: nullableText, preset_key: nullableText, count_focus_duration_minutes: nullableNumber,
    count_short_break_minutes: nullableNumber, count_long_break_minutes: nullableNumber,
    count_long_break_after_focus_count: nullableNumber, sequence_steps: nullableText, idle_timeout_minutes: nullableNumber,
  });
  const override = record<DbOverride>({
    id: text, parent_event_id: text, recurrence_id: text, recurrence_range: nullableText,
    title: nullableText, start_time: nullableText, end_time: nullableText, color: nullableNumber,
    status: nullable(status), transparency: nullable(transparency),
  });
  const payload = record<NativeCalendarWindow>({
    events: array(event), overrides: array(override),
    attendees: array(record<DbWindowAttendee>({ event_id: text, email: text, status: text })),
    total_event_count: nullable(number),
    occurrences: array(occurrence),
    diagnostics: array(record<CalendarExpansionDiagnostic>({ event_id: text, message: text })),
    omitted_template_count: (value): value is number => number(value) && value >= 0,
    shortened_text: array(record<ShortenedWindowText>({ event_id: text, title: boolean, location: boolean })),
  });
  if (!payload(value)) throw new Error("Invalid native Calendar window");
  const events = new Set(value.events.map((event) => event.id));
  const overrides = new Set(value.overrides.map((override) => override.id));
  const ids = new Set<string>();
  if (events.size !== value.events.length || overrides.size !== value.overrides.length
    || value.events.length > 10_000 || value.occurrences.length > 10_000
    || (value.total_event_count !== null && value.total_event_count < value.events.length)
    || value.attendees.some((row) => !events.has(row.event_id))
    || value.overrides.some((row) => !events.has(row.parent_event_id))
    || value.diagnostics.some((row) => !events.has(row.event_id))
    || value.shortened_text.some((row) => !events.has(row.event_id))) {
    throw new Error("Invalid native Calendar row ownership or bounds");
  }
  for (const row of value.occurrences) {
    const [eventIndex, , , start, end, overrideIndex] = row;
    const event = value.events.at(eventIndex);
    const id = event && occurrenceId(event.id, row);
    if (!event || id === undefined || ids.has(id)
      || (overrideIndex !== null && value.overrides.at(overrideIndex)?.parent_event_id !== event.id)
      || Date.parse(end) < Date.parse(start)
      || (event.all_day === 0 && end === start)) {
      throw new Error("Invalid native Calendar occurrence provenance or range");
    }
    ids.add(id);
  }
  return value;
}

/** Mark the template text native reads shortened, so a panel always loads its full value. */
function markShortenedText(events: readonly CalendarEvent[], rows: readonly ShortenedWindowText[]): void {
  const byId = new Map(rows.map((row) => [row.event_id, row]));
  for (const event of events) {
    const row = byId.get(event.id);
    if (row?.title) event.windowTitleShortened = true;
    if (row?.location) event.windowLocationShortened = true;
  }
}

/** Freeze a value and everything it holds. */
function deepFreeze(value: unknown): void {
  if (typeof value !== "object" || value === null || Object.isFrozen(value)) return;
  Object.freeze(value);
  for (const nested of Object.values(value)) deepFreeze(nested);
}

/**
 * Map canonical instants to render labels, applying only the override selected by native expansion.
 *
 * Every occurrence shares its template's nested values (recurrence, reminders, Focus rhythm, overrides, attendees)
 * instead of holding a copy, so those are frozen.
 */
export function mapNativeCalendarWindow(value: unknown, renderZone: string): MappedNativeCalendarWindow {
  const rows = parseNativeCalendarWindow(value);
  const sourceEvents = mapWindowRows(rows, renderZone);
  markShortenedText(sourceEvents, rows.shortened_text);
  for (const template of sourceEvents) {
    for (const shared of Object.values(template)) deepFreeze(shared);
  }
  const windowEvents = rows.occurrences.map((row): CalendarEvent => {
    const [templateIndex, original, recurrenceDate, start, end, overrideIndex] = row;
    const template = sourceEvents.at(templateIndex);
    if (!template) throw new Error("Native Calendar occurrence template is missing");
    const event: CalendarEvent = {
      ...template,
      id: occurrenceId(template.id, row),
      start: toCalendarDate(start, renderZone, template.allDay),
      end: toCalendarDate(end, renderZone, template.allDay),
      recurrenceDate,
    };
    if (!template.allDay) {
      event.startInstant = start;
      event.endInstant = end;
    }
    if (original === 0) event.recurringParentId = template.id;
    if (overrideIndex !== null) {
      const override = rows.overrides.at(overrideIndex);
      if (!override) throw new Error("Native Calendar selected override is missing");
      if (override.title !== null) {
        event.title = override.title;
        delete event.windowTitleShortened;
      }
      const color = normalizeEventColor(override.color);
      if (color !== undefined) event.color = color;
      if (override.status === "cancelled" || override.status === "tentative" || override.status === "confirmed") event.status = override.status;
      if (override.transparency === "opaque" || override.transparency === "transparent") event.transparency = override.transparency;
    }
    return event;
  });
  return {
    sourceEvents,
    windowEvents,
    totalEventCount: rows.total_event_count,
    diagnostics: rows.diagnostics,
    omittedTemplateCount: rows.omitted_template_count,
  };
}

/** Fetch canonical source rows and occurrences without sending a frontend recurrence projection back to Rust. */
export async function loadNativeCalendarWindow(
  request: NativeCalendarWindowRequest,
  purpose: "render" | "focus" | "notifications" = "render",
): Promise<MappedNativeCalendarWindow> {
  const command = purpose === "focus" ? "calendar_load_native_focus_window"
    : purpose === "notifications" ? "calendar_load_native_notification_window" : "calendar_load_native_window";
  const value = await invoke<unknown>(command, {
    dbUrl: await ensureDbUrl(), request,
  });
  return mapNativeCalendarWindow(value, request.renderZone);
}
