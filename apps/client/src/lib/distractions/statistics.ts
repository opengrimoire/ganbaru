import type { EventColor } from "$lib/calendar/types";
import type { DistractionsUsageSourceType } from "./rules";
import { DISTRACTIONS_SOURCE_COLOR_ORDER, distractionsSourceColor } from "./source-colors";
import { distractionsUsageServiceSlots, distractionsUsageServices } from "./usage-services";

/** The parts of the blocker that statistics can describe. */
export const DISTRACTIONS_STATISTICS_SCOPES = ["limits", "websites", "mobile-apps", "desktop-apps"] as const;
export type DistractionsStatisticsScope = (typeof DISTRACTIONS_STATISTICS_SCOPES)[number];

/** The periods that statistics can cover, each one ending today. */
export const DISTRACTIONS_STATISTICS_RANGES = ["week", "month", "quarter", "year"] as const;
export type DistractionsStatisticsRange = (typeof DISTRACTIONS_STATISTICS_RANGES)[number];

/** The usage of one website, phone app, or desktop app in each bucket. */
export interface DistractionsStatisticsSource {
  sourceType: DistractionsUsageSourceType;
  sourceKey: string;
  displayName: string | null;
  /** The first category that covers the source now, if any. */
  category: string | null;
  seconds: number[];
}

/** What one device recorded in the period. */
export interface DistractionsStatisticsDevice {
  deviceId: string;
  label: string | null;
  thisDevice: boolean;
  seconds: number;
}

/** The usage that one limit counts now, in each bucket. */
export interface DistractionsStatisticsLimit {
  id: string;
  name: string;
  enabled: boolean;
  minutesPerDay: number | null;
  minutesPerWeek: number | null;
  seconds: number[];
  /** Days of the period whose usage passed the daily budget that the limit has now. */
  daysOverDailyLimit: number | null;
}

/** How many times the blocker acted in one bucket. */
export interface DistractionsStatisticsBlockBucket {
  blocked: number;
  limitReached: number;
  allowed: number;
}

/** How many times one source was blocked in the period. */
export interface DistractionsStatisticsBlockSource {
  sourceType: DistractionsUsageSourceType;
  sourceKey: string;
  displayName: string | null;
  count: number;
}

/** The recorded block events of the period. */
export interface DistractionsStatisticsBlocks {
  buckets: DistractionsStatisticsBlockBucket[];
  previousTotal: number | null;
  sources: DistractionsStatisticsBlockSource[];
  /** Blocks by weekday and local hour, Monday first: `weekday * 24 + hour`. */
  hours: number[];
  truncated: boolean;
}

/** The history of one part of the blocker over one period, grouped with the rules that exist now. */
export interface DistractionsStatistics {
  scope: DistractionsStatisticsScope;
  range: DistractionsStatisticsRange;
  localDate: string;
  /** Days that each bucket covers. */
  bucketDays: 1 | 7;
  /** First local date of each bucket, the oldest first. The last bucket ends on `localDate`. */
  buckets: string[];
  /** First local date with recorded usage, or null when nothing was recorded. */
  trackedSinceLocalDate: string | null;
  sources: DistractionsStatisticsSource[];
  /** Usage of the sources that `sources` leaves out. */
  otherSeconds: number[];
  /** Usage in the period of the same length right before this one, when it is known. */
  previousSeconds: number | null;
  devices: DistractionsStatisticsDevice[];
  /** Usage by weekday, Monday first. */
  weekdaySeconds: number[];
  /** Tracked days of each weekday in the period, Monday first. */
  weekdayDays: number[];
  limits: DistractionsStatisticsLimit[];
  blocks: DistractionsStatisticsBlocks;
  truncated: boolean;
}

/** How many series a chart shows before the rest fold into one. */
export const DISTRACTIONS_STATISTICS_SERIES_LIMIT = 7;

