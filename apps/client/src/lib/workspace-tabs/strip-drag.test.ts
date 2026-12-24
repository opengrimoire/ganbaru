import { describe, expect, it } from "vitest";
import {
  groupStripPlace,
  tabDragLeftBar,
  tabDragPassedTrack,
  tabStripPlace,
  tabStripRight,
  tabStripVisualLeft,
  type DraggedTabUnit,
  type TabStripSlot,
  type TabStripUnit,
} from "./strip-drag";

const WIDTH = 100;
const GAP = 2;

function slots(...ids: string[]): TabStripSlot[] {
  return ids.map((id, index) => ({ id, left: 10 + index * (WIDTH + GAP), width: WIDTH }));
}

const LABEL = 40;

function unit(id: string, overrides: Partial<TabStripUnit> = {}): TabStripUnit {
  return { tabIds: [id], width: WIDTH, groupId: null, label: null, pinned: false, joined: false, ...overrides };
}

function label(tabIds: string[], collapsed = false): TabStripUnit {
  return unit("", { tabIds, width: LABEL, groupId: "g", label: collapsed ? "collapsed" : "expanded" });
}

describe("group strip place", () => {
  const place = (units: readonly TabStripUnit[], left: number) => groupStripPlace(units, "own", left, GAP);

  it("takes the nearest gap and keeps its own group", () => {
    const units = [unit("a"), unit("b")];
    expect(place(units, 50)).toEqual({ anchorIds: ["a"], placement: "before", pinned: false, groupId: "own" });
    expect(place(units, 52)).toEqual({ anchorIds: ["b"], placement: "before", pinned: false, groupId: "own" });
    expect(place(units, 5_000)).toEqual({ anchorIds: ["b"], placement: "after", pinned: false, groupId: "own" });
  });

  it("passes another group whole, keeping its own group right before and after it", () => {
    const units = [label(["a", "b"]), unit("a", { groupId: "g" }), unit("b", { groupId: "g" }), unit("c")];
    const width = LABEL + 2 * WIDTH + 3 * GAP;
    expect(place(units, width / 2 - 1)).toMatchObject({ anchorIds: ["a", "b"], placement: "before", groupId: "own" });
    expect(place(units, width / 2 + 1)).toMatchObject({ anchorIds: ["c"], placement: "before", groupId: "own" });
    expect(place(units.slice(0, 3), width)).toMatchObject({ anchorIds: ["b"], placement: "after", groupId: "own" });
  });

  it("passes a collapsed group by its label", () => {
    const units = [label(["a", "b"], true), unit("c")];
    expect(place(units, 0)).toMatchObject({ anchorIds: ["a", "b"], placement: "before" });
    expect(place(units, LABEL)).toMatchObject({ anchorIds: ["c"], placement: "before" });
  });

  it("stays after the pinned tabs and out of a split", () => {
    const units = [unit("p", { pinned: true }), unit("q", { pinned: true }), unit("a"), unit("b", { joined: true })];
    expect(place(units, -100)).toMatchObject({ anchorIds: ["a"], placement: "before", pinned: false });
    expect(place(units, 3 * (WIDTH + GAP) + 10)).toMatchObject({ anchorIds: ["b"], placement: "after" });
    expect(place(units.slice(0, 2), 0)).toMatchObject({ anchorIds: ["q"], placement: "after", pinned: false });
  });

  it("has no place in an empty strip", () => {
    expect(place([], 10)).toBeNull();
  });
});

