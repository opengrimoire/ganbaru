import { Temporal } from "@js-temporal/polyfill";
import type {
  ProjectDashboardDailyFlow,
  ProjectDashboardSectionCount,
  ProjectSection,
  ProjectStatus,
} from "./types";

/** Most weeks the flow chart covers; the native read returns this many weeks of daily counts. */
export const DASHBOARD_FLOW_MAX_WEEKS = 12;

/** Fewest weeks the flow chart draws, so a young project still reads as a trend rather than one bar. */
export const DASHBOARD_FLOW_MIN_WEEKS = 4;

/** Created and completed task counts for the seven days from `start` through `end`. */
export interface DashboardFlowWeek {
  start: string;
  end: string;
  created: number;
  completed: number;
}

/**
 * How many weeks the flow chart covers on `today`: back to the week the first matching task was created, within the
 * chart's bounds, or none when no task matches.
 */
export function dashboardFlowWeekCount(today: string, firstCreatedDate: string | undefined): number {
  if (!firstCreatedDate) return 0;
  const days = Temporal.PlainDate.from(firstCreatedDate).until(Temporal.PlainDate.from(today), { largestUnit: "days" }).days;
  const weeks = Math.floor(Math.max(days, 0) / 7) + 1;
  return Math.min(Math.max(weeks, DASHBOARD_FLOW_MIN_WEEKS), DASHBOARD_FLOW_MAX_WEEKS);
}

/** Sums daily counts into consecutive seven-day weeks that end on `today`, oldest first. */
export function dashboardFlowWeeks(
  daily: readonly ProjectDashboardDailyFlow[],
  today: string,
  firstCreatedDate: string | undefined,
): DashboardFlowWeek[] {
  const count = dashboardFlowWeekCount(today, firstCreatedDate);
  const end = Temporal.PlainDate.from(today);
  const weeks: DashboardFlowWeek[] = [];
  for (let index = count - 1; index >= 0; index -= 1) {
    const weekEnd = end.subtract({ days: index * 7 });
    weeks.push({ start: weekEnd.subtract({ days: 6 }).toString(), end: weekEnd.toString(), created: 0, completed: 0 });
  }
  for (const day of daily) {
    const week = weeks.find((entry) => entry.start <= day.date && day.date <= entry.end);
    if (!week) continue;
    week.created += day.created;
    week.completed += day.completed;
  }
  return weeks;
}

/** One status's share of the matching tasks. */
export interface DashboardStatusSegment {
  status: ProjectStatus;
  count: number;
}

/** The statuses that hold matching tasks, in workflow order, including a deleted status that tasks still use. */
export function dashboardStatusSegments(
  statuses: readonly ProjectStatus[],
  counts: Readonly<Record<string, number>>,
): DashboardStatusSegment[] {
  return statuses
    .map((status) => ({ status, count: counts[status.id] ?? 0 }))
    .filter((segment) => segment.count > 0);
}

/** Open and completed matching tasks in one section. */
export interface DashboardSectionRow {
  section: ProjectSection;
  open: number;
  completed: number;
}

/** Sections that hold matching tasks, in project order. */
export function dashboardSectionRows(
  sections: readonly ProjectSection[],
  counts: readonly ProjectDashboardSectionCount[],
): DashboardSectionRow[] {
  const bySection = new Map(counts.map((count) => [count.sectionId, count]));
  return sections.flatMap((section) => {
    const count = bySection.get(section.id);
    return count && count.open + count.completed > 0 ? [{ section, open: count.open, completed: count.completed }] : [];
  });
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

/** Whole days from `today` to `date`, negative for a past date. */
export function dashboardDaysFrom(today: string, date: string): number {
  return Temporal.PlainDate.from(today).until(Temporal.PlainDate.from(date), { largestUnit: "days" }).days;
}

/** Percentage of `part` in `total`, rounded down so a project reads as fully done only when every task is. */
export function dashboardPercent(part: number, total: number): number {
  if (total <= 0) return 0;
  return Math.floor((part / total) * 100);
}
