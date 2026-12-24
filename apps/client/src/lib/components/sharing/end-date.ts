import { Temporal } from "@js-temporal/polyfill";
import type { UtcTimestamp } from "$lib/chat/contracts";

/** A wall-clock date and time a person picks: `YYYY-MM-DD` and `HH:MM`, read in the viewer's time zone. */
export type LocalDateTime = { date: string; time: string };

const DATE_TEXT = /^\d{4}-\d{2}-\d{2}$/;
const TIME_TEXT = /^\d{2}:\d{2}$/;
const SLOT_MINUTES = 30;

/**
 * The instant a picked date and time names in `timeZone`. A time the clock skips moves forward past the gap, and a
 * time the clock repeats takes its earlier reading.
 *
 * @returns The instant, or null for text that is not a real date and time or an unknown zone.
 */
export function dateTimeToTimestamp(value: LocalDateTime, timeZone: string): UtcTimestamp | null {
  if (!DATE_TEXT.test(value.date) || !TIME_TEXT.test(value.time)) return null;
  try {
    const date = Temporal.PlainDate.from(value.date, { overflow: "reject" });
    const time = Temporal.PlainTime.from(value.time, { overflow: "reject" });
    return date.toPlainDateTime(time).toZonedDateTime(timeZone, { disambiguation: "compatible" }).toInstant().toString({ fractionalSecondDigits: 3 });
  } catch {
    return null;
  }
}

/**
 * The date and time, in `timeZone`, of an instant; the inverse of `dateTimeToTimestamp`.
 *
 * @returns The wall-clock reading, or null when the timestamp cannot be read.
 */
export function timestampToDateTime(value: UtcTimestamp, timeZone: string): LocalDateTime | null {
  try {
    const local = Temporal.Instant.from(value).toZonedDateTimeISO(timeZone).toPlainDateTime();
    return { date: local.toPlainDate().toString(), time: local.toPlainTime().toString({ smallestUnit: "minute" }) };
  } catch {
    return null;
  }
}

/**
 * The date and time a picker starts on: `days` from now, rounded up to the next half hour so it matches a time the
 * time list offers.
 *
 * @param nowMs The current time in Unix milliseconds.
 * @param timeZone The viewer's time zone.
 * @param days How many days ahead to start.
 */
export function suggestedDateTime(nowMs: number, timeZone: string, days: number): LocalDateTime {
  const local = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone).add({ days }).toPlainDateTime();
  const minutes = local.hour * 60 + local.minute + (local.second > 0 || local.millisecond > 0 ? 1 : 0);
  const rounded = Math.ceil(minutes / SLOT_MINUTES) * SLOT_MINUTES;
  const slot = local.with({ hour: 0, minute: 0, second: 0, millisecond: 0, microsecond: 0, nanosecond: 0 }).add({ minutes: rounded });
  return { date: slot.toPlainDate().toString(), time: slot.toPlainTime().toString({ smallestUnit: "minute" }) };
}

/** The earliest date a picker offers: today in `timeZone`. */
export function earliestPickableDate(nowMs: number, timeZone: string): string {
  return Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone).toPlainDate().toString();
}

/**
 * Writes a moment as `YYYY-MM-DD HH:MM` in 24-hour time in `timeZone`, the same in every locale, so sharing dates
 * read like the values the date and time pickers take.
 *
 * @param value The moment as an ISO 8601 UTC timestamp.
 * @param timeZone The viewer's time zone.
 * @returns The written moment, or null when `value` or `timeZone` is not valid.
 */
export function formatShortTimestamp(value: UtcTimestamp, timeZone: string): string | null {
  const local = timestampToDateTime(value, timeZone);
  return local === null ? null : `${local.date} ${local.time}`;
}