/** How many rows a ranked list shows before the rest fold into one. */
export const DISTRACTIONS_STATISTICS_LIST_LIMIT = 8;

const DAY_MS = 86_400_000;
const WEEKDAYS = 7;
const HOURS = 24;

function dayNumber(localDate: string): number {
  return Math.round(Date.parse(`${localDate}T00:00:00Z`) / DAY_MS);
}

function sum(values: readonly number[]): number {
  return values.reduce((total, value) => total + value, 0);
}

/**
 * Moves a local date by whole days.
 *
 * @param localDate - A `yyyy-mm-dd` date.
 * @param days - Days to add; negative values go back.
 * @returns The moved date in the same form.
 */
export function shiftStatisticsDate(localDate: string, days: number): string {
  return new Date((dayNumber(localDate) + days) * DAY_MS).toISOString().slice(0, 10);
}

/**
 * Formats a length of time for a figure or an axis.
 *
 * @param seconds - The length in seconds.
 * @returns Hours and minutes, such as `1h 30m`; a length under one minute that is not zero reads `<1m`.
 */
export function formatStatisticsDuration(seconds: number): string {
  if (seconds > 0 && seconds < 30) return "<1m";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const remainder = minutes % 60;
  return remainder > 0 ? `${hours}h ${remainder}m` : `${hours}h`;
}

/**
 * Counts, for each bucket, the days that have recorded usage behind them.
 *
 * Usage exists only from the first day that a site or an app was recorded, so the days before it are unknown and not
 * zero.
 *
 * @returns The tracked days of each bucket, from zero to the length of the bucket.
 */
export function statisticsTrackedDays(statistics: DistractionsStatistics): number[] {
  const since = statistics.trackedSinceLocalDate;
  if (since === null) return statistics.buckets.map(() => 0);
  const first = dayNumber(since);
  return statistics.buckets.map((bucket) => {
    const start = dayNumber(bucket);
    const end = start + statistics.bucketDays - 1;
    return Math.min(Math.max(end - Math.max(start, first) + 1, 0), statistics.bucketDays);
  });
}

/**
 * Turns the totals of each bucket into time per day, so a bucket of one week compares with a bucket of one day and
 * with a daily budget.
 *
 * @param seconds - The total of each bucket.
 * @param trackedDays - The tracked days of each bucket.
 * @returns Seconds per tracked day, or null for a bucket without tracked days.
 */
export function statisticsPerDay(seconds: readonly number[], trackedDays: readonly number[]): (number | null)[] {
  return seconds.map((value, index) => {
    const days = trackedDays[index] ?? 0;
    return days > 0 ? value / days : null;
  });
}

/** One place that a service was used from. */
export interface StatisticsServiceSource {
  sourceType: DistractionsUsageSourceType;
  sourceKey: string;
  label: string;
  /** Seconds of usage, or the count of blocks in a list of blocks. */
  total: number;
}

/** A service with what its website and its apps add up to in each bucket. */
export interface StatisticsService {
  key: string;
  label: string;
  /** The category of the most used place of the service. */
  category: string | null;
  values: number[];
  total: number;
  sources: StatisticsServiceSource[];
}

interface WeightedSource {
  sourceType: DistractionsUsageSourceType;
  sourceKey: string;
  displayName: string | null;
  category: string | null;
  values: readonly number[];
}

function sourceIdentity(source: { sourceType: DistractionsUsageSourceType; sourceKey: string }): string {
  return `${source.sourceType}:${source.sourceKey}`;
}

