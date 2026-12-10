import { describe, expect, it } from "vitest";
import { searchTabKeyAction, type SearchTabFieldState, type SearchTabKey } from "./keys";

function key(value: string, modifiers: Partial<Omit<SearchTabKey, "key">> = {}): SearchTabKey {
  return { key: value, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...modifiers };
}

function field(overrides: Partial<SearchTabFieldState> = {}): SearchTabFieldState {
  return { query: "", caretAtStart: true, caretAtEnd: true, scoped: false, highlightHasChildren: false, ...overrides };
}

describe("search tab keys", () => {
  it("picks a numbered result with a digit only while the field is empty", () => {
    expect(searchTabKeyAction(key("1"), field())).toEqual({ type: "pick", index: 0 });
    expect(searchTabKeyAction(key("9"), field())).toEqual({ type: "pick", index: 8 });
    expect(searchTabKeyAction(key("0"), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("2"), field({ query: "a" }))).toEqual({ type: "none" });
    // A leading space lets a search start with a digit.
    expect(searchTabKeyAction(key("2"), field({ query: " " }))).toEqual({ type: "none" });
  });

  it("leaves modified keys to app shortcuts and keys in a composition to the input method", () => {
    expect(searchTabKeyAction(key("3", { altKey: true }), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Enter", { isComposing: true }), field({ query: "ka" }))).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("3", { ctrlKey: true }), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("3", { shiftKey: true }), field())).toEqual({ type: "none" });
  });

  it("moves, picks, and closes", () => {
    expect(searchTabKeyAction(key("ArrowDown"), field())).toEqual({ type: "move", step: 1 });
    expect(searchTabKeyAction(key("ArrowUp"), field())).toEqual({ type: "move", step: -1 });
    expect(searchTabKeyAction(key("PageUp"), field())).toEqual({ type: "edge", edge: "first" });
    expect(searchTabKeyAction(key("PageDown"), field())).toEqual({ type: "edge", edge: "last" });
    expect(searchTabKeyAction(key("Enter"), field({ query: "x" }))).toEqual({ type: "pick", index: null });
    expect(searchTabKeyAction(key("Escape"), field({ query: "x" }))).toEqual({ type: "clear" });
    expect(searchTabKeyAction(key("Escape"), field())).toEqual({ type: "close" });
  });

  it("searches inside the highlighted place with Tab or ArrowRight at the end of the text", () => {
    const holds = field({ query: "res", highlightHasChildren: true });
    expect(searchTabKeyAction(key("Tab"), holds)).toEqual({ type: "scope-in" });
    expect(searchTabKeyAction(key("ArrowRight"), holds)).toEqual({ type: "scope-in" });
    expect(searchTabKeyAction(key("ArrowRight"), { ...holds, caretAtEnd: false })).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Tab"), field({ query: "res" }))).toEqual({ type: "hold" });
  });

  it("leaves a scope with Backspace at the start of the text or Shift and Tab", () => {
    expect(searchTabKeyAction(key("Backspace"), field({ scoped: true }))).toEqual({ type: "scope-out" });
    expect(searchTabKeyAction(key("Backspace"), field({ scoped: true, query: "a", caretAtStart: false })))
      .toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Backspace"), field())).toEqual({ type: "none" });
    expect(searchTabKeyAction(key("Tab", { shiftKey: true }), field({ scoped: true }))).toEqual({ type: "scope-out" });
    expect(searchTabKeyAction(key("Tab", { shiftKey: true }), field())).toEqual({ type: "hold" });
  });
});
