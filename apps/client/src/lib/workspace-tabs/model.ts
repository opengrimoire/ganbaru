import { PALETTE_SIZE, type EventColor } from "$lib/calendar/types";
import { isView, type View } from "$lib/navigation";

/** What Notes or Chat shows: a page, a channel, or one reply thread on its own with the channel it belongs to. */
export type ProjectContentPlace =
  | { type: "notes-page"; id: string }
  | { type: "chat-channel"; id: string }
  | { type: "chat-reply-thread"; id: string; channelId: string };

/**
 * What a tab shows inside its kind: a project view, with the page or channel open in it when it is the project's Notes
 * or Chat, or the bare place when Notes or Chat shows it outside a project.
 */
export type WorkspaceTabItem = { type: "project-view"; id: string; place?: ProjectContentPlace } | ProjectContentPlace;

/** Where a tab is, in a form that is saved with the tab and restores into the view stores of the pane showing it. */
export interface WorkspaceTabLocation {
  /**
   * The view the tab opens. A project's Notes and Chat are views of `projects`; `notes` and `chat` show only what has no
   * project, or a project that cannot show the view here.
   */
  kind: View;
  projectId: string | null;
  item: WorkspaceTabItem | null;
}

export interface WorkspaceTab {
  id: string;
  /** Where the tab is, or null for a new tab that has not gone anywhere yet, which shows only its search field. */
  location: WorkspaceTabLocation | null;
  /** Last known name of the item the tab shows, rendered while the tab is inactive, or null when it shows no item. */
  title: string | null;
  /** Last known name of the project the tab shows, rendered beside its label. */
  projectTitle: string | null;
  /** Whether the tab stays at the start of the strip, compact and without a close button. */
  pinned: boolean;
  /** The group the tab belongs to, or null. A pinned tab belongs to none. */
  groupId: string | null;
}

/** A named, colored set of tabs that sit together in the strip. */
export interface WorkspaceTabGroup {
  id: string;
  /** Name shown on the group's label, which may be empty. */
  title: string;
  /** Event palette slot the group is drawn in. */
  color: EventColor;
  /** Whether the desktop strip shows only the group's label. The active tab's group is never collapsed. */
  collapsed: boolean;
}

/** A closed tab kept for reopening at its former position. */
export interface ClosedWorkspaceTab {
  location: WorkspaceTabLocation;
  title: string | null;
  projectTitle: string | null;
  index: number;
}

/** How a split view lays out its two tabs: beside each other, or one above the other. */
export type WorkspaceSplitOrientation = "side-by-side" | "stacked";

/**
 * Two tabs shown together while either is active. They sit next to each other in the strip, in the order the view
 * shows them: the first on the left or on top.
 */
export interface WorkspaceTabSplit {
  tabIds: readonly [string, string];
  orientation: WorkspaceSplitOrientation;
  /** Share of the space the first tab takes. */
  ratio: number;
}

export interface WorkspaceTabsState {
  tabs: WorkspaceTab[];
  activeTabId: string;
  /** Most recently closed first. */
  closed: ClosedWorkspaceTab[];
  /** Split views; a tab belongs to at most one. */
  splits: readonly WorkspaceTabSplit[];
  /** Tab groups, each with at least one tab. */
  groups: readonly WorkspaceTabGroup[];
}

export type WorkspaceTabPlacement = "before" | "after";
export type WorkspaceTabIdFactory = () => string;

/** The most open tabs. Two digits, so the phone tab count always fits its square. */
export const MAX_WORKSPACE_TABS = 99;
export const MAX_CLOSED_WORKSPACE_TABS = 10;
export const DEFAULT_SPLIT_RATIO = 0.5;
/** Smallest share either tab of a split keeps, so neither can be dragged out of sight. */
export const MIN_SPLIT_RATIO = 0.15;
const SPLIT_ORIENTATIONS: readonly WorkspaceSplitOrientation[] = ["side-by-side", "stacked"];
const MAX_ID_LENGTH = 1_024;
const MAX_TITLE_LENGTH = 200;
const MAX_GROUP_TITLE_LENGTH = 80;
/**
 * Event palette slots a tab group can take, in the order new groups use them: gray, blue, red, yellow, green, pink,
 * purple, cyan, and orange.
 */
export const WORKSPACE_TAB_GROUP_COLORS: readonly EventColor[] = [30, 17, 3, 8, 12, 1, 22, 16, 7];
/** Kinds opened when a vault has no saved tabs yet. */
export const DEFAULT_WORKSPACE_TAB_KINDS: readonly View[] = ["calendar"];

/** Return the location a kind opens at before any project or item is chosen. */
export function kindLocation(kind: View): WorkspaceTabLocation {
  return { kind, projectId: null, item: null };
}

/** Return the projects that tabs of Projects hold, shown or not. */
export function tabProjectIds(tabs: readonly Pick<WorkspaceTab, "location">[]): string[] {
  return tabs.flatMap(({ location }) => location?.kind === "projects" && location.projectId ? [location.projectId] : []);
}

function samePlace(a: ProjectContentPlace | null, b: ProjectContentPlace | null): boolean {
  if (!a || !b) return a === b;
  if (a.type !== b.type || a.id !== b.id) return false;
  return a.type !== "chat-reply-thread" || (b.type === "chat-reply-thread" && a.channelId === b.channelId);
}

/** Return the page or channel a project view item shows, or null. */
export function contentPlaceOf(item: WorkspaceTabItem | null): ProjectContentPlace | null {
  return item?.type === "project-view" ? item.place ?? null : null;
}

export function sameTabItem(a: WorkspaceTabItem | null, b: WorkspaceTabItem | null): boolean {
  if (!a || !b) return a === b;
  if (a.type !== b.type || a.id !== b.id) return false;
  if (a.type === "project-view") return samePlace(a.place ?? null, contentPlaceOf(b));
  if (a.type === "chat-reply-thread") return b.type === "chat-reply-thread" && a.channelId === b.channelId;
  return true;
}

/**
 * Whether two locations show the same surface, so going from one to the other changes what the surface holds and not
 * its layout: the same item, or a page or channel in both, in whatever project.
 */
