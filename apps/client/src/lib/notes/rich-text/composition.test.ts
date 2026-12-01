import { describe, expect, it } from "vitest";
import {
  createNotesCompositions,
  shouldDeferNotesCompositionInput,
  shouldLetNativeCompositionHandleKeydown,
} from "./composition";

describe("open input compositions", () => {
  it("reports a block as composing until every editor of it ended", () => {
    const compositions = createNotesCompositions();
    const first = {};
    const second = {};
    compositions.begin(first, "a");
    compositions.begin(second, "a");
    compositions.end(first);
    expect(compositions.isComposing("a")).toBe(true);
    expect(compositions.isComposing("b")).toBe(false);
    compositions.end(second);
    expect(compositions.isComposing("a")).toBe(false);
  });

  it("moves an editor's composition when it starts one in another block and ignores an end without one", () => {
    const compositions = createNotesCompositions();
    const editor = {};
    compositions.end(editor);
    compositions.begin(editor, "a");
    compositions.begin(editor, "b");
    expect(compositions.isComposing("a")).toBe(false);
    expect(compositions.isComposing("b")).toBe(true);
  });
});

describe("notes IME composition planning", () => {
  it("defers input while a composition session is active", () => {
    expect(shouldDeferNotesCompositionInput({
      active: true,
      eventIsComposing: false,
    })).toBe(true);
    expect(shouldDeferNotesCompositionInput({
      active: false,
      eventIsComposing: true,
    })).toBe(true);
  });

  it("allows input after composition has committed", () => {
    expect(shouldDeferNotesCompositionInput({
      active: false,
      eventIsComposing: false,
    })).toBe(false);
  });

  it("lets native IME key handling own slash, enter, tab, and process keys", () => {
    for (const key of ["/", "Enter", "Tab", "Process"]) {
      expect(shouldLetNativeCompositionHandleKeydown({
        active: key !== "Process",
        eventIsComposing: key === "Process",
        key,
      })).toBe(true);
    }
  });

  it("keeps normal rich editor key handling outside composition", () => {
    expect(shouldLetNativeCompositionHandleKeydown({
      active: false,
      eventIsComposing: false,
      key: "/",
    })).toBe(false);
  });
});
