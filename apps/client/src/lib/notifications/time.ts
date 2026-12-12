import { formatDateTime, formatRelativeMinutes } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";
import type { Translate } from "$lib/i18n/translator.svelte";

const MINUTE_MS = 60_000;
const RELATIVE_LIMIT_MINUTES = 60;

/**
 * Formats when a notification happened as briefly as it stays clear: minutes within the last hour, the time within
 * the same day, and the date before that.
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
  if (minutesAgo < RELATIVE_LIMIT_MINUTES) return formatRelativeMinutes(t, -minutesAgo);
  const at = new Date(atMs);
  const now = new Date(nowMs);
  if (at.toDateString() === now.toDateString()) {
    return formatDateTime(locale, at, { hour: "numeric", minute: "2-digit", hour12: timeFormat === "12h" });
  }
  return formatDateTime(locale, at, {
    month: "short",
    day: "numeric",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}