export function sameTabSurface(a: WorkspaceTabLocation | null, b: WorkspaceTabLocation | null): boolean {
  if (!a || !b) return a === b;
  if (a.kind !== b.kind) return false;
  const placeA = contentPlaceOf(a.item) ?? (a.item?.type === "project-view" ? null : a.item);
  const placeB = contentPlaceOf(b.item) ?? (b.item?.type === "project-view" ? null : b.item);
  if (placeA && placeB) return placeA.type === placeB.type;
  return a.projectId === b.projectId && sameTabItem(a.item, b.item);
}

export function sameTabLocation(a: WorkspaceTabLocation | null, b: WorkspaceTabLocation | null): boolean {
  if (!a || !b) return a === b;
  return a.kind === b.kind && a.projectId === b.projectId && sameTabItem(a.item, b.item);
}

export function createWorkspaceTab(
  id: string,
  location: WorkspaceTabLocation | null,
  options: { title?: string | null; projectTitle?: string | null; pinned?: boolean; groupId?: string | null } = {},
): WorkspaceTab {
  return {
    id,
    location,
    title: options.title ?? null,
    projectTitle: options.projectTitle ?? null,
    pinned: options.pinned ?? false,
    groupId: options.pinned ? null : options.groupId ?? null,
  };
}

/** Build the first-run tabs from the kinds this platform exposes. */
export function defaultWorkspaceTabsState(
  availableKinds: readonly View[],
  createId: WorkspaceTabIdFactory,
): WorkspaceTabsState {
  const defaults = DEFAULT_WORKSPACE_TAB_KINDS.filter((kind) => availableKinds.includes(kind));
  const kinds = defaults.length > 0 ? defaults : availableKinds.slice(0, 1);
  const tabs = (kinds.length > 0 ? kinds : ["calendar" as const])
    .map((kind) => createWorkspaceTab(createId(), kindLocation(kind)));
  return { tabs, activeTabId: tabs[0].id, closed: [], splits: [], groups: [] };
}

/** Return the split a tab belongs to, or null. */
export function workspaceTabSplit(state: WorkspaceTabsState, id: string): WorkspaceTabSplit | null {
  return state.splits.find((split) => split.tabIds.includes(id)) ?? null;
}

/** Return the tab shown beside `id` in its split, or null. */
export function workspaceSplitPartnerId(state: WorkspaceTabsState, id: string): string | null {
  const split = workspaceTabSplit(state, id);
  if (!split) return null;
  return split.tabIds[0] === id ? split.tabIds[1] : split.tabIds[0];
}

/** The tabs that move together with `id`: its split, or the tab alone. */
function tabBlockIds(state: WorkspaceTabsState, id: string): readonly string[] {
  return workspaceTabSplit(state, id)?.tabIds ?? [id];
}

export function clampSplitRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return DEFAULT_SPLIT_RATIO;
  return Math.min(1 - MIN_SPLIT_RATIO, Math.max(MIN_SPLIT_RATIO, ratio));
}

/** Expand a group, returning the same groups when it is already expanded or does not exist. */
function expandGroup(groups: readonly WorkspaceTabGroup[], groupId: string | null): readonly WorkspaceTabGroup[] {
  if (!groups.some((group) => group.id === groupId && group.collapsed)) return groups;
  return groups.map((group) => (group.id === groupId ? { ...group, collapsed: false } : group));
}

/**
 * Clear group memberships that name no group, and pinned tabs' memberships, then drop groups left without tabs and
 * expand the active tab's group.
 */
function normalizeGroupMembership(state: WorkspaceTabsState): {
  tabs: WorkspaceTab[];
  groups: readonly WorkspaceTabGroup[];
} {
  const groupIds = new Set(state.groups.map((group) => group.id));
  const tabs = state.tabs.map((tab) => (
    tab.groupId !== null && (tab.pinned || !groupIds.has(tab.groupId)) ? { ...tab, groupId: null } : tab
  ));
  const used = new Set(tabs.map((tab) => tab.groupId));
  const kept = state.groups.filter((group, index) => (
    used.has(group.id) && state.groups.findIndex((candidate) => candidate.id === group.id) === index
  ));
  const groups = kept.length === state.groups.length ? state.groups : kept;
  const activeGroupId = tabs.find((tab) => tab.id === state.activeTabId)?.groupId ?? null;
  return { tabs, groups: expandGroup(groups, activeGroupId) };
}

/** Order tabs as the strip draws them: pinned tabs first, then the rest with each group's tabs together. */
function orderStrip(tabs: readonly WorkspaceTab[]): WorkspaceTab[] {
  const ordered: WorkspaceTab[] = tabs.filter((tab) => tab.pinned);
  const placedGroups = new Set<string>();
  for (const tab of tabs) {
    if (tab.pinned) continue;
    if (tab.groupId === null) {
      ordered.push(tab);
    } else if (!placedGroups.has(tab.groupId)) {
      placedGroups.add(tab.groupId);
      ordered.push(...tabs.filter((member) => !member.pinned && member.groupId === tab.groupId));
    }
  }
  return ordered;
}

/**
 * Keep the strip consistent: pinned tabs first and outside groups, each group's tabs together, groups without tabs
 * dropped, the active tab's group expanded, splits only between tabs that are pinned alike and in the same group, splits whose tabs are gone or
 * claimed twice dropped, and each split's second tab right after its first. Returns the same state when nothing
 * changed.
 */
export function normalizeWorkspaceTabs(state: WorkspaceTabsState): WorkspaceTabsState {
  const membership = normalizeGroupMembership(state);
  const byId = new Map(membership.tabs.map((tab) => [tab.id, tab]));
  const claimed = new Set<string>();
  const splits = state.splits.filter(({ tabIds: [first, second] }) => {
    const a = byId.get(first);
    const b = byId.get(second);
    if (!a || !b || first === second || claimed.has(first) || claimed.has(second)) return false;
    if (a.pinned !== b.pinned || a.groupId !== b.groupId) return false;
    claimed.add(first);
    claimed.add(second);
    return true;
  });
  const strip = orderStrip(membership.tabs);
  let tabs = strip.every((tab, index) => tab === state.tabs[index]) ? state.tabs : strip;
  for (const { tabIds: [first, second] } of splits) {
    const firstIndex = tabs.findIndex((tab) => tab.id === first);
    const secondIndex = tabs.findIndex((tab) => tab.id === second);
    if (secondIndex === firstIndex + 1) continue;
    const moving = tabs[secondIndex];
    const without = tabs.filter((tab) => tab.id !== second);
    without.splice(without.findIndex((tab) => tab.id === first) + 1, 0, moving);
    tabs = without;
  }
  if (tabs === state.tabs && splits.length === state.splits.length && membership.groups === state.groups) return state;
  return { ...state, tabs, splits: splits.length === state.splits.length ? state.splits : splits, groups: membership.groups };
}

