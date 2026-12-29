import { describe, expect, it } from "vitest";
import { parseDistractionsStatistics } from "./distractions-statistics";

const WEEK = ["2026-12-23", "2026-12-24", "2026-12-25", "2026-12-26", "2026-12-27", "2026-12-28", "2026-12-29"];
const ZEROS = [0, 0, 0, 0, 0, 0, 0];

function response(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    scope: "limits",
    range: "week",
    localDate: "2026-12-29",
    bucketDays: 1,
    buckets: WEEK,
    trackedSinceLocalDate: "2026-12-01",
    sources: [
      { sourceType: "website", sourceKey: "x.com", displayName: null, category: "social-media", seconds: [0, 0, 0, 0, 0, 60, 120] },
      { sourceType: "mobile-app", sourceKey: "com.twitter.android", displayName: "X", category: null, seconds: ZEROS },
    ],
    otherSeconds: ZEROS,
    previousSeconds: 90,
    devices: [{ deviceId: "device-a", label: null, thisDevice: true, seconds: 180 }],
    weekdaySeconds: ZEROS,
    weekdayDays: [1, 1, 1, 1, 1, 1, 1],
    limits: [{ id: "limit-a", name: "Social", enabled: true, minutesPerDay: 90, minutesPerWeek: null, seconds: ZEROS, daysOverDailyLimit: 0 }],
    blocks: {
      buckets: WEEK.map(() => ({ blocked: 1, limitReached: 0, allowed: 0 })),
      previousTotal: null,
      sources: [{ sourceType: "website", sourceKey: "x.com", displayName: null, count: 7 }],
      hours: Array.from({ length: 168 }, () => 0),
      truncated: false,
    },
    truncated: false,
    ...overrides,
  };
}

function parse(overrides: Record<string, unknown> = {}) {
  return parseDistractionsStatistics(response(overrides), "limits", "week");
}

describe("distraction statistics response", () => {
  it("accepts a response of the period that was asked for", () => {
    const parsed = parse();
    expect(parsed.buckets).toEqual(WEEK);
    expect(parsed.bucketDays).toBe(1);
    expect(parsed.sources[0]).toEqual({ sourceType: "website", sourceKey: "x.com", displayName: null, category: "social-media", seconds: [0, 0, 0, 0, 0, 60, 120] });
    expect(parsed.limits[0]?.minutesPerWeek).toBeNull();
    expect(parsed.blocks.sources[0]?.count).toBe(7);
    expect(parsed.devices[0]?.thisDevice).toBe(true);
  });

  it("accepts weekly buckets that end on the local date", () => {
    const buckets = Array.from({ length: 13 }, (_, index) => {
      const start = Date.parse("2026-12-23T00:00:00Z") - (12 - index) * 7 * 86_400_000;
      return new Date(start).toISOString().slice(0, 10);
    });
    const zeros = buckets.map(() => 0);
    const parsed = parseDistractionsStatistics(response({
      range: "quarter",
      bucketDays: 7,
      buckets,
      sources: [],
      otherSeconds: zeros,
      limits: [],
      blocks: { buckets: buckets.map(() => ({ blocked: 0, limitReached: 0, allowed: 0 })), previousTotal: 4, sources: [], hours: Array.from({ length: 168 }, () => 0), truncated: true },
    }), "limits", "quarter");
    expect(parsed.buckets[12]).toBe("2026-12-23");
    expect(parsed.bucketDays).toBe(7);
    expect(parsed.blocks.previousTotal).toBe(4);
    expect(parsed.blocks.truncated).toBe(true);
  });

  it("refuses a response that answers another scope or period", () => {
    expect(() => parseDistractionsStatistics(response(), "websites", "week")).toThrow("Invalid native Distractions statistics");
    expect(() => parseDistractionsStatistics(response(), "limits", "month")).toThrow();
    expect(() => parse({ bucketDays: 7 })).toThrow();
  });

  it("refuses buckets that are not the days up to the local date", () => {
    expect(() => parse({ buckets: WEEK.slice(1) })).toThrow();
    expect(() => parse({ buckets: [...WEEK.slice(0, 6), "2026-12-30"] })).toThrow();
    expect(() => parse({ localDate: "2026-12-28" })).toThrow();
    expect(() => parse({ buckets: [...WEEK.slice(0, 6), "2026-13-01"] })).toThrow();
  });

  it("refuses a series of another length than the period", () => {
    expect(() => parse({ otherSeconds: [0, 0] })).toThrow();
    expect(() => parse({ weekdayDays: [1, 1, 1] })).toThrow();
    expect(() => parse({ sources: [{ sourceType: "website", sourceKey: "x.com", displayName: null, category: null, seconds: [1] }] })).toThrow();
    expect(() => parse({ blocks: { ...(response().blocks as Record<string, unknown>), hours: [0] } })).toThrow();
    expect(() => parse({ blocks: { ...(response().blocks as Record<string, unknown>), buckets: [] } })).toThrow();
  });

  it("refuses values of the wrong kind", () => {
    expect(() => parse({ otherSeconds: [0, 0, 0, 0, 0, 0, -1] })).toThrow();
    expect(() => parse({ otherSeconds: [0, 0, 0, 0, 0, 0, 1.5] })).toThrow();
    expect(() => parse({ truncated: "no" })).toThrow();
    expect(() => parse({ trackedSinceLocalDate: "yesterday" })).toThrow();
    expect(() => parse({ sources: [{ sourceType: "tablet-app", sourceKey: "x", displayName: null, category: null, seconds: ZEROS }] })).toThrow();
    expect(() => parse({ devices: [{ deviceId: "", label: null, thisDevice: true, seconds: 1 }] })).toThrow();
    expect(() => parseDistractionsStatistics(null, "limits", "week")).toThrow();
    expect(() => parseDistractionsStatistics([], "limits", "week")).toThrow();
  });

  it("refuses the same source twice and lists past their bounds", () => {
    const repeated = { sourceType: "website", sourceKey: "x.com", displayName: null, category: null, seconds: ZEROS };
    expect(() => parse({ sources: [repeated, repeated] })).toThrow();
    const many = Array.from({ length: 201 }, (_, index) => ({ ...repeated, sourceKey: `site-${index}.com` }));
    expect(() => parse({ sources: many })).toThrow();
    expect(parse({ sources: many.slice(0, 200) }).sources).toHaveLength(200);
  });

  it("reads a vault without recorded usage", () => {
    const parsed = parse({ trackedSinceLocalDate: null, previousSeconds: null, sources: [], devices: [], limits: [] });
    expect(parsed.trackedSinceLocalDate).toBeNull();
    expect(parsed.previousSeconds).toBeNull();
    expect(parsed.sources).toEqual([]);
  });
});
