import { describe, expect, it } from "vitest";
import { earlierDataEntries } from "./earlier-data";

const EMPTY = { rollbacks: [], unreadable: [], replaced: [], kept: [] };

describe("earlierDataEntries", () => {
  it("lists every kind of kept copy in one list, newest first", () => {
    const entries = earlierDataEntries({
      rollbacks: [{ id: "1", createdAt: "2026-12-01T10:00:00Z", sizeBytes: 10, origin: "reset", flagged: false, dismissed: false }],
      unreadable: [{ id: "2", createdAt: "2026-11-01T10:00:00Z", sizeBytes: 20 }],
      replaced: [{ id: "1", displayName: "Phone", replacedAtMs: Date.parse("2026-12-03T10:00:00Z"), sizeBytes: 30 }],
      kept: [{ id: "4", displayName: null, keptAtMs: Date.parse("2026-12-02T10:00:00Z"), sizeBytes: 40 }],
    });
    expect(entries.map((entry) => entry.key)).toEqual(["replaced:1", "kept:4", "rollback:1", "unreadable:2"]);
  });

  it("keeps copies of different kinds with the same id apart", () => {
    const entries = earlierDataEntries({
      ...EMPTY,
      rollbacks: [{ id: "a", createdAt: "2026-12-01T10:00:00Z", sizeBytes: 1, origin: "upgrade", flagged: false, dismissed: false }],
      kept: [{ id: "a", displayName: null, keptAtMs: 0, sizeBytes: 1 }],
    });
    expect(new Set(entries.map((entry) => entry.key)).size).toBe(2);
  });

  it("puts a copy whose time cannot be read last", () => {
    const entries = earlierDataEntries({
      ...EMPTY,
      unreadable: [{ id: "x", createdAt: "not a time", sizeBytes: 1 }],
      kept: [{ id: "k", displayName: null, keptAtMs: 0, sizeBytes: 1 }],
    });
    expect(entries.map((entry) => entry.key)).toEqual(["kept:k", "unreadable:x"]);
  });

  it("is empty when nothing was kept", () => {
    expect(earlierDataEntries(EMPTY)).toEqual([]);
  });
});
