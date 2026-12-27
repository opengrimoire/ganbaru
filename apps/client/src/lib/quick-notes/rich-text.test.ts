// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import {
  applyQuickNoteBeforeInput,
  clearQuickNoteFormatting,
  normalizeQuickNoteRuns,
  pasteQuickNoteRuns,
  quickNoteHeadingAt,
  quickNoteHeadingForSelection,
  quickNotePlainText,
  quickNoteRunsFromHtml,
  reconcileQuickNotePlainText,
  setQuickNoteHeading,
  toggleQuickNoteFormatting,
} from "./rich-text";

const plain = (content: string) => ({ content, bold: false, italic: false, underline: false });

describe("Quick note rich text", () => {
  it("merges adjacent formatting and removes empty runs", () => {
    expect(normalizeQuickNoteRuns([plain("a"), plain(""), plain("b")])).toEqual([plain("ab")]);
  });

  it("splits and merges runs when formatting a selection", () => {
    expect(toggleQuickNoteFormatting([plain("hello")], { start: 1, end: 4 }, "bold")).toEqual([
      plain("h"),
      { ...plain("ell"), bold: true },
      plain("o"),
    ]);
  });

  it("applies controlled text insertion and Unicode deletion", () => {
    const inserted = applyQuickNoteBeforeInput([plain("ac")], { start: 1, end: 1 }, "insertText", "b", {
      bold: true,
      italic: false,
      underline: false,
    });
    expect(inserted && quickNotePlainText(inserted.runs)).toBe("abc");
    const deleted = applyQuickNoteBeforeInput([plain("a😀b")], { start: 3, end: 3 }, "deleteContentBackward", null, {
      bold: false,
      italic: false,
      underline: false,
    });
    expect(deleted && quickNotePlainText(deleted.runs)).toBe("ab");
  });

  it("inserts visible trailing lines and handles word deletion", () => {
    const newline = applyQuickNoteBeforeInput([plain("hello")], { start: 5, end: 5 }, "insertParagraph", null, {
      bold: false,
      italic: false,
      underline: false,
    });
    expect(newline && quickNotePlainText(newline.runs)).toBe("hello\n");
    expect(newline?.selection).toEqual({ start: 6, end: 6 });

    const deleted = applyQuickNoteBeforeInput([plain("one two")], { start: 7, end: 7 }, "deleteWordBackward", null, {
      bold: false,
      italic: false,
      underline: false,
    });
    expect(deleted && quickNotePlainText(deleted.runs)).toBe("one ");
    expect(deleted?.selection).toEqual({ start: 4, end: 4 });
  });

  it("accepts browser replacement and drag insertion input types", () => {
    const replacement = applyQuickNoteBeforeInput([plain("teh")], { start: 0, end: 3 }, "insertReplacementText", "the", {
      bold: false,
      italic: false,
      underline: false,
    });
    expect(replacement && quickNotePlainText(replacement.runs)).toBe("the");
    const dropped = applyQuickNoteBeforeInput([plain("ac")], { start: 1, end: 1 }, "insertFromDrop", "b", {
      bold: false,
      italic: false,
      underline: false,
    });
    expect(dropped && quickNotePlainText(dropped.runs)).toBe("abc");
  });

  it("sanitizes pasted HTML to supported formatting", () => {
    const runs = quickNoteRunsFromHtml("<p><strong>Bold</strong> <a href='https://example.com'><u>link</u></a><script>bad()</script></p>");
    expect(quickNotePlainText(runs)).toBe("Bold link");
    expect(runs.some((run) => run.bold)).toBe(true);
    expect(runs.some((run) => run.underline)).toBe(true);
    expect(quickNotePlainText(runs)).not.toContain("bad");
  });

  it("drops the invisible filler of empty lines from pasted HTML and keeps the lines", () => {
    const runs = quickNoteRunsFromHtml("<div>one</div><div><span>\u200b</span></div><div>t\u200bwo</div>");
    expect(quickNotePlainText(runs)).toBe("one\n\ntwo");
  });
});

const NONE = { bold: false, italic: false, underline: false } as const;
const heading = (content: string, level: 1 | 2) => ({ ...plain(content), heading: level });

