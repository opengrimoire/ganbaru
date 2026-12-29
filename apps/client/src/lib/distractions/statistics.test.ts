import { describe, expect, it } from "vitest";
import {
  STATISTICS_OTHER_SERIES_KEY,
  formatStatisticsDuration,
  shiftStatisticsDate,
  statisticsAxisLabelIndexes,
  statisticsBlockHours,
  statisticsBlockedServices,
  statisticsChange,
  statisticsCountTicks,
  statisticsDurationTicks,
  statisticsLimitRows,
  statisticsPerDay,
  statisticsPlaces,
  statisticsRanked,
  statisticsSeries,
  statisticsServices,
  statisticsSummary,
  statisticsTrackedDays,
  statisticsWeekdayAverages,
  type DistractionsStatistics,
  type DistractionsStatisticsSource,
} from "./statistics";

const WEEK = ["2026-12-23", "2026-12-24", "2026-12-25", "2026-12-26", "2026-12-27", "2026-12-28", "2026-12-29"];

function statistics(overrides: Partial<DistractionsStatistics> = {}): DistractionsStatistics {
  const buckets = overrides.buckets ?? WEEK;
  return {
    scope: "limits",
    range: "week",
    localDate: "2026-12-29",
    bucketDays: 1,
    buckets,
    trackedSinceLocalDate: "2026-01-01",
    sources: [],
    otherSeconds: buckets.map(() => 0),
    previousSeconds: null,
    devices: [],
    weekdaySeconds: [0, 0, 0, 0, 0, 0, 0],
    weekdayDays: [1, 1, 1, 1, 1, 1, 1],
    limits: [],
    blocks: {
      buckets: buckets.map(() => ({ blocked: 0, limitReached: 0, allowed: 0 })),
      previousTotal: null,
      sources: [],
      hours: Array.from({ length: 168 }, () => 0),
      truncated: false,
    },
    truncated: false,
    ...overrides,
  };
}

function source(
  sourceType: DistractionsStatisticsSource["sourceType"],
  sourceKey: string,
  seconds: number[],
  extra: Partial<DistractionsStatisticsSource> = {},
): DistractionsStatisticsSource {
  return { sourceType, sourceKey, displayName: null, category: null, seconds, ...extra };
}

describe("statistics dates and durations", () => {
  it("moves a date across the ends of months and years", () => {
    expect(shiftStatisticsDate("2026-12-29", 3)).toBe("2027-01-01");
    expect(shiftStatisticsDate("2028-03-01", -1)).toBe("2028-02-29");
    expect(shiftStatisticsDate("2026-12-29", 0)).toBe("2026-12-29");
  });

  it("rounds a duration to the minute and keeps a short one apart from zero", () => {
    expect(formatStatisticsDuration(0)).toBe("0m");
    expect(formatStatisticsDuration(12)).toBe("<1m");
    expect(formatStatisticsDuration(45)).toBe("1m");
    expect(formatStatisticsDuration(45 * 60)).toBe("45m");
    expect(formatStatisticsDuration(5_400)).toBe("1h 30m");
    expect(formatStatisticsDuration(7_200)).toBe("2h");
    expect(formatStatisticsDuration(3_599)).toBe("1h");
  });
});

describe("tracked days", () => {
  it("counts no day before the first recorded one", () => {
    expect(statisticsTrackedDays(statistics({ trackedSinceLocalDate: "2026-12-26" }))).toEqual([0, 0, 0, 1, 1, 1, 1]);
    expect(statisticsTrackedDays(statistics({ trackedSinceLocalDate: null }))).toEqual([0, 0, 0, 0, 0, 0, 0]);
    expect(statisticsTrackedDays(statistics({ trackedSinceLocalDate: "2027-01-05" }))).toEqual([0, 0, 0, 0, 0, 0, 0]);
  });

  it("counts part of a week when tracking began inside it", () => {
    const weekly = statistics({ range: "quarter", bucketDays: 7, buckets: ["2026-12-09", "2026-12-16", "2026-12-23"], trackedSinceLocalDate: "2026-12-19" });
    expect(statisticsTrackedDays(weekly)).toEqual([0, 4, 7]);
  });

  it("gives time per tracked day and nothing for a bucket without one", () => {
    expect(statisticsPerDay([700, 400, 90], [7, 4, 0])).toEqual([100, 100, null]);
  });
});