export function activeWorkspaceTab(state: WorkspaceTabsState): WorkspaceTab {
  return state.tabs.find((tab) => tab.id === state.activeTabId) ?? state.tabs[0];
}

/** Show a tab, expanding its group when it is collapsed. */
export function activateWorkspaceTab(state: WorkspaceTabsState, id: string): WorkspaceTabsState {
  if (state.activeTabId === id) return state;
  const tab = state.tabs.find((candidate) => candidate.id === id);
  return tab ? { ...state, activeTabId: id, groups: expandGroup(state.groups, tab.groupId) } : state;
}

/** Return the tabs the strip shows, which leaves out those of collapsed groups. */
export function expandedWorkspaceTabs(
  state: { tabs: readonly WorkspaceTab[]; groups: readonly WorkspaceTabGroup[] },
): readonly WorkspaceTab[] {
  const collapsed = new Set(state.groups.filter((group) => group.collapsed).map((group) => group.id));
  return collapsed.size === 0 ? state.tabs : state.tabs.filter((tab) => tab.groupId === null || !collapsed.has(tab.groupId));
}

export function canAddWorkspaceTab(state: WorkspaceTabsState): boolean {
  return state.tabs.length < MAX_WORKSPACE_TABS;
}

/** Whether the strip has room for `count` more tabs. */
export function canAddWorkspaceTabs(state: WorkspaceTabsState, count: number): boolean {
  return state.tabs.length + count <= MAX_WORKSPACE_TABS;
}

/** Where a new tab goes: the end, right after the active tab, or right after a given tab. */
export type WorkspaceTabInsertPosition = "end" | "after-active" | { afterId: string };

/**
 * Insert a tab, activating it unless `activate` is false. A position after a tab that no longer exists
 * falls back to after the active tab, and a position after a tab in a split lands after the whole split.
 * A tab inserted after a grouped tab joins its group, as a browser opens a tab from a grouped tab; a tab after a
 * pinned tab lands right after the pinned tabs. Returns the same state when the tab limit is reached.
 */
export function insertWorkspaceTab(
  state: WorkspaceTabsState,
  tab: WorkspaceTab,
  position: WorkspaceTabInsertPosition,
  activate = true,
): WorkspaceTabsState {
  if (!canAddWorkspaceTab(state)) return state;
  const tabs = [...state.tabs];
  const anchorId = tabBlockIds(state, typeof position === "object" ? position.afterId : state.activeTabId).at(-1);
  const anchorIndex = tabs.findIndex((candidate) => candidate.id === anchorId);
  const activeBlockEnd = tabBlockIds(state, state.activeTabId).at(-1);
  const activeIndex = tabs.findIndex((candidate) => candidate.id === activeBlockEnd);
  const afterIndex = anchorIndex >= 0 ? anchorIndex : activeIndex;
  const index = position !== "end" && afterIndex >= 0 ? afterIndex + 1 : tabs.length;
  const anchor = position !== "end" ? tabs[afterIndex] : undefined;
  tabs.splice(index, 0, anchor?.groupId ? { ...tab, pinned: false, groupId: anchor.groupId } : tab);
  return normalizeWorkspaceTabs({ ...state, tabs, activeTabId: activate ? tab.id : state.activeTabId });
}

/** Replace one tab, returning the same state when nothing changed. */
export function updateWorkspaceTab(
  state: WorkspaceTabsState,
  id: string,
  patch: Partial<Omit<WorkspaceTab, "id">>,
): WorkspaceTabsState {
  const index = state.tabs.findIndex((tab) => tab.id === id);
  if (index < 0) return state;
  const current = state.tabs[index];
  const next = { ...current, ...patch };
  if (
    next.title === current.title
    && next.projectTitle === current.projectTitle
    && next.pinned === current.pinned
    && next.groupId === current.groupId
    && sameTabLocation(next.location, current.location)
  ) return state;
  const tabs = [...state.tabs];
  tabs[index] = next;
  const updated = { ...state, tabs };
  return next.pinned === current.pinned && next.groupId === current.groupId ? updated : normalizeWorkspaceTabs(updated);
}

/** Remember a closed tab for reopening. A new tab that never went anywhere has nothing to reopen. */
function rememberClosed(
  closed: readonly ClosedWorkspaceTab[],
  tab: WorkspaceTab,
  index: number,
): ClosedWorkspaceTab[] {
  if (!tab.location) return [...closed];
  const entry: ClosedWorkspaceTab = {
    location: tab.location,
    title: tab.title,
    projectTitle: tab.projectTitle,
    index,
  };
  return [entry, ...closed].slice(0, MAX_CLOSED_WORKSPACE_TABS);
}

/** Remember closed tabs at the end of the list, for example the tabs of a window that closed. */
export function rememberClosedWorkspaceTabs(
  state: WorkspaceTabsState,
  tabs: readonly WorkspaceTab[],
): WorkspaceTabsState {
  if (tabs.length === 0) return state;
  let closed = state.closed;
  for (const tab of tabs) closed = rememberClosed(closed, tab, state.tabs.length);
  return { ...state, closed };
}

/**
 * Pick the tab that takes focus when one closes or leaves: the other tab of its split, else its right neighbor,
 * else its left one, passing over collapsed groups while any other tab remains.
 */
function neighborTabId(state: WorkspaceTabsState, id: string): string | null {
  const partner = workspaceSplitPartnerId(state, id);
  if (partner) return partner;
  return nearestTabId(expandedWorkspaceTabs(state), state, [id]) ?? nearestTabId(state.tabs, state, [id]);
}

/** Return the candidate nearest after the run of tabs `ids`, else the nearest before it. */
function nearestTabId(
  candidates: readonly WorkspaceTab[],
  state: WorkspaceTabsState,
  ids: readonly string[],
): string | null {
  const order = new Map(state.tabs.map((tab, index) => [tab.id, index]));
  const start = Math.min(...ids.map((id) => order.get(id) ?? Infinity));
  const others = candidates.filter((tab) => !ids.includes(tab.id));
  const after = others.find((tab) => (order.get(tab.id) ?? -1) > start);
  return (after ?? others.at(-1))?.id ?? null;
}

