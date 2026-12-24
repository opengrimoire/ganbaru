import { Temporal } from "@js-temporal/polyfill";
import {
  PROJECT_TASK_TYPES,
  type ProjectDashboardBreakdownRow,
  type ProjectDashboardDailyFlow,
  type ProjectDashboardDimension,
  type ProjectDashboardDueDay,
  type ProjectDashboardSlices,
  type ProjectTaskType,
} from "./types";

/** Spans the progress chart offers, shortest first. */
export const DASHBOARD_RANGES = ["1m", "3m", "6m", "1y", "all"] as const;
export type DashboardRange = (typeof DASHBOARD_RANGES)[number];

const RANGE_DAYS: Record<Exclude<DashboardRange, "all">, number> = { "1m": 30, "3m": 91, "6m": 182, "1y": 365 };

/** Fewest days the progress chart spans, so a young project still reads as a trend rather than one point. */
export const DASHBOARD_MIN_SPAN_DAYS = 14;

/** Most recent days the forecast measures the pace of work over. */
export const DASHBOARD_FORECAST_WINDOW_DAYS = 28;

/** Weeks the due calendar shows, starting with the current one. */
export const DASHBOARD_CALENDAR_WEEKS = 5;

function plainDate(date: string): Temporal.PlainDate {
  return Temporal.PlainDate.from(date);
}

/** Whole days from `today` to `date`, negative for a past date. */
export function dashboardDaysFrom(today: string, date: string): number {
  return plainDate(today).until(plainDate(date), { largestUnit: "days" }).days;
}

function shiftDate(date: string, days: number): string {
  return plainDate(date).add({ days }).toString();
}

/** Percentage of `part` in `total`, rounded down so a project reads as fully done only when every task is. */
export function dashboardPercent(part: number, total: number): number {
  if (total <= 0) return 0;
  return Math.floor((part / total) * 100);
}

/** Days from the first created or completed task through `today`, counting both ends, or zero without history. */
export function dashboardHistoryDays(daily: readonly ProjectDashboardDailyFlow[], today: string): number {
  const first = daily[0]?.date;
  if (!first) return 0;
  return Math.max(dashboardDaysFrom(first, today), 0) + 1;
}

/** The spans worth offering for a history: each fixed span the history outgrows, then the whole history. */
export function dashboardRanges(historyDays: number): DashboardRange[] {
  return DASHBOARD_RANGES.filter((range) => range === "all" || RANGE_DAYS[range] < historyDays);
}

/** The first date a span covers on `today`, never shorter than the minimum span. */
export function dashboardRangeStart(range: DashboardRange, today: string, historyDays: number): string {
  const days = range === "all" ? historyDays : RANGE_DAYS[range];
  return shiftDate(today, -(Math.max(days, DASHBOARD_MIN_SPAN_DAYS) - 1));
}

/** Tasks created and completed up to the end of one date. */
export interface DashboardBurnupPoint {
  date: string;
  /** Every matched task created by then. */
  scope: number;
  /** Matched tasks completed by then. */
  done: number;
}

/** Days per point: daily for a few months, weekly for two years, and then roughly monthly. */
export function dashboardBurnupStep(spanDays: number): number {
  if (spanDays <= 120) return 1;
  if (spanDays <= 730) return 7;
  return 30;
}

/** Cumulative scope and done at the end of evenly spaced dates from `start` through `today`, oldest first. */
export function dashboardBurnup(
  daily: readonly ProjectDashboardDailyFlow[],
  start: string,
  today: string,
): DashboardBurnupPoint[] {
  const span = Math.max(dashboardDaysFrom(start, today), 0) + 1;
  const step = dashboardBurnupStep(span);
  const dates: string[] = [];
  for (let offset = 0; offset < span; offset += step) dates.unshift(shiftDate(today, -offset));
  const ordered = [...daily].sort((first, second) => first.date.localeCompare(second.date));
  const points: DashboardBurnupPoint[] = [];
  let index = 0;
  let scope = 0;
  let done = 0;
  for (const date of dates) {
    while (index < ordered.length && ordered[index].date <= date) {
      scope += ordered[index].created;
      done += ordered[index].completed;
      index += 1;
    }
    points.push({ date, scope, done });
  }
  return points;
}

/** When open work runs out at the recent pace of completing and adding tasks. */
export type DashboardForecast =
  | { kind: "done" }
  /** Nothing was completed over the window. */
  | { kind: "idle" }
  /** Tasks are added at least as fast as they are completed. */
  | { kind: "growing"; completedPerDay: number; createdPerDay: number }
  | { kind: "date"; date: string; days: number; completedPerDay: number; createdPerDay: number };

