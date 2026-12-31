import { describe, expect, it } from "vitest";
import {
  createQuickNoteHistory,
  recordQuickNoteHistory,
  type QuickNoteHistorySnapshot,
} from "$lib/quick-notes/history";
import { continuesDictation, editAsDictation } from "./editing-run";

const formatting = { bold: false, italic: false, underline: false };

function snapshot(text: string, start = text.length, end = start): QuickNoteHistorySnapshot {
  return {
    runs: text ? [{ content: text, ...formatting }] : [],
    selection: { start, end },
    typingFormatting: formatting,
  };
}

describe("dictated edits", () => {
  it("belong together only while an edit of their run happens", () => {
    expect(continuesDictation(10)).toBe(false);
    editAsDictation(5, () => {
      expect(continuesDictation(5)).toBe(true);
      expect(continuesDictation(4)).toBe(false);
    });
    expect(() => editAsDictation(5, () => { throw new Error("edit"); })).toThrow("edit");
    expect(continuesDictation(10)).toBe(false);
  });

  it("undo as one step in Quick notes, apart from the text typed before and after", () => {
    let state = createQuickNoteHistory();
    const dictate = (before: QuickNoteHistorySnapshot, after: QuickNoteHistorySnapshot, now: number) => {
      state = editAsDictation(60_000, () => recordQuickNoteHistory(state, before, after, "insert", now));
    };
    state = recordQuickNoteHistory(state, snapshot(""), snapshot("a"), "insert", 1_000);
    dictate(snapshot("a"), snapshot("a wet"), 60_000);
    // A correction first selects the words it replaces.
    dictate(snapshot("a wet", 4, 5), snapshot("a way"), 90_000);
    expect(state.undo).toHaveLength(2);
    expect(state.undo.at(-1)?.before).toEqual(snapshot("a"));
    expect(state.undo.at(-1)?.after).toEqual(snapshot("a way"));
    state = recordQuickNoteHistory(state, snapshot("a way"), snapshot("a way!"), "insert", 95_000);
    expect(state.undo).toHaveLength(3);
  });
});
