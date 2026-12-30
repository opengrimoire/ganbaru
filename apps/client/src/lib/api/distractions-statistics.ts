import { invoke } from "@tauri-apps/api/core";
import {
  type DistractionsStatistics,
  type DistractionsStatisticsBlockBucket,
  type DistractionsStatisticsBlockSource,
  type DistractionsStatisticsDevice,
  type DistractionsStatisticsLimit,
  type DistractionsStatisticsRange,
  type DistractionsStatisticsScope,
  type DistractionsStatisticsSource,
  type DistractionsUsageSourceType,
} from "$lib/distractions";

/** Buckets of each period: days of a week and of a month, and weeks of a quarter and of a year. */
const BUCKETS: Readonly<Record<DistractionsStatisticsRange, { count: number; days: 1 | 7 }>> = {
  week: { count: 7, days: 1 },
  month: { count: 30, days: 1 },
  quarter: { count: 13, days: 7 },
  year: { count: 52, days: 7 },
};

const SOURCE_LIMIT = 200;
const BLOCK_SOURCE_LIMIT = 20;
const DEVICE_LIMIT = 256;
const LIMIT_LIMIT = 512;
const WEEKDAYS = 7;
const WEEK_HOURS = 168;
const DAY_MS = 86_400_000;
const SOURCE_TYPES: readonly DistractionsUsageSourceType[] = ["website", "mobile-app", "desktop-app"];

function fail(what: string): never {
  throw new Error(`Invalid native Distractions statistics ${what}`);
}

function object(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail("object");
  return value as Record<string, unknown>;
}

function text(value: unknown, limit: number): string {
  if (typeof value !== "string" || !value.trim() || value.length > limit) fail("text");
  return value;
}

function optionalText(value: unknown, limit: number): string | null {
  return value === null || value === undefined ? null : text(value, limit);
}

function date(value: unknown): string {
  const result = text(value, 10);
  const timestamp = Date.parse(`${result}T00:00:00Z`);
  if (!/^\d{4}-\d{2}-\d{2}$/u.test(result) || result.startsWith("0000")
    || !Number.isFinite(timestamp) || new Date(timestamp).toISOString().slice(0, 10) !== result) fail("date");
  return result;
}

function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) fail("count");
  return value;
}

function optionalCount(value: unknown): number | null {
  return value === null || value === undefined ? null : count(value);
}

function flag(value: unknown): boolean {
  if (typeof value !== "boolean") fail("flag");
  return value;
}

function list(value: unknown, limit: number): unknown[] {
  if (!Array.isArray(value) || value.length > limit) fail("list");
  return value;
}

function counts(value: unknown, length: number): number[] {
  if (!Array.isArray(value) || value.length !== length) fail("series");
  return value.map(count);
}

function sourceType(value: unknown): DistractionsUsageSourceType {
  return SOURCE_TYPES.find((type) => type === value) ?? fail("source type");
}

/**
 * Checks statistics that the native side returned.
 *
 * @param value - The untrusted response.
 * @param scope - The scope that was asked for.
 * @param range - The period that was asked for.
 * @returns The statistics, with every series as long as the period has buckets.
 * @throws When a value has the wrong type, a list passes its bound, or the response answers another request.
 */
