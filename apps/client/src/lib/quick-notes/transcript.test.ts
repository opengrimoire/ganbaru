import { describe, expect, it } from "vitest";
import type { DictationWord } from "$lib/dictation/types";
import { quickNotePlainText } from "./rich-text";
import { appendTranscript, transcriptText, withTranscriptItems } from "./transcript";
import { EMPTY_QUICK_NOTE_FORMATTING, QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS, type QuickNoteTextRun } from "./types";

function word(text: string, start: number, join = false): DictationWord {
  return { text, join, start, end: start + 0.3 };
}

function ids(): () => string {
  let next = 0;
  return () => `new-${++next}`;
}

describe("transcriptText", () => {
  it("joins words with spaces, except the parts of one word", () => {
    expect(transcriptText([word("Buy", 0), word("bread", 0.4), word("-making", 0.8, true), word("flour.", 1.2)]))
      .toBe("Buy bread-making flour.");
  });

  it("starts a paragraph at a long silence after a sentence only", () => {
    expect(transcriptText([word("First", 0), word("thing.", 3), word("Second", 5.5), word("thing.", 6)]))
      .toBe("First thing.\nSecond thing.");
  });

  it("starts no paragraph for a silence before the first word", () => {
    expect(transcriptText([word("Hello", 4)])).toBe("Hello");
    expect(transcriptText([])).toBe("");
  });
});

describe("appendTranscript", () => {
  it("adds the text on its own line and keeps the formatting before it", () => {
    const runs: QuickNoteTextRun[] = [{ content: "Plan", ...EMPTY_QUICK_NOTE_FORMATTING, heading: 1 }];
    const next = appendTranscript(runs, "Call Ana.");
    expect(quickNotePlainText(next)).toBe("Plan\nCall Ana.");
    expect(next.find((run) => run.content.includes("Plan"))?.heading).toBe(1);
    expect(next.find((run) => run.content.includes("Call"))?.heading ?? 0).toBe(0);
  });

  it("adds no empty line to an empty note or after a line break", () => {
    expect(quickNotePlainText(appendTranscript([], "Hi."))).toBe("Hi.");
    expect(quickNotePlainText(appendTranscript([{ content: "A\n", ...EMPTY_QUICK_NOTE_FORMATTING }], "Hi."))).toBe("A\nHi.");
  });
});

describe("withTranscriptItems", () => {
  it("adds paragraphs after the unchecked items in place of empty ones", () => {
    const items = [
      { id: "a", text: "Milk", checked: false },
      { id: "b", text: "", checked: false },
      { id: "c", text: "Eggs", checked: true },
    ];
    expect(withTranscriptItems(items, "Bread.\nRice.", ids())).toEqual([
      items[0],
      { id: "new-1", text: "Bread.", checked: false },
      { id: "new-2", text: "Rice.", checked: false },
      items[2],
    ]);
  });

  it("cuts a paragraph too long for one item between words", () => {
    const texts = withTranscriptItems([], "word ".repeat(700).trim(), ids()).map((item) => item.text);
    expect(texts).toHaveLength(2);
    expect(texts.every((text) => text.length <= QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS)).toBe(true);
    expect(texts.join(" ")).toBe("word ".repeat(700).trim());
  });
});
