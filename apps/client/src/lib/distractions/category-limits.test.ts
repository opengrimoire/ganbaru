import { describe, expect, it } from "vitest";
import {
  distractionsCategoryLimits,
  joinDistractionsLimitMinutes,
  splitDistractionsLimitMinutes,
  stepDistractionsLimitMinutes,
} from "./category-limits";
import { distractionsLimitCategoryOptions } from "./limit-categories";
import type { DistractionsUsageLimit } from "./rules";

function limit(id: string, overrides: Partial<DistractionsUsageLimit> = {}): DistractionsUsageLimit {
  return {
    id,
    name: id,
    enabled: true,
    minutesPerDay: 60,
    minutesPerWeek: null,
    entries: [],
    categories: ["gaming"],
    ...overrides,
  };
}

const CATEGORIES = distractionsLimitCategoryOptions([{ id: "custom-1", name: "Comics", enabled: true, hosts: [], apps: [] }], (key) => key);

function boundLimits(limits: readonly DistractionsUsageLimit[]): Record<string, string> {
  const { rows } = distractionsCategoryLimits(CATEGORIES, limits);
  return Object.fromEntries(rows.flatMap(({ category, limit: own }) => own ? [[category.id, own.id]] : []));
}

describe("distractions category limits", () => {
  it("shows a row for every category, custom ones included, before any limit exists", () => {
    const { rows, groups } = distractionsCategoryLimits(CATEGORIES, []);
    expect(rows.map((row) => row.category.id)).toEqual(CATEGORIES.map((category) => category.id));
    expect(rows.every((row) => row.limit === null)).toBe(true);
    expect(groups).toEqual([]);
  });

  it("binds a limit to its category even while it is off", () => {
    expect(boundLimits([limit("a", { enabled: false }), limit("b", { categories: ["custom-1"] })]))
      .toEqual({ gaming: "a", "custom-1": "b" });
  });

  it("lists every limit that counts something else, has no daily time, or repeats a category", () => {
    const limits = [
      limit("weekly", { minutesPerDay: null, minutesPerWeek: 300 }),
      limit("two", { categories: ["gaming", "sports"] }),
      limit("own"),
      limit("repeat"),
      limit("gone", { categories: ["custom-deleted"] }),
    ];
    expect(boundLimits(limits)).toEqual({ gaming: "own" });
    expect(distractionsCategoryLimits(CATEGORIES, limits).groups.map(({ id }) => id))
      .toEqual(["weekly", "two", "repeat", "gone"]);
  });

  it("binds the limit of a category whatever else it counts, before a limit that only counts the category", () => {
    const limits = [
      limit("plain"),
      limit("owned", { ownerCategory: "gaming", categories: ["gaming", "sports"] }),
      limit("weekly", { ownerCategory: "custom-1", categories: ["custom-1"], minutesPerDay: null, minutesPerWeek: 300 }),
    ];
    expect(boundLimits(limits)).toEqual({ gaming: "owned" });
    expect(distractionsCategoryLimits(CATEGORIES, limits).groups.map(({ id }) => id)).toEqual(["plain", "weekly"]);
  });

  it("splits and joins a daily time within one day", () => {
    expect(splitDistractionsLimitMinutes(95)).toEqual({ hours: 1, minutes: 35 });
    expect(joinDistractionsLimitMinutes(1, 35)).toBe(95);
    expect(joinDistractionsLimitMinutes(0, 90)).toBe(90);
    expect(joinDistractionsLimitMinutes(30, 0)).toBe(1440);
    expect(joinDistractionsLimitMinutes(0, 0)).toBeNull();
  });

  it("lets a weekly time pass one day and stops it at the end of the week", () => {
    expect(joinDistractionsLimitMinutes(30, 0, "week")).toBe(1800);
    expect(joinDistractionsLimitMinutes(200, 0, "week")).toBe(10080);
    expect(stepDistractionsLimitMinutes(1410, "hours", 1, "week")).toBe(1470);
    expect(stepDistractionsLimitMinutes(10080, "minutes", 1, "week")).toBeNull();
    expect(stepDistractionsLimitMinutes(60, "hours", -1, "week")).toBeNull();
  });

  it("steps minutes to multiples of five and stops at the ends of the day", () => {
    expect(stepDistractionsLimitMinutes(62, "minutes", 1)).toBe(65);
    expect(stepDistractionsLimitMinutes(62, "minutes", -1)).toBe(60);
    expect(stepDistractionsLimitMinutes(115, "minutes", 1)).toBe(120);
    expect(stepDistractionsLimitMinutes(5, "minutes", -1)).toBeNull();
    expect(stepDistractionsLimitMinutes(90, "hours", -1)).toBe(30);
    expect(stepDistractionsLimitMinutes(60, "hours", -1)).toBeNull();
    expect(stepDistractionsLimitMinutes(1410, "hours", 1)).toBeNull();
    expect(stepDistractionsLimitMinutes(null, "hours", 1)).toBe(60);
  });
});
