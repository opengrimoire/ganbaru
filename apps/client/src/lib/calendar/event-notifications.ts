import type { CalendarEvent } from "./types";
import { addDays, formatDatePart, formatTimeLabel, formatTimeRange, parseCalendarDate } from "./utils";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { CalendarTimeFormat } from "$lib/stores/preference-options";

export type EventNotificationCopyInput = Pick<
  CalendarEvent,
  "start" | "end" | "allDay" | "location"
>;

/** The catalog, locale, and time format a Calendar notification is written in. */
export interface EventNotificationFormatOptions {
  readonly t: Translate;
  readonly locale: string | readonly string[];
  readonly timeFormat: CalendarTimeFormat;
}

/** A short date, with its year only when `withYear` is set, such as "Dec 8" or "Dec 8, 2027". */
function formatNotificationDate(
  date: Date,
  locale: string | readonly string[],
  withYear: boolean,
): string {
  return new Intl.DateTimeFormat(locale, {
    month: "short",
    day: "numeric",
    ...(withYear ? { year: "numeric" } : {}),
  }).format(date);
}

/** Whether a timed event ends on its start date, counting an end at the next midnight as the same day. */
function endsOnStartDay(start: Date, end: Date): boolean {
  if (formatDatePart(start) === formatDatePart(end)) return true;
  return end.getHours() === 0
    && end.getMinutes() === 0
    && formatDatePart(addDays(start, 1)) === formatDatePart(end);
}

/**
 * When an event happens, the way the notification reads it: the time range alone for an event today, with the date
 * for another day, and each end's date and time for an event spanning days. Years appear when a date falls outside
 * the year of `now` or the two ends fall in different years.
 */
function formatEventNotificationWhen(
  event: EventNotificationCopyInput,
  now: Date,
  options: EventNotificationFormatOptions,
): string {
  const { t, locale, timeFormat } = options;
  const start = parseCalendarDate(event.start);
  const end = parseCalendarDate(event.end);
  const validEnd = Number.isNaN(end.getTime()) || end < start ? start : end;
  const year = now.getFullYear();
  const withYear = start.getFullYear() !== year
    || validEnd.getFullYear() !== year
    || start.getFullYear() !== validEnd.getFullYear();
  const startDate = formatNotificationDate(start, locale, withYear);
  const endDate = formatNotificationDate(validEnd, locale, withYear);
  const today = formatDatePart(start) === formatDatePart(now);

  if (event.allDay) {
    if (formatDatePart(start) !== formatDatePart(validEnd)) return `${startDate} - ${endDate}`;
    return today
      ? t("calendar.notification.allDay")
      : t("calendar.notification.allDayOn", startDate);
  }

  if (!endsOnStartDay(start, validEnd)) {
    const startLabel = t("calendar.notification.dateTime", startDate, formatTimeLabel(event.start, timeFormat));
    const endLabel = t("calendar.notification.dateTime", endDate, formatTimeLabel(event.end, timeFormat));
    return `${startLabel} - ${endLabel}`;
  }
  const range = formatTimeRange(event.start, event.end, timeFormat, "compact");
  return today ? range : t("calendar.notification.datedTimeRange", startDate, range);
}

/** The body of a Calendar event notification: when the event happens, then its location when it has one. */
export function formatEventNotificationBody(
  event: EventNotificationCopyInput,
  now: Date,
  options: EventNotificationFormatOptions,
): string {
  const lines = [formatEventNotificationWhen(event, now, options)];
  const location = event.location?.trim().replace(/\s+/g, " ");
  if (location) lines.push(location);
  return lines.join("\n");
}

/** How long before an event or date a notification fires, in words, such as "2 hours before" or "At start". */
export function formatNotificationOffset(minutes: number, t: Translate): string {
  if (minutes === 0) return t("calendar.notifications.atStart");
  if (minutes < 60) return t("calendar.notifications.minutesBefore", minutes);
  const hours = Math.floor(minutes / 60);
  const remainingMinutes = minutes % 60;
  if (minutes < 1440) {
    if (remainingMinutes === 0) return t("calendar.notifications.hoursBefore", hours);
    return t("calendar.notifications.compactHoursMinutesBefore", hours, remainingMinutes);
  }
  const days = Math.floor(minutes / 1440);
  if (minutes % 10080 === 0) return t("calendar.notifications.weeksBefore", minutes / 10080);
  if (minutes % 1440 === 0) return t("calendar.notifications.daysBefore", days);
  const remainingHours = Math.floor((minutes % 1440) / 60);
  return t("calendar.notifications.compactDaysHoursBefore", days, remainingHours);
}
