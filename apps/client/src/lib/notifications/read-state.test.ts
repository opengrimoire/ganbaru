import { describe, expect, it } from "vitest";
import { MAX_NOTIFICATION_KEY_LENGTH } from "./model";
import { MAX_READ_KEYS, markRead, parseRead, pruneRead, serializeRead } from "./read-state";

describe("read notifications", () => {
  it("adds keys and returns the same set when nothing is new", () => {
    const read = markRead(new Set(["note:1"]), ["note:2"]);
    expect([...read]).toEqual(["note:1", "note:2"]);
    expect(markRead(read, ["note:1", "note:2"])).toBe(read);
  });

  it("drops the oldest keys past the bound", () => {
    const full = new Set(Array.from({ length: MAX_READ_KEYS }, (_, index) => `note:${index}`));
    const read = markRead(full, ["note:new"]);
    expect(read.size).toBe(MAX_READ_KEYS);
    expect(read.has("note:0")).toBe(false);
    expect(read.has("note:new")).toBe(true);
  });

  it("forgets a notification that is gone, unless its source did not finish loading", () => {
    const read = new Set(["note:gone", "note:here", "message:gone"]);
    const kept = pruneRead(read, new Set(["note:here"]), new Set(["note"]));
    expect([...kept]).toEqual(["note:here", "message:gone"]);
    expect(pruneRead(kept, new Set(["note:here"]), new Set(["note"]))).toBe(kept);
  });

  it("forgets keys by their whole source name", () => {
    const read = new Set(["authority:contest:abc", "authority:late:4:notes_pages:x"]);
    expect(pruneRead(read, new Set(), new Set(["authority"])).size).toBe(0);
  });

  it("round-trips its stored form", () => {
    const read = new Set(["invitation:1", "message:2"]);
    expect([...parseRead(serializeRead(read))]).toEqual([...read]);
  });

  it.each([
    ["nothing stored", null],
    ["broken JSON", "{"],
    ["another shape", "[\"note:1\"]"],
    ["another version", JSON.stringify({ version: 2, keys: ["note:1"] })],
    ["a key that is not text", JSON.stringify({ version: 1, keys: ["note:1", 2] })],
    ["an empty key", JSON.stringify({ version: 1, keys: [""] })],
    ["an oversized key", JSON.stringify({ version: 1, keys: ["x".repeat(MAX_NOTIFICATION_KEY_LENGTH + 1)] })],
    ["too many keys", JSON.stringify({ version: 1, keys: Array.from({ length: MAX_READ_KEYS + 1 }, (_, index) => `note:${index}`) })],
  ])("reads %s as nothing read", (_label, raw) => {
    expect(parseRead(raw).size).toBe(0);
  });
});
