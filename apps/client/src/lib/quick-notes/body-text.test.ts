import { describe, expect, it } from "vitest";
import { quickNoteBodyLoaded, quickNoteHasBodyText, quickNotesBodyText } from "./body-text";
import type { QuickNoteChecklistItem, QuickNoteTextRun } from "./types";

function run(content: string): QuickNoteTextRun {
  return { content, bold: false, italic: false, underline: false };
}

function item(text: string, checked = false): QuickNoteChecklistItem {
  return { id: text, text, checked };
}

describe("Quick note body text", () => {
  it("joins the text runs and puts the checklist below them", () => {
    expect(quickNotesBodyText([{ runs: [run("Buy "), run("today\n")], checklist: [item("Milk"), item("Bread", true)] }]))
      .toBe("Buy today\nMilk\nBread");
  });

  it("separates notes with a blank line and leaves out the ones without text", () => {
    expect(quickNotesBodyText([
      { runs: [run("First")], checklist: [] },
      { runs: [run("  \n")], checklist: [item(" ")] },
      { runs: [], checklist: [item("Second")] },
    ])).toBe("First\n\nSecond");
  });

  it("keeps the indentation of the first line", () => {
    expect(quickNotesBodyText([{ runs: [run("  indented")], checklist: [] }])).toBe("  indented");
  });

  it("finds text in the body or in a checklist the preview does not list", () => {
    expect(quickNoteHasBodyText({ runs: [run(" ")], checklistSize: 0 })).toBe(false);
    expect(quickNoteHasBodyText({ runs: [], checklistSize: 2 })).toBe(true);
    expect(quickNoteHasBodyText({ runs: [run("a")], checklistSize: 0 })).toBe(true);
  });

  it("needs a read for a shortened preview or a partly listed checklist", () => {
    expect(quickNoteBodyLoaded({ previewTruncated: false, checklist: [item("a")], checklistSize: 1 })).toBe(true);
    expect(quickNoteBodyLoaded({ previewTruncated: true, checklist: [], checklistSize: 0 })).toBe(false);
    expect(quickNoteBodyLoaded({ previewTruncated: false, checklist: [], checklistSize: 1 })).toBe(false);
  });
});