/**
 * Show the neighbor of the active tab `id` while `id` is pulled out of the strip, keeping its slot. Any other
 * tab, or a tab alone in its window, leaves the state unchanged.
 */
export function showWorkspaceTabNeighbor(state: WorkspaceTabsState, id: string): WorkspaceTabsState {
  if (state.activeTabId !== id) return state;
  const neighbor = neighborTabId(state, id);
  return neighbor ? activateWorkspaceTab(state, neighbor) : state;
}

/**
 * Close a tab and remember it for reopening. Returns null when it is the window's last tab, which the
 * caller turns into closing the window.
 */
export function closeWorkspaceTab(state: WorkspaceTabsState, id: string): WorkspaceTabsState | null {
  const index = state.tabs.findIndex((tab) => tab.id === id);
  if (index < 0) return state;
  if (state.tabs.length <= 1) return null;
  const tab = state.tabs[index];
  const without = takeWorkspaceTab(state, id);
  return without && { ...without, closed: rememberClosed(state.closed, tab, index) };
}

/**
 * Remove a tab without remembering it, as when it moves to another window, ending its split. Returns null when
 * it is the window's last tab, so the window has nothing left to show.
 */
export function takeWorkspaceTab(state: WorkspaceTabsState, id: string): WorkspaceTabsState | null {
  if (!state.tabs.some((tab) => tab.id === id)) return state;
  const tabs = state.tabs.filter((candidate) => candidate.id !== id);
  if (tabs.length === 0) return null;
  const activeTabId = state.activeTabId === id ? neighborTabId(state, id) ?? tabs[0].id : state.activeTabId;
  const splits = state.splits.filter((split) => !split.tabIds.includes(id));
  return normalizeWorkspaceTabs({ ...state, tabs, activeTabId, splits });
}

/**
 * Move a tab before or after another one. A tab in a split moves together with its partner, and a target in a
 * split stands for the whole split, so nothing lands between the two. The moved tabs take the target's pinning and
 * group, so dropping a tab among a group's tabs adds it to the group and dropping it among pinned tabs pins it.
 */
export function moveWorkspaceTab(
  state: WorkspaceTabsState,
  id: string,
  targetId: string,
  placement: WorkspaceTabPlacement,
): WorkspaceTabsState {
  const block = tabBlockIds(state, id);
  if (block.includes(targetId)) return state;
  const target = state.tabs.find((tab) => tab.id === targetId);
  if (!target) return state;
  const moving = state.tabs
    .filter((tab) => block.includes(tab.id))
    .map((tab) => (
      tab.pinned === target.pinned && tab.groupId === target.groupId
        ? tab
        : { ...tab, pinned: target.pinned, groupId: target.groupId }
    ));
  if (moving.length === 0) return state;
  const targetBlock = tabBlockIds(state, targetId);
  const anchorId = placement === "before" ? targetBlock[0] : targetBlock[targetBlock.length - 1];
  const tabs = state.tabs.filter((tab) => !block.includes(tab.id));
  const targetIndex = tabs.findIndex((tab) => tab.id === anchorId);
  if (targetIndex < 0) return state;
  tabs.splice(placement === "before" ? targetIndex : targetIndex + 1, 0, ...moving);
  if (tabs.every((tab, index) => tab === state.tabs[index])) return state;
  return normalizeWorkspaceTabs({ ...state, tabs });
}

/** Where a run of tabs lands: before or after other tabs, and the pinning and group it takes there. */
export interface WorkspaceTabsPlace {
  anchorIds: readonly string[];
  placement: WorkspaceTabPlacement;
  pinned: boolean;
  groupId: string | null;
}

/**
 * Move `ids`, with their split partners, as one run before the first of `place.anchorIds` or after the last of them,
 * giving them the place's pinning and group. It drops a tab beside a whole group without joining it, or moves a
 * group's tabs together. `restoredGroup` brings back the group the tabs return to when it was dropped with its last
 * tab. Returns the same state when nothing moves.
 */
export function placeWorkspaceTabs(
  state: WorkspaceTabsState,
  ids: readonly string[],
  place: WorkspaceTabsPlace,
  restoredGroup: WorkspaceTabGroup | null = null,
): WorkspaceTabsState {
  const moving = new Set(ids.flatMap((id) => tabBlockIds(state, id)));
  const anchors = state.tabs.filter((tab) => place.anchorIds.includes(tab.id) && !moving.has(tab.id));
  if (moving.size === 0 || anchors.length === 0) return state;
  const anchorId = place.placement === "before" ? anchors[0].id : anchors[anchors.length - 1].id;
  const run = state.tabs
    .filter((tab) => moving.has(tab.id))
    .map((tab) => (
      tab.pinned === place.pinned && tab.groupId === place.groupId
        ? tab
        : { ...tab, pinned: place.pinned, groupId: place.groupId }
    ));
  const tabs = state.tabs.filter((tab) => !moving.has(tab.id));
  const anchorIndex = tabs.findIndex((tab) => tab.id === anchorId);
  tabs.splice(place.placement === "before" ? anchorIndex : anchorIndex + 1, 0, ...run);
  if (tabs.every((tab, index) => tab === state.tabs[index])) return state;
  const missing = restoredGroup && restoredGroup.id === place.groupId
    && !state.groups.some((group) => group.id === restoredGroup.id);
  return normalizeWorkspaceTabs({ ...state, tabs, groups: missing ? [...state.groups, restoredGroup] : state.groups });
}

/**
 * Show `addedId` beside `currentId` and keep `currentId` active. A tab already in a split leaves it first. When
 * `currentId` is in a split, `addedId` takes its partner's side, keeping the layout, and the partner stays in the
 * strip right after the new split.
 */
export function splitWorkspaceTabs(state: WorkspaceTabsState, currentId: string, addedId: string): WorkspaceTabsState {
  if (currentId === addedId) return state;
  if (!state.tabs.some((tab) => tab.id === currentId) || !state.tabs.some((tab) => tab.id === addedId)) return state;
  const existing = workspaceTabSplit(state, currentId);
  const currentFirst = existing ? existing.tabIds[0] === currentId : true;
  const unsplit = {
    ...state,
    splits: state.splits.filter((split) => !split.tabIds.includes(currentId) && !split.tabIds.includes(addedId)),
  };
  const placed = moveWorkspaceTab(unsplit, addedId, currentId, currentFirst ? "after" : "before");
  const split: WorkspaceTabSplit = {
    tabIds: currentFirst ? [currentId, addedId] : [addedId, currentId],
    orientation: existing?.orientation ?? "side-by-side",
    ratio: existing?.ratio ?? DEFAULT_SPLIT_RATIO,
  };
  return normalizeWorkspaceTabs({ ...placed, activeTabId: currentId, splits: [...placed.splits, split] });
}

