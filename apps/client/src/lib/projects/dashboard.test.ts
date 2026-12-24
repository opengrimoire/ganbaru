import { describe, expect, it } from "vitest";
import {
  dashboardActiveSlices,
  dashboardAxisTicks,
  dashboardBreakdownRows,
  dashboardBurnup,
  dashboardBurnupStep,
  dashboardDateTicks,
  dashboardDaysFrom,
  dashboardDueCalendar,
  dashboardDueGroups,
  dashboardForecast,
  dashboardHistoryDays,
  dashboardLeadBuckets,
  dashboardPercent,
  dashboardPercentile,
  dashboardRangeStart,
  dashboardRanges,
  dashboardTrendWeeks,
  dashboardWeekTotals,
  toggleDashboardSlice,
} from "./dashboard";
import type { ProjectDashboardBreakdownRow } from "./types";

function row(dimension: ProjectDashboardBreakdownRow["dimension"], key: string): ProjectDashboardBreakdownRow {
  return { dimension, key, open: 1, completed: 0, overdue: 0, openEstimateMinutes: 0 };
}

describe("dashboard history ranges", () => {
  it("offers only the fixed spans a history outgrows, then the whole history", () => {
    expect(dashboardRanges(0)).toEqual(["all"]);
    expect(dashboardRanges(30)).toEqual(["all"]);
    expect(dashboardRanges(31)).toEqual(["1m", "all"]);
    expect(dashboardRanges(400)).toEqual(["1m", "3m", "6m", "1y", "all"]);
  });

  it("counts history days from the first activity through today", () => {
    expect(dashboardHistoryDays([], "2026-07-10")).toBe(0);
    expect(dashboardHistoryDays([{ date: "2026-07-10", created: 1, completed: 0 }], "2026-07-10")).toBe(1);
    expect(dashboardHistoryDays([{ date: "2026-07-01", created: 1, completed: 0 }], "2026-07-10")).toBe(10);
  });

  it("starts a span far enough back to read as a trend for a young project", () => {
    expect(dashboardRangeStart("all", "2026-07-10", 3)).toBe("2026-06-27");
    expect(dashboardRangeStart("all", "2026-07-10", 40)).toBe("2026-06-01");
    expect(dashboardRangeStart("1m", "2026-07-10", 400)).toBe("2026-06-11");
  });
});

describe("dashboardBurnup", () => {
  const daily = [
    { date: "2026-06-01", created: 3, completed: 0 },
    { date: "2026-07-02", created: 1, completed: 2 },
    { date: "2026-07-04", created: 0, completed: 1 },
  ];

  it("carries activity before the span into its first point and accumulates daily", () => {
    expect(dashboardBurnup(daily, "2026-07-01", "2026-07-04")).toEqual([
      { date: "2026-07-01", scope: 3, done: 0 },
      { date: "2026-07-02", scope: 4, done: 2 },
      { date: "2026-07-03", scope: 4, done: 2 },
      { date: "2026-07-04", scope: 4, done: 3 },
    ]);
  });

  it("ends every coarser point on today so the latest value is exact", () => {
    const points = dashboardBurnup(daily, "2025-07-01", "2026-07-04");
    expect(dashboardBurnupStep(369)).toBe(7);
    expect(points.at(-1)).toEqual({ date: "2026-07-04", scope: 4, done: 3 });
    expect(points.at(-2)?.date).toBe("2026-06-27");
    expect(points[0].date >= "2025-07-01").toBe(true);
  });

  it("accepts unordered daily rows", () => {
    expect(dashboardBurnup([...daily].reverse(), "2026-07-04", "2026-07-04")).toEqual([{ date: "2026-07-04", scope: 4, done: 3 }]);
  });
});