function groupServices(sources: readonly WeightedSource[], buckets: number): StatisticsService[] {
  const phoneAppNames = new Map<string, string>();
  const bySource = new Map<string, WeightedSource>();
  for (const source of sources) {
    bySource.set(sourceIdentity(source), source);
    if (source.sourceType === "mobile-app" && source.displayName) {
      phoneAppNames.set(source.sourceKey.toLowerCase(), source.displayName);
    }
  }
  const grouped = distractionsUsageServices(
    sources.map((source) => ({ sourceType: source.sourceType, sourceKey: source.sourceKey, usedSeconds: sum(source.values) })),
    phoneAppNames,
  );
  return grouped.map((service) => {
    const values = Array.from({ length: buckets }, () => 0);
    for (const place of service.sources) {
      const source = bySource.get(sourceIdentity(place));
      source?.values.forEach((value, index) => {
        if (index < buckets) values[index] += value;
      });
    }
    const first = service.sources[0];
    return {
      key: service.key,
      label: service.label,
      category: (first ? bySource.get(sourceIdentity(first))?.category : null) ?? null,
      values,
      total: service.usedSeconds,
      sources: service.sources.map((place) => ({
        sourceType: place.sourceType,
        sourceKey: place.sourceKey,
        label: place.label,
        total: place.usedSeconds,
      })),
    };
  });
}

/**
 * Groups the used sources into services, so a site and the apps of the same service read as one.
 *
 * @returns The services, the most used first, with their seconds in each bucket.
 */
export function statisticsServices(statistics: DistractionsStatistics): StatisticsService[] {
  return groupServices(
    statistics.sources.map((source) => ({ ...source, values: source.seconds })),
    statistics.buckets.length,
  );
}

/**
 * Groups the blocked sources into services.
 *
 * @returns The services, the most blocked first, with one value: the count of blocks in the period.
 */
export function statisticsBlockedServices(statistics: DistractionsStatistics): StatisticsService[] {
  return groupServices(
    statistics.blocks.sources.map((source) => ({ ...source, category: null, values: [source.count] })),
    1,
  );
}

/** A category that a chart can name and color. */
export interface StatisticsCategory {
  id: string;
  name: string;
  color: EventColor;
}

/** One stacked part of the usage chart. */
export interface StatisticsSeries {
  key: string;
  /** Null names what does not fit in its own series. */
  label: string | null;
  /** Null paints what does not fit in its own series, which has no color of its own. */
  color: EventColor | null;
  values: number[];
  total: number;
}

/** The key of the series that holds everything without a series of its own. No service or category key has parentheses. */
export const STATISTICS_OTHER_SERIES_KEY = "(other)";

function foldSeries(named: readonly StatisticsSeries[], rest: readonly (readonly number[])[], buckets: number): StatisticsSeries[] {
  const values = Array.from({ length: buckets }, () => 0);
  for (const series of rest) {
    series.forEach((value, index) => {
      if (index < buckets) values[index] += value;
    });
  }
  const total = sum(values);
  if (total <= 0) return [...named];
  return [...named, { key: STATISTICS_OTHER_SERIES_KEY, label: null, color: null, values, total }];
}

/**
 * Adds up the usage of each category.
 *
 * A category keeps the color it has in every other place. Usage that no category covers now, or whose category no
 * longer exists, folds into the last series together with the categories past the limit.
 *
 * @param categories - Every category that exists now.
 * @param limit - How many categories keep a series of their own.
 * @returns The categories, the most used first, and then the series of the rest when it holds usage.
 */
export function statisticsCategorySeries(
  statistics: DistractionsStatistics,
  categories: readonly StatisticsCategory[],
  limit: number = DISTRACTIONS_STATISTICS_LIST_LIMIT,
): StatisticsSeries[] {
  const buckets = statistics.buckets.length;
  const byCategory = new Map<string, number[]>();
  const uncategorized: number[][] = [];
  for (const source of statistics.sources) {
    if (source.category === null) {
      uncategorized.push(source.seconds);
      continue;
    }
    const values = byCategory.get(source.category) ?? Array.from({ length: buckets }, () => 0);
    byCategory.set(source.category, values);
    source.seconds.forEach((value, index) => {
      if (index < buckets) values[index] += value;
    });
  }
  const known: StatisticsSeries[] = [];
  const unknown: number[][] = [...uncategorized, statistics.otherSeconds];
  for (const [id, values] of byCategory) {
    const category = categories.find((option) => option.id === id);
    if (category) known.push({ key: id, label: category.name, color: category.color, values, total: sum(values) });
    else unknown.push(values);
  }
  known.sort((left, right) => right.total - left.total || left.key.localeCompare(right.key));
  return foldSeries(
    known.slice(0, limit).filter((series) => series.total > 0),
    [...known.slice(limit).map((series) => series.values), ...unknown],
    buckets,
  );
}

