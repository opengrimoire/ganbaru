import { describe, expect, it } from "vitest";
import {
  tabGridAutoScrollStep,
  tabGridCanGroup,
  tabGridCards,
  tabGridDropPlan,
  tabGridDropTarget,
  tabGridGroupCardId,
  type TabGridRect,
  type TabGridTab,
} from "./tab-grid";
import type { WorkspaceTabGroup } from "$lib/workspace-tabs/model";

const work: WorkspaceTabGroup = { id: "work", title: "Work", color: 3, collapsed: false };
const home: WorkspaceTabGroup = { id: "home", title: "", color: 8, collapsed: false };

function tab(id: string, overrides: Partial<TabGridTab> = {}): TabGridTab {
  return { id, pinned: false, groupId: null, ...overrides };
}

const tabs = [
  tab("pin", { pinned: true }),
  tab("a"),
  tab("w1", { groupId: "work" }),
  tab("w2", { groupId: "work" }),
  tab("b"),
  tab("h1", { groupId: "home" }),
];
const cards = tabGridCards(tabs, [work, home]);
const workCard = tabGridGroupCardId("work");
const homeCard = tabGridGroupCardId("home");
const workMembers = tabGridCards(tabs.filter((entry) => entry.groupId === "work"), []);

/** Two columns of 100 by 120 cards with a 10 pixel gap. */
function rects(ids: readonly string[]): TabGridRect[] {
  return ids.map((id, index) => ({
    id,
    left: (index % 2) * 110,
    top: Math.floor(index / 2) * 130,
    width: 100,
    height: 120,
  }));
}

describe("tab grid cards", () => {
  it("draws each group once where its first tab sits", () => {
    expect(cards.map((card) => card.id)).toEqual(["pin", "a", workCard, "b", homeCard]);
    const group = cards[2];
    expect(group.type === "group" ? group.tabs.map((member) => member.id) : []).toEqual(["w1", "w2"]);
  });

  it("draws a tab whose group is unknown as a tab", () => {
    expect(tabGridCards([tab("x", { groupId: "gone" })], []).map((card) => card.type)).toEqual(["tab"]);
  });
});

describe("tab grid grouping", () => {
  it("groups a tab with another tab or a group card", () => {
    expect(tabGridCanGroup(cards, "a", "b")).toBe(true);
    expect(tabGridCanGroup(cards, "a", workCard)).toBe(true);
  });

  it("does not group onto a pinned tab", () => {
    expect(tabGridCanGroup(cards, "a", "pin")).toBe(false);
  });

  it("only moves a group card", () => {
    expect(tabGridCanGroup(cards, workCard, "a")).toBe(false);
    expect(tabGridCanGroup(cards, workCard, homeCard)).toBe(false);
  });

  it("does not group the tabs of an open group again", () => {
    expect(tabGridCanGroup(workMembers, "w1", "w2")).toBe(false);
  });

  it("does not group a card with itself or with an unknown card", () => {
    expect(tabGridCanGroup(cards, "a", "a")).toBe(false);
    expect(tabGridCanGroup(cards, "a", "missing")).toBe(false);
  });
});

describe("tab grid drop targets", () => {
  const grid = rects(["pin", "a", "g", "b"]);
  const any = () => true;
  const none = () => false;

  it("lands onto a card over its middle", () => {
    expect(tabGridDropTarget(grid, "pin", 160, 60, any)).toEqual({ targetId: "a", placement: "onto" });
    expect(tabGridDropTarget(grid, "pin", 135, 10, any)).toEqual({ targetId: "a", placement: "onto" });
  });

  it("lands beside a card over its sides", () => {
    expect(tabGridDropTarget(grid, "pin", 120, 10, any)).toEqual({ targetId: "a", placement: "before" });
    expect(tabGridDropTarget(grid, "pin", 200, 140, any)).toEqual({ targetId: "b", placement: "after" });
  });

  it("lands beside a card that refuses grouping, by its half", () => {
    expect(tabGridDropTarget(grid, "pin", 150, 60, none)).toEqual({ targetId: "a", placement: "before" });
    expect(tabGridDropTarget(grid, "pin", 170, 60, none)).toEqual({ targetId: "a", placement: "after" });
  });

  it("uses the nearest card in the row over a gap", () => {
    expect(tabGridDropTarget(grid, "a", 103, 140, any)).toEqual({ targetId: "g", placement: "after" });
  });

  it("lands beside the nearest card past the last row", () => {
    expect(tabGridDropTarget(grid, "pin", 160, 400, any)).toEqual({ targetId: "b", placement: "after" });
  });

  it("ignores the dragged card's own place and an empty grid", () => {
    expect(tabGridDropTarget(grid, "a", 150, 10, any)).toBeNull();
    expect(tabGridDropTarget([], "a", 0, 0, any)).toBeNull();
  });
});