describe("Quick note headings", () => {
  it("gives every piece of a line the heading of its first character", () => {
    expect(normalizeQuickNoteRuns([heading("Ti", 1), plain("tle\nbody")])).toEqual([
      heading("Title\n", 1),
      plain("body"),
    ]);
    expect(normalizeQuickNoteRuns([plain("a"), heading("b\nc", 2)])).toEqual([plain("ab\n"), heading("c", 2)]);
  });

  it("keeps an empty line's heading on its line break", () => {
    const runs = normalizeQuickNoteRuns([plain("a\n"), heading("\n", 1), plain("b")]);
    expect(runs).toEqual([plain("a\n"), heading("\n", 1), plain("b")]);
    expect(quickNoteHeadingAt(runs, 2)).toBe(1);
    expect(quickNoteHeadingAt(runs, 3)).toBe(0);
  });

  it("sets the heading of every line a selection touches, and of the caret's line", () => {
    const runs = [plain("one\ntwo\nthree")];
    expect(setQuickNoteHeading(runs, { start: 2, end: 5 }, 1)).toEqual([heading("one\ntwo\n", 1), plain("three")]);
    expect(setQuickNoteHeading(runs, { start: 10, end: 10 }, 2)).toEqual([plain("one\ntwo\n"), heading("three", 2)]);
    expect(setQuickNoteHeading([heading("one\n", 1), plain("two")], { start: 1, end: 1 }, 0)).toEqual([plain("one\ntwo")]);
  });

  it("reports a shared heading or none when the selected lines differ", () => {
    const runs = [heading("one\n", 1), heading("two\n", 1), plain("three")];
    expect(quickNoteHeadingForSelection(runs, { start: 0, end: 6 })).toBe(1);
    expect(quickNoteHeadingForSelection(runs, { start: 0, end: 10 })).toBeNull();
    expect(quickNoteHeadingForSelection(runs, { start: 9, end: 9 })).toBe(0);
  });

  it("clears inline formatting in the selection and headings on its lines", () => {
    const runs = [heading("Title\n", 1), { ...plain("bold"), bold: true, italic: true }];
    expect(clearQuickNoteFormatting(runs, { start: 2, end: 8 })).toEqual([plain("Title\nbo"), { ...plain("ld"), bold: true, italic: true }]);
    expect(clearQuickNoteFormatting(runs, { start: 1, end: 1 })).toEqual([plain("Title\n"), { ...plain("bold"), bold: true, italic: true }]);
  });

  it("types into a heading line without changing its heading, including at its start", () => {
    const runs = [heading("itle", 1)];
    const typed = applyQuickNoteBeforeInput(runs, { start: 0, end: 0 }, "insertText", "T", NONE);
    expect(typed?.runs).toEqual([heading("Title", 1)]);
  });

  it("starts body text after a line break at the end of a heading, and splits a heading into two", () => {
    const atEnd = applyQuickNoteBeforeInput([heading("Title\n", 1), plain("body")], { start: 5, end: 5 }, "insertParagraph", null, NONE);
    expect(atEnd?.runs).toEqual([heading("Title\n", 1), plain("\nbody")]);
    const lastLine = applyQuickNoteBeforeInput([heading("Title", 1)], { start: 5, end: 5 }, "insertParagraph", null, NONE);
    expect(lastLine?.runs).toEqual([heading("Title\n", 1)]);
    expect(lastLine && quickNoteHeadingAt(lastLine.runs, 6)).toBe(0);
    const split = applyQuickNoteBeforeInput([heading("Title", 2)], { start: 2, end: 2 }, "insertParagraph", null, NONE);
    expect(split?.runs).toEqual([heading("Ti\ntle", 2)]);
  });

  it("gives the first character typed on an empty last line a heading chosen before it", () => {
    const typed = applyQuickNoteBeforeInput([plain("a\n")], { start: 2, end: 2 }, "insertText", "B", NONE, 1);
    expect(typed?.runs).toEqual([plain("a\n"), heading("B", 1)]);
  });

  it("keeps the heading of a line edited through the browser's own input", () => {
    expect(reconcileQuickNotePlainText([heading("ac", 1)], "abc")).toEqual([heading("abc", 1)]);
  });

  it("pastes headings and joins the first pasted line to the line it lands on", () => {
    const pasted = quickNoteRunsFromHtml("<h1>Big</h1><h2>Small</h2><h3>Plain</h3><p>Body</p>");
    expect(pasted).toEqual([heading("Big\n", 1), heading("Small\n", 2), plain("Plain\nBody")]);
    expect(pasteQuickNoteRuns([plain("x")], { start: 1, end: 1 }, pasted)).toEqual([
      plain("xBig\n"),
      heading("Small\n", 2),
      plain("Plain\nBody"),
    ]);
    expect(pasteQuickNoteRuns([plain("x\n")], { start: 2, end: 2 }, pasted)).toEqual([plain("x\n"), ...pasted]);
  });
});