/** Projects the open work's end from the pace over the last weeks, or the project's whole history when younger. */
export function dashboardForecast(
  daily: readonly ProjectDashboardDailyFlow[],
  today: string,
  open: number,
): DashboardForecast {
  if (open <= 0) return { kind: "done" };
  const windowDays = Math.min(DASHBOARD_FORECAST_WINDOW_DAYS, Math.max(dashboardHistoryDays(daily, today), 1));
  const windowStart = shiftDate(today, -(windowDays - 1));
  let completed = 0;
  let created = 0;
  for (const day of daily) {
    if (day.date < windowStart || day.date > today) continue;
    completed += day.completed;
    created += day.created;
  }
  if (completed === 0) return { kind: "idle" };
  const completedPerDay = completed / windowDays;
  const createdPerDay = created / windowDays;
  const net = completedPerDay - createdPerDay;
  if (net <= 0) return { kind: "growing", completedPerDay, createdPerDay };
  const days = Math.ceil(open / net);
  return { kind: "date", date: shiftDate(today, days), days, completedPerDay, createdPerDay };
}

/** The value below which `fraction` of the values fall, interpolating between neighbors, or null without values. */
export function dashboardPercentile(values: readonly number[], fraction: number): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((first, second) => first - second);
  const position = Math.min(Math.max(fraction, 0), 1) * (sorted.length - 1);
  const lower = Math.floor(position);
  const upper = Math.ceil(position);
  return sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower);
}

/** One seven-day week's total. */
export interface DashboardWeekTotal {
  start: string;
  end: string;
  value: number;
}

/** Sums dated values into `weeks` consecutive seven-day weeks that end on `today`, oldest first. */
export function dashboardWeekTotals(
  entries: readonly { date: string; value: number }[],
  today: string,
  weeks: number,
): DashboardWeekTotal[] {
  const totals: DashboardWeekTotal[] = [];
  for (let index = weeks - 1; index >= 0; index -= 1) {
    const end = shiftDate(today, -index * 7);
    totals.push({ start: shiftDate(end, -6), end, value: 0 });
  }
  for (const entry of entries) {
    const week = totals.find((total) => total.start <= entry.date && entry.date <= total.end);
    if (week) week.value += entry.value;
  }
  return totals;
}

/** Weeks a weekly trend covers: the project's age in weeks, between four and eight. */
export function dashboardTrendWeeks(historyDays: number): number {
  return Math.min(Math.max(Math.ceil(historyDays / 7), 4), 8);
}

/** One date of the due calendar. */
export interface DashboardCalendarDay {
  date: string;
  open: number;
  milestones: number;
  past: boolean;
  today: boolean;
}

/** Monday-first weeks from the current one, each date carrying its open due tasks. */
export function dashboardDueCalendar(
  dueDays: readonly ProjectDashboardDueDay[],
  today: string,
  weeks = DASHBOARD_CALENDAR_WEEKS,
): DashboardCalendarDay[][] {
  const byDate = new Map(dueDays.map((day) => [day.date, day]));
  const start = plainDate(today).subtract({ days: plainDate(today).dayOfWeek - 1 });
  return Array.from({ length: weeks }, (_, week) =>
    Array.from({ length: 7 }, (_, weekday) => {
      const date = start.add({ days: week * 7 + weekday }).toString();
      const due = byDate.get(date);
      return { date, open: due?.open ?? 0, milestones: due?.milestones ?? 0, past: date < today, today: date === today };
    }),
  );
}

/** Tasks that share one due date. */
export interface DashboardDueGroup<T> {
  date: string;
  tasks: T[];
}

/** Groups tasks already ordered by due date into one group per date, keeping their order. */
export function dashboardDueGroups<T extends { dueDate?: string }>(tasks: readonly T[]): DashboardDueGroup<T>[] {
  const groups: DashboardDueGroup<T>[] = [];
  for (const task of tasks) {
    if (!task.dueDate) continue;
    const last = groups.at(-1);
    if (last?.date === task.dueDate) last.tasks.push(task);
    else groups.push({ date: task.dueDate, tasks: [task] });
  }
  return groups;
}

/** One dimension's rows in `order`, values missing from it after, and the empty value (none) last. */
export function dashboardBreakdownRows(
  rows: readonly ProjectDashboardBreakdownRow[],
  dimension: ProjectDashboardDimension,
  order: readonly string[],
): ProjectDashboardBreakdownRow[] {
  const rank = (key: string): number => {
    if (key === "") return order.length + 1;
    const index = order.indexOf(key);
    return index === -1 ? order.length : index;
  };
  return rows
    .filter((row) => row.dimension === dimension)
    .sort((first, second) => rank(first.key) - rank(second.key) || first.key.localeCompare(second.key));
}

/** The task types in their fixed order. */
export const DASHBOARD_TYPE_ORDER: readonly string[] = PROJECT_TASK_TYPES;