describe("tab strip place", () => {
  function dragged(left: number, overrides: Partial<DraggedTabUnit> = {}): DraggedTabUnit {
    return { left, width: WIDTH, lead: 0, groupId: null, carriedGroupId: null, pinned: false, ...overrides };
  }

  it("lands in the nearest gap", () => {
    const units = [unit("a"), unit("b")];
    expect(tabStripPlace(units, dragged(50), GAP)).toMatchObject({ anchorIds: ["a"], placement: "before" });
    expect(tabStripPlace(units, dragged(52), GAP)).toMatchObject({ anchorIds: ["b"], placement: "before" });
    expect(tabStripPlace(units, dragged(5_000), GAP)).toMatchObject({ anchorIds: ["b"], placement: "after" });
    expect(tabStripPlace(units, dragged(-500), GAP)).toMatchObject({ anchorIds: ["a"], placement: "before" });
  });

  it("returns null in a strip with no other tab", () => {
    expect(tabStripPlace([], dragged(0), GAP)).toBeNull();
  });

  describe("among a group's tabs", () => {
    // Gaps start at 0, 102 (before the label), 144, 246, and 348 (the end of the group).
    const units = [unit("a"), label(["g1", "g2"]), unit("g1", { groupId: "g" }), unit("g2", { groupId: "g" }), unit("b")];

    it("stays out of the group before its label and joins it right after", () => {
      expect(tabStripPlace(units, dragged(102), GAP)).toEqual({ anchorIds: ["g1", "g2"], placement: "before", pinned: false, groupId: null });
      expect(tabStripPlace(units, dragged(144), GAP)).toEqual({ anchorIds: ["g1"], placement: "before", pinned: false, groupId: "g" });
    });

    it("joins in the middle", () => {
      expect(tabStripPlace(units, dragged(246), GAP)).toMatchObject({ anchorIds: ["g2"], groupId: "g" });
    });

    it("joins at the end from the right once it overlaps the group, and leaves once it is past it", () => {
      const end = { anchorIds: ["b"], placement: "before" };
      expect(tabStripPlace(units, dragged(330), GAP)).toMatchObject({ ...end, groupId: "g" });
      expect(tabStripPlace(units, dragged(366, { groupId: "g" }), GAP)).toMatchObject({ ...end, groupId: null });
    });

    it("keeps the membership it has while it rests at the end", () => {
      expect(tabStripPlace(units, dragged(350, { groupId: "g" }), GAP)?.groupId).toBe("g");
      expect(tabStripPlace(units, dragged(346), GAP)?.groupId).toBeNull();
    });

    it("joins the end of a group at the end of the strip", () => {
      const last = units.slice(0, 4);
      expect(tabStripPlace(last, dragged(330), GAP)).toMatchObject({ anchorIds: ["g2"], placement: "after", groupId: "g" });
      expect(tabStripPlace(last, dragged(400), GAP)).toMatchObject({ anchorIds: ["g2"], placement: "after", groupId: null });
    });
  });

  it("joins a group of one tab on either side of it", () => {
    const units = [label(["g1"]), unit("g1", { groupId: "g" })];
    expect(tabStripPlace(units, dragged(42), GAP)).toMatchObject({ anchorIds: ["g1"], placement: "before", groupId: "g" });
    expect(tabStripPlace(units, dragged(125), GAP)).toMatchObject({ anchorIds: ["g1"], placement: "after", groupId: "g" });
  });

  it("keeps a group's only tab in its group wherever it goes outside other groups", () => {
    const only = { groupId: "own", carriedGroupId: "own", lead: LABEL + GAP };
    const loose = [unit("a"), unit("b")];
    expect(tabStripPlace(loose, dragged(42, only), GAP)).toMatchObject({ anchorIds: ["a"], groupId: "own" });
    expect(tabStripPlace(loose, dragged(165, only), GAP)).toMatchObject({ anchorIds: ["b"], groupId: "own" });
    expect(tabStripPlace(loose, dragged(5_000, only), GAP)).toMatchObject({ placement: "after", groupId: "own" });

    const beside = [label(["g1", "g2"]), unit("g1", { groupId: "g" }), unit("g2", { groupId: "g" })];
    expect(tabStripPlace(beside, dragged(186, only), GAP)).toMatchObject({ anchorIds: ["g2"], groupId: "g" });
    expect(tabStripPlace(beside, dragged(0, { ...only, groupId: "g", lead: 0 }), GAP)?.groupId).toBe("own");
    expect(tabStripPlace([unit("p", { pinned: true })], dragged(0, only), GAP)).toMatchObject({ pinned: true, groupId: null });
  });

  it("passes a collapsed group as one block without joining it", () => {
    const units = [unit("a"), label(["g1", "g2"], true), unit("b")];
    expect(tabStripPlace(units, dragged(102), GAP)).toMatchObject({ anchorIds: ["g1", "g2"], placement: "before", groupId: null });
    expect(tabStripPlace(units, dragged(130), GAP)).toMatchObject({ anchorIds: ["b"], placement: "before", groupId: null });
  });

  it("never lands between the tabs of a split", () => {
    const units = [unit("a"), unit("b", { joined: true }), unit("c")];
    expect(tabStripPlace(units, dragged(95), GAP)?.anchorIds).toEqual(["a"]);
    expect(tabStripPlace(units, dragged(110), GAP)?.anchorIds).toEqual(["c"]);
  });

  it("counts from the tab's own place in its split", () => {
    const units = [unit("a"), unit("b")];
    expect(tabStripPlace(units, dragged(102, { lead: WIDTH + GAP }), GAP)?.anchorIds).toEqual(["a"]);
  });

  it("pins among pinned tabs and keeps its pinning where they end", () => {
    const units = [unit("p", { pinned: true }), unit("a")];
    expect(tabStripPlace(units, dragged(0), GAP)?.pinned).toBe(true);
    expect(tabStripPlace(units, dragged(102), GAP)?.pinned).toBe(false);
    expect(tabStripPlace(units, dragged(102, { pinned: true }), GAP)?.pinned).toBe(true);
    expect(tabStripPlace(units, dragged(204, { pinned: true }), GAP)?.pinned).toBe(false);
  });
});

describe("tab drag leaving the bar", () => {
  const bar = { top: 0, bottom: 36 };

  it("keeps reordering while the pointer stays near the bar", () => {
    expect(tabDragLeftBar(18, bar, 14)).toBe(false);
    expect(tabDragLeftBar(50, bar, 14)).toBe(false);
  });

  it("pulls the tab off once the pointer is past the margin", () => {
    expect(tabDragLeftBar(51, bar, 14)).toBe(true);
    expect(tabDragLeftBar(400, bar, 14)).toBe(true);
    expect(tabDragLeftBar(-15, bar, 14)).toBe(true);
  });
});

describe("dragged tab position", () => {
  it("follows the pointer from where the tab was grabbed", () => {
    expect(tabStripVisualLeft(150, 40, 100, 400)).toBe(110);
  });

  it("stops at either end of the strip", () => {
    expect(tabStripVisualLeft(10, 40, 100, 400)).toBe(0);
    expect(tabStripVisualLeft(900, 40, 100, 400)).toBe(300);
  });

  it("stays at the start when the strip is narrower than the tab", () => {
    expect(tabStripVisualLeft(900, 40, 100, 60)).toBe(0);
  });

  it("passes the end of its track only once its right edge would", () => {
    expect(tabDragPassedTrack(340, 40, 100, 400)).toBe(false);
    expect(tabDragPassedTrack(341, 40, 100, 400)).toBe(true);
  });

  it("measures the strip by its rightmost tab", () => {
    expect(tabStripRight(slots("a", "b", "c"))).toBe(10 + 2 * (WIDTH + GAP) + WIDTH);
    expect(tabStripRight([])).toBe(0);
  });
});
