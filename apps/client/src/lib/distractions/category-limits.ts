import type { DistractionsLimitCategoryOption } from "./limit-categories";
import type { DistractionsLimitPeriod, DistractionsUsageLimit } from "./rules";

const MINUTES_PER_HOUR = 60;
const DAYS_PER_WEEK = 7;

/** The longest time that a limit can allow in each period. */
const MAX_LIMIT_MINUTES: Readonly<Record<DistractionsLimitPeriod, number>> = {
  day: 24 * MINUTES_PER_HOUR,
  week: DAYS_PER_WEEK * 24 * MINUTES_PER_HOUR,
};

/**
 * The times of the limit that a category starts with. The week allows an hour for each day, and one day allows more,
 * so a long day is paid for by the rest of the week.
 */
export const DEFAULT_CATEGORY_LIMIT_MINUTES: Readonly<Record<DistractionsLimitPeriod, number>> = {
  day: 1.5 * MINUTES_PER_HOUR,
  week: DAYS_PER_WEEK * MINUTES_PER_HOUR,
};

/** Daily times that a phone offers with one tap. */
export const DISTRACTIONS_LIMIT_MINUTE_PRESETS: readonly number[] = [15, 30, 45, 60, 90, 120, 180, 240];

/** How far one press moves the minutes of a daily time. */
export const DISTRACTIONS_LIMIT_MINUTE_STEP = 5;

/** One category and the daily limit that counts it alone. */
export interface DistractionsCategoryLimitRow {
  category: DistractionsLimitCategoryOption;
  limit: DistractionsUsageLimit | null;
}

/**
 * Pairs each category with its own daily limit.
 *
 * The limit of a category is its row whatever else it counts, as long as it has a daily time. Without one, a limit
 * that counts that category and nothing else and has a daily time is the row, and the first one is taken.
 *
 * @param categories - Every category that exists.
 * @param limits - The stored limits.
 * @returns A row for each category, and the limits that no row shows.
 */
export function distractionsCategoryLimits(
  categories: readonly DistractionsLimitCategoryOption[],
  limits: readonly DistractionsUsageLimit[],
): { rows: DistractionsCategoryLimitRow[]; groups: DistractionsUsageLimit[] } {
  const rows = categories.map((category) => ({
    category,
    limit: limits.find((limit) => limit.minutesPerDay !== null && limit.ownerCategory === category.id)
      ?? limits.find((limit) =>
        limit.minutesPerDay !== null
        && limit.entries.length === 0
        && limit.categories.length === 1
        && limit.categories[0] === category.id
      )
      ?? null,
  }));
  const shown = new Set(rows.map((row) => row.limit?.id));
  return { rows, groups: limits.filter((limit) => !shown.has(limit.id)) };
}

/** The whole hours and the remaining minutes of a time. */
export function splitDistractionsLimitMinutes(total: number): { hours: number; minutes: number } {
  return { hours: Math.floor(total / MINUTES_PER_HOUR), minutes: total % MINUTES_PER_HOUR };
}

/** The time of typed hours and minutes, at most the whole period, or `null` for no time at all. */
export function joinDistractionsLimitMinutes(
  hours: number,
  minutes: number,
  period: DistractionsLimitPeriod = "day",
): number | null {
  const total = Math.min(MAX_LIMIT_MINUTES[period], hours * MINUTES_PER_HOUR + minutes);
  return total >= 1 ? total : null;
}

/**
 * The time of a limit after one press of a stepper button.
 *
 * Hours keep the minutes, and minutes move to the next multiple of {@link DISTRACTIONS_LIMIT_MINUTE_STEP}.
 *
 * @param total - The current time in minutes, or `null` for none.
 * @param unit - The part of the time that the button changes.
 * @param direction - Whether the button adds or takes away.
 * @param period - The span that the time covers, which bounds it.
 * @returns The new time, or `null` when the button cannot move it.
 */
export function stepDistractionsLimitMinutes(
  total: number | null,
  unit: "hours" | "minutes",
  direction: 1 | -1,
  period: DistractionsLimitPeriod = "day",
): number | null {
  const current = total ?? 0;
  const step = DISTRACTIONS_LIMIT_MINUTE_STEP;
  const next = unit === "hours"
    ? current + direction * MINUTES_PER_HOUR
    : direction === 1
      ? (Math.floor(current / step) + 1) * step
      : (Math.ceil(current / step) - 1) * step;
  return next >= 1 && next <= MAX_LIMIT_MINUTES[period] ? next : null;
}
