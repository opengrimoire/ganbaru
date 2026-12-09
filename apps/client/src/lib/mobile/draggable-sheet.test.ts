import { describe, expect, it } from "vitest";
import { DRAGGABLE_SHEET_PEEK_RATIO, draggableSheetHeights } from "./draggable-sheet.svelte";

describe("draggableSheetHeights", () => {
  it("peeks at part of the area when the content is taller than the area", () => {
    expect(draggableSheetHeights(800, 1200)).toEqual({ full: 800, peek: 800 * DRAGGABLE_SHEET_PEEK_RATIO, dip: 0 });
  });

  it("fits short content exactly and lets the peek match it", () => {
    expect(draggableSheetHeights(800, 300)).toEqual({ full: 300, peek: 300, dip: 0 });
  });

  it("caps the peek at the content height between the peek and full heights", () => {
    expect(draggableSheetHeights(800, 600)).toEqual({ full: 600, peek: 480, dip: 0 });
  });

  it("peeks at the share of the area a sheet asks for", () => {
    expect(draggableSheetHeights(900, 900, 1 / 3)).toEqual({ full: 900, peek: 300, dip: 0 });
  });
});
