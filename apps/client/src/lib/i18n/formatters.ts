import type { AppLocale } from "./locales";
import type { Translate } from "./translator.svelte";

export function formatDateTime(
  locale: AppLocale,
  value: Date | number,
  options: Intl.DateTimeFormatOptions,
): string {
  return new Intl.DateTimeFormat(locale, options).format(value);
}

/** Formats a span between two instants the way the locale writes ranges, sharing the parts both ends have in common. */
export function formatDateRange(
  locale: AppLocale,
  start: Date | number,
  end: Date | number,
  options: Intl.DateTimeFormatOptions,
): string {
  return new Intl.DateTimeFormat(locale, options).formatRange(start, end);
}

/**
 * Starts a label with a capital letter in the given locale. Some locales, such as Spanish, write day and month names
 * in lowercase; the app capitalizes them when they open a label, so "domingo 7" shows as "Domingo 7".
 */
export function capitalizeLabel(text: string, locale?: string | readonly string[]): string {
  const [first = ""] = text;
  const language = typeof locale === "string" ? locale : locale?.[0];
  return first.toLocaleUpperCase(language) + text.slice(first.length);
}

/** Formats a date or time as a label that starts with a capital letter, whatever the locale's own casing. */
export function formatDateLabel(
  locale: AppLocale,
  value: Date | number,
  options: Intl.DateTimeFormatOptions,
): string {
  return capitalizeLabel(formatDateTime(locale, value, options), locale);
}

/** Locales whose full dates join the weekday to the date without a comma, as in "Viernes 6 de noviembre de 2026". */
const WEEKDAY_WITHOUT_COMMA_LOCALES: ReadonlySet<AppLocale> = new Set<AppLocale>(["es"]);

/** Formats the full date with its weekday, as a label that starts with a capital letter. */
export function formatFullDateLabel(
  locale: AppLocale,
  value: Date | number,
  options: Pick<Intl.DateTimeFormatOptions, "timeZone"> = {},
): string {
  const parts = new Intl.DateTimeFormat(locale, { ...options, dateStyle: "full" }).formatToParts(value);
  const dropComma = WEEKDAY_WITHOUT_COMMA_LOCALES.has(locale);
  const text = parts
    .map((part, index) => (dropComma && part.type === "literal" && parts[index - 1]?.type === "weekday" ? part.value.replace(",", "") : part.value))
    .join("");
  return capitalizeLabel(text, locale);
}

export function formatNumber(
  locale: AppLocale,
  value: number,
  options: Intl.NumberFormatOptions = {},
): string {
  return new Intl.NumberFormat(locale, options).format(value);
}

/** A size in the largest unit that keeps it at one or more, with one decimal below ten. */
export function formatByteSize(locale: AppLocale, bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"] as const;
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  const digits = unitIndex === 0 || value >= 10 ? 0 : 1;
  return `${formatNumber(locale, value, { minimumFractionDigits: digits, maximumFractionDigits: digits })} ${units[unitIndex]}`;
}

export function formatList(
  locale: AppLocale,
  values: readonly string[],
  options: Intl.ListFormatOptions = {},
): string {
  return new Intl.ListFormat(locale, options).format(values);
}

/** One piece of a localized list: a value by its index in the input, or the separator text between values. */
export type ListPart = { type: "value"; index: number } | { type: "separator"; text: string };

/**
 * Splits a localized list into its values and separators, so each value can render as its own element, such as a
 * button, while the locale still decides the commas and conjunction around them.
 */
export function formatListParts(
  locale: AppLocale,
  values: readonly string[],
  options: Intl.ListFormatOptions = {},
): ListPart[] {
  let index = 0;
  return new Intl.ListFormat(locale, options).formatToParts(values).map((part): ListPart =>
    part.type === "element" ? { type: "value", index: index++ } : { type: "separator", text: part.value },
  );
}

export function pluralCategory(
  locale: AppLocale,
  value: number,
  options: Intl.PluralRulesOptions = {},
): Intl.LDMLPluralRule {
  return new Intl.PluralRules(locale, options).select(value);
}

export function formatRelativeMinutes(
  t: Translate,
  minutesFromNow: number,
): string {
  const rounded = Math.round(minutesFromNow);
  if (rounded === 0) return t("format.relativeMinutesNow");
  if (rounded > 0) return t("format.relativeMinutesFuture", rounded);
  return t("format.relativeMinutesPast", Math.abs(rounded));
}

export function formatRelativeDays(
  t: Translate,
  daysFromNow: number,
): string {
  const rounded = Math.round(daysFromNow);
  if (rounded === 0) return t("format.relativeDaysToday");
  if (rounded > 0) return t("format.relativeDaysFuture", rounded);
  return t("format.relativeDaysPast", Math.abs(rounded));
}

/**
 * Wraps text from another person or device in first-strong isolate marks, so a right-to-left
 * name interpolated into a sentence keeps its own direction without reordering the sentence.
 */
export function isolateText(text: string): string {
  return `\u{2068}${text}\u{2069}`;
}