describe("tab grid edge scrolling", () => {
  it("rests away from the edges", () => {
    expect(tabGridAutoScrollStep(300, 0, 600)).toBe(0);
  });

  it("scrolls toward an edge, faster closer to it", () => {
    expect(tabGridAutoScrollStep(50, 0, 600)).toBeLessThan(0);
    expect(tabGridAutoScrollStep(10, 0, 600)).toBeLessThan(tabGridAutoScrollStep(50, 0, 600));
    expect(tabGridAutoScrollStep(590, 0, 600)).toBeGreaterThan(tabGridAutoScrollStep(550, 0, 600));
  });

  it("keeps its fastest step past the edge", () => {
    expect(tabGridAutoScrollStep(700, 0, 600)).toBe(tabGridAutoScrollStep(600, 0, 600));
  });

  it("keeps a resting middle in a short grid and ignores an empty one", () => {
    expect(tabGridAutoScrollStep(30, 0, 60)).toBe(0);
    expect(tabGridAutoScrollStep(0, 0, 0)).toBe(0);
  });
});

describe("tab grid drop plans", () => {
  it("groups two tabs dropped onto each other", () => {
    expect(tabGridDropPlan(cards, "b", { targetId: "a", placement: "onto" })).toEqual({
      type: "group",
      tabId: "b",
      targetTabId: "a",
    });
  });

  it("joins the group of the card a tab is dropped onto", () => {
    expect(tabGridDropPlan(cards, "b", { targetId: workCard, placement: "onto" })).toEqual({
      type: "join",
      tabId: "b",
      groupId: "work",
    });
  });

  it("does nothing for a drop onto a card that refuses grouping", () => {
    expect(tabGridDropPlan(cards, "a", { targetId: "pin", placement: "onto" })).toBeNull();
    expect(tabGridDropPlan(cards, workCard, { targetId: homeCard, placement: "onto" })).toBeNull();
  });

  it("keeps a tab dropped beside a group card outside the group", () => {
    expect(tabGridDropPlan(cards, "b", { targetId: workCard, placement: "before" })).toEqual({
      type: "place",
      ids: ["b"],
      place: { anchorIds: ["w1", "w2"], placement: "before", pinned: false, groupId: null },
    });
  });

  it("pins a tab dropped beside a pinned tab", () => {
    expect(tabGridDropPlan(cards, "a", { targetId: "pin", placement: "after" })).toEqual({
      type: "place",
      ids: ["a"],
      place: { anchorIds: ["pin"], placement: "after", pinned: true, groupId: null },
    });
  });

  it("moves a group card's tabs together and keeps them grouped", () => {
    expect(tabGridDropPlan(cards, workCard, { targetId: "b", placement: "after" })).toEqual({
      type: "place",
      ids: ["w1", "w2"],
      place: { anchorIds: ["b"], placement: "after", pinned: false, groupId: "work" },
    });
  });

  it("reorders within an open group by the target tab's group", () => {
    expect(tabGridDropPlan(workMembers, "w2", { targetId: "w1", placement: "before" })).toEqual({
      type: "place",
      ids: ["w2"],
      place: { anchorIds: ["w1"], placement: "before", pinned: false, groupId: "work" },
    });
  });

  it("does nothing for unknown cards or a card dropped on itself", () => {
    expect(tabGridDropPlan(cards, "missing", { targetId: "a", placement: "after" })).toBeNull();
    expect(tabGridDropPlan(cards, "a", { targetId: "a", placement: "after" })).toBeNull();
  });
});
