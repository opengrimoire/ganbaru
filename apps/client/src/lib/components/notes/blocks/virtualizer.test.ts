import { describe, expect, it } from "vitest";
import { NotesHeightIndex } from "$lib/notes/editor/height-index";
import { notesFocusedBlockEstimatedOffset } from "./virtualizer.svelte";

const index = (items: { id: string; estimatedHeight: number }[], measured = new Map<string, number>()) =>
  new NotesHeightIndex(items, measured);

describe("Notes block virtual focus recovery", () => {
  it("does not estimate a scroll jump for pointer focus during a render update", () => {
    const heights = index([{ id: "first", estimatedHeight: 36 }, { id: "target", estimatedHeight: 48 }]);
    expect(notesFocusedBlockEstimatedOffset(heights, "target", false, true)).toBeNull();
    expect(notesFocusedBlockEstimatedOffset(heights, "target", false)).toBe(36);
  });

  it("uses measured predecessors before retained-height estimates", () => {
    const items = [
      { id: "first", estimatedHeight: 36 },
      { id: "second", estimatedHeight: 48 },
      { id: "target", estimatedHeight: 36 },
    ];
    expect(notesFocusedBlockEstimatedOffset(index(items, new Map([["first", 52]])), "target", false)).toBe(100);
    expect(notesFocusedBlockEstimatedOffset(index(items), "missing", false)).toBeNull();
  });

  it("leaves scrolling to the visible editor for a rendered focus target", () => {
    const heights = index([{ id: "first", estimatedHeight: 36 }, { id: "target", estimatedHeight: 48 }]);
    expect(notesFocusedBlockEstimatedOffset(heights, "target", true)).toBeNull();
    expect(notesFocusedBlockEstimatedOffset(heights, "target", false)).toBe(36);
  });
});
