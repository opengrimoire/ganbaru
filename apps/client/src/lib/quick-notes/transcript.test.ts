import { describe, expect, it } from "vitest";
import type { DictationWord } from "$lib/dictation/types";
import { transcriptParts, transcriptText, transcriptWordAt } from "./transcript";

function word(text: string, start: number, join = false): DictationWord {
  return { text, join, start, end: start + 0.3 };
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

describe("transcriptParts", () => {
  it("keeps one part for each word, so a part and its times share an index", () => {
    expect(transcriptParts([word("你", 0), word("好。", 0.3, true), word("Hi", 4)])).toEqual([
      { before: "", text: "你" },
      { before: "", text: "好。" },
      { before: " ", text: "Hi" },
    ]);
  });
});

describe("transcriptWordAt", () => {
  const words = [word("One", 1), word("two", 2), word("three", 5)];

  it("finds the word being said and keeps it through a silence", () => {
    expect([1, 1.9, 2, 4.9, 5, 60].map((seconds) => transcriptWordAt(words, seconds))).toEqual([0, 0, 1, 1, 2, 2]);
  });

  it("finds no word before the first one", () => {
    expect(transcriptWordAt(words, 0.9)).toBe(-1);
    expect(transcriptWordAt([], 3)).toBe(-1);
  });
});
