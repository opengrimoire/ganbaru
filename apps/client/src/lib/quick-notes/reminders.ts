import { Temporal } from "@js-temporal/polyfill";
import type { CalendarTimeFormat } from "$lib/stores/preference-options";
import { formatTimeLabel } from "$lib/calendar/utils";
import { formatDateLabel } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";
import type { Translate } from "$lib/i18n/translator.svelte";
import { QUICK_NOTE_MAX_REMINDER_MS } from "./types";

/** The quick reminder choices the reminder picker offers before Custom. */
export type QuickNoteReminderPresetKind = "laterToday" | "tomorrow" | "nextWeek";

/** A wall-clock date and time read in the viewer's time zone: `YYYY-MM-DD` and `HH:MM`. */
export interface QuickNoteReminderWallTime {
  date: string;
  time: string;
}

/** A quick reminder choice and the instant it names. */
export interface QuickNoteReminderPreset extends QuickNoteReminderWallTime {
  kind: QuickNoteReminderPresetKind;
  atMs: number;
}

/** Which day a reminder falls on, relative to today, for its label. */
export type QuickNoteReminderDay = "today" | "tomorrow" | "other";

/** Hour of the evening reminder later today. */
export const QUICK_NOTE_REMINDER_EVENING_HOUR = 18;
/** Hour of the morning reminders tomorrow and next week. */
export const QUICK_NOTE_REMINDER_MORNING_HOUR = 8;

const DATE_TEXT = /^\d{4}-\d{2}-\d{2}$/;
const TIME_TEXT = /^\d{2}:\d{2}$/;
const SLOT_MINUTES = 30;
const MONDAY = 1;

function wallTime(value: Temporal.ZonedDateTime): QuickNoteReminderWallTime {
  return {
    date: value.toPlainDate().toString(),
    time: value.toPlainTime().toString({ smallestUnit: "minute" }),
  };
}

function atHour(day: Temporal.PlainDate, hour: number, timeZone: string): Temporal.ZonedDateTime {
  return day.toPlainDateTime({ hour }).toZonedDateTime(timeZone, { disambiguation: "compatible" });
}

/**
 * The quick reminder choices at `nowMs`: this evening while it is still ahead, tomorrow morning, and the Monday
 * morning of next week, which is never tomorrow.
 */
export function quickNoteReminderPresets(nowMs: number, timeZone: string): QuickNoteReminderPreset[] {
  const now = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone);
  const today = now.toPlainDate();
  const presets: QuickNoteReminderPreset[] = [];
  const evening = atHour(today, QUICK_NOTE_REMINDER_EVENING_HOUR, timeZone);
  if (evening.epochMilliseconds > nowMs) {
    presets.push({ kind: "laterToday", atMs: evening.epochMilliseconds, ...wallTime(evening) });
  }
  const tomorrow = atHour(today.add({ days: 1 }), QUICK_NOTE_REMINDER_MORNING_HOUR, timeZone);
  presets.push({ kind: "tomorrow", atMs: tomorrow.epochMilliseconds, ...wallTime(tomorrow) });
  let daysUntilMonday = (7 + MONDAY - today.dayOfWeek) % 7;
  if (daysUntilMonday <= 1) daysUntilMonday += 7;
  const monday = atHour(today.add({ days: daysUntilMonday }), QUICK_NOTE_REMINDER_MORNING_HOUR, timeZone);
  presets.push({ kind: "nextWeek", atMs: monday.epochMilliseconds, ...wallTime(monday) });
  return presets;
}

/**
 * The instant a picked date and time names in `timeZone`. A time the clock skips moves forward past the gap, and a
 * time the clock repeats takes its earlier reading.
 *
 * @returns Unix milliseconds, or null for text that is not a real date and time or an unknown zone.
 */
export function quickNoteReminderAt(value: QuickNoteReminderWallTime, timeZone: string): number | null {
  if (!DATE_TEXT.test(value.date) || !TIME_TEXT.test(value.time)) return null;
  try {
    const date = Temporal.PlainDate.from(value.date, { overflow: "reject" });
    const time = Temporal.PlainTime.from(value.time, { overflow: "reject" });
    const ms = date.toPlainDateTime(time).toZonedDateTime(timeZone, { disambiguation: "compatible" }).epochMilliseconds;
    return ms > 0 && ms <= QUICK_NOTE_MAX_REMINDER_MS ? ms : null;
  } catch {
    return null;
  }
}

/** The wall-clock date and time of a reminder in `timeZone`. */
export function quickNoteReminderWallTime(ms: number, timeZone: string): QuickNoteReminderWallTime {
  return wallTime(Temporal.Instant.fromEpochMilliseconds(ms).toZonedDateTimeISO(timeZone));
}

