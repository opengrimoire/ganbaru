import type { WorkspaceTabGroup, WorkspaceTabPlacement, WorkspaceTabsPlace } from "$lib/workspace-tabs/model";

/** The parts of a tab the grid arranges by. */
export interface TabGridTab {
  id: string;
  pinned: boolean;
  groupId: string | null;
}

/** One card of the phone's tab grid: a tab, or a whole group drawn as one card. */
export type TabGridCard<T extends TabGridTab> =
  | { type: "tab"; id: string; tab: T }
  | { type: "group"; id: string; group: WorkspaceTabGroup; tabs: T[] };

/** A card's box on screen, in the same coordinates as the point it is compared with. */
export interface TabGridRect {
  id: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The card a dragged card would land beside, and on which side, or the card it would land onto. */
export interface TabGridDrop {
  targetId: string;
  placement: WorkspaceTabPlacement | "onto";
}

/** What a drop does to the tabs. */
export type TabGridDropPlan =
  | { type: "place"; ids: string[]; place: WorkspaceTabsPlace }
  /** The dragged tab joins the group whose card it was dropped onto. */
  | { type: "join"; tabId: string; groupId: string }
  /** The dragged tab and the tab it was dropped onto become a new group. */
  | { type: "group"; tabId: string; targetTabId: string };

/** Share of a card's width, at each side, where a drop lands beside the card instead of onto it. */
const BESIDE_SHARE = 0.25;
/** Distance from the grid's top or bottom edge, in CSS pixels, within which a drag scrolls the grid. */
const AUTO_SCROLL_ZONE_PX = 72;
/** How far a drag at the very edge scrolls the grid in one animation frame, in CSS pixels. */
const AUTO_SCROLL_MAX_STEP_PX = 14;

/** Group cards take an id no tab id can collide with. */
export function tabGridGroupCardId(groupId: string): string {
  return `group:${groupId}`;
}

/**
 * The grid's cards in strip order: pinned tabs, then the other tabs, with each group drawn once where its first tab
 * sits.
 */
export function tabGridCards<T extends TabGridTab>(
  tabs: readonly T[],
  groups: readonly WorkspaceTabGroup[],
): TabGridCard<T>[] {
  const byId = new Map(groups.map((group) => [group.id, group]));
  const cards: TabGridCard<T>[] = [];
  const placed = new Set<string>();
  for (const tab of tabs) {
    const group = tab.groupId === null ? undefined : byId.get(tab.groupId);
    if (!group) {
      cards.push({ type: "tab", id: tab.id, tab });
      continue;
    }
    if (placed.has(group.id)) continue;
    placed.add(group.id);
    cards.push({
      type: "group",
      id: tabGridGroupCardId(group.id),
      group,
      tabs: tabs.filter((member) => member.groupId === group.id),
    });
  }
  return cards;
}

/**
 * Whether dropping one card onto another groups them. A tab joins a group card or makes a group with another tab; a
 * group card only moves, a pinned tab stays out of groups, and the tabs of one open group are already together.
 */
export function tabGridCanGroup<T extends TabGridTab>(
  cards: readonly TabGridCard<T>[],
  draggedId: string,
  targetId: string,
): boolean {
  if (draggedId === targetId) return false;
  const dragged = cards.find((card) => card.id === draggedId);
  const target = cards.find((card) => card.id === targetId);
  if (dragged?.type !== "tab" || !target) return false;
  return target.type === "group" || (!target.tab.pinned && target.tab.groupId === null);
}

/**
 * Where a dragged card whose center is at (`x`, `y`) would land. Over the middle of a card that `canGroup` accepts it
 * lands onto that card. Elsewhere it lands beside the card there, or beside the nearest card in that row, on the side
 * the point is on. Returns null over an empty grid or over the dragged card's own place.
 */
export function tabGridDropTarget(
  rects: readonly TabGridRect[],
  draggedId: string,
  x: number,
  y: number,
  canGroup: (targetId: string) => boolean,
): TabGridDrop | null {
  const inRow = (rect: TabGridRect) => y >= rect.top && y <= rect.top + rect.height;
  const contains = (rect: TabGridRect) => x >= rect.left && x <= rect.left + rect.width && inRow(rect);
  const distance = (rect: TabGridRect) => Math.hypot(
    x - (rect.left + rect.width / 2),
    y - (rect.top + rect.height / 2),
  );
  const row = rects.filter(inRow);
  const candidates = row.length > 0 ? row : rects;
  const under = rects.find(contains);
  const target = under ?? candidates.reduce<TabGridRect | null>(
    (nearest, rect) => (nearest === null || distance(rect) < distance(nearest) ? rect : nearest),
    null,
  );
  if (!target || target.id === draggedId) return null;
  const across = (x - target.left) / target.width;
  if (under && across >= BESIDE_SHARE && across <= 1 - BESIDE_SHARE && canGroup(target.id)) {
    return { targetId: target.id, placement: "onto" };
  }
  return { targetId: target.id, placement: across < 0.5 ? "before" : "after" };
}

/**
 * How far one animation frame scrolls the grid while a drag's pointer is at `y`: nothing away from the top and bottom
 * edges, and faster closer to an edge.
 */
export function tabGridAutoScrollStep(y: number, top: number, bottom: number): number {
  const zone = Math.min(AUTO_SCROLL_ZONE_PX, (bottom - top) / 2);
  if (zone <= 0) return 0;
  const step = (distance: number) => Math.ceil(AUTO_SCROLL_MAX_STEP_PX * Math.min(1, 1 - distance / zone));
  if (y - top < zone) return -step(y - top);
  if (bottom - y < zone) return step(bottom - y);
  return 0;
}

/**
 * What dropping a card does. Onto a card, a tab joins that group or makes a group with that tab. Beside a tab, it
 * takes that tab's pinning and group, so the grid of an open group reorders within it; beside a group card, a tab
 * stays outside the group. A group card moves its tabs together and keeps them grouped.
 */
export function tabGridDropPlan<T extends TabGridTab>(
  cards: readonly TabGridCard<T>[],
  draggedId: string,
  drop: TabGridDrop,
): TabGridDropPlan | null {
  const dragged = cards.find((card) => card.id === draggedId);
  const target = cards.find((card) => card.id === drop.targetId);
  if (!dragged || !target || dragged === target) return null;
  const { placement } = drop;
  if (placement === "onto") {
    if (dragged.type !== "tab" || !tabGridCanGroup(cards, draggedId, drop.targetId)) return null;
    return target.type === "group"
      ? { type: "join", tabId: dragged.tab.id, groupId: target.group.id }
      : { type: "group", tabId: dragged.tab.id, targetTabId: target.tab.id };
  }
  const ids = dragged.type === "tab" ? [dragged.tab.id] : dragged.tabs.map((tab) => tab.id);
  const anchorIds = target.type === "tab" ? [target.tab.id] : target.tabs.map((tab) => tab.id);
  if (dragged.type === "group") {
    return { type: "place", ids, place: { anchorIds, placement, pinned: false, groupId: dragged.group.id } };
  }
  const pinned = target.type === "tab" ? target.tab.pinned : false;
  const groupId = target.type === "tab" ? target.tab.groupId : null;
  return { type: "place", ids, place: { anchorIds, placement, pinned, groupId } };
}
