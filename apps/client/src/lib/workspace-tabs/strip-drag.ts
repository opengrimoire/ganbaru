import type { WorkspaceTabsPlace } from "./model";

/** Horizontal extent of a shown label or tab, in layout coordinates that ignore running slide animations. */
export interface TabStripSlot {
  id: string;
  left: number;
  width: number;
}

/** Vertical extent of the bar that holds the tab strip. */
export interface TabStripBand {
  top: number;
  bottom: number;
}

/**
 * What a dragged tab moves among: every label and tab of the strip except the dragged tab, its split partner, and the
 * label of a group it carries along.
 */
export interface TabStripUnit {
  /** The tabs it stands for: one tab, or a group's other tabs for the group's label. */
  tabIds: readonly string[];
  width: number;
  /** The group it labels or belongs to. */
  groupId: string | null;
  /** Whether it is a group's label, and whether that group shows its tabs. */
  label: "expanded" | "collapsed" | null;
  pinned: boolean;
  /** Whether nothing may land between it and the unit before it, as with the second tab of a split. */
  joined: boolean;
}

/** The tab being dragged: where it is drawn and what it belongs to before this step. */
export interface DraggedTabUnit {
  /** Left edge under the pointer, in strip coordinates, which may lie past either end of the strip. */
  left: number;
  width: number;
  /** Distance from the start of the dragged block to the tab: the carried label and split partner before it. */
  lead: number;
  groupId: string | null;
  /** The group with no other tabs that the tab takes along, so dragging its only tab does not dissolve it. */
  carriedGroupId: string | null;
  pinned: boolean;
}

/**
 * How far a tab goes past the end of a group before it joins or leaves it, as a share of its width and at most in
 * pixels. The last place in a group and the first one after it are the same spot, so only the way there tells.
 */
const GROUP_END_SHARE = 0.25;
const GROUP_END_MAX = 12;

/** The group a tab takes between `before` and `after`, given how far past that gap it was dragged. */
function groupAtGap(
  before: TabStripUnit | undefined,
  after: TabStripUnit | undefined,
  dragged: DraggedTabUnit,
  offset: number,
): string | null {
  if (after && after.label === null && after.groupId !== null) return after.groupId;
  const ending = before && before.label !== "collapsed" ? before.groupId : null;
  if (ending === null) return null;
  const threshold = Math.min(dragged.width * GROUP_END_SHARE, GROUP_END_MAX);
  if (offset < -threshold) return ending;
  if (offset > threshold) return null;
  return dragged.groupId === ending ? ending : null;
}

/** Whether a tab between `before` and `after` is pinned: at the end of the pinned tabs it stays as it is. */
function pinnedAtGap(before: TabStripUnit | undefined, after: TabStripUnit | undefined, pinned: boolean): boolean {
  if (after?.pinned) return true;
  return before && !before.pinned ? false : pinned;
}

/**
 * Where a tab dragged along the strip lands. The places come from the widths of the other units packed from the
 * strip's start, so they hold still while units slide, and the nearest one to the dragged tab wins. Every gap is a
 * place, including the end of a group. Outside other groups the tab stays in the group it carries. Returns null when
 * the strip has no other tab.
 */
export function tabStripPlace(
  units: readonly TabStripUnit[],
  dragged: DraggedTabUnit,
  gap: number,
): WorkspaceTabsPlace | null {
  let index = 0;
  let offset = Number.POSITIVE_INFINITY;
  let left = dragged.lead;
  for (let at = 0; at <= units.length; at += 1) {
    const distance = dragged.left - left;
    if (!units[at]?.joined && Math.abs(distance) < Math.abs(offset)) {
      index = at;
      offset = distance;
    }
    left += (units[at]?.width ?? 0) + gap;
  }
  const before = units[index - 1];
  const after = units[index];
  const pinned = pinnedAtGap(before, after, dragged.pinned);
  const groupId = pinned ? null : groupAtGap(before, after, dragged, offset) ?? dragged.carriedGroupId;
  if (after) return { anchorIds: after.tabIds, placement: "before", pinned, groupId };
  return before ? { anchorIds: before.tabIds, placement: "after", pinned, groupId } : null;
}

/**
 * Where the group `groupId` dragged along the strip lands, with its left edge at `left`. `units` leave out the group's
 * own label and tabs. Like a tab, it takes the nearest place, but never one among the pinned tabs, inside another
 * group, or between the tabs of a split. Returns null when the strip has no other tab.
 */
export function groupStripPlace(
  units: readonly TabStripUnit[],
  groupId: string,
  left: number,
  gap: number,
): WorkspaceTabsPlace | null {
  let index = units.length;
  let nearest = Number.POSITIVE_INFINITY;
  let gapLeft = 0;
  for (let at = 0; at <= units.length; at += 1) {
    const after = units[at];
    const open = !after || (!after.pinned && !after.joined && (after.label !== null || after.groupId === null));
    const distance = Math.abs(left - gapLeft);
    if (open && distance < nearest) {
      index = at;
      nearest = distance;
    }
    gapLeft += (after?.width ?? 0) + gap;
  }
  const after = units[index];
  if (after) return { anchorIds: after.tabIds, placement: "before", pinned: false, groupId };
  const before = units[index - 1];
  return before ? { anchorIds: before.tabIds, placement: "after", pinned: false, groupId } : null;
}

/**
 * Whether a tab dragged to `y` has been pulled far enough off its bar to leave the window, as when a browser
 * tab is dragged down from its strip. `margin` is how far past the bar the pointer may stray while reordering.
 */
export function tabDragLeftBar(y: number, band: TabStripBand, margin: number): boolean {
  return y < band.top - margin || y > band.bottom + margin;
}

/**
 * Left edge, in strip coordinates, that a dragged tab takes under the pointer: the pointer minus where the tab
 * was grabbed, kept between the strip's start and `right` so the tab never slides past either end.
 */
export function tabStripVisualLeft(pointerX: number, grabX: number, width: number, right: number): number {
  return Math.min(Math.max(pointerX - grabX, 0), Math.max(right - width, 0));
}

/** Whether a tab grabbed at `grabX` and dragged to `pointerX` would pass `right`, the end of its track. */
export function tabDragPassedTrack(pointerX: number, grabX: number, width: number, right: number): boolean {
  return pointerX - grabX + width > right;
}

/** Right edge of the shown labels and tabs, or zero for an empty strip. */
export function tabStripRight(slots: readonly TabStripSlot[]): number {
  return slots.reduce((right, slot) => Math.max(right, slot.left + slot.width), 0);
}
