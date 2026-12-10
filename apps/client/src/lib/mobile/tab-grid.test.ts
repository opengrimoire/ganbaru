import { describe, expect, it } from "vitest";
import {
  tabGridCards,
  tabGridDropTarget,
  tabGridGroupCardId,
  tabGridPlacement,
  type TabGridRect,
  type TabGridTab,
} from "./tab-grid";
import type { WorkspaceTabGroup } from "$lib/workspace-tabs/model";

const work: WorkspaceTabGroup = { id: "work", title: "Work", color: 3 };
const home: WorkspaceTabGroup = { id: "home", title: "", color: 8 };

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
    const cards = tabGridCards(tabs, [work, home]);
    expect(cards.map((card) => card.id)).toEqual(["pin", "a", tabGridGroupCardId("work"), "b", tabGridGroupCardId("home")]);
    const group = cards[2];
    expect(group.type === "group" ? group.tabs.map((member) => member.id) : []).toEqual(["w1", "w2"]);
  });

  it("draws a tab whose group is unknown as a tab", () => {
    expect(tabGridCards([tab("x", { groupId: "gone" })], []).map((card) => card.type)).toEqual(["tab"]);
  });
});

describe("tab grid drop targets", () => {
  const grid = rects(["pin", "a", "g", "b"]);

  it("lands before or after the card under the pointer by its half", () => {
    expect(tabGridDropTarget(grid, "pin", 120, 10)).toEqual({ targetId: "a", placement: "before" });
    expect(tabGridDropTarget(grid, "pin", 200, 140)).toEqual({ targetId: "b", placement: "after" });
  });

  it("uses the nearest card in the pointer's row over a gap", () => {
    expect(tabGridDropTarget(grid, "a", 105, 140)).toEqual({ targetId: "g", placement: "after" });
  });

  it("uses the nearest card past the last row", () => {
    expect(tabGridDropTarget(grid, "pin", 200, 400)).toEqual({ targetId: "b", placement: "after" });
  });

  it("ignores the dragged card and an empty grid", () => {
    expect(tabGridDropTarget(grid, "a", 150, 10)).toBeNull();
    expect(tabGridDropTarget([], "a", 0, 0)).toBeNull();
  });
});

describe("tab grid placement", () => {
  const cards = tabGridCards(tabs, [work, home]);
  const workCard = tabGridGroupCardId("work");

  it("keeps a tab dropped beside a group card outside the group", () => {
    expect(tabGridPlacement(cards, "b", { targetId: workCard, placement: "before" })).toEqual({
      ids: ["b"],
      place: { anchorIds: ["w1", "w2"], placement: "before", pinned: false, groupId: null },
    });
  });

  it("pins a tab dropped beside a pinned tab", () => {
    expect(tabGridPlacement(cards, "a", { targetId: "pin", placement: "after" })?.place).toEqual({
      anchorIds: ["pin"],
      placement: "after",
      pinned: true,
      groupId: null,
    });
  });

  it("moves a group card's tabs together and keeps them grouped", () => {
    expect(tabGridPlacement(cards, workCard, { targetId: "b", placement: "after" })).toEqual({
      ids: ["w1", "w2"],
      place: { anchorIds: ["b"], placement: "after", pinned: false, groupId: "work" },
    });
  });

  it("reorders within an open group by the target tab's group", () => {
    const groupCards = tabGridCards(tabs.filter((entry) => entry.groupId === "work"), []);
    expect(tabGridPlacement(groupCards, "w2", { targetId: "w1", placement: "before" })?.place).toEqual({
      anchorIds: ["w1"],
      placement: "before",
      pinned: false,
      groupId: "work",
    });
  });

  it("does nothing for unknown cards or a card dropped on itself", () => {
    expect(tabGridPlacement(cards, "missing", { targetId: "a", placement: "after" })).toBeNull();
    expect(tabGridPlacement(cards, "a", { targetId: "a", placement: "after" })).toBeNull();
  });
});