describe("services and series", () => {
  const shown = statistics({
    sources: [
      source("mobile-app", "com.twitter.android", [0, 0, 0, 0, 0, 300, 300], { displayName: "X", category: "social-media" }),
      source("website", "x.com", [0, 0, 0, 0, 0, 0, 100], { category: "social-media" }),
      source("website", "www.youtube.com", [60, 0, 0, 0, 0, 0, 0], { category: "video" }),
      source("desktop-app", "steam", [0, 0, 30, 0, 0, 0, 0]),
    ],
    otherSeconds: [0, 0, 0, 0, 0, 0, 10],
  });

  it("joins the places of one service and keeps its seconds by bucket", () => {
    const services = statisticsServices(shown);
    expect(services.map((service) => [service.key, service.total, service.category])).toEqual([
      ["x", 700, "social-media"],
      ["youtube", 60, "video"],
      ["steam", 30, null],
    ]);
    expect(services[0]?.values).toEqual([0, 0, 0, 0, 0, 300, 400]);
    expect(services[0]?.sources.map((place) => [place.sourceType, place.total])).toEqual([["mobile-app", 600], ["website", 100]]);
  });

  it("gives each service a series and folds the rest with the uncounted sources", () => {
    const series = statisticsSeries(shown, statisticsServices(shown), [], 2);
    expect(series.map((entry) => [entry.key, entry.label, entry.total])).toEqual([
      ["x", "X", 700],
      ["youtube", "YouTube", 60],
      [STATISTICS_OTHER_SERIES_KEY, null, 40],
    ]);
    expect(series[2]?.values).toEqual([0, 0, 30, 0, 0, 0, 10]);
    expect(series[2]?.color).toBeNull();
    expect(new Set(series.slice(0, 2).map((entry) => entry.color)).size).toBe(2);
  });

  it("keeps the color of a service when the other services change", () => {
    const services = statisticsServices(shown);
    const all = statisticsSeries(shown, services, []);
    const alone = statisticsSeries(shown, services.slice(0, 1), []);
    expect(alone[0]?.color).toBe(all.find((entry) => entry.key === "x")?.color);
  });

  it("has no series for the rest when nothing is left over", () => {
    const exact = statistics({ sources: [source("website", "x.com", [0, 0, 0, 0, 0, 0, 100])] });
    expect(statisticsSeries(exact, statisticsServices(exact), []).map((entry) => entry.key)).toEqual(["x"]);
  });

  it("stacks by category in the scope of all categories", () => {
    const byCategory = { ...shown, scope: "categories" as const };
    const categories = [
      { id: "video", name: "Video", color: 3 },
      { id: "social-media", name: "Social media", color: 5 },
    ];
    const series = statisticsSeries(byCategory, statisticsServices(byCategory), categories);
    expect(series.map((entry) => [entry.key, entry.label, entry.color, entry.total])).toEqual([
      ["social-media", "Social media", 5, 700],
      ["video", "Video", 3, 60],
      [STATISTICS_OTHER_SERIES_KEY, null, null, 40],
    ]);
  });

  it("folds a category that no longer exists into the rest", () => {
    const byCategory = { ...shown, scope: "categories" as const };
    const series = statisticsSeries(byCategory, statisticsServices(byCategory), [{ id: "video", name: "Video", color: 3 }]);
    expect(series.map((entry) => [entry.key, entry.total])).toEqual([["video", 60], [STATISTICS_OTHER_SERIES_KEY, 740]]);
  });

  it("groups the blocked sources by service with their counts", () => {
    const blocked = statistics();
    blocked.blocks.sources = [
      { sourceType: "website", sourceKey: "x.com", displayName: null, count: 4 },
      { sourceType: "mobile-app", sourceKey: "com.twitter.android", displayName: "X", count: 6 },
      { sourceType: "website", sourceKey: "reddit.com", displayName: null, count: 3 },
    ];
    expect(statisticsBlockedServices(blocked).map((service) => [service.key, service.total])).toEqual([["x", 10], ["reddit", 3]]);
  });

  it("adds up the kinds of place, the most used first", () => {
    expect(statisticsPlaces(shown)).toEqual([
      { sourceType: "mobile-app", seconds: 600 },
      { sourceType: "website", seconds: 160 },
      { sourceType: "desktop-app", seconds: 30 },
    ]);
    expect(statisticsPlaces(statistics())).toEqual([]);
  });
});