/**
 * Builds the series of the usage chart, one for each service.
 *
 * A service takes a color from its name, so it keeps that color when the period or the other services change. Only the
 * most used services get one; the rest fold into the last series.
 *
 * @param services - The services of the period, the most used first.
 * @param limit - How many series keep a color of their own.
 * @returns The series, the most used first, and then the series of the rest when it holds usage.
 */
export function statisticsSeries(
  statistics: DistractionsStatistics,
  services: readonly StatisticsService[],
  limit: number = DISTRACTIONS_STATISTICS_SERIES_LIMIT,
): StatisticsSeries[] {
  const buckets = statistics.buckets.length;
  const named = services.slice(0, limit).filter((service) => service.total > 0);
  const slots = distractionsUsageServiceSlots(named.map((service) => service.key), DISTRACTIONS_SOURCE_COLOR_ORDER.length);
  return foldSeries(
    named.map((service) => ({
      key: service.key,
      label: service.label,
      color: distractionsSourceColor(slots.get(service.key) ?? 0),
      values: service.values,
      total: service.total,
    })),
    [...services.slice(limit).map((service) => service.values), statistics.otherSeconds],
    buckets,
  );
}

/**
 * Compares a figure with the same figure of the period before.
 *
 * @returns The change as a fraction of the earlier figure, or null when there is no earlier figure to compare with.
 */
export function statisticsChange(current: number, previous: number | null): number | null {
  if (previous === null || previous <= 0) return null;
  return (current - previous) / previous;
}

/** The headline figures of a period. */
export interface StatisticsSummary {
  totalSeconds: number;
  /** Days of the period that the whole period covers. */
  rangeDays: number;
  /** Days of the period with recorded usage behind them. */
  trackedDays: number;
  /** Seconds per tracked day, or null when no day is tracked. */
  averageSeconds: number | null;
  /** Change of the total against the period before, when that period is tracked in full. */
  change: number | null;
  /** The bucket with the most time per day, or null when nothing was used. */
  peak: { bucket: number; seconds: number } | null;
  blockCount: number;
  allowedCount: number;
  blockChange: number | null;
}

/**
 * Works out the headline figures of a period.
 *
 * The period before is compared only when usage was already recorded on its first day; a period that began before
 * tracking did would always look lower than it was.
 */
export function statisticsSummary(statistics: DistractionsStatistics): StatisticsSummary {
  const buckets = statistics.buckets.length;
  const rangeDays = buckets * statistics.bucketDays;
  const tracked = statisticsTrackedDays(statistics);
  const trackedDays = sum(tracked);
  const totals = Array.from({ length: buckets }, (_, index) => (
    sum(statistics.sources.map((source) => source.seconds[index] ?? 0)) + (statistics.otherSeconds[index] ?? 0)
  ));
  const totalSeconds = sum(totals);
  const first = statistics.buckets[0];
  const comparable = first !== undefined
    && statistics.trackedSinceLocalDate !== null
    && statistics.trackedSinceLocalDate <= shiftStatisticsDate(first, -rangeDays);
  let peak: StatisticsSummary["peak"] = null;
  for (const [bucket, seconds] of statisticsPerDay(totals, tracked).entries()) {
    if (seconds !== null && seconds > 0 && (peak === null || seconds > peak.seconds)) peak = { bucket, seconds };
  }
  const blockCount = sum(statistics.blocks.buckets.map((bucket) => bucket.blocked + bucket.limitReached));
  return {
    totalSeconds,
    rangeDays,
    trackedDays,
    averageSeconds: trackedDays > 0 ? totalSeconds / trackedDays : null,
    change: comparable ? statisticsChange(totalSeconds, statistics.previousSeconds) : null,
    peak,
    blockCount,
    allowedCount: sum(statistics.blocks.buckets.map((bucket) => bucket.allowed)),
    blockChange: comparable ? statisticsChange(blockCount, statistics.blocks.previousTotal) : null,
  };
}

