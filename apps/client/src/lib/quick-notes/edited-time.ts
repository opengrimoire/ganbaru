import { Temporal } from "@js-temporal/polyfill";
import { formatDateTime } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";

/**
 * When a note was last edited, as short as it can be told apart: the time for an edit today, the day and month for an
 * edit earlier this year, and the full date for an older one.
 *
 * @param locale The locale that writes the time or date.
 * @param updatedAt The note's last edit, as an ISO instant.
 * @param now The current instant.
 * @param timeZone The time zone that decides which day the edit falls on.
 * @returns The formatted time or date, or null when `updatedAt` is not a valid instant.
 */
export function quickNoteEditedTime(
  locale: AppLocale,
  updatedAt: string,
  now: Temporal.Instant = Temporal.Now.instant(),
  timeZone: string = Temporal.Now.timeZoneId(),
): string | null {
  let edited: Temporal.ZonedDateTime;
  try {
    edited = Temporal.Instant.from(updatedAt).toZonedDateTimeISO(timeZone);
  } catch {
    return null;
  }
  const today = now.toZonedDateTimeISO(timeZone).toPlainDate();
  const options: Intl.DateTimeFormatOptions = edited.toPlainDate().equals(today)
    ? { hour: "numeric", minute: "2-digit" }
    : edited.year === today.year
      ? { month: "short", day: "numeric" }
      : { year: "numeric", month: "short", day: "numeric" };
  return formatDateTime(locale, edited.epochMilliseconds, { ...options, timeZone });
}
