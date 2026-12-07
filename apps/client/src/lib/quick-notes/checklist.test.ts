import { describe, expect, it } from "vitest";
import {
  checklistFromText,
  checklistToText,
  mergeChecklist,
  partitionChecklist,
  sameChecklist,
} from "./checklist";
import type { QuickNoteChecklistItem } from "./types";

function item(id: string, text = id, checked = false): QuickNoteChecklistItem {
  return { id, text, checked };
}

function ids(items: readonly QuickNoteChecklistItem[]): string[] {
  return items.map((entry) => entry.id);
}

describe("mergeChecklist", () => {
  it("takes remote edits of items the local side left alone", () => {
    const base = [item("a", "milk"), item("b", "eggs")];
    const remote = [item("a", "oat milk", true), item("b", "eggs")];
    expect(mergeChecklist(base, base, remote)).toEqual(remote);
  });

  it("keeps a local check and a remote text edit of the same item", () => {
    expect(mergeChecklist([item("a", "milk")], [item("a", "milk", true)], [item("a", "oat milk")]))
      .toEqual([item("a", "oat milk", true)]);
  });

  it("prefers local text when both sides edited it", () => {
    expect(mergeChecklist([item("a", "milk")], [item("a", "whole milk")], [item("a", "oat milk")]))
      .toEqual([item("a", "whole milk")]);
  });

  it("keeps deletions from either side", () => {
    const base = [item("a"), item("b")];
    expect(mergeChecklist(base, [item("b", "b edited")], [item("a", "a edited")])).toEqual([]);
  });

  it("places local additions after their local predecessor", () => {
    const base = [item("a"), item("b")];
    const local = [item("new"), item("a"), item("after"), item("b")];
    const remote = [item("a"), item("remote"), item("b")];
    expect(ids(mergeChecklist(base, local, remote))).toEqual(["new", "a", "after", "remote", "b"]);
  });

  it("moves a locally moved item and keeps the remote order elsewhere", () => {
    const base = [item("a"), item("b"), item("c")];
    const local = [item("b"), item("c"), item("a")];
    const remote = [item("a"), item("b"), item("r"), item("c")];
    expect(ids(mergeChecklist(base, local, remote))).toEqual(["b", "r", "c", "a"]);
  });

  it("keeps an item deleted remotely deleted even when the local side moved it", () => {
    const base = [item("a"), item("b")];
    expect(ids(mergeChecklist(base, [item("b"), item("a")], [item("b")]))).toEqual(["b"]);
  });

  it("rebases in-flight edits on the items a save returned", () => {
    const sent = [item("a", "milk"), item("b", "eggs")];
    const local = [item("a", "milk", true), item("b", "eggs"), item("c", "bread")];
    const stored = [item("a", "milk"), item("b", "eggs"), item("d", "jam")];
    expect(mergeChecklist(sent, local, stored)).toEqual([
      item("a", "milk", true),
      item("b", "eggs"),
      item("c", "bread"),
      item("d", "jam"),
    ]);
  });
});

describe("checklist helpers", () => {
  it("compares items field by field and in order", () => {
    expect(sameChecklist([item("a")], [item("a")])).toBe(true);
    expect(sameChecklist([item("a")], [item("a", "a", true)])).toBe(false);
    expect(sameChecklist([item("a"), item("b")], [item("b"), item("a")])).toBe(false);
  });

  it("shows unchecked items before checked items and keeps list order in each", () => {
    const { unchecked, checked } = partitionChecklist([item("a", "a", true), item("b"), item("c", "c", true), item("d")]);
    expect(ids(unchecked)).toEqual(["b", "d"]);
    expect(ids(checked)).toEqual(["a", "c"]);
  });

  it("turns non-empty lines into items and items back into lines", () => {
    let next = 0;
    const items = checklistFromText("milk\n\n  eggs \n", () => `id${(next += 1)}`);
    expect(items).toEqual([item("id1", "milk"), item("id2", "eggs")]);
    expect(checklistToText([...items, item("blank", " ")])).toBe("milk\neggs");
  });
});