describe("dashboardForecast", () => {
  it("projects the end of open work from the net pace", () => {
    const daily = [
      { date: "2026-06-13", created: 7, completed: 0 },
      { date: "2026-06-20", created: 0, completed: 14 },
    ];
    const forecast = dashboardForecast(daily, "2026-07-10", 5);
    expect(forecast).toMatchObject({ kind: "date", date: "2026-07-30", days: 20 });
  });

  it("measures a young project over its own age rather than the full window", () => {
    const forecast = dashboardForecast([{ date: "2026-07-09", created: 0, completed: 2 }], "2026-07-10", 4);
    expect(forecast).toMatchObject({ kind: "date", completedPerDay: 1, days: 4 });
  });

  it("reports finished, idle, and growing work instead of a date", () => {
    expect(dashboardForecast([], "2026-07-10", 0)).toEqual({ kind: "done" });
    expect(dashboardForecast([{ date: "2026-05-01", created: 2, completed: 2 }], "2026-07-10", 3).kind).toBe("idle");
    expect(dashboardForecast([{ date: "2026-07-09", created: 4, completed: 2 }], "2026-07-10", 3).kind).toBe("growing");
  });
});

describe("dashboardPercentile", () => {
  it("interpolates between neighbors and handles small inputs", () => {
    expect(dashboardPercentile([], 0.5)).toBeNull();
    expect(dashboardPercentile([7], 0.85)).toBe(7);
    expect(dashboardPercentile([4, 1, 3, 2], 0.5)).toBe(2.5);
    expect(dashboardPercentile([0, 10], 0.85)).toBeCloseTo(8.5);
  });
});

describe("dashboardWeekTotals", () => {
  it("sums values into weeks ending today and drops older ones", () => {
    const weeks = dashboardWeekTotals(
      [
        { date: "2026-07-10", value: 2 },
        { date: "2026-07-04", value: 3 },
        { date: "2026-07-03", value: 5 },
        { date: "2026-06-01", value: 9 },
      ],
      "2026-07-10",
      2,
    );
    expect(weeks).toEqual([
      { start: "2026-06-27", end: "2026-07-03", value: 5 },
      { start: "2026-07-04", end: "2026-07-10", value: 5 },
    ]);
  });

  it("covers the project's age in weeks within four and eight", () => {
    expect(dashboardTrendWeeks(0)).toBe(4);
    expect(dashboardTrendWeeks(36)).toBe(6);
    expect(dashboardTrendWeeks(900)).toBe(8);
  });
});

describe("dashboardDueCalendar", () => {
  it("lays out Monday-first weeks from the current one and marks today and past dates", () => {
    const weeks = dashboardDueCalendar([{ date: "2026-07-08", open: 2, milestones: 1 }], "2026-07-09", 2);
    expect(weeks).toHaveLength(2);
    expect(weeks[0][0]).toEqual({ date: "2026-07-06", open: 0, milestones: 0, past: true, today: false });
    expect(weeks[0][2]).toMatchObject({ date: "2026-07-08", open: 2, milestones: 1, past: true });
    expect(weeks[0][3]).toMatchObject({ date: "2026-07-09", today: true, past: false });
    expect(weeks[1][6].date).toBe("2026-07-19");
  });

  it("starts on today when today is a Monday", () => {
    expect(dashboardDueCalendar([], "2026-07-06", 1)[0][0]).toMatchObject({ date: "2026-07-06", today: true });
  });
});

describe("dashboard breakdown and slices", () => {
  it("orders rows by the given order, unknown values after, and the empty value last", () => {
    const rows = [row("tag", ""), row("tag", "b"), row("tag", "z"), row("tag", "a"), row("status", "s")];
    expect(dashboardBreakdownRows(rows, "tag", ["a", "b"]).map((entry) => entry.key)).toEqual(["a", "b", "z", ""]);
  });

  it("toggles one dimension without touching the others", () => {
    const sliced = toggleDashboardSlice({ priority: "high" }, "assignee", "");
    expect(sliced).toEqual({ priority: "high", assignee: "" });
    expect(toggleDashboardSlice(sliced, "assignee", "")).toEqual({ priority: "high" });
    expect(toggleDashboardSlice(sliced, "priority", undefined)).toEqual({ assignee: "" });
    expect(dashboardActiveSlices(sliced)).toEqual([
      { dimension: "priority", key: "high" },
      { dimension: "assignee", key: "" },
    ]);
  });

  it("accepts only known task types as a type slice", () => {
    expect(toggleDashboardSlice({}, "type", "bug")).toEqual({ taskType: "bug" });
    expect(toggleDashboardSlice({}, "type", "epic")).toEqual({});
  });
});

