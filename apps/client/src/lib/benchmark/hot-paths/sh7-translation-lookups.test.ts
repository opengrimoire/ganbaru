/**
 * SH7 (`interaction.md`): every translation lookup splits its key and walks the catalog, twice.
 *
 * Runs 10,000 lookups through the real `translate` with English active, cycling through every plain string message
 * of the English catalog. `translateFromCatalog` reads the key from the active catalog with `readCatalogPath`, and
 * `translateWithFallback` reads it again from the English catalog, so each call splits the key twice and checks every
 * segment twice with `Object.hasOwn`.
 *
 * Counted units: calls of `String.prototype.split` (each allocates a segment array) and of `Object.hasOwn` (one per
 * segment walked) during the 10,000 lookups. At the pin the lookups split 20,000 times, two per call, and the walks
 * check twice the summed segment count of the keys looked up (printed as `segments`). "Done when" (10,000 lookups
 * show no per-call allocation) expects 0 splits, with each key resolved from a cache or a flattened map.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";

vi.mock("$lib/vault/config", () => ({
  getConfigKey: () => undefined,
  setConfigKey: async () => undefined,
}));

const LOOKUPS = 10_000;

/** Dotted paths of every plain string message, in catalog order. */
function stringLeafKeys(branch: unknown, prefix = ""): string[] {
  if (typeof branch !== "object" || branch === null) return [];
  const keys: string[] = [];
  for (const [name, value] of Object.entries(branch)) {
    const path = prefix ? `${prefix}.${name}` : name;
    if (typeof value === "string") keys.push(path);
    else keys.push(...stringLeafKeys(value, path));
  }
  return keys;
}

describe("SH7 translation lookups", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("splits each key twice per lookup", async () => {
    const { translate } = await import("$lib/i18n/translator.svelte");
    const { en } = await import("$lib/i18n/messages/en");
    const lookup = translate as unknown as (key: string) => string;
    const leaves = stringLeafKeys(en);
    const keys = Array.from({ length: LOOKUPS }, (_, index) => leaves[index % leaves.length]);
    const segments = keys.reduce((total, key) => total + key.split(".").length, 0);
    expect(lookup(keys[0])).not.toBe(keys[0]);

    const split = vi.spyOn(String.prototype, "split");
    const hasOwn = vi.spyOn(Object, "hasOwn");
    let resolved = 0;
    for (const key of keys) resolved += lookup(key) === key ? 0 : 1;
    const splits = split.mock.calls.length;
    const segmentChecks = hasOwn.mock.calls.length;
    vi.restoreAllMocks();
    reportCount("SH7 translation lookups", { lookups: LOOKUPS, splits, segmentChecks, segments, resolved });

    expect(resolved).toBe(LOOKUPS);
    expect(splits).toBe(2 * LOOKUPS);
    expect(segmentChecks).toBe(2 * segments);

    const timing = await medianTime("SH7 10,000 lookups", () => {
      for (const key of keys) lookup(key);
    });
    reportTiming(timing, { splits });
  });
});
