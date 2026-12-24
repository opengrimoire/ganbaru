import { describe, expect, it } from "vitest";
import {
  MAX_FIRST_SEEN,
  parseFirstSeen,
  recordFirstSeen,
  serializeFirstSeen,
  withFirstSeen,
  type FirstSeen,
} from "./first-seen";
import type { NotificationSource } from "./model";

const ALL_READY: ReadonlySet<NotificationSource> = new Set(["authority", "appUpdate", "conflict"]);

describe("recordFirstSeen", () => {
  it("remembers when a row without a time first appeared and keeps that time later", () => {
    const first = recordFirstSeen(new Map(), [{ key: "authority:kit", atMs: null }], ALL_READY, 100);
    const later = recordFirstSeen(first, [{ key: "authority:kit", atMs: null }], ALL_READY, 900);
    expect(first.get("authority:kit")).toBe(100);
    expect(later).toBe(first);
  });

  it("ignores rows that carry their own time", () => {
    expect(recordFirstSeen(new Map(), [{ key: "message:a", atMs: 5 }], ALL_READY, 100).size).toBe(0);
  });

  it("forgets a row that is gone, unless its source did not finish loading", () => {
    const seen: FirstSeen = new Map([["authority:kit", 1], ["appUpdate:1.0.0", 2]]);
    const next = recordFirstSeen(seen, [], new Set<NotificationSource>(["authority"]), 100);
    expect([...next.keys()]).toEqual(["appUpdate:1.0.0"]);
  });

  it("keeps the time of a row its source cannot judge now", () => {
    const seen: FirstSeen = new Map([["authority:kit", 1]]);
    expect(recordFirstSeen(seen, [], ALL_READY, 100, new Set(["authority:kit"])).get("authority:kit")).toBe(1);
  });

  it("dates a row that comes back after it was resolved from its return", () => {
    const gone = recordFirstSeen(new Map([["authority:kit", 1]]), [], ALL_READY, 50);
    expect(recordFirstSeen(gone, [{ key: "authority:kit", atMs: null }], ALL_READY, 100).get("authority:kit")).toBe(100);
  });

  it("drops the oldest times past the bound", () => {
    const items = Array.from({ length: MAX_FIRST_SEEN + 1 }, (_, index) => ({ key: `conflict:${index}`, atMs: null }));
    const seen = recordFirstSeen(new Map([["conflict:old", 0]]), items, new Set(), 10);
    expect(seen.size).toBe(MAX_FIRST_SEEN);
    expect(seen.has("conflict:old")).toBe(false);
  });
});

describe("withFirstSeen", () => {
  it("fills only rows without a time", () => {
    const rows = withFirstSeen(
      [{ key: "authority:kit", atMs: null }, { key: "message:a", atMs: 7 }, { key: "appUpdate:2", atMs: null }],
      new Map([["authority:kit", 3], ["message:a", 99]]),
    );
    expect(rows.map(({ atMs }) => atMs)).toEqual([3, 7, null]);
  });
});

describe("stored first-seen times", () => {
  it("round-trips its stored form", () => {
    const seen: FirstSeen = new Map([["authority:kit", 12]]);
    expect(parseFirstSeen(serializeFirstSeen(seen))).toEqual(seen);
  });

  it("reads anything malformed or of another version as nothing seen", () => {
    for (const raw of [
      null,
      "{",
      "[]",
      JSON.stringify({ version: 2, entries: [] }),
      JSON.stringify({ version: 1, entries: [["", 1]] }),
      JSON.stringify({ version: 1, entries: [["authority:kit", -1]] }),
      JSON.stringify({ version: 1, entries: [["authority:kit", "1"]] }),
    ]) {
      expect(parseFirstSeen(raw).size).toBe(0);
    }
  });
});
