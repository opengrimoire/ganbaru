/** The area one note card takes in the scrolled content. */
export interface CardRect {
  id: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

export type CardDirection = "left" | "right" | "up" | "down";

/**
 * Where the keyboard stands in the collection: a card and the point it aims from. The point keeps its horizontal place
 * through vertical moves and its vertical place through horizontal ones, so passing cards of other sizes doesn't lose
 * the line of travel. It also outlives its card, so a move after the card left starts from the same place.
 */
export interface CardCursor {
  noteId: string;
  x: number;
  y: number;
  /** Where the card was when the point was taken, which tells whether the card moved since. */
  cardLeft: number;
  cardTop: number;
}

/** Room for rounding between cards that share an edge or a column. */
const EDGE_TOLERANCE_PX = 1;

const right = (rect: CardRect): number => rect.left + rect.width;
const bottom = (rect: CardRect): number => rect.top + rect.height;
const centerX = (rect: CardRect): number => rect.left + rect.width / 2;
const centerY = (rect: CardRect): number => rect.top + rect.height / 2;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/** How far a value is outside a range, or 0 inside it. */
function distanceToRange(value: number, start: number, end: number): number {
  return Math.max(start - value, value - end, 0);
}

/** The card with the smallest first score, where the second one settles ties. */
function closest(rects: readonly CardRect[], score: (rect: CardRect) => [number, number]): CardRect | null {
  let best: CardRect | null = null;
  let bestScore: [number, number] = [Infinity, Infinity];
  for (const rect of rects) {
    const next = score(rect);
    if (next[0] < bestScore[0] || (next[0] === bestScore[0] && next[1] < bestScore[1])) {
      best = rect;
      bestScore = next;
    }
  }
  return best;
}

/** The cursor on a card, aiming from its middle unless a point is given. */
export function cursorOnCard(rect: CardRect, x: number = centerX(rect), y: number = centerY(rect)): CardCursor {
  return { noteId: rect.id, x, y, cardLeft: rect.left, cardTop: rect.top };
}

/** The cursor as the current layout has it: a card that moved is aimed from its middle again, and `null` means it left. */
export function cursorInLayout(rects: readonly CardRect[], cursor: CardCursor): CardCursor | null {
  const rect = rects.find((candidate) => candidate.id === cursor.noteId);
  if (!rect) return null;
  return rect.left === cursor.cardLeft && rect.top === cursor.cardTop ? cursor : cursorOnCard(rect);
}

/** The first card in reading order: the highest one, from the left. */
export function firstCard(rects: readonly CardRect[]): CardRect | null {
  return closest(rects, (rect) => [rect.top, rect.left]);
}

/** The card under a point, or the nearest one. */
export function cardNearest(rects: readonly CardRect[], point: Pick<CardCursor, "x" | "y">): CardRect | null {
  return closest(rects, (rect) => [
    Math.hypot(distanceToRange(point.x, rect.left, right(rect)), distanceToRange(point.y, rect.top, bottom(rect))),
    rect.top,
  ]);
}

/**
 * Moves the cursor to the card a person would expect in that direction. Up and down stay in the column of the aim
 * point and take the next card there. Left and right go to the next column and take the card beside the aim point.
 *
 * @returns The new cursor, or `null` when no card lies that way or the cursor's card isn't shown.
 */
export function moveCardCursor(
  rects: readonly CardRect[],
  cursor: CardCursor,
  direction: CardDirection,
): CardCursor | null {
  const current = rects.find((rect) => rect.id === cursor.noteId);
  if (!current) return null;

  if (direction === "up" || direction === "down") {
    const gap = (rect: CardRect): number =>
      direction === "down" ? rect.top - bottom(current) : current.top - bottom(rect);
    const target = closest(
      rects.filter((rect) => rect.id !== current.id && gap(rect) >= -EDGE_TOLERANCE_PX),
      (rect) => [distanceToRange(cursor.x, rect.left, right(rect)), gap(rect)],
    );
    return target && cursorOnCard(target, cursor.x);
  }

  const gap = (rect: CardRect): number =>
    direction === "right" ? rect.left - right(current) : current.left - right(rect);
  const beside = rects.filter((rect) => rect.id !== current.id && gap(rect) >= -EDGE_TOLERANCE_PX);
  const nearestGap = Math.min(...beside.map(gap));
  const target = closest(
    beside.filter((rect) => gap(rect) <= nearestGap + EDGE_TOLERANCE_PX),
    (rect) => [distanceToRange(cursor.y, rect.top, bottom(rect)), rect.top],
  );
  return target && cursorOnCard(target, undefined, cursor.y);
}

/**
 * The cards an extended selection covers: every card touched by the box between the point where the extension began
 * and the cursor. A straight line takes the cards it passes, a turn takes the block between both corners, and moving
 * back gives cards up again. Both end cards are always part of it.
 */
export function cardsBetween(rects: readonly CardRect[], anchor: CardCursor, focus: CardCursor): string[] {
  const inside = (cursor: CardCursor): Pick<CardCursor, "x" | "y"> => {
    const rect = rects.find((candidate) => candidate.id === cursor.noteId);
    if (!rect) return cursor;
    return { x: clamp(cursor.x, rect.left, right(rect)), y: clamp(cursor.y, rect.top, bottom(rect)) };
  };
  const from = inside(anchor);
  const to = inside(focus);
  const left = Math.min(from.x, to.x);
  const top = Math.min(from.y, to.y);
  const boxRight = Math.max(from.x, to.x);
  const boxBottom = Math.max(from.y, to.y);
  return rects
    .filter((rect) => (
      rect.id === anchor.noteId
      || rect.id === focus.noteId
      || (rect.left <= boxRight && right(rect) >= left && rect.top <= boxBottom && bottom(rect) >= top)
    ))
    .map((rect) => rect.id);
}

/** The keyboard's place in the collection, with the selection that Shift is widening while it does. */
export interface CardKeyboardPlace {
  cursor: CardCursor;
  /** Where the widening began and the notes that were selected then, which stay selected. */
  extension: { anchor: CardCursor; base: readonly string[] } | null;
}

/**
 * Takes one arrow step through the notes. The first step selects the note at the place the keyboard had, or the first
 * note when it had none. Later steps select the next note alone, or widen the selection up to it.
 *
 * @returns The new place and selection, or `null` when there are no notes.
 */
export function stepCardSelection(
  rects: readonly CardRect[],
  place: CardKeyboardPlace | null,
  selectedIds: readonly string[],
  step: { direction: CardDirection; extend: boolean },
): { place: CardKeyboardPlace; selectedIds: string[] } | null {
  const cursor = place && cursorInLayout(rects, place.cursor);
  if (!cursor || selectedIds.length === 0) {
    const card = place && !cursor ? cardNearest(rects, place.cursor) : firstCard(rects);
    const start = cursor ?? (card && cursorOnCard(card));
    if (!start) return null;
    const base = step.extend ? selectedIds.filter((id) => id !== start.noteId) : [];
    return { place: { cursor: start, extension: null }, selectedIds: [...base, start.noteId] };
  }
  const next = moveCardCursor(rects, cursor, step.direction) ?? cursor;
  if (!step.extend) return { place: { cursor: next, extension: null }, selectedIds: [next.noteId] };
  const anchor = place?.extension ? cursorInLayout(rects, place.extension.anchor) : null;
  const extension = place?.extension && anchor
    ? { anchor, base: place.extension.base }
    : { anchor: cursor, base: selectedIds };
  return {
    place: { cursor: next, extension },
    selectedIds: [...new Set([...extension.base, ...cardsBetween(rects, extension.anchor, next)])],
  };
}

/**
 * Where to scroll so a card shows whole with some room around it, or from its top when it is taller than the view. The
 * first row scrolls to the very start, which also brings back what stands above the notes.
 */
export function scrollTopForCard(
  rects: readonly CardRect[],
  card: CardRect,
  view: { scrollTop: number; height: number; roomAbove: number; roomBelow: number },
): number {
  const highest = rects.every((rect) => rect.top >= card.top) ? 0 : card.top - view.roomAbove;
  const lowest = bottom(card) + view.roomBelow - view.height;
  if (view.scrollTop > highest || lowest > card.top - view.roomAbove) return Math.max(0, highest);
  return Math.max(view.scrollTop, lowest);
}
