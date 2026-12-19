import { describe, expect, it } from "vitest";
import { searchTabKeyAction, type SearchTabFieldState, type SearchTabKey } from "./keys";

function key(value: string, modifiers: Partial<Omit<SearchTabKey, "key">> = {}): SearchTabKey {
  return { key: value, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...modifiers };
}

function field(overrides: Partial<SearchTabFieldState> = {}): SearchTabFieldState {
  return { query: "", caretAtEnd: true, completion: false, ...overrides };
}

describe("search tab keys", () => {
  it("types digits into the field instead of picking a row", () => {
    expect(searchTabKeyAction(key("1"), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("2"), field({ query: "a" }))).toEqual({ type: "none" });
  });

  it("leaves modified keys to app shortcuts and keys in a composition to the input method", () => {
    expect(searchTabKeyAction(key("Enter", { altKey: true }), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Enter", { isComposing: true }), field({ query: "ka" }))).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Tab", { ctrlKey: true }), field({ completion: true }))).toEqual({ type: "none" });
  });

  it("moves, picks, and closes", () => {
    expect(searchTabKeyAction(key("ArrowDown"), field())).toEqual({ type: "move", step: 1 });
    expect(searchTabKeyAction(key("ArrowUp"), field())).toEqual({ type: "move", step: -1 });
    expect(searchTabKeyAction(key("Enter"), field({ query: "x" }))).toEqual({ type: "pick" });
    expect(searchTabKeyAction(key("PageDown"), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Escape"), field({ query: "x" }))).toEqual({ type: "clear" });
    expect(searchTabKeyAction(key("Escape"), field())).toEqual({ type: "close" });
  });

  it("takes the inline completion with Tab, or ArrowRight at the end of the text", () => {
    const completing = field({ query: "pla", completion: true });
    expect(searchTabKeyAction(key("Tab"), completing)).toEqual({ type: "complete" });
    expect(searchTabKeyAction(key("ArrowRight"), completing)).toEqual({ type: "complete" });
    expect(searchTabKeyAction(key("ArrowRight"), { ...completing, caretAtEnd: false })).toEqual({ type: "none" });
  });

  it("keeps Tab in the field when there is nothing to complete", () => {
    expect(searchTabKeyAction(key("Tab"), field({ query: "pla" }))).toEqual({ type: "hold" });
    expect(searchTabKeyAction(key("Tab", { shiftKey: true }), field({ completion: true }))).toEqual({ type: "hold" });
    expect(searchTabKeyAction(key("ArrowRight"), field({ query: "pla" }))).toEqual({ type: "none" });
  });
});