/**
 * The set of view stores a shown tab reads and restores. A window has one primary set; the second tab of a split
 * whose tabs would otherwise share stores takes a secondary set of its own.
 */
export type WorkspacePaneScope = "primary" | "secondary";

/**
 * Whether two locations show through the same stores: tabs of one kind, the same view, such as Notes inside
 * a project and on its own, or two views that follow the selected project, which every view except Calendar does.
 */
export function sharesViewStores(
  a: WorkspaceTabLocation,
  b: WorkspaceTabLocation,
  paneView: (location: WorkspaceTabLocation) => View,
): boolean {
  if (a.kind === b.kind || paneView(a) === paneView(b)) return true;
  return a.kind !== "calendar" && b.kind !== "calendar";
}

/**
 * The shown tab that takes the secondary stores, or null when the shown tabs use different stores. A tab that
 * already has them keeps them while it shows, so focusing either pane never swaps what a pane shows through;
 * otherwise the partner takes them, leaving the primary stores with the tab that showed before the split.
 */
export function secondaryScopeTabId(
  active: WorkspaceTab,
  partner: WorkspaceTab | null,
  current: string | null,
  paneView: (location: WorkspaceTabLocation) => View,
): string | null {
  if (!partner?.location || !active.location) return null;
  if (!sharesViewStores(active.location, partner.location, paneView)) return null;
  return current === active.id || current === partner.id ? current : partner.id;
}

/** End the split `id` belongs to, keeping both tabs where they are. */
export function unsplitWorkspaceTab(state: WorkspaceTabsState, id: string): WorkspaceTabsState {
  const split = workspaceTabSplit(state, id);
  return split ? { ...state, splits: state.splits.filter((candidate) => candidate !== split) } : state;
}

function replaceSplit(
  state: WorkspaceTabsState,
  id: string,
  change: (split: WorkspaceTabSplit) => WorkspaceTabSplit,
): WorkspaceTabsState {
  const split = workspaceTabSplit(state, id);
  if (!split) return state;
  const next = change(split);
  if (
    next.tabIds[0] === split.tabIds[0]
    && next.orientation === split.orientation
    && next.ratio === split.ratio
  ) return state;
  return { ...state, splits: state.splits.map((candidate) => candidate === split ? next : candidate) };
}

/** Swap which side of its split each tab shows on, along with their order in the strip. */
export function swapWorkspaceSplit(state: WorkspaceTabsState, id: string): WorkspaceTabsState {
  const split = workspaceTabSplit(state, id);
  if (!split) return state;
  const [first, second] = split.tabIds;
  const tabs = [...state.tabs];
  const firstIndex = tabs.findIndex((tab) => tab.id === first);
  const secondIndex = tabs.findIndex((tab) => tab.id === second);
  [tabs[firstIndex], tabs[secondIndex]] = [tabs[secondIndex], tabs[firstIndex]];
  const swapped = replaceSplit(state, id, (current) => ({
    ...current,
    tabIds: [second, first],
    ratio: clampSplitRatio(1 - current.ratio),
  }));
  return { ...swapped, tabs };
}

export function setWorkspaceSplitOrientation(
  state: WorkspaceTabsState,
  id: string,
  orientation: WorkspaceSplitOrientation,
): WorkspaceTabsState {
  return replaceSplit(state, id, (split) => ({ ...split, orientation }));
}

/** Set the share of the space the first tab of a split takes, kept within the bounds either tab needs. */
export function resizeWorkspaceSplit(state: WorkspaceTabsState, id: string, ratio: number): WorkspaceTabsState {
  return replaceSplit(state, id, (split) => ({ ...split, ratio: clampSplitRatio(ratio) }));
}

/**
 * Pin or unpin a tab. Pinning ends its split and takes it out of its group; it moves to the end of the pinned
 * tabs, and an unpinned tab moves to the start of the others.
 */
export function setWorkspaceTabPinned(state: WorkspaceTabsState, id: string, pinned: boolean): WorkspaceTabsState {
  const tab = state.tabs.find((candidate) => candidate.id === id);
  if (!tab || tab.pinned === pinned) return state;
  const unsplit = pinned ? unsplitWorkspaceTab(state, id) : state;
  return updateWorkspaceTab(unsplit, id, { pinned, groupId: null });
}

/**
 * Put a copy of a tab right after it, or after its split, in its group and pinned alike. The copy is activated
 * unless `activate` is false. Returns the same state when the tab limit is reached.
 */
export function duplicateWorkspaceTab(
  state: WorkspaceTabsState,
  id: string,
  copyId: string,
  activate = true,
): WorkspaceTabsState {
  const tab = state.tabs.find((candidate) => candidate.id === id);
  if (!tab) return state;
  const copy: WorkspaceTab = { ...tab, id: copyId };
  if (!canAddWorkspaceTab(state)) return state;
  const tabs = [...state.tabs];
  const blockEnd = tabBlockIds(state, id).at(-1);
  tabs.splice(tabs.findIndex((candidate) => candidate.id === blockEnd) + 1, 0, copy);
  return normalizeWorkspaceTabs({ ...state, tabs, activeTabId: activate ? copyId : state.activeTabId });
}

/** Return the group a tab belongs to, or null. */
export function workspaceTabGroup(state: WorkspaceTabsState, id: string): WorkspaceTabGroup | null {
  const groupId = state.tabs.find((tab) => tab.id === id)?.groupId;
  return groupId ? state.groups.find((group) => group.id === groupId) ?? null : null;
}

/** Return the palette slot a new group takes: the first group color no group uses yet, cycling when all are taken. */
export function nextWorkspaceTabGroupColor(groups: readonly WorkspaceTabGroup[]): EventColor {
  const unused = WORKSPACE_TAB_GROUP_COLORS.find((color) => !groups.some((group) => group.color === color));
  return unused ?? WORKSPACE_TAB_GROUP_COLORS[groups.length % WORKSPACE_TAB_GROUP_COLORS.length];
}