describe("dashboardAxisTicks", () => {
  it("rounds the axis to whole, readable steps", () => {
    expect(dashboardAxisTicks(0)).toEqual([0, 1]);
    expect(dashboardAxisTicks(3)).toEqual([0, 1, 2, 3]);
    expect(dashboardAxisTicks(37)).toEqual([0, 10, 20, 30, 40]);
    expect(dashboardAxisTicks(130)).toEqual([0, 50, 100, 150]);
  });
});

describe("dashboard dates", () => {
  it("groups ordered tasks by due date and skips undated ones", () => {
    const groups = dashboardDueGroups([{ dueDate: "2026-07-10" }, { dueDate: "2026-07-10" }, {}, { dueDate: "2026-07-11" }]);
    expect(groups.map((group) => [group.date, group.tasks.length])).toEqual([["2026-07-10", 2], ["2026-07-11", 1]]);
  });

  it("measures days and percentages", () => {
    expect(dashboardDaysFrom("2026-07-10", "2026-07-07")).toBe(-3);
    expect(dashboardPercent(1, 3)).toBe(33);
    expect(dashboardPercent(0, 0)).toBe(0);
  });
});

describe("dashboardLeadBuckets", () => {
  it("counts each completion time into the bucket below its upper bound", () => {
    const buckets = dashboardLeadBuckets([0, 0.5, 1, 2.9, 3, 13.9, 14, 30, 400]);
    expect(buckets.map((bucket) => [bucket.from, bucket.to, bucket.count])).toEqual([
      [0, 1, 2],
      [1, 3, 2],
      [3, 7, 1],
      [7, 14, 1],
      [14, 30, 1],
      [30, null, 2],
    ]);
  });

  it("keeps every bucket when nothing was completed", () => {
    expect(dashboardLeadBuckets([]).every((bucket) => bucket.count === 0)).toBe(true);
    expect(dashboardLeadBuckets([])).toHaveLength(6);
  });
});

describe("dashboardDateTicks", () => {
  it("steps back from the anchor so it always has a tick", () => {
    expect(dashboardDateTicks("2026-07-01", "2026-07-10", "2026-07-10", 10)).toEqual([
      "2026-07-01", "2026-07-02", "2026-07-03", "2026-07-04", "2026-07-05",
      "2026-07-06", "2026-07-07", "2026-07-08", "2026-07-09", "2026-07-10",
    ]);
    expect(dashboardDateTicks("2026-07-01", "2026-07-10", "2026-07-10", 4)).toEqual(["2026-07-01", "2026-07-04", "2026-07-07", "2026-07-10"]);
  });

  it("grows the step to weeks and months for long spans", () => {
    expect(dashboardDateTicks("2026-06-01", "2026-07-10", "2026-07-10", 6)).toEqual(["2026-06-05", "2026-06-12", "2026-06-19", "2026-06-26", "2026-07-03", "2026-07-10"]);
    expect(dashboardDateTicks("2025-07-10", "2026-07-10", "2026-07-10", 5)).toHaveLength(5);
  });

  it("continues past the anchor through a projected end", () => {
    expect(dashboardDateTicks("2026-07-06", "2026-07-14", "2026-07-10", 9)).toEqual([
      "2026-07-06", "2026-07-07", "2026-07-08", "2026-07-09", "2026-07-10", "2026-07-11", "2026-07-12", "2026-07-13", "2026-07-14",
    ]);
    expect(dashboardDateTicks("2026-07-06", "2026-07-14", "2026-07-10", 3)).toEqual(["2026-07-07", "2026-07-10", "2026-07-13"]);
  });

  it("keeps a single tick for a one-day span or no room", () => {
    expect(dashboardDateTicks("2026-07-10", "2026-07-10", "2026-07-10", 5)).toEqual(["2026-07-10"]);
    expect(dashboardDateTicks("2026-07-01", "2026-07-10", "2026-07-10", 0)).toEqual(["2026-07-10"]);
  });
});