/** Where a custom reminder starts: the next half hour at least an hour from now. */
export function suggestedQuickNoteReminder(nowMs: number, timeZone: string): QuickNoteReminderWallTime {
  const later = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone).add({ hours: 1 });
  const minutes = later.hour * 60 + later.minute + (later.second > 0 || later.millisecond > 0 ? 1 : 0);
  const midnight = later.toPlainDate().toPlainDateTime();
  const slot = midnight.add({ minutes: Math.ceil(minutes / SLOT_MINUTES) * SLOT_MINUTES });
  return { date: slot.toPlainDate().toString(), time: slot.toPlainTime().toString({ smallestUnit: "minute" }) };
}

/** Which day a reminder falls on relative to the day of `nowMs` in `timeZone`. */
export function quickNoteReminderDay(ms: number, nowMs: number, timeZone: string): QuickNoteReminderDay {
  const day = Temporal.Instant.fromEpochMilliseconds(ms).toZonedDateTimeISO(timeZone).toPlainDate();
  const today = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone).toPlainDate();
  if (day.equals(today)) return "today";
  if (day.equals(today.add({ days: 1 }))) return "tomorrow";
  return "other";
}

/** Reminder times without repeats, earliest first. */
export function normalizeQuickNoteReminders(times: readonly number[]): number[] {
  return [...new Set(times)].sort((left, right) => left - right);
}

/** Whether two reminder lists hold the same times. */
export function sameQuickNoteReminders(left: readonly number[], right: readonly number[]): boolean {
  const a = normalizeQuickNoteReminders(left);
  const b = normalizeQuickNoteReminders(right);
  return a.length === b.length && a.every((time, index) => time === b[index]);
}

/** The times to add and remove to turn the stored reminders into the shown ones. */
export function quickNoteReminderChanges(
  stored: readonly number[],
  shown: readonly number[],
): { added: number[]; removed: number[] } {
  const storedSet = new Set(stored);
  const shownSet = new Set(shown);
  return {
    added: normalizeQuickNoteReminders(shown.filter((time) => !storedSet.has(time))),
    removed: normalizeQuickNoteReminders(stored.filter((time) => !shownSet.has(time))),
  };
}

/**
 * The reminders to show after a save that sent `sent` stored `stored`, keeping what was added or removed while the
 * save ran.
 */
export function mergeQuickNoteReminders(
  sent: readonly number[],
  current: readonly number[],
  stored: readonly number[],
): number[] {
  const { added, removed } = quickNoteReminderChanges(sent, current);
  const removedSet = new Set(removed);
  return normalizeQuickNoteReminders([...stored, ...added].filter((time) => !removedSet.has(time)));
}

/** Reminders at or after `nowMs`, earliest first. */
export function upcomingQuickNoteReminders(times: readonly number[], nowMs: number): number[] {
  return normalizeQuickNoteReminders(times.filter((time) => time >= nowMs));
}

/** What a reminder label needs from the viewer's settings. */
export interface QuickNoteReminderLabelContext {
  locale: AppLocale;
  timeZone: string;
  timeFormat: CalendarTimeFormat;
  t: Translate;
  nowMs: number;
}

/** The time of day of a reminder, in the viewer's clock format. */
export function quickNoteReminderTimeLabel(ms: number, context: QuickNoteReminderLabelContext): string {
  return formatTimeLabel(quickNoteReminderWallTime(ms, context.timeZone).time, context.timeFormat);
}

/** The day of a reminder with its weekday, adding the year only when it is not the current one. */
export function quickNoteReminderDateLabel(ms: number, context: QuickNoteReminderLabelContext): string {
  const sameYear = quickNoteReminderWallTime(ms, context.timeZone).date.slice(0, 4)
    === quickNoteReminderWallTime(context.nowMs, context.timeZone).date.slice(0, 4);
  return formatDateLabel(context.locale, ms, {
    timeZone: context.timeZone,
    weekday: "long",
    month: "short",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  });
}

/** A reminder as people say it: today or tomorrow by name, other days by their date, and the time. */
export function quickNoteReminderLabel(ms: number, context: QuickNoteReminderLabelContext): string {
  const time = quickNoteReminderTimeLabel(ms, context);
  const day = quickNoteReminderDay(ms, context.nowMs, context.timeZone);
  if (day === "today") return context.t("quickNotes.reminder.todayAt", time);
  if (day === "tomorrow") return context.t("quickNotes.reminder.tomorrowAt", time);
  return `${quickNoteReminderDateLabel(ms, context)}, ${time}`;
}

/**
 * Reads the note id of a `quick-note-notification-open` event, or null when the payload is not one.
 *
 * @param payload The untrusted event payload.
 */
export function quickNoteNotificationNoteId(payload: unknown): string | null {
  if (!payload || typeof payload !== "object") return null;
  const noteId = (payload as Record<string, unknown>).noteId;
  return typeof noteId === "string" && noteId.length > 0 ? noteId : null;
}
