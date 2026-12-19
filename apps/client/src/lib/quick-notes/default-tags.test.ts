import { describe, expect, it } from "vitest";
import { QUICK_NOTE_BACKGROUNDS } from "./types";
import { QUICK_NOTE_DEFAULT_TAGS } from "./default-tags";

describe("default quick note tags", () => {
  it("are Ideas, Quotes, and Journal with Journal's mind background, each in its own valid palette slot", () => {
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.key)).toEqual(["ideas", "quotes", "journal"]);
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.color)).toEqual([8, 26, 23]);
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.background)).toEqual([null, null, "mind"]);
    expect(QUICK_NOTE_BACKGROUNDS).toContain("mind");
  });
});