function groupTitle(title: string): string {
  return title.trim().slice(0, MAX_GROUP_TITLE_LENGTH);
}

/** The tabs that join a group with `ids`: those tabs and their split partners. */
function withSplitPartners(state: WorkspaceTabsState, ids: readonly string[]): Set<string> {
  return new Set(ids.flatMap((id) => tabBlockIds(state, id)));
}

/**
 * Put tabs in a new group, together with their split partners. The group sits where the first of them is, and
 * pinned tabs are unpinned to join it. Returns the same state when no tab exists or the group id is taken.
 */
export function createWorkspaceTabGroup(
  state: WorkspaceTabsState,
  tabIds: readonly string[],
  group: WorkspaceTabGroup,
): WorkspaceTabsState {
  if (state.groups.some((candidate) => candidate.id === group.id)) return state;
  const members = withSplitPartners(state, tabIds);
  const first = state.tabs.find((tab) => members.has(tab.id));
  if (!first) return state;
  const joined = state.tabs.map((tab) => (members.has(tab.id) ? { ...tab, pinned: false, groupId: group.id } : tab));
  const rest = joined.filter((tab) => !members.has(tab.id));
  const anchor = joined.findIndex((tab) => tab.id === first.id);
  const before = joined.slice(0, anchor).filter((tab) => !members.has(tab.id));
  const tabs = [...before, ...joined.filter((tab) => members.has(tab.id)), ...rest.slice(before.length)];
  const created = { ...group, title: groupTitle(group.title) };
  return normalizeWorkspaceTabs({ ...state, tabs, groups: [...state.groups, created] });
}

/** Rename a group, or recolor it, returning the same state when nothing changed. */
export function editWorkspaceTabGroup(
  state: WorkspaceTabsState,
  groupId: string,
  patch: Partial<Pick<WorkspaceTabGroup, "title" | "color">>,
): WorkspaceTabsState {
  const group = state.groups.find((candidate) => candidate.id === groupId);
  if (!group) return state;
  const next = { ...group, ...patch, title: patch.title === undefined ? group.title : groupTitle(patch.title) };
  if (next.title === group.title && next.color === group.color) return state;
  return { ...state, groups: state.groups.map((candidate) => (candidate === group ? next : candidate)) };
}

/**
 * Show the nearest tab outside a group while the group is pulled out of the strip or collapses, passing over collapsed
 * groups. The state stays the same when the group does not hold the active tab or no such tab exists.
 */
export function showWorkspaceTabOutsideGroup(state: WorkspaceTabsState, groupId: string): WorkspaceTabsState {
  const memberIds = workspaceTabGroupTabIds(state, groupId);
  if (!memberIds.includes(state.activeTabId)) return state;
  const shown = nearestTabId(expandedWorkspaceTabs(state), state, memberIds);
  return shown ? activateWorkspaceTab(state, shown) : state;
}

/**
 * Collapse a group to its label, or expand it. Collapsing the active tab's group shows the nearest tab outside it
 * first, passing over collapsed groups, and leaves the state unchanged when there is none.
 */
export function setWorkspaceTabGroupCollapsed(
  state: WorkspaceTabsState,
  groupId: string,
  collapsed: boolean,
): WorkspaceTabsState {
  const group = state.groups.find((candidate) => candidate.id === groupId);
  if (!group || group.collapsed === collapsed) return state;
  const { activeTabId } = collapsed ? showWorkspaceTabOutsideGroup(state, groupId) : state;
  if (collapsed && workspaceTabGroupTabIds(state, groupId).includes(activeTabId)) return state;
  const groups = state.groups.map((candidate) => (candidate === group ? { ...group, collapsed } : candidate));
  return { ...state, activeTabId, groups };
}

/**
 * Return a window state that holds only a group's tabs, with their splits, as when the group moves to a window of its
 * own. Returns null when the group has no tabs.
 */
export function workspaceTabGroupWindowState(state: WorkspaceTabsState, groupId: string): WorkspaceTabsState | null {
  const tabs = state.tabs.filter((tab) => tab.groupId === groupId);
  if (tabs.length === 0) return null;
  const activeTabId = tabs.some((tab) => tab.id === state.activeTabId) ? state.activeTabId : tabs[0].id;
  return normalizeWorkspaceTabs({ ...state, tabs, activeTabId, closed: [] });
}

/**
 * Add a group that comes from another window, given as that window's {@link workspaceTabGroupWindowState}, at `place`.
 * The group's tab shows, unless the group arrives `collapsed`, which leaves the shown tab as it is. Tabs already here
 * are not added twice. Returns the same state when the strip lacks room for the whole group.
 */
export function adoptWorkspaceTabGroup(
  state: WorkspaceTabsState,
  moved: WorkspaceTabsState,
  place: WorkspaceTabsPlace,
  collapsed: boolean,
): WorkspaceTabsState {
  const held = new Set(state.tabs.map((tab) => tab.id));
  const arriving = moved.tabs.filter((tab) => !held.has(tab.id));
  if (arriving.length === 0 || !canAddWorkspaceTabs(state, arriving.length)) return state;
  const added = normalizeWorkspaceTabs({
    ...state,
    tabs: [...state.tabs, ...arriving],
    activeTabId: collapsed ? state.activeTabId : moved.activeTabId,
    splits: [...state.splits, ...moved.splits],
    groups: [...state.groups, ...moved.groups.map((group) => ({ ...group, collapsed }))],
  });
  return placeWorkspaceTabs(added, arriving.map((tab) => tab.id), place);
}

/**
 * Add a tab, with its split partner, to the end of an existing group, or take it out of its group with
 * `groupId` null, which places it right after the group.
 */
export function setWorkspaceTabGroup(
  state: WorkspaceTabsState,
  id: string,
  groupId: string | null,
): WorkspaceTabsState {
  const tab = state.tabs.find((candidate) => candidate.id === id);
  if (!tab || tab.groupId === groupId) return state;
  if (groupId !== null && !state.groups.some((group) => group.id === groupId)) return state;
  const members = withSplitPartners(state, [id]);
  const leftGroup = groupId ?? tab.groupId;
  const changed = state.tabs.map((candidate) => (
    members.has(candidate.id) ? { ...candidate, pinned: false, groupId } : candidate
  ));
  const moving = changed.filter((candidate) => members.has(candidate.id));
  const rest = changed.filter((candidate) => !members.has(candidate.id));
  const lastOfGroup = rest.findLastIndex((candidate) => candidate.groupId === leftGroup);
  if (lastOfGroup < 0) return normalizeWorkspaceTabs({ ...state, tabs: changed });
  rest.splice(lastOfGroup + 1, 0, ...moving);
  return normalizeWorkspaceTabs({ ...state, tabs: rest });
}

