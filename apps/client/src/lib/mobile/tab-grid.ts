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

/** A card's box on screen, in the same coordinates as the pointer. */
export interface TabGridRect {
  id: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The card a dragged card would land beside, and on which side. */
export interface TabGridDrop {
  targetId: string;
  placement: WorkspaceTabPlacement;
}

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
 * The card under the pointer, or else the nearest card in the pointer's row, and the side of it the pointer is on.
 * Returns null over an empty grid or when the pointer is on the dragged card itself.
 */
export function tabGridDropTarget(
  rects: readonly TabGridRect[],
  draggedId: string,
  x: number,
  y: number,
): TabGridDrop | null {
  const contains = (rect: TabGridRect) => (
    x >= rect.left && x <= rect.left + rect.width && y >= rect.top && y <= rect.top + rect.height
  );
  const inRow = (rect: TabGridRect) => y >= rect.top && y <= rect.top + rect.height;
  const distance = (rect: TabGridRect) => Math.hypot(
    x - (rect.left + rect.width / 2),
    y - (rect.top + rect.height / 2),
  );
  const row = rects.filter(inRow);
  const candidates = row.length > 0 ? row : rects;
  const target = rects.find(contains) ?? candidates.reduce<TabGridRect | null>(
    (nearest, rect) => (nearest === null || distance(rect) < distance(nearest) ? rect : nearest),
    null,
  );
  if (!target || target.id === draggedId) return null;
  return { targetId: target.id, placement: x < target.left + target.width / 2 ? "before" : "after" };
}

/**
 * What dropping one card beside another does to the tabs: which tabs move, and where. A tab dropped beside a tab
 * takes that tab's pinning and group, so the grid of an open group reorders within it; a tab dropped beside a group
 * card stays outside the group; a group card moves its tabs together and keeps them grouped.
 */
export function tabGridPlacement<T extends TabGridTab>(
  cards: readonly TabGridCard<T>[],
  draggedId: string,
  drop: TabGridDrop,
): { ids: string[]; place: WorkspaceTabsPlace } | null {
  const dragged = cards.find((card) => card.id === draggedId);
  const target = cards.find((card) => card.id === drop.targetId);
  if (!dragged || !target || dragged === target) return null;
  const ids = dragged.type === "tab" ? [dragged.tab.id] : dragged.tabs.map((tab) => tab.id);
  const anchorIds = target.type === "tab" ? [target.tab.id] : target.tabs.map((tab) => tab.id);
  if (dragged.type === "group") {
    return { ids, place: { anchorIds, placement: drop.placement, pinned: false, groupId: dragged.group.id } };
  }
  const pinned = target.type === "tab" ? target.tab.pinned : false;
  const groupId = target.type === "tab" ? target.tab.groupId : null;
  return { ids, place: { anchorIds, placement: drop.placement, pinned, groupId } };
}
