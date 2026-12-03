import { describe, expect, it } from "vitest";
import {
  dashboardDaysFrom,
  dashboardDueGroups,
  dashboardFlowWeekCount,
  dashboardFlowWeeks,
  dashboardPercent,
  dashboardSectionRows,
  dashboardStatusSegments,
} from "./dashboard";
import type { ProjectSection, ProjectStatus } from "./types";

function status(id: string): ProjectStatus {
  return {
    id,
    projectId: "project-1",
    name: id,
    category: "not_started",
    color: 0,
    orderKey: id,
    terminal: false,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  };
}

function section(id: string): ProjectSection {
  return {
    id,
    projectId: "project-1",
    name: id,
    orderKey: id,
    collapsed: false,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  };
}

describe("dashboardFlowWeekCount", () => {
  it("draws no weeks when no task matches", () => {
    expect(dashboardFlowWeekCount("2026-07-12", undefined)).toBe(0);
  });

  it("draws the minimum for a project started this week", () => {
    expect(dashboardFlowWeekCount("2026-07-12", "2026-07-10")).toBe(4);
  });

  it("reaches back to the first task's week", () => {
    expect(dashboardFlowWeekCount("2026-07-12", "2026-06-07")).toBe(6);
    expect(dashboardFlowWeekCount("2026-07-12", "2026-06-06")).toBe(6);
    expect(dashboardFlowWeekCount("2026-07-12", "2026-06-05")).toBe(6);
  });

  it("stops at the weeks the native read covers", () => {
    expect(dashboardFlowWeekCount("2026-07-12", "2020-01-01")).toBe(12);
  });
});

describe("dashboardFlowWeeks", () => {
  it("sums days into weeks ending today, oldest first", () => {
    const weeks = dashboardFlowWeeks(
      [
        { date: "2026-06-15", created: 2, completed: 0 },
        { date: "2026-07-06", created: 1, completed: 1 },
        { date: "2026-07-12", created: 0, completed: 3 },
      ],
      "2026-07-12",
      "2026-06-15",
    );
    expect(weeks.map((week) => [week.start, week.end, week.created, week.completed])).toEqual([
      ["2026-06-15", "2026-06-21", 2, 0],
      ["2026-06-22", "2026-06-28", 0, 0],
      ["2026-06-29", "2026-07-05", 0, 0],
      ["2026-07-06", "2026-07-12", 1, 4],
    ]);
  });

  it("ignores days outside the drawn weeks", () => {
    const weeks = dashboardFlowWeeks([{ date: "2026-01-01", created: 9, completed: 9 }], "2026-07-12", "2026-07-01");
    expect(weeks.every((week) => week.created === 0 && week.completed === 0)).toBe(true);
  });

  it("crosses a year boundary", () => {
    const weeks = dashboardFlowWeeks([{ date: "2025-12-31", created: 1, completed: 0 }], "2026-01-03", "2025-12-30");
    expect(weeks.at(-1)).toEqual({ start: "2025-12-28", end: "2026-01-03", created: 1, completed: 0 });
  });
});

describe("dashboardStatusSegments", () => {
  it("keeps workflow order and drops empty statuses", () => {
    const segments = dashboardStatusSegments([status("todo"), status("doing"), status("done")], { done: 3, todo: 1, gone: 2 });
    expect(segments.map((segment) => [segment.status.id, segment.count])).toEqual([["todo", 1], ["done", 3]]);
  });
});

describe("dashboardSectionRows", () => {
  it("lists sections with tasks in project order", () => {
    const rows = dashboardSectionRows(
      [section("a"), section("b"), section("c")],
      [
        { sectionId: "c", open: 1, completed: 0 },
        { sectionId: "b", open: 0, completed: 0 },
        { sectionId: "a", open: 2, completed: 5 },
      ],
    );
    expect(rows.map((row) => [row.section.id, row.open, row.completed])).toEqual([["a", 2, 5], ["c", 1, 0]]);
  });
});

describe("dashboardDueGroups", () => {
  it("groups consecutive tasks by date and skips undated ones", () => {
    const groups = dashboardDueGroups([
      { id: "1", dueDate: "2026-07-12" },
      { id: "2", dueDate: "2026-07-12" },
      { id: "3" },
      { id: "4", dueDate: "2026-07-15" },
    ]);
    expect(groups.map((group) => [group.date, group.tasks.map((task) => task.id)])).toEqual([
      ["2026-07-12", ["1", "2"]],
      ["2026-07-15", ["4"]],
    ]);
  });
});

describe("dashboardDaysFrom", () => {
  it("counts signed whole days", () => {
    expect(dashboardDaysFrom("2026-07-12", "2026-07-12")).toBe(0);
    expect(dashboardDaysFrom("2026-07-12", "2026-07-09")).toBe(-3);
    expect(dashboardDaysFrom("2026-02-27", "2026-03-02")).toBe(3);
  });
});

describe("dashboardPercent", () => {
  it("rounds down so only a finished project reads 100", () => {
    expect(dashboardPercent(199, 200)).toBe(99);
    expect(dashboardPercent(2, 2)).toBe(100);
    expect(dashboardPercent(0, 0)).toBe(0);
  });
});