/** Take every tab out of a group and drop the group, keeping the tabs where they are. */
export function ungroupWorkspaceTabGroup(state: WorkspaceTabsState, groupId: string): WorkspaceTabsState {
  if (!state.groups.some((group) => group.id === groupId)) return state;
  const tabs = state.tabs.map((tab) => (tab.groupId === groupId ? { ...tab, groupId: null } : tab));
  return normalizeWorkspaceTabs({ ...state, tabs, groups: state.groups.filter((group) => group.id !== groupId) });
}

/** Return the ids of a group's tabs, in strip order. */
export function workspaceTabGroupTabIds(state: WorkspaceTabsState, groupId: string): string[] {
  return state.tabs.filter((tab) => tab.groupId === groupId).map((tab) => tab.id);
}

/** Return the ids of the tabs after a tab and its split, which "Close tabs to the right" closes. */
export function workspaceTabIdsAfter(state: WorkspaceTabsState, id: string): string[] {
  const blockEnd = tabBlockIds(state, id).at(-1);
  const index = state.tabs.findIndex((tab) => tab.id === blockEnd);
  return index < 0 ? [] : state.tabs.slice(index + 1).map((tab) => tab.id);
}

/**
 * Close several tabs, remembering each for reopening, nearest the end first so their former positions stay right.
 * Returns null when no tab would remain, which the caller turns into closing the window.
 */
export function closeWorkspaceTabs(state: WorkspaceTabsState, ids: readonly string[]): WorkspaceTabsState | null {
  const closing = new Set(ids);
  if (state.tabs.every((tab) => closing.has(tab.id))) return null;
  let next = state;
  for (const tab of [...state.tabs].reverse()) {
    if (!closing.has(tab.id)) continue;
    const closed = closeWorkspaceTab(next, tab.id);
    if (closed) next = closed;
  }
  return next;
}

/**
 * Close tabs where closing every tab leaves `blank` in their place, as a phone browser does, so the window always
 * has a tab. The closed tabs are remembered, so they can be reopened.
 */
export function closeWorkspaceTabsToNewTab(
  state: WorkspaceTabsState,
  ids: readonly string[],
  blank: WorkspaceTab,
): WorkspaceTabsState {
  const closing = new Set(ids);
  if (!state.tabs.every((tab) => closing.has(tab.id))) return closeWorkspaceTabs(state, ids) ?? state;
  const withBlank = normalizeWorkspaceTabs({ ...state, tabs: [...state.tabs, blank], activeTabId: blank.id });
  return closeWorkspaceTabs(withBlank, ids) ?? withBlank;
}

/** Reopen a remembered tab at its former position, the most recent one by default. */
export function reopenWorkspaceTab(
  state: WorkspaceTabsState,
  createId: WorkspaceTabIdFactory,
  closedIndex = 0,
): { state: WorkspaceTabsState; tab: WorkspaceTab } | null {
  const entry = state.closed[closedIndex];
  if (!entry || !canAddWorkspaceTab(state)) return null;
  const tab = createWorkspaceTab(createId(), entry.location, {
    title: entry.title,
    projectTitle: entry.projectTitle,
  });
  const tabs = [...state.tabs];
  tabs.splice(Math.min(entry.index, tabs.length), 0, tab);
  const closed = state.closed.filter((_, index) => index !== closedIndex);
  return { state: normalizeWorkspaceTabs({ ...state, tabs, activeTabId: tab.id, closed }), tab };
}

/** Return the tab next to the active one, wrapping around the ends and passing over collapsed groups. */
export function relativeWorkspaceTabId(state: WorkspaceTabsState, direction: -1 | 1): string | null {
  const tabs = expandedWorkspaceTabs(state);
  if (tabs.length === 0) return null;
  const index = Math.max(0, tabs.findIndex((tab) => tab.id === state.activeTabId));
  return tabs[(index + direction + tabs.length) % tabs.length].id;
}

/**
 * Return the tab at a zero-based position among those the strip shows; the ninth position always means the last one.
 */
export function workspaceTabIdAtPosition(state: WorkspaceTabsState, index: number): string | null {
  const tabs = expandedWorkspaceTabs(state);
  if (index === 8) return tabs.at(-1)?.id ?? null;
  return tabs[index]?.id ?? null;
}

function boundedId(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 && value.length <= MAX_ID_LENGTH ? value : null;
}