/** One limit with its usage per day and the budget it has now. */
export interface StatisticsLimitRow {
  id: string;
  name: string;
  enabled: boolean;
  /** Seconds per day in each bucket, or null for a bucket without tracked days. */
  perDay: (number | null)[];
  averageSeconds: number | null;
  /** The budget that the limit has now as seconds per day, when the buckets can be compared with it. */
  reference: { seconds: number; period: "day" | "week" } | null;
  /** The daily budget that the limit has now, in seconds. */
  dailyLimitSeconds: number | null;
  /** The weekly budget that the limit has now, in seconds. */
  weeklyLimitSeconds: number | null;
  daysOverDailyLimit: number | null;
}

/**
 * Lays out each limit against the budget it has now.
 *
 * Past budgets are not recorded, so the budget is a reference line of today and never a verdict on a past day. A weekly
 * budget is compared only with buckets of one week, as its seventh part per day.
 */
export function statisticsLimitRows(statistics: DistractionsStatistics): StatisticsLimitRow[] {
  const tracked = statisticsTrackedDays(statistics);
  const trackedDays = sum(tracked);
  return statistics.limits.map((limit) => {
    let reference: StatisticsLimitRow["reference"] = null;
    if (limit.minutesPerDay !== null) reference = { seconds: limit.minutesPerDay * 60, period: "day" };
    else if (limit.minutesPerWeek !== null && statistics.bucketDays === WEEKDAYS) {
      reference = { seconds: (limit.minutesPerWeek * 60) / WEEKDAYS, period: "week" };
    }
    return {
      id: limit.id,
      name: limit.name,
      enabled: limit.enabled,
      perDay: statisticsPerDay(limit.seconds, tracked),
      averageSeconds: trackedDays > 0 ? sum(limit.seconds) / trackedDays : null,
      reference,
      dailyLimitSeconds: limit.minutesPerDay === null ? null : limit.minutesPerDay * 60,
      weeklyLimitSeconds: limit.minutesPerWeek === null ? null : limit.minutesPerWeek * 60,
      daysOverDailyLimit: limit.daysOverDailyLimit,
    };
  });
}

/**
 * Averages the usage of each weekday over the tracked days of that weekday.
 *
 * @returns Seconds per day, Monday first, or null for a weekday without tracked days.
 */
export function statisticsWeekdayAverages(statistics: DistractionsStatistics): (number | null)[] {
  return statisticsPerDay(statistics.weekdaySeconds, statistics.weekdayDays);
}

/** The usage of one kind of place. */
export interface StatisticsPlace {
  sourceType: DistractionsUsageSourceType;
  seconds: number;
}

/**
 * Adds up the usage of websites, phone apps, and desktop apps.
 *
 * @returns The kinds of place with usage, the most used first.
 */
export function statisticsPlaces(statistics: DistractionsStatistics): StatisticsPlace[] {
  const totals = new Map<DistractionsUsageSourceType, number>();
  for (const source of statistics.sources) {
    totals.set(source.sourceType, (totals.get(source.sourceType) ?? 0) + sum(source.seconds));
  }
  return [...totals]
    .map(([sourceType, seconds]) => ({ sourceType, seconds }))
    .filter((place) => place.seconds > 0)
    .sort((left, right) => right.seconds - left.seconds || left.sourceType.localeCompare(right.sourceType));
}