/** Whether a breakdown key names a known task type. */
export function isDashboardTaskType(value: string): value is ProjectTaskType {
  return (PROJECT_TASK_TYPES as readonly string[]).includes(value);
}

/** The slice value of one dimension, if the dashboard is narrowed by it. */
export function dashboardSliceValue(
  slices: ProjectDashboardSlices,
  dimension: ProjectDashboardDimension,
): string | undefined {
  if (dimension === "status") return slices.statusId;
  if (dimension === "priority") return slices.priority;
  if (dimension === "assignee") return slices.assignee;
  if (dimension === "tag") return slices.tagId;
  return slices.taskType;
}

/** Slices with one dimension set to `key`, or cleared when `key` is undefined or already selected. */
export function toggleDashboardSlice(
  slices: ProjectDashboardSlices,
  dimension: ProjectDashboardDimension,
  key: string | undefined,
): ProjectDashboardSlices {
  const value = key === undefined || dashboardSliceValue(slices, dimension) === key ? undefined : key;
  const next = { ...slices };
  if (dimension === "status") next.statusId = value;
  else if (dimension === "priority") next.priority = value;
  else if (dimension === "assignee") next.assignee = value;
  else if (dimension === "tag") next.tagId = value;
  else next.taskType = value !== undefined && isDashboardTaskType(value) ? value : undefined;
  return Object.fromEntries(Object.entries(next).filter(([, entry]) => entry !== undefined));
}

/** The dimensions the dashboard is narrowed by, in a stable order. */
export function dashboardActiveSlices(
  slices: ProjectDashboardSlices,
): Array<{ dimension: ProjectDashboardDimension; key: string }> {
  const dimensions: ProjectDashboardDimension[] = ["status", "priority", "assignee", "tag", "type"];
  return dimensions.flatMap((dimension) => {
    const key = dashboardSliceValue(slices, dimension);
    return key === undefined ? [] : [{ dimension, key }];
  });
}

/** Rounded maximum for a chart axis and its gridline values, at most `count` steps of 1, 2, or 5 times a power of ten. */
export function dashboardAxisTicks(maximum: number, count = 4): number[] {
  if (maximum <= 0) return [0, 1];
  const rough = maximum / count;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((factor) => factor * power).find((candidate) => candidate >= rough) ?? 10 * power;
  const wholeStep = Math.max(step, 1);
  const top = Math.ceil(maximum / wholeStep) * wholeStep;
  return Array.from({ length: Math.round(top / wholeStep) + 1 }, (_, index) => index * wholeStep);
}

/** Upper bounds in days of the completion time buckets, each bucket covering from the previous bound. */
export const DASHBOARD_LEAD_BUCKET_LIMITS = [1, 3, 7, 14, 30] as const;

/** Completed tasks within one completion time bucket; `to` is null for the last, open-ended one. */
export interface DashboardLeadBucket {
  from: number;
  to: number | null;
  count: number;
}

/** Counts completion times into fixed buckets from under a day to a month or more. */
export function dashboardLeadBuckets(days: readonly number[]): DashboardLeadBucket[] {
  const buckets: DashboardLeadBucket[] = DASHBOARD_LEAD_BUCKET_LIMITS.map((to, index) => ({
    from: index === 0 ? 0 : DASHBOARD_LEAD_BUCKET_LIMITS[index - 1],
    to,
    count: 0,
  }));
  buckets.push({ from: DASHBOARD_LEAD_BUCKET_LIMITS.at(-1) ?? 0, to: null, count: 0 });
  for (const value of days) {
    const bucket = buckets.find((entry) => entry.to === null || value < entry.to);
    if (bucket) bucket.count += 1;
  }
  return buckets;
}

/** Day spacings a date axis may step by, from daily to yearly. */
const DATE_TICK_STEPS = [1, 2, 3, 7, 14, 28, 56, 91, 182, 364];

/**
 * Dates for the ticks of a date axis from `start` to `end`, stepping from `anchor` in both directions so the
 * anchor (usually today) always has a tick.
 *
 * @param maxTicks Most ticks that fit; the step grows through whole days, weeks, and months until they do.
 * @returns Tick dates in order.
 */
export function dashboardDateTicks(start: string, end: string, anchor: string, maxTicks: number): string[] {
  const before = Math.max(dashboardDaysFrom(start, anchor), 0);
  const after = Math.max(dashboardDaysFrom(anchor, end), 0);
  const limit = Math.max(Math.floor(maxTicks), 1);
  const step =
    DATE_TICK_STEPS.find((candidate) => Math.floor(before / candidate) + Math.floor(after / candidate) + 1 <= limit) ??
    DATE_TICK_STEPS[DATE_TICK_STEPS.length - 1];
  const ticks: string[] = [];
  for (let offset = -Math.floor(before / step) * step; offset <= after; offset += step) ticks.push(shiftDate(anchor, offset));
  return ticks;
}