describe("summary", () => {
  const sources = [source("website", "x.com", [0, 0, 600, 0, 0, 1_200, 300])];

  it("averages over the tracked days only", () => {
    const summary = statisticsSummary(statistics({ sources, trackedSinceLocalDate: "2026-12-25" }));
    expect(summary.totalSeconds).toBe(2_100);
    expect(summary.rangeDays).toBe(7);
    expect(summary.trackedDays).toBe(5);
    expect(summary.averageSeconds).toBe(420);
    expect(summary.peak).toEqual({ bucket: 5, seconds: 1_200 });
  });

  it("has no average and no peak when nothing is tracked", () => {
    const summary = statisticsSummary(statistics({ trackedSinceLocalDate: null }));
    expect(summary.averageSeconds).toBeNull();
    expect(summary.peak).toBeNull();
    expect(summary.totalSeconds).toBe(0);
  });

  it("compares with the period before only when that period was tracked from its first day", () => {
    const tracked = statisticsSummary(statistics({ sources, previousSeconds: 4_200, trackedSinceLocalDate: "2026-12-16" }));
    expect(tracked.change).toBe(-0.5);
    const partly = statisticsSummary(statistics({ sources, previousSeconds: 4_200, trackedSinceLocalDate: "2026-12-17" }));
    expect(partly.change).toBeNull();
    expect(partly.blockChange).toBeNull();
  });

  it("counts blocks apart from what was allowed", () => {
    const shown = statistics({ trackedSinceLocalDate: "2026-01-01" });
    shown.blocks.buckets[6] = { blocked: 3, limitReached: 2, allowed: 1 };
    shown.blocks.buckets[0] = { blocked: 1, limitReached: 0, allowed: 0 };
    shown.blocks.previousTotal = 3;
    const summary = statisticsSummary(shown);
    expect(summary.blockCount).toBe(6);
    expect(summary.allowedCount).toBe(1);
    expect(summary.blockChange).toBe(1);
  });

  it("picks the week with the most time per tracked day as the peak", () => {
    const weekly = statistics({
      range: "quarter",
      bucketDays: 7,
      buckets: ["2026-12-09", "2026-12-16", "2026-12-23"],
      trackedSinceLocalDate: "2026-12-21",
      sources: [source("website", "x.com", [0, 1_000, 2_100])],
    });
    expect(statisticsSummary(weekly).peak).toEqual({ bucket: 1, seconds: 500 });
  });

  it("has no change without an earlier figure", () => {
    expect(statisticsChange(10, null)).toBeNull();
    expect(statisticsChange(10, 0)).toBeNull();
    expect(statisticsChange(15, 10)).toBe(0.5);
    expect(statisticsChange(0, 10)).toBe(-1);
  });
});

describe("limits", () => {
  const limit = { id: "a", name: "Social", enabled: true, minutesPerDay: 90, minutesPerWeek: 420, seconds: [0, 0, 0, 0, 0, 3_600, 7_200], daysOverDailyLimit: 1 };

  it("draws the daily budget as the reference of a limit that has one", () => {
    const [row] = statisticsLimitRows(statistics({ limits: [limit], trackedSinceLocalDate: "2026-12-28" }));
    expect(row?.reference).toEqual({ seconds: 5_400, period: "day" });
    expect(row?.perDay).toEqual([null, null, null, null, null, 3_600, 7_200]);
    expect(row?.averageSeconds).toBe(5_400);
    expect(row?.dailyLimitSeconds).toBe(5_400);
    expect(row?.weeklyLimitSeconds).toBe(25_200);
    expect(row?.daysOverDailyLimit).toBe(1);
  });

  it("compares a weekly budget only with weeks, as its seventh part per day", () => {
    const weeklyOnly = { ...limit, minutesPerDay: null, daysOverDailyLimit: null };
    expect(statisticsLimitRows(statistics({ limits: [weeklyOnly] }))[0]?.reference).toBeNull();
    const weeks = statistics({
      range: "quarter",
      bucketDays: 7,
      buckets: ["2026-12-16", "2026-12-23"],
      limits: [{ ...weeklyOnly, seconds: [7_000, 14_000] }],
    });
    const [row] = statisticsLimitRows(weeks);
    expect(row?.reference).toEqual({ seconds: 3_600, period: "week" });
    expect(row?.perDay).toEqual([1_000, 2_000]);
  });

  it("has no average when no day is tracked", () => {
    expect(statisticsLimitRows(statistics({ limits: [limit], trackedSinceLocalDate: null }))[0]?.averageSeconds).toBeNull();
  });
});

