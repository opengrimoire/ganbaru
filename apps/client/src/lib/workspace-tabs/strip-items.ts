import type { WorkspaceTab, WorkspaceTabGroup, WorkspaceTabsPlace } from "./model";

/** What the desktop strip draws in a row: each group's label, then its tabs unless it is collapsed. */
export type TabStripItem =
  | { kind: "label"; key: string; group: WorkspaceTabGroup; count: number }
  | { kind: "tab"; key: string; tab: WorkspaceTab };

/** Key of a group's label among the strip's items, which no tab id can equal. */
export function tabStripLabelKey(groupId: string): string {
  return `label:${groupId}`;
}

/**
 * Lay out the strip's items in order. Labels and tabs are siblings in one list, so a tab that joins or leaves a group
 * keeps its element, which a native drag needs to run to its end.
 */
export function tabStripItems(
  tabs: readonly WorkspaceTab[],
  groups: readonly WorkspaceTabGroup[],
): TabStripItem[] {
  const byId = new Map(groups.map((group) => [group.id, group]));
  const labelled = new Set<string>();
  return tabs.flatMap((tab) => {
    const item: TabStripItem = { kind: "tab", key: tab.id, tab };
    const group = tab.groupId === null ? undefined : byId.get(tab.groupId);
    if (!group) return [item];
    if (labelled.has(group.id)) return group.collapsed ? [] : [item];
    labelled.add(group.id);
    const count = tabs.filter((candidate) => candidate.groupId === group.id).length;
    const label: TabStripItem = { kind: "label", key: tabStripLabelKey(group.id), group, count };
    return group.collapsed ? [label] : [label, item];
  });
}

/**
 * Return the strip's items with the label of a group from another window drawn at `place`, or at the end when the
 * place names no tab here. The group shows collapsed, since its tabs are still in that window.
 */
export function withVisitingGroup(
  tabs: readonly WorkspaceTab[],
  groups: readonly WorkspaceTabGroup[],
  visitor: { group: WorkspaceTabGroup; tabCount: number },
  place: WorkspaceTabsPlace,
): TabStripItem[] {
  const key = tabStripLabelKey(visitor.group.id);
  const label: TabStripItem = { kind: "label", key, group: { ...visitor.group, collapsed: true }, count: visitor.tabCount };
  const anchors = tabs.filter((tab) => place.anchorIds.includes(tab.id));
  const anchor = place.placement === "before" ? anchors[0] : anchors.at(-1);
  if (!anchor) return [...tabStripItems(tabs, groups), label];
  const index = tabs.indexOf(anchor) + (place.placement === "before" ? 0 : 1);
  return [...tabStripItems(tabs.slice(0, index), groups), label, ...tabStripItems(tabs.slice(index), groups)];
}

/** Return the tabs with one from another window drawn at `place`, or at the end when the place names no tab here. */
export function withVisitingTab(
  tabs: readonly WorkspaceTab[],
  visitor: WorkspaceTab,
  place: WorkspaceTabsPlace | null,
): WorkspaceTab[] {
  const drawn = { ...visitor, pinned: place?.pinned ?? false, groupId: place?.groupId ?? null };
  const anchors = place ? tabs.filter((tab) => place.anchorIds.includes(tab.id)) : [];
  const anchor = place?.placement === "before" ? anchors[0] : anchors.at(-1);
  if (!place || !anchor) return [...tabs, drawn];
  const index = tabs.indexOf(anchor) + (place.placement === "before" ? 0 : 1);
  return [...tabs.slice(0, index), drawn, ...tabs.slice(index)];
}
