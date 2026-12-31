import { describe, expect, it } from "vitest";
import {
  cardNearest,
  cardsBetween,
  cursorInLayout,
  cursorOnCard,
  firstCard,
  moveCardCursor,
  scrollTopForCard,
  stepCardSelection,
  type CardCursor,
  type CardDirection,
  type CardRect,
} from "./card-navigation";

/** Builds columns of cards 100 wide with gaps of 10, from the height of each card. */
function columns(...shape: Record<string, number>[]): CardRect[] {
  return shape.flatMap((column, index) => {
    let top = 0;
    return Object.entries(column).map(([id, height]) => {
      const rect = { id, left: index * 110, top, width: 100, height };
      top += height + 10;
      return rect;
    });
  });
}

/**
 * a   b   c
 * a   b   f
 * a   e   f
 * d   e   f
 * d   e
 *     g
 */
const board = columns(
  { a: 300, d: 200 },
  { b: 200, e: 300, g: 100 },
  { c: 100, f: 280 },
);

function rectOf(id: string, rects: readonly CardRect[] = board): CardRect {
  const rect = rects.find((candidate) => candidate.id === id);
  if (!rect) throw new Error(`No card ${id}`);
  return rect;
}

function walk(from: string, ...directions: CardDirection[]): string[] {
  let cursor: CardCursor = cursorOnCard(rectOf(from));
  return directions.map((direction) => {
    cursor = moveCardCursor(board, cursor, direction) ?? cursor;
    return cursor.noteId;
  });
}

describe("moveCardCursor", () => {
  it("stays in its column when it moves vertically", () => {
    expect(walk("b", "down", "down", "up", "up")).toEqual(["e", "g", "e", "b"]);
  });

  it("takes the card beside the middle of a tall one", () => {
    // The middle of a is at 150, which b covers. The middle of f is at 250, which e covers.
    expect(walk("a", "right")).toEqual(["b"]);
    expect(walk("f", "left")).toEqual(["e"]);
  });

  it("returns to the card it came from after a horizontal move and back", () => {
    expect(walk("d", "right", "right", "left", "left")).toEqual(["e", "f", "e", "d"]);
  });

  it("goes on in the nearest column when its own ends, and comes back to its own", () => {
    expect(walk("d", "down", "up")).toEqual(["g", "d"]);
  });

  it("stays when no card lies that way", () => {
    const at = (id: string, direction: CardDirection) => moveCardCursor(board, cursorOnCard(rectOf(id)), direction);
    expect(at("a", "left")).toBeNull();
    expect(at("c", "right")).toBeNull();
    expect(at("a", "up")).toBeNull();
    expect(at("g", "down")).toBeNull();
  });
});

describe("cardsBetween", () => {
  function extend(from: string, ...directions: CardDirection[]): string[] {
    const anchor = cursorOnCard(rectOf(from));
    let focus = anchor;
    for (const direction of directions) focus = moveCardCursor(board, focus, direction) ?? focus;
    return cardsBetween(board, anchor, focus).sort();
  }

  it("takes exactly the cards a straight move passes", () => {
    expect(extend("b", "down")).toEqual(["b", "e"]);
    expect(extend("b", "down", "down")).toEqual(["b", "e", "g"]);
    expect(extend("a", "right")).toEqual(["a", "b"]);
  });

  it("gives cards up again when it moves back", () => {
    expect(extend("b", "down", "down", "up")).toEqual(["b", "e"]);
    expect(extend("b", "down", "up")).toEqual(["b"]);
  });

  it("takes the block between both corners after a turn", () => {
    expect(extend("a", "right", "down")).toEqual(["a", "b", "d", "e"]);
  });
});

describe("cursor lifetime", () => {
  it("starts on the highest card from the left", () => {
    expect(firstCard(board)?.id).toBe("a");
    expect(firstCard([])).toBeNull();
  });

  it("finds the card that took the place of one that left", () => {
    const cursor = cursorOnCard(rectOf("b"));
    const after = columns({ a: 300, d: 200 }, { e: 300, g: 100 }, { c: 100, f: 280 });
    expect(cursorInLayout(after, cursor)).toBeNull();
    expect(cardNearest(after, cursor)?.id).toBe("e");
  });

  it("aims from the middle again when its card moved", () => {
    const cursor = { ...cursorOnCard(rectOf("e")), x: 5 };
    expect(cursorInLayout(board, cursor)).toBe(cursor);
    const moved = columns({ e: 300 });
    expect(cursorInLayout(moved, cursor)).toMatchObject({ noteId: "e", x: 50, y: 150 });
  });
});

describe("stepCardSelection", () => {
  const press = (
    state: ReturnType<typeof stepCardSelection>,
    direction: CardDirection,
    extend = false,
    rects: readonly CardRect[] = board,
  ) => stepCardSelection(rects, state?.place ?? null, state?.selectedIds ?? [], { direction, extend });

  it("selects the first note whichever arrow starts, then moves", () => {
    for (const direction of ["left", "right", "up", "down"] as const) {
      expect(press(null, direction)?.selectedIds).toEqual(["a"]);
    }
    expect(press(press(null, "down"), "right")?.selectedIds).toEqual(["b"]);
  });

  it("widens the selection with Shift and narrows it to one note without", () => {
    let state = press(press(null, "right"), "right");
    state = press(state, "down", true);
    state = press(state, "down", true);
    expect(state?.selectedIds.toSorted()).toEqual(["b", "e", "g"]);
    state = press(state, "up", true);
    expect(state?.selectedIds.toSorted()).toEqual(["b", "e"]);
    expect(press(state, "up")?.selectedIds).toEqual(["b"]);
  });

  it("keeps the notes selected before the widening began", () => {
    const place = { cursor: cursorOnCard(rectOf("b")), extension: null };
    const state = stepCardSelection(board, place, ["f", "b"], { direction: "down", extend: true });
    expect(state?.selectedIds.toSorted()).toEqual(["b", "e", "f"]);
    expect(press(state, "up", true)?.selectedIds.toSorted()).toEqual(["b", "f"]);
  });

  it("goes on from the same place after the selected note left", () => {
    const place = { cursor: cursorOnCard(rectOf("b")), extension: null };
    const after = columns({ a: 300, d: 200 }, { e: 300, g: 100 }, { c: 100, f: 280 });
    expect(stepCardSelection(after, place, [], { direction: "down", extend: false })?.selectedIds).toEqual(["e"]);
  });

  it("has nothing to select in an empty view", () => {
    expect(press(null, "down", false, [])).toBeNull();
  });
});

describe("scrollTopForCard", () => {
  const view = { scrollTop: 0, height: 400, roomAbove: 10, roomBelow: 50 };

  it("stays when the card already shows", () => {
    expect(scrollTopForCard(board, rectOf("f"), { ...view, scrollTop: 60 })).toBe(60);
  });

  it("scrolls only as far as the card needs", () => {
    // e ends at 510 and starts at 210.
    expect(scrollTopForCard(board, rectOf("e"), view)).toBe(160);
    expect(scrollTopForCard(board, rectOf("e"), { ...view, scrollTop: 300 })).toBe(200);
  });

  it("returns to the very start for the first row", () => {
    expect(scrollTopForCard(board, rectOf("a"), { ...view, scrollTop: 100 })).toBe(0);
  });

  it("shows a card taller than the view from its top", () => {
    expect(scrollTopForCard(board, rectOf("e"), { ...view, height: 200 })).toBe(200);
  });
});
