import { describe, expect, it } from "vitest";
import { createWorkspaceTab, kindLocation, type WorkspaceTab, type WorkspaceTabGroup } from "./model";
import { tabStripItems, tabStripLabelKey, withVisitingGroup, withVisitingTab } from "./strip-items";

function tab(id: string, groupId: string | null = null): WorkspaceTab {
  return { ...createWorkspaceTab(id, kindLocation("notes")), groupId };
}

const group: WorkspaceTabGroup = { id: "g", title: "Work", color: 17, collapsed: false };
const tabs = [tab("a"), tab("g1", "g"), tab("g2", "g"), tab("b")];

describe("tab strip items", () => {
  it("puts a group's label once, before its first tab", () => {
    const items = tabStripItems(tabs, [group]);
    expect(items.map((item) => item.key)).toEqual(["a", tabStripLabelKey("g"), "g1", "g2", "b"]);
    expect(items[1]).toMatchObject({ kind: "label", count: 2 });
  });

  it("shows only the label of a collapsed group", () => {
    const items = tabStripItems(tabs, [{ ...group, collapsed: true }]);
    expect(items.map((item) => item.key)).toEqual(["a", tabStripLabelKey("g"), "b"]);
    expect(items[1]).toMatchObject({ kind: "label", count: 2 });
  });

  it("shows a tab whose group is unknown without a label", () => {
    expect(tabStripItems([tab("a", "missing")], [group]).map((item) => item.key)).toEqual(["a"]);
  });
});

describe("a group visiting from another window", () => {
  const visitor = { group: { ...group, id: "v" }, tabCount: 3 };
  const keys = (anchorIds: string[], placement: "before" | "after"): string[] =>
    withVisitingGroup(tabs, [group], visitor, { anchorIds, placement, pinned: false, groupId: "v" }).map((item) => item.key);

  it("is drawn as one collapsed label at its place, beside whole groups", () => {
    expect(keys(["g1", "g2"], "before")).toEqual(["a", tabStripLabelKey("v"), tabStripLabelKey("g"), "g1", "g2", "b"]);
    expect(keys(["g1", "g2"], "after")).toEqual(["a", tabStripLabelKey("g"), "g1", "g2", tabStripLabelKey("v"), "b"]);
    const [label] = withVisitingGroup([], [], visitor, { anchorIds: [], placement: "after", pinned: false, groupId: "v" });
    expect(label).toMatchObject({ kind: "label", count: 3, group: { id: "v", collapsed: true } });
  });

  it("is drawn at the end without a place here", () => {
    expect(keys(["gone"], "before").at(-1)).toBe(tabStripLabelKey("v"));
  });
});

describe("a tab visiting from another window", () => {
  it("is drawn at its place with the pinning and group it would take", () => {
    const drawn = withVisitingTab(tabs, tab("v"), { anchorIds: ["g1", "g2"], placement: "after", pinned: false, groupId: "g" });
    expect(drawn.map((entry) => entry.id)).toEqual(["a", "g1", "g2", "v", "b"]);
    expect(drawn[3].groupId).toBe("g");
  });

  it("is drawn at the end, in no group, without a place here", () => {
    expect(withVisitingTab(tabs, tab("v", "other"), null).at(-1)).toMatchObject({ id: "v", groupId: null });
    expect(withVisitingTab(tabs, tab("v"), { anchorIds: ["gone"], placement: "before", pinned: false, groupId: null }).at(-1)?.id).toBe("v");
  });
});