/** The blocks of one weekday by local hour. */
export interface StatisticsBlockHours {
  /** Seven rows of 24 counts, Monday first. */
  rows: number[][];
  max: number;
}

/** Splits the blocks by weekday and hour into one row for each weekday. */
export function statisticsBlockHours(statistics: DistractionsStatistics): StatisticsBlockHours {
  const rows = Array.from({ length: WEEKDAYS }, (_, weekday) => (
    Array.from({ length: HOURS }, (_, hour) => statistics.blocks.hours[weekday * HOURS + hour] ?? 0)
  ));
  return { rows, max: Math.max(0, ...rows.flat()) };
}

/** Steps of a time axis in seconds, from one minute to one day. */
const DURATION_STEPS = [60, 120, 300, 600, 900, 1_800, 3_600, 7_200, 10_800, 14_400, 21_600, 43_200, 86_400] as const;

/** How many steps an axis has above zero, at most. */
const AXIS_STEPS = 4;

/**
 * Picks the ticks of a time axis.
 *
 * @param maximum - The largest value on the axis, in seconds.
 * @returns Ticks from zero in round steps of minutes or hours, the last one at or above the maximum.
 */
export function statisticsDurationTicks(maximum: number): number[] {
  const step = DURATION_STEPS.find((candidate) => maximum / candidate <= AXIS_STEPS) ?? DURATION_STEPS[DURATION_STEPS.length - 1];
  const steps = Math.max(1, Math.ceil(maximum / step));
  return Array.from({ length: steps + 1 }, (_, index) => index * step);
}

/**
 * Picks the ticks of an axis that counts whole things.
 *
 * @param maximum - The largest count on the axis.
 * @returns Whole ticks from zero in steps of 1, 2, or 5 times a power of ten.
 */
export function statisticsCountTicks(maximum: number): number[] {
  if (maximum <= 0) return [0, 1];
  const rough = maximum / AXIS_STEPS;
  const power = 10 ** Math.floor(Math.log10(Math.max(rough, 1)));
  const step = [1, 2, 5, 10].map((factor) => factor * power).find((candidate) => candidate >= rough) ?? 10 * power;
  const steps = Math.ceil(maximum / step);
  return Array.from({ length: steps + 1 }, (_, index) => index * step);
}

/**
 * Picks the buckets that get a date under the chart, counted back from the last one so today is always named.
 *
 * @param count - How many buckets the chart has.
 * @param bucketDays - Days that each bucket covers.
 * @returns The indexes of the labeled buckets, in order.
 */
export function statisticsAxisLabelIndexes(count: number, bucketDays: number): number[] {
  if (count <= 0) return [];
  const step = count <= WEEKDAYS ? 1 : bucketDays === 1 ? WEEKDAYS : Math.ceil(count / AXIS_STEPS);
  const indexes: number[] = [];
  for (let index = count - 1; index >= 0; index -= step) indexes.unshift(index);
  return indexes;
}

/** A row of a ranked list, or the row that sums what the list leaves out. */
export interface StatisticsRanked<Item> {
  shown: Item[];
  /** How many items the list leaves out, and what they add up to. */
  rest: { count: number; total: number } | null;
}

/**
 * Cuts a ranked list to its first rows.
 *
 * @param items - The items, the largest first.
 * @param extra - A total that belongs to no item and joins what the list leaves out.
 * @param limit - How many rows the list shows.
 */
export function statisticsRanked<Item extends { total: number }>(
  items: readonly Item[],
  extra: number = 0,
  limit: number = DISTRACTIONS_STATISTICS_LIST_LIMIT,
): StatisticsRanked<Item> {
  const shown = items.slice(0, limit);
  const hidden = items.slice(limit);
  const total = sum(hidden.map((item) => item.total)) + extra;
  return { shown, rest: total > 0 ? { count: hidden.length, total } : null };
}
