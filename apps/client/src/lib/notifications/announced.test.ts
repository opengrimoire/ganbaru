import { describe, expect, it } from "vitest";
import {
  ANNOUNCED_SOURCES,
  MAX_ANNOUNCED_KEYS,
  NOTHING_ANNOUNCED,
  announcementPass,
  parseAnnounced,
  serializeAnnounced,
  type Announced,
} from "./announced";
import type { NotificationItem, NotificationSource } from "./model";

const ALL_READY: ReadonlySet<NotificationSource> = new Set(ANNOUNCED_SOURCES);
const unread = (): boolean => true;

function item(source: NotificationSource, ...ids: string[]): NotificationItem {
  const keys = ids.map((id) => `${source}:${id}`);
  return {
    key: keys[0] ?? source,
    source,
    title: "Title",
    detail: "Detail",
    person: null,
    agent: null,
    project: null,
    atMs: null,
    target: { kind: "settings", section: "data" },
    keys,
  };
}

function baselined(keys: string[] = []): Announced {
  return { keys: new Set(keys), sources: new Set(ANNOUNCED_SOURCES) };
}

describe("announcementPass", () => {
  it("records rows from before silently the first time a source is ready", () => {
    const pass = announcementPass(NOTHING_ANNOUNCED, [item("conflict", "a")], ALL_READY, unread);
    expect(pass.announce).toEqual([]);
    expect([...pass.announced.keys]).toEqual(["conflict:a"]);
    expect(pass.announced.sources.has("conflict")).toBe(true);
  });

  it("announces a new unread row once", () => {
    const first = announcementPass(baselined(), [item("backup", "noRecoveryKit")], ALL_READY, unread);
    const second = announcementPass(first.announced, [item("backup", "noRecoveryKit")], ALL_READY, unread);
    expect(first.announce.map((row) => row.key)).toEqual(["backup:noRecoveryKit"]);
    expect(second.announce).toEqual([]);
    expect(second.announced).toBe(first.announced);
  });

  it("records a read row without announcing it", () => {
    const pass = announcementPass(baselined(), [item("appUpdate", "1.2.0")], ALL_READY, () => false);
    expect(pass.announce).toEqual([]);
    expect(pass.announced.keys.has("appUpdate:1.2.0")).toBe(true);
  });

  it("announces a row again when it gains a key", () => {
    const pass = announcementPass(baselined(["authority:a"]), [item("authority", "a", "b")], ALL_READY, unread);
    expect(pass.announce).toHaveLength(1);
  });

  it("leaves out sources that notify on their own", () => {
    const pass = announcementPass(baselined(), [item("invitation", "a"), item("message", "b")], new Set(["invitation", "message"]), unread);
    expect(pass.announce).toEqual([]);
    expect(pass.announced.keys.size).toBe(0);
  });

  it("waits for a source to be ready and keeps its keys meanwhile", () => {
    const pass = announcementPass(baselined(["conflict:a"]), [item("conflict", "b")], new Set(), unread);
    expect(pass.announce).toEqual([]);
    expect([...pass.announced.keys]).toEqual(["conflict:a"]);
  });

  it("forgets a resolved row, so it is announced if it comes back", () => {
    const gone = announcementPass(baselined(["conflict:a"]), [], ALL_READY, unread);
    expect(gone.announced.keys.size).toBe(0);
    expect(announcementPass(gone.announced, [item("conflict", "a")], ALL_READY, unread).announce).toHaveLength(1);
  });

  it("does not announce a row again after its source could not judge it for a while", () => {
    const held = announcementPass(baselined(["agentModel:a"]), [], ALL_READY, unread, new Set(["agentModel:a"]));
    expect([...held.announced.keys]).toEqual(["agentModel:a"]);
    expect(announcementPass(held.announced, [item("agentModel", "a")], ALL_READY, unread).announce).toEqual([]);
  });

  it("keeps at most the bound of keys", () => {
    const rows = Array.from({ length: MAX_ANNOUNCED_KEYS + 5 }, (_, index) => item("contactRequest", `${index}`));
    expect(announcementPass(baselined(), rows, ALL_READY, unread).announced.keys.size).toBe(MAX_ANNOUNCED_KEYS);
  });
});

describe("parseAnnounced", () => {
  it("reads back what it stored", () => {
    const stored = baselined(["conflict:a", "authority:kit"]);
    const read = parseAnnounced(serializeAnnounced(stored));
    expect([...read.keys]).toEqual([...stored.keys]);
    expect([...read.sources]).toEqual([...stored.sources]);
  });

  it("reads malformed, unknown, or other versions as nothing recorded", () => {
    for (const raw of [
      null,
      "{",
      "[]",
      JSON.stringify({ version: 2, keys: [], sources: [] }),
      JSON.stringify({ version: 1, keys: [3], sources: [] }),
      JSON.stringify({ version: 1, keys: [], sources: ["message"] }),
      JSON.stringify({ version: 1, keys: Array.from({ length: MAX_ANNOUNCED_KEYS + 1 }, (_, i) => `a:${i}`), sources: [] }),
    ]) {
      expect(parseAnnounced(raw)).toBe(NOTHING_ANNOUNCED);
    }
  });
});
