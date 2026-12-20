import { describe, expect, it } from "vitest";
import { createWorkspaceTab, kindLocation, type WorkspaceTab, type WorkspaceTabGroup } from "./model";
import { tabStripItems, tabStripLabelKey, withVisitingTab } from "./strip-items";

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
