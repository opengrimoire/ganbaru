import type { EarlierShare, EarlierShareEffect, ShareSummary } from "$lib/api/collaboration";
import { formatNumber } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";

/** The kinds of item a first share counts, in display order. */
export const SUMMARY_ITEM_KINDS = ["pages", "databases", "tasks", "channels", "files"] as const;
export type SummaryItemKind = (typeof SUMMARY_ITEM_KINDS)[number];

const BYTE_UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
const BYTE_STEP = 1000;

/** The kinds that would hold something, with their counts; kinds with nothing are left out. */
export function summaryItems(summary: ShareSummary): { kind: SummaryItemKind; count: number }[] {
  return SUMMARY_ITEM_KINDS.map((kind) => ({ kind, count: summary[kind] })).filter((item) => item.count > 0);
}

/** Whether sharing would include anything besides the item itself. */
export function summaryIsEmpty(summary: ShareSummary): boolean {
  return summaryItems(summary).length === 0;
}

/** A size such as "1.5 MB" in the locale's own unit names, or null when there are no bytes to show. */
export function formatAssetBytes(locale: AppLocale, bytes: number): string | null {
  if (!Number.isFinite(bytes) || bytes <= 0) return null;
  let value = bytes;
  let unit = 0;
  while (value >= BYTE_STEP && unit < BYTE_UNITS.length - 1) {
    value /= BYTE_STEP;
    unit += 1;
  }
  return formatNumber(locale, value, {
    style: "unit",
    unit: BYTE_UNITS[unit],
    unitDisplay: "short",
    maximumFractionDigits: unit === 0 || value >= 10 ? 0 : 1,
  });
}

/** The catalog line an earlier share's effect reads as, under `collaboration.share.summary.earlier`. */
export type EarlierShareLine = EarlierShareEffect | "joinsAlone" | "joinedAlone";

/** The line for an earlier share: one nobody else holds has no people to keep their access, so a join leaves that part out. */
export function earlierShareLine(share: Pick<EarlierShare, "effect" | "others">): EarlierShareLine {
  if (share.others > 0) return share.effect;
  if (share.effect === "joins") return "joinsAlone";
  if (share.effect === "joined") return "joinedAlone";
  return share.effect;
}
