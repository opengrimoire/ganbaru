import { Temporal } from "@js-temporal/polyfill";
import type { UtcTimestamp } from "$lib/chat/contracts";

const DATE_TEXT = /^\d{4}-\d{2}-\d{2}$/;

/**
 * The instant access ends for a calendar date chosen in `timeZone`: the start of the following day, so the chosen
 * date is the last full day of access. Returns null for text that is not a valid date.
 */
export function endDateToTimestamp(dateText: string, timeZone: string): UtcTimestamp | null {
  if (!DATE_TEXT.test(dateText)) return null;
  try {
    const next = Temporal.PlainDate.from(dateText, { overflow: "reject" }).add({ days: 1 });
    return next.toZonedDateTime(timeZone).toInstant().toString({ fractionalSecondDigits: 3 });
  } catch {
    return null;
  }
}

/** The calendar date, in `timeZone`, of the last full day of access before `endsAt`; the inverse of `endDateToTimestamp`. */
export function timestampToEndDate(endsAt: UtcTimestamp, timeZone: string): string | null {
  try {
    return Temporal.Instant.from(endsAt).toZonedDateTimeISO(timeZone).toPlainDate().subtract({ days: 1 }).toString();
  } catch {
    return null;
  }
}

/** The earliest end date the picker offers: today in `timeZone`. */
export function earliestEndDate(nowMs: number, timeZone: string): string {
  return Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(timeZone).toPlainDate().toString();
}

/** The epoch milliseconds of the start of a calendar date in `timeZone`, for formatting that date; null for text that is not a valid date. */
export function endDateToDisplayMs(dateText: string, timeZone: string): number | null {
  if (!DATE_TEXT.test(dateText)) return null;
  try {
    return Temporal.PlainDate.from(dateText, { overflow: "reject" }).toZonedDateTime(timeZone).epochMilliseconds;
  } catch {
    return null;
  }
}