describe("weekdays and hours", () => {
  it("averages each weekday over its tracked days", () => {
    const shown = statistics({ weekdaySeconds: [600, 0, 0, 0, 0, 0, 900], weekdayDays: [2, 1, 1, 1, 1, 0, 3] });
    expect(statisticsWeekdayAverages(shown)).toEqual([300, 0, 0, 0, 0, null, 300]);
  });

  it("splits the blocks into one row for each weekday", () => {
    const shown = statistics();
    shown.blocks.hours[0] = 2;
    shown.blocks.hours[24 + 13] = 5;
    shown.blocks.hours[167] = 1;
    const hours = statisticsBlockHours(shown);
    expect(hours.rows).toHaveLength(7);
    expect(hours.rows.every((row) => row.length === 24)).toBe(true);
    expect(hours.rows[0]?.[0]).toBe(2);
    expect(hours.rows[1]?.[13]).toBe(5);
    expect(hours.rows[6]?.[23]).toBe(1);
    expect(hours.max).toBe(5);
    expect(statisticsBlockHours(statistics()).max).toBe(0);
  });
});

describe("axes", () => {
  it("steps a time axis in round minutes and hours with the last tick at or above the maximum", () => {
    expect(statisticsDurationTicks(0)).toEqual([0, 60]);
    expect(statisticsDurationTicks(200)).toEqual([0, 60, 120, 180, 240]);
    expect(statisticsDurationTicks(5_400)).toEqual([0, 1_800, 3_600, 5_400]);
    expect(statisticsDurationTicks(9_000)).toEqual([0, 3_600, 7_200, 10_800]);
    expect(statisticsDurationTicks(86_400).at(-1)).toBe(86_400);
  });

  it("steps a count axis in whole numbers", () => {
    expect(statisticsCountTicks(0)).toEqual([0, 1]);
    expect(statisticsCountTicks(3)).toEqual([0, 1, 2, 3]);
    expect(statisticsCountTicks(9)).toEqual([0, 5, 10]);
    expect(statisticsCountTicks(37)).toEqual([0, 10, 20, 30, 40]);
    expect(statisticsCountTicks(450)).toEqual([0, 200, 400, 600]);
  });

  it("labels every day of a week, every seventh day of a month, and a few weeks of a longer period", () => {
    expect(statisticsAxisLabelIndexes(7, 1)).toEqual([0, 1, 2, 3, 4, 5, 6]);
    expect(statisticsAxisLabelIndexes(30, 1)).toEqual([1, 8, 15, 22, 29]);
    expect(statisticsAxisLabelIndexes(13, 7)).toEqual([0, 4, 8, 12]);
    expect(statisticsAxisLabelIndexes(52, 7)).toEqual([12, 25, 38, 51]);
    expect(statisticsAxisLabelIndexes(0, 1)).toEqual([]);
  });
});

describe("ranked lists", () => {
  const items = [{ total: 50 }, { total: 30 }, { total: 20 }];

  it("sums what the list leaves out, with the total that belongs to no item", () => {
    expect(statisticsRanked(items, 5, 2)).toEqual({ shown: [{ total: 50 }, { total: 30 }], rest: { count: 1, total: 25 } });
    expect(statisticsRanked(items, 5, 3)).toEqual({ shown: items, rest: { count: 0, total: 5 } });
  });

  it("has no last row when nothing is left out", () => {
    expect(statisticsRanked(items, 0, 3).rest).toBeNull();
    expect(statisticsRanked([], 0).rest).toBeNull();
  });
});
