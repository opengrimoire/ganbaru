import { describe, expect, it } from "vitest";
import {
  STEP_DRIFT_LIMIT,
  UsageError,
  countDifferences,
  growingActions,
  ratio,
  renderTable,
  requireComparable,
  scoreboard,
} from "./action-contracts.mjs";

const SCOREBOARD_ACTIONS = [
  "chat-channel-page-50",
  "calendar-week-render",
  "notes-search-after-edit",
  "task-done-toggle-16000-completed",
  "desktop-boot",
  "android-notification-reconcile",
];

function action(id, vmSteps, overrides = {}) {
  const cost = {
    statements: 3,
    rowsFetched: 10,
    writeTransactions: 0,
    vmSteps,
    databaseBytesRead: 4096,
    responseBytes: 200,
    responseRows: 5,
  };
  return {
    id,
    windowBounded: true,
    rowsAre: "rows",
    wallClock: false,
    cost,
    firstCost: cost,
    medianMs: 1,
    calls: [],
    facts: {},
    ...overrides,
  };
}

function report(profile, actions) {
  return {
    formatVersion: 1,
    profile,
    seed: { version: 4, seed: "67616e6261727531", anchor: "2026-11-30" },
    actions,
  };
}

describe("ratio", () => {
  it("divides the second value by the first", () => {
    expect(ratio(4, 10)).toBe(2.5);
  });

  it("reports no growth between two zeros and unbounded growth from zero", () => {
    expect(ratio(0, 0)).toBe(1);
    expect(ratio(0, 3)).toBe(Number.POSITIVE_INFINITY);
  });
});

describe("requireComparable", () => {
  it("accepts two profiles of one seeded shape", () => {
    expect(() =>
      requireComparable(report("y1", [action("a", 1)]), report("y4", [action("a", 2)])),
    ).not.toThrow();
  });

  it("refuses another seeder version, report format, or action set", () => {
    const first = report("y1", [action("a", 1)]);
    const otherSeed = { ...first, seed: { ...first.seed, version: 3 } };
    expect(() => requireComparable(first, otherSeed)).toThrow(UsageError);
    expect(() => requireComparable(first, { ...first, formatVersion: 2 })).toThrow(UsageError);
    expect(() => requireComparable(first, report("y4", [action("b", 1)]))).toThrow(UsageError);
  });
});

describe("countDifferences", () => {
  it("ignores time and names every count that moved, in either counted pass", () => {
    const first = report("y1", [action("a", 1), action("b", 7)]);
    const faster = report("y1", [action("a", 1, { medianMs: 9 }), action("b", 7)]);
    expect(countDifferences(first, faster)).toEqual({ differences: [], notes: [] });
    const otherPages = { ...first.actions[0].cost, databaseBytesRead: 8192 };
    const replaced = report("y1", [action("a", 1, { cost: otherPages }), action("b", 7)]);
    expect(countDifferences(first, replaced)).toEqual({ differences: [], notes: [] });
    const moved = report("y1", [action("a", 1), action("b", 8)]);
    expect(countDifferences(first, moved)).toEqual({
      differences: ["b firstCost.vmSteps: 7 and 8", "b cost.vmSteps: 7 and 8"],
      notes: [],
    });
  });

  it("notes a step drift up to the limit and reports a larger one", () => {
    const steps = 1_000_000;
    const first = report("y1", [action("a", steps)]);
    const atLimit = report("y1", [action("a", steps * (1 - STEP_DRIFT_LIMIT))]);
    expect(countDifferences(first, atLimit)).toEqual({
      differences: [],
      notes: ["a firstCost.vmSteps: 1000000 and 999900", "a cost.vmSteps: 1000000 and 999900"],
    });
    const past = report("y1", [action("a", steps * (1 - STEP_DRIFT_LIMIT) - 1)]);
    expect(countDifferences(first, past).notes).toEqual([]);
    expect(countDifferences(first, past).differences).toHaveLength(2);
  });

  it.each(["statements", "rowsFetched", "writeTransactions", "responseBytes", "responseRows"])(
    "allows no drift in %s",
    (column) => {
      const large = { ...action("a", 1).cost, [column]: 71_166_943 };
      const first = report("y1", [action("a", 1, { cost: large })]);
      const second = report("y1", [action("a", 1, { cost: { ...large, [column]: 71_166_944 } })]);
      expect(countDifferences(first, second)).toEqual({
        differences: [`a cost.${column}: 71166943 and 71166944`],
        notes: [],
      });
    },
  );
});

describe("growingActions", () => {
  it("lists only window-bounded actions past the limit, worst first", () => {
    const first = report("y1", [
      action("at-limit", 100),
      action("past", 100),
      action("worst", 100),
      action("whole", 100, { windowBounded: false }),
    ]);
    const second = report("y4", [
      action("at-limit", 125),
      action("past", 126),
      action("worst", 400),
      action("whole", 400, { windowBounded: false }),
    ]);
    expect(growingActions(first, second)).toEqual([
      { id: "worst", ratio: 4 },
      { id: "past", ratio: 1.26 },
    ]);
  });
});

describe("rendering", () => {
  it("prints both values and the ratio of each action", () => {
    const table = renderTable(report("y1", [action("a", 0)]), report("y4", [action("a", 2)]));
    expect(table).toContain("| a | 3 / 3 | 10 / 10 | 0 / 0 | 0 / 2 | 4096 / 4096 | 200 / 200 | 5 / 5 |");
    expect(table).toContain("| from zero | 1.00 | 1.00 |");
  });

  it("sums only the Focus writes of a boot", () => {
    const calls = [
      { name: "focus recovery", writeTransactions: 1 },
      { name: "focus snapshot request", writeTransactions: 2 },
      { name: "projects_load_workspace", writeTransactions: 5 },
    ];
    const actions = (steps) =>
      SCOREBOARD_ACTIONS.map((id) => action(id, steps, id === "desktop-boot" ? { calls } : {}));
    const rows = scoreboard(report("y1", actions(10)), report("y4", actions(10)));
    expect(rows).toContain("Row 25, Focus write transactions of a desktop boot: y1 3, y4 3");
    expect(rows[0]).toContain("0 of 6");
    expect(rows[1]).toContain("none");
  });

  it("answers only the rows of the actions that ran", () => {
    const only = (profile, kept) =>
      report(profile, [
        action("android-notification-reconcile", 10, { facts: { deliveriesKept: kept } }),
      ]);
    const rows = scoreboard(only("y1", 4), only("y4", 5));
    expect(rows.map((row) => row.split(",")[0])).toEqual(["Row 2", "Row 3", "Row 29", "Row 29"]);
    expect(rows[2]).toContain("y1 5 for 4, y4 5 for 5");
  });
});
