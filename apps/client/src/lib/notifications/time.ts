import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";
import type { Translate } from "$lib/i18n/translator.svelte";

const MINUTE_MS = 60_000;
const RELATIVE_LIMIT_MINUTES = 60;
const DAY_MS = 24 * 60 * MINUTE_MS;
/** Days back that still show as a count, such as "7d", before the date takes over. */
const RELATIVE_LIMIT_DAYS = 7;

/** Calendar days between two local dates, steady across daylight saving changes. */
function calendarDaysBetween(earlier: Date, later: Date): number {
  const start = new Date(earlier.getFullYear(), earlier.getMonth(), earlier.getDate()).getTime();
  const end = new Date(later.getFullYear(), later.getMonth(), later.getDate()).getTime();
  return Math.round((end - start) / DAY_MS);
}

/**
 * Formats when a notification happened as briefly as it stays clear: "Now" within the first half minute, compact
 * minutes such as "5m" within the last hour, the time within the same day, days such as "2d" within the last week, and
 * the date before that. The list is
 * about the past, so it leaves out "ago" like other notification lists.
 *
 * @param t Translates the relative form.
 * @param locale Locale of the time and date.
 * @param timeFormat The clock the person chose.
 * @param atMs When it happened, in Unix milliseconds.
 * @param nowMs The current time, in Unix milliseconds.
 */
export function formatNotificationTime(
  t: Translate,
  locale: AppLocale,
  timeFormat: "12h" | "24h",
  atMs: number,
  nowMs: number,
): string {
  // Another device's clock may run ahead; the notification still happened by now.
  const minutesAgo = Math.max(0, (nowMs - atMs) / MINUTE_MS);
  if (minutesAgo < RELATIVE_LIMIT_MINUTES) {
    const rounded = Math.round(minutesAgo);
    return rounded === 0
      ? t("format.relativeMinutesNow")
      : formatNumber(locale, rounded, { style: "unit", unit: "minute", unitDisplay: "narrow" });
  }
  const at = new Date(atMs);
  const now = new Date(nowMs);
  const daysAgo = calendarDaysBetween(at, now);
  if (daysAgo <= 0) {
    return formatDateTime(locale, at, { hour: "numeric", minute: "2-digit", hour12: timeFormat === "12h" });
  }
  if (daysAgo <= RELATIVE_LIMIT_DAYS) {
    return formatNumber(locale, daysAgo, { style: "unit", unit: "day", unitDisplay: "narrow" });
  }
  return formatDateTime(locale, at, {
    month: "short",
    day: "numeric",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}
