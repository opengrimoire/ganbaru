import { describe, expect, it } from "vitest";
import {
  EMPTY_READ_SEQUENCE,
  EMPTY_SEEN_STATE,
  applyRead,
  MAX_STORED_SEEN,
  markSeen,
  openInbox,
  parseSeen,
  resetReads,
  serializeSeen,
  startRead,
  unseenCount,
} from "./inbox-reads";

describe("read sequence", () => {
  it("applies reads in order and drops an older read that finishes after a newer one", () => {
    const first = startRead(EMPTY_READ_SEQUENCE);
    const second = startRead(first.sequence);
    const newer = applyRead(second.sequence, second.number);
    expect(newer.applied).toBe(true);
    const older = applyRead(newer.sequence, first.number);
    expect(older.applied).toBe(false);
    expect(older.sequence).toBe(newer.sequence);
  });

  it("drops a read that finishes twice", () => {
    const read = startRead(EMPTY_READ_SEQUENCE);
    const once = applyRead(read.sequence, read.number);
    expect(applyRead(once.sequence, read.number).applied).toBe(false);
  });

  it("makes every running read stale on reset while later reads still apply", () => {
    const running = startRead(EMPTY_READ_SEQUENCE);
    const reset = resetReads(running.sequence);
    expect(applyRead(reset, running.number).applied).toBe(false);
    const fresh = startRead(reset);
    expect(applyRead(fresh.sequence, fresh.number).applied).toBe(true);
  });
});

describe("seen state", () => {
  it("counts only keys the person has not seen", () => {
    const seen = markSeen(EMPTY_SEEN_STATE, ["a"]);
    expect(unseenCount(seen, ["a", "b"])).toBe(1);
    expect(unseenCount(EMPTY_SEEN_STATE, [])).toBe(0);
  });

  it("marks keys new on first sight and keeps the state when nothing is new", () => {
    const seen = markSeen(EMPTY_SEEN_STATE, ["a", "b"]);
    expect([...seen.unread]).toEqual(["a", "b"]);
    expect(markSeen(seen, ["a"])).toBe(seen);
  });

  it("clears the previous visit's unread marks when the inbox opens", () => {
    const visited = markSeen(EMPTY_SEEN_STATE, ["a"]);
    const reopened = openInbox(visited, ["a", "c"]);
    expect([...reopened.unread]).toEqual(["c"]);
    expect([...reopened.seen].sort()).toEqual(["a", "c"]);
    expect(openInbox(visited, null).unread.size).toBe(0);
  });
});

describe("stored seen keys", () => {
  it("keeps only the keys still waiting and reads them back without unread marks", () => {
    const state = markSeen(EMPTY_SEEN_STATE, ["invitation:a", "transfer:b", "code:gone"]);
    const restored = parseSeen(serializeSeen(state, ["invitation:a", "transfer:b", "invitation:new"]));
    expect([...restored.seen]).toEqual(["invitation:a", "transfer:b"]);
    expect(restored.unread.size).toBe(0);
    expect(unseenCount(restored, ["invitation:a", "invitation:new"])).toBe(1);
  });

  it.each([
    ["nothing stored", null],
    ["text that is not JSON", "{"],
    ["an array", "[]"],
    ["another version", JSON.stringify({ version: 2, keys: ["a"] })],
    ["keys that are not a list", JSON.stringify({ version: 1, keys: "a" })],
    ["a key that is not text", JSON.stringify({ version: 1, keys: [3] })],
    ["an empty key", JSON.stringify({ version: 1, keys: [""] })],
    ["an overlong key", JSON.stringify({ version: 1, keys: ["k".repeat(97)] })],
    ["too many keys", JSON.stringify({ version: 1, keys: Array.from({ length: MAX_STORED_SEEN + 1 }, (_, index) => `k${index}`) })],
  ])("reads %s as nothing seen", (_label, raw) => {
    expect(parseSeen(raw).seen.size).toBe(0);
  });
});