export function parseDistractionsStatistics(
  value: unknown,
  scope: DistractionsStatisticsScope,
  range: DistractionsStatisticsRange,
): DistractionsStatistics {
  const row = object(value);
  if (row.scope !== scope || row.range !== range) fail("request");
  const shape = BUCKETS[range];
  if (row.bucketDays !== shape.days) fail("bucket length");
  const localDate = date(row.localDate);
  const buckets = list(row.buckets, shape.count).map(date);
  if (buckets.length !== shape.count) fail("buckets");
  const lastStart = Date.parse(`${localDate}T00:00:00Z`) - (shape.days - 1) * DAY_MS;
  buckets.forEach((bucket, index) => {
    const expected = lastStart - (shape.count - 1 - index) * shape.days * DAY_MS;
    if (Date.parse(`${bucket}T00:00:00Z`) !== expected) fail("bucket dates");
  });
  const trackedSinceLocalDate = row.trackedSinceLocalDate === null ? null : date(row.trackedSinceLocalDate);

  const identities = new Set<string>();
  const sources = list(row.sources, SOURCE_LIMIT).map((item): DistractionsStatisticsSource => {
    const source = object(item);
    const result = {
      sourceType: sourceType(source.sourceType),
      sourceKey: text(source.sourceKey, 255),
      displayName: optionalText(source.displayName, 255),
      category: optionalText(source.category, 80),
      seconds: counts(source.seconds, shape.count),
    };
    const identity = `${result.sourceType}:${result.sourceKey}`;
    if (identities.has(identity)) fail("duplicate source");
    identities.add(identity);
    return result;
  });

  const devices = list(row.devices, DEVICE_LIMIT).map((item): DistractionsStatisticsDevice => {
    const device = object(item);
    return {
      deviceId: text(device.deviceId, 80),
      label: optionalText(device.label, 255),
      thisDevice: flag(device.thisDevice),
      seconds: count(device.seconds),
    };
  });

  const limits = list(row.limits, LIMIT_LIMIT).map((item): DistractionsStatisticsLimit => {
    const limit = object(item);
    return {
      id: text(limit.id, 80),
      name: text(limit.name, 255),
      enabled: flag(limit.enabled),
      minutesPerDay: optionalCount(limit.minutesPerDay),
      minutesPerWeek: optionalCount(limit.minutesPerWeek),
      seconds: counts(limit.seconds, shape.count),
      daysOverDailyLimit: optionalCount(limit.daysOverDailyLimit),
    };
  });

  const blocks = object(row.blocks);
  const blockBuckets = list(blocks.buckets, shape.count).map((item): DistractionsStatisticsBlockBucket => {
    const bucket = object(item);
    return { blocked: count(bucket.blocked), limitReached: count(bucket.limitReached), allowed: count(bucket.allowed) };
  });
  if (blockBuckets.length !== shape.count) fail("block buckets");
  const blockSources = list(blocks.sources, BLOCK_SOURCE_LIMIT).map((item): DistractionsStatisticsBlockSource => {
    const source = object(item);
    return {
      sourceType: sourceType(source.sourceType),
      sourceKey: text(source.sourceKey, 255),
      displayName: optionalText(source.displayName, 255),
      count: count(source.count),
    };
  });

  return {
    scope,
    range,
    localDate,
    bucketDays: shape.days,
    buckets,
    trackedSinceLocalDate,
    sources,
    otherSeconds: counts(row.otherSeconds, shape.count),
    previousSeconds: optionalCount(row.previousSeconds),
    devices,
    weekdaySeconds: counts(row.weekdaySeconds, WEEKDAYS),
    weekdayDays: counts(row.weekdayDays, WEEKDAYS),
    limits,
    blocks: {
      buckets: blockBuckets,
      previousTotal: optionalCount(blocks.previousTotal),
      sources: blockSources,
      hours: counts(blocks.hours, WEEK_HOURS),
      truncated: flag(blocks.truncated),
    },
    truncated: flag(row.truncated),
  };
}

/**
 * Reads the history of one part of the blocker from the active vault.
 *
 * The read changes nothing. Usage and blocks are grouped with the categories and limits that exist now.
 *
 * @param scope - The part of the blocker to describe.
 * @param range - The period to cover, which ends today.
 * @param target - One blocked website or app of the scope to describe alone: the host, the package name, or the
 *   identity of its rule. Null describes the whole scope.
 * @throws When the vault cannot be read or the response is not valid.
 */
export async function loadDistractionsStatistics(
  scope: DistractionsStatisticsScope,
  range: DistractionsStatisticsRange,
  target: string | null = null,
): Promise<DistractionsStatistics> {
  return parseDistractionsStatistics(await invoke<unknown>("distractions_load_statistics", { scope, range, target }), scope, range);
}
