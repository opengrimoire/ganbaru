import { describe, expect, it } from "vitest";
import { WindowRowCache } from "./window-cache";

/** A cache whose values are their own row counts. */
function rowCache(rowBudget: number, protectedKeys: readonly string[] = []): WindowRowCache<number> {
  return new WindowRowCache<number>({
    rowBudget,
    rowsOf: (rows) => rows,
    protectedKeys: () => new Set(protectedKeys),
  });
}

describe("WindowRowCache", () => {
  it("evicts prefetched windows nobody opened before any shown one", () => {
    const cache = rowCache(100);
    cache.set("shown", 40, { shown: true });
    cache.set("prefetched", 40, { shown: false });
    cache.set("next", 40, { shown: true });

    expect(cache.has("shown")).toBe(true);
    expect(cache.has("prefetched")).toBe(false);
    expect(cache.has("next")).toBe(true);
    expect(cache.rows).toBe(80);
  });

  it("then evicts the least recently shown window", () => {
    const cache = rowCache(100);
    cache.set("a", 40, { shown: true });
    cache.set("b", 40, { shown: false });
    cache.markShown("b");
    cache.markShown("a");
    cache.set("c", 40, { shown: true });

    expect(cache.has("a")).toBe(true);
    expect(cache.has("b")).toBe(false);
    expect(cache.has("c")).toBe(true);
  });

  it("counts rows rather than windows", () => {
    const cache = rowCache(100);
    for (let index = 0; index < 50; index++) cache.set(`small-${index}`, 2, { shown: true });
    expect(cache.size).toBe(50);
    cache.set("large", 90, { shown: true });
    expect(cache.rows).toBe(100);
    expect(cache.size).toBe(6);
  });

  it("keeps protected windows and the one being stored even over budget", () => {
    const cache = rowCache(100, ["current", "neighbour"]);
    cache.set("current", 80, { shown: true });
    cache.set("neighbour", 80, { shown: false });
    cache.set("old", 10, { shown: true });
    cache.set("stored", 300, { shown: false });

    expect(cache.has("current")).toBe(true);
    expect(cache.has("neighbour")).toBe(true);
    expect(cache.has("old")).toBe(false);
    expect(cache.has("stored")).toBe(true);
  });

  it("replaces the row count of a window stored again and keeps that it was shown", () => {
    const cache = rowCache(100);
    cache.set("a", 60, { shown: true });
    cache.set("a", 20, { shown: false });
    expect(cache.rows).toBe(20);
    cache.set("b", 50, { shown: false });
    cache.set("c", 50, { shown: true });
    expect(cache.has("a")).toBe(true);
    expect(cache.has("b")).toBe(false);
  });

  it("reads and finds windows without changing recency", () => {
    const cache = rowCache(2);
    cache.set("a", 1, { shown: true });
    cache.set("b", 1, { shown: true });
    expect(cache.peek("a")).toBe(1);
    expect(cache.find((_, key) => key === "a")).toBe(1);
    cache.set("c", 1, { shown: true });
    expect(cache.has("a")).toBe(false);
    expect(cache.has("b")).toBe(true);
  });

  it("clears every cached window before a forced reload", () => {
    const cache = rowCache(10);
    cache.set("a", 3, { shown: true });
    cache.clear();
    expect(cache.size).toBe(0);
    expect(cache.rows).toBe(0);
    expect(cache.has("a")).toBe(false);
  });
});