function optionalId(value: unknown): string | null | undefined {
  if (value === null || value === undefined) return null;
  return boundedId(value) ?? undefined;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const NOTES_PLACE_TYPES: readonly ProjectContentPlace["type"][] = ["notes-page"];
const CHAT_PLACE_TYPES: readonly ProjectContentPlace["type"][] = ["chat-channel", "chat-reply-thread"];

function parseTabItem(value: unknown, kind: Exclude<View, "calendar">): WorkspaceTabItem | null | undefined {
  if (kind === "notes") return parseContentPlace(value, NOTES_PLACE_TYPES);
  if (kind === "chat") return parseContentPlace(value, CHAT_PLACE_TYPES);
  if (value === null || value === undefined) return null;
  if (!isRecord(value)) return undefined;
  const id = boundedId(value.id);
  const place = parseContentPlace(value.place, [...NOTES_PLACE_TYPES, ...CHAT_PLACE_TYPES]);
  if (!id || value.type !== "project-view" || place === undefined) return undefined;
  return place ? { type: "project-view", id, place } : { type: "project-view", id };
}

function parseContentPlace(
  value: unknown,
  types: readonly ProjectContentPlace["type"][],
): ProjectContentPlace | null | undefined {
  if (value === null || value === undefined) return null;
  if (!isRecord(value)) return undefined;
  const id = boundedId(value.id);
  const type = types.find((candidate) => candidate === value.type);
  if (!id || !type) return undefined;
  if (type !== "chat-reply-thread") return { type, id };
  const channelId = boundedId(value.channelId);
  return channelId ? { type, id, channelId } : undefined;
}

/** Validate an untrusted location, rejecting items that do not belong to its kind. */
export function parseWorkspaceTabLocation(value: unknown): WorkspaceTabLocation | null {
  if (!isRecord(value) || !isView(value.kind)) return null;
  const kind = value.kind;
  if (kind === "calendar") return kindLocation(kind);
  const projectId = optionalId(value.projectId);
  const item = parseTabItem(value.item, kind);
  if (projectId === undefined || item === undefined) return null;
  return { kind, projectId, item };
}

function parseTitle(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value.slice(0, MAX_TITLE_LENGTH) : null;
}

/** Validate one untrusted tab, such as a tab moved in from another window. */
export function parseWorkspaceTab(value: unknown, availableKinds: readonly View[]): WorkspaceTab | null {
  if (!isRecord(value)) return null;
  const id = boundedId(value.id);
  const location = value.location === null ? null : parseWorkspaceTabLocation(value.location);
  if (!id || (value.location !== null && (!location || !availableKinds.includes(location.kind)))) return null;
  return createWorkspaceTab(id, location, {
    title: parseTitle(value.title),
    projectTitle: parseTitle(value.projectTitle),
    pinned: value.pinned === true,
    groupId: optionalId(value.groupId) ?? null,
  });
}

/** Validate a tab group from outside this window, such as a saved one. */
export function parseWorkspaceTabGroup(value: unknown): WorkspaceTabGroup | null {
  if (!isRecord(value)) return null;
  const id = boundedId(value.id);
  const color = value.color;
  if (!id || typeof value.title !== "string") return null;
  if (typeof color !== "number" || !Number.isInteger(color) || color < 0 || color >= PALETTE_SIZE) return null;
  return { id, title: groupTitle(value.title), color, collapsed: value.collapsed === true };
}

function parseClosedTab(value: unknown, availableKinds: readonly View[]): ClosedWorkspaceTab | null {
  if (!isRecord(value)) return null;
  const location = parseWorkspaceTabLocation(value.location);
  const index = typeof value.index === "number" && Number.isInteger(value.index) && value.index >= 0
    ? Math.min(value.index, MAX_WORKSPACE_TABS)
    : null;
  if (!location || index === null || !availableKinds.includes(location.kind)) return null;
  return {
    location,
    title: parseTitle(value.title),
    projectTitle: parseTitle(value.projectTitle),
    index,
  };
}

/**
 * Labels of the windows besides the main one that saved tabs, read from the storage keys under `prefix`.
 * The main window's key and keys nested deeper than one label are left out.
 */
export function savedWindowLabels(keys: Iterable<string>, prefix: string): string[] {
  const labels: string[] = [];
  for (const key of keys) {
    if (!key.startsWith(prefix)) continue;
    const label = key.slice(prefix.length);
    if (label.length > 0 && !label.includes(":")) labels.push(label);
  }
  return labels;
}

/**
 * Validate a window's persisted tabs. Returns null when nothing usable remains. The reopen history is saved
 * apart, shared by every window, so the state comes back without it.
 */
export function parseWorkspaceTabsState(
  value: unknown,
  availableKinds: readonly View[],
): WorkspaceTabsState | null {
  if (!isRecord(value) || !Array.isArray(value.tabs)) return null;
  const seen = new Set<string>();
  const tabs = value.tabs.slice(0, MAX_WORKSPACE_TABS).flatMap((entry) => {
    const tab = parseWorkspaceTab(entry, availableKinds);
    if (!tab || seen.has(tab.id)) return [];
    seen.add(tab.id);
    return [tab];
  });
  if (tabs.length === 0) return null;
  const activeTabId = tabs.find((tab) => tab.id === value.activeTabId)?.id ?? tabs[0].id;
  const splits = Array.isArray(value.splits) ? value.splits.flatMap((entry) => parseSplit(entry) ?? []) : [];
  const groups = Array.isArray(value.groups) ? value.groups.flatMap((entry) => parseWorkspaceTabGroup(entry) ?? []) : [];
  return normalizeWorkspaceTabs({ tabs, activeTabId, closed: [], splits, groups });
}

/**
 * Validate a group sent by another window with its tabs and splits. Returns null unless every tab is usable and
 * belongs to the one group, since a group only moves whole.
 */
export function parseWorkspaceTabGroupWindow(
  value: unknown,
  availableKinds: readonly View[],
): WorkspaceTabsState | null {
  const state = parseWorkspaceTabsState(value, availableKinds);
  if (!state || !isRecord(value) || !Array.isArray(value.tabs) || value.tabs.length !== state.tabs.length) return null;
  const [group, ...others] = state.groups;
  if (!group || others.length > 0) return null;
  return state.tabs.every((tab) => tab.groupId === group.id) ? state : null;
}

function parseSplit(value: unknown): WorkspaceTabSplit | null {
  if (!isRecord(value) || !Array.isArray(value.tabIds) || value.tabIds.length !== 2) return null;
  const first = boundedId(value.tabIds[0]);
  const second = boundedId(value.tabIds[1]);
  const orientation = SPLIT_ORIENTATIONS.find((candidate) => candidate === value.orientation);
  if (!first || !second || !orientation || typeof value.ratio !== "number") return null;
  return { tabIds: [first, second], orientation, ratio: clampSplitRatio(value.ratio) };
}

/** Return the persisted shape of a window's tabs, without the shared reopen history. */
export function serializeWorkspaceTabsState(state: WorkspaceTabsState): string {
  return JSON.stringify({
    tabs: state.tabs,
    activeTabId: state.activeTabId,
    splits: state.splits,
    groups: state.groups,
  });
}

/** Validate the persisted reopen history that every window shares, keeping only valid entries. */
export function parseClosedWorkspaceTabs(value: unknown, availableKinds: readonly View[]): ClosedWorkspaceTab[] {
  if (!Array.isArray(value)) return [];
  return value.slice(0, MAX_CLOSED_WORKSPACE_TABS).flatMap((entry) => {
    const parsed = parseClosedTab(entry, availableKinds);
    return parsed ? [parsed] : [];
  });
}

/** Return the persisted shape of the shared reopen history. */
export function serializeClosedWorkspaceTabs(closed: readonly ClosedWorkspaceTab[]): string {
  return JSON.stringify(closed.slice(0, MAX_CLOSED_WORKSPACE_TABS));
}
