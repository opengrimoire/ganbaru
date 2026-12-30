import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { availableAppViews, type View } from "$lib/navigation";
import { getNavigation, registerNavigationRouter, type NavigationRouterRegistration } from "$lib/stores/navigation.svelte";
import { activeVaultIdentity, onActiveVaultIdentityChange } from "$lib/vault/active-vault";
import { reportNotesHeldEditFailure } from "$lib/stores/notes/held-edit-notice.svelte";
import { holdForRead } from "$lib/utils/held-read";
import type {
  ScreenPoint,
  TabGroupClaim,
  TabGroupDragStarted,
  TabGroupRelease,
  TabGroupTransfer,
  TabDragGrab,
  TabDragOutcome,
  TabWindowClaim,
  TabWindowDrag,
  TabWindowDragEnded,
  TabWindowTransfer,
  WorkspaceTabWindows,
} from "$lib/windows/tab-windows";
import {
  activateWorkspaceTab,
  activeWorkspaceTab,
  adoptWorkspaceTabGroup,
  canAddWorkspaceTab,
  canAddWorkspaceTabs,
  closeWorkspaceTab,
  closeWorkspaceTabs,
  closeWorkspaceTabsToNewTab,
  createWorkspaceTabGroup,
  duplicateWorkspaceTab,
  editWorkspaceTabGroup,
  nextWorkspaceTabGroupColor,
  setWorkspaceTabGroup,
  setWorkspaceTabPinned,
  ungroupWorkspaceTabGroup,
  workspaceTabGroupTabIds,
  workspaceTabIdsAfter,
  createWorkspaceTab,
  defaultWorkspaceTabsState,
  insertWorkspaceTab,
  kindLocation,
  placeWorkspaceTabs,
  normalizeWorkspaceTabs,
  parseClosedWorkspaceTabs,
  parseWorkspaceTabsState,
  relativeWorkspaceTabId,
  rememberClosedWorkspaceTabs,
  reopenWorkspaceTab,
  resizeWorkspaceSplit,
  savedWindowLabels,
  serializeClosedWorkspaceTabs,
  serializeWorkspaceTabsState,
  setWorkspaceSplitOrientation,
  setWorkspaceTabGroupCollapsed,
  secondaryScopeTabId,
  showWorkspaceTabNeighbor,
  showWorkspaceTabOutsideGroup,
  splitWorkspaceTabs,
  swapWorkspaceSplit,
  takeWorkspaceTab,
  unsplitWorkspaceTab,
  updateWorkspaceTab,
  workspaceSplitPartnerId,
  workspaceTabGroupWindowState,
  workspaceTabIdAtPosition,
  workspaceTabSplit,
  sameTabLocation,
  type ClosedWorkspaceTab,
  type WorkspacePaneScope,
  type WorkspaceSplitOrientation,
  type WorkspaceTab,
  type WorkspaceTabInsertPosition,
  type WorkspaceTabLocation,
  type WorkspaceTabsPlace,
  type WorkspaceTabGroup,
  type WorkspaceTabSplit,
  type WorkspaceTabsState,
} from "$lib/workspace-tabs/model";
import {
  IDLE_TAB_DRAG,
  arrivalTarget,
  ownsTabDrag,
  shouldAskForTab,
  transitionTabDrag,
  type LiveTabDrag,
  type TabDragEvent,
  type TabDragState,
  type TabDropTarget,
} from "$lib/workspace-tabs/drag-state";

/** Reads and restores the view stores that a tab location describes. */
export interface WorkspaceLocationAdapter {
  /**
   * Where the stores behind a kind are now, in the primary pane scope unless `scope` says otherwise, or null
   * while they are not loaded, so nothing is recorded yet.
   */
  read(kind: View, scope?: WorkspacePaneScope): WorkspaceTabLocation | null;
  /** Name of the item a location points at, or null when it has none or it is not loaded. */
  itemTitle(location: WorkspaceTabLocation): string | null;
  /** Name of the project view a location is in, which stands for a page or channel in it whose name never loaded, or null. */
  viewTitle(location: WorkspaceTabLocation): string | null;
  /** Name of a project, or null when it is not loaded. */
  projectName(projectId: string): string | null;
  /** The view that shows a location, such as Notes for a project's Notes view. */
  paneView(location: WorkspaceTabLocation): View;
  /**
   * Restore a location into a pane scope, the primary one by default, stopping between steps once `isCurrent` turns
   * false. The stores keep what they show until the location can be shown, then take its project, view, and place in
   * one step.
   *
   * @param onShown - Runs in that step, before what the location shows finishes loading. It never runs for a location
   * that cannot be shown.
   * @returns A promise that settles once what the location shows has loaded or failed to.
   */
  apply(
    location: WorkspaceTabLocation,
    isCurrent: () => boolean,
    scope?: WorkspacePaneScope,
    onShown?: () => void,
  ): Promise<void>;
}

export interface WorkspaceTabsConnection {
  adapter: WorkspaceLocationAdapter;
  /** Windows the tabs can move between. Without them every tab stays in the one window. */
  windows?: WorkspaceTabWindows;
  /** Tab a new window opened with, used when the window has no saved tabs yet. */
  initialTab?: WorkspaceTab | null;
  /** Save edits that are still pending, so a tab that moves shows them in its new window. */
  flushPendingEdits?(): Promise<void>;
  /** Ask to close this window, which closes the app when it is the last one open. */
  requestWindowClose(): void;
  /**
   * What closing every tab does: close the window, the default, or leave a new tab, as on a phone where the app
   * has one window that stays open.
   */
  emptyWindow?: "close" | "new-tab";
  /** The kinds a tab can show, every available app view by default. */
  tabKinds?: readonly View[];
  /** Show a kind that {@link tabKinds} leaves out, such as the phone's Calendar section. */
  showOutsideTabs?(kind: View): void;
  /** Runs as the person asks for a new tab, which does not open when this returns true. */
  interceptNewTab?(): boolean;
}

export type WorkspaceTabDetachBlock = "unsupported" | "last-tab";

/** Another window's dragged group: passing over, or dropped at a place here and on its way. */
export type VisitingGroup =
  | { phase: "dragged"; drag: TabGroupDragStarted }
  | { phase: "dropped"; drag: TabGroupDragStarted; place: WorkspaceTabsPlace };

/**
 * A group this window drags. Tabs that another window took before the drag ends are `moved` and leave the strip when
 * it ends, since the drag needs its label in the page until then.
 */
interface OwnGroupDrag {
  groupId: string;
  shownTabId: string | null;
  state: { phase: "dragging" } | { phase: "moved"; tabIds: readonly string[] } | { phase: "ended" };
}

/** A group another window asked for, until that window has it or fails to take it. */
interface GroupHandoff {
  groupId: string;
  settled: Promise<void>;
  settle(): void;
}

export type { LiveTabDrag } from "$lib/workspace-tabs/drag-state";

/** How a tab drag ended, as each window hears of it once. */
export interface TabDragEnd extends TabDragOutcome {
  tabId: string;
}

const STORAGE_PREFIX = "ganbaru.workspace-tabs.v1";
/** Reopen history of a vault, shared by every window so a tab closed in one can be reopened in any. */
const CLOSED_STORAGE_PREFIX = "ganbaru.workspace-tabs-closed.v1";
/**
 * How long a tab dropped outside its window waits before it opens a window of its own. A drop on another
 * window asks for the tab within this time, and that move wins.
 */
const TEAR_OFF_SETTLE_MS = 250;
/**
 * How long a tab dropped on another window keeps its slot there while it has not arrived, and stays hidden in
 * the window it left while it has not gone.
 */
export const TAB_ARRIVAL_TIMEOUT_MS = 3000;

function createTabId(): string {
  return crypto.randomUUID();
}

let tabsState = $state.raw<WorkspaceTabsState>(defaultWorkspaceTabsState(availableAppViews(), createTabId));
let restoring = $state(false);
/**
 * The longest a pane keeps presenting what it presented while the stores do not yet show the place of its tab. A
 * restore that takes longer presents the tab's own kind with its loading state, so a slow restore is never hidden.
 */
export const TAB_PLACE_HOLD_LIMIT_MS = 400;
/** The kind each pane scope presents, or null for the empty area of a new tab. */
type PresentedKinds = Partial<Record<WorkspacePaneScope, View | null>>;
/**
 * What the panes present in place of the kinds of their tabs while a restore is still applying their places, or null
 * when every pane presents its own tab. The view stores hold the place of the tab shown before until the restore
 * applies, so the kind of that tab keeps presenting it.
 */
let heldKinds = $state.raw<PresentedKinds | null>(null);
/** What the panes presented when their tabs last settled, which the next restore holds. */
let settledKinds: PresentedKinds = {};
/**
 * The address field of the active tab, like a browser's address bar. A new tab always shows it; another tab shows it
 * while `editing` names it, as after F6. `focusRequest` grows each time a gesture asks for the field, so it takes the
 * keyboard again.
 */
export interface WorkspaceTabAddress {
  tabId: string;
  focusRequest: number;
}

let addressEditing = $state.raw<string | null>(null);
let addressFocusRequest = $state(0);
/**
 * How many times a navigation request took the active tab somewhere or opened a place in a new tab in front, so a
 * shell that shows the tabs only part of the time, such as the phone's Projects section, can bring them on screen.
 */
let navigationRequests = $state(0);
/** How many times each pane scope's view was reloaded, which mounts it anew each time. */
let paneReloads = $state<Record<WorkspacePaneScope, number>>({ primary: 0, secondary: 0 });
/** The shown tab that reads and restores the secondary view stores, or null when the shown tabs use different stores. */
let secondaryTabId = $state<string | null>(null);
let restoreSequence = 0;
/** The latest restore of the shown tabs, settled once they show their locations or a later change takes over. */
let latestRestore: Promise<void> = Promise.resolve();
let connection: WorkspaceTabsConnection | null = null;
/** The last tab opened in the background and the tab it was opened from, so a run of them keeps its order. */
let lastBackgroundOpen: { fromId: string; tabId: string } | null = null;
let navigation: NavigationRouterRegistration | null = null;
let storageVaultId: string | null = null;
/** Set once this window closes or hides, so it stops saving tabs it has handed off or remembered as closed. */
let windowReleased = false;
/**
 * Tabs that moved to another window, which a closing window must not remember as closed. A window's last tab
 * stays in its state when it leaves, so this also tells that the window no longer holds it.
 */
const departedTabIds = new SvelteSet<string>();
/** Tabs on their way to another window, so a second move of the same tab cannot start meanwhile. */
const departingTabIds = new Set<string>();
/** Tabs another window asked for, so a tear-off of the same drag leaves them to that window. */
const requestedTabIds = new Set<string>();
/** The drag this window draws, its own drag source, and the tab it waits for, until each ends. */
let dragState = $state.raw<TabDragState>(IDLE_TAB_DRAG);
/** The drawn drag alone, so its readers wake only when it changes, not on every claim. */
const liveDrag = $derived(dragState.live);
let visitingGroup = $state.raw<VisitingGroup | null>(null);
let visitingGroupTimer: ReturnType<typeof setTimeout> | null = null;
let ownGroupDrag: OwnGroupDrag | null = null;
let groupHandoff: GroupHandoff | null = null;
let arrivalTimer: ReturnType<typeof setTimeout> | null = null;
/** What this window does when a drag ends elsewhere. */
let dragEndListener: ((end: TabDragEnd) => void) | null = null;

/**
 * Every window saves its tabs under its own key per vault. The host window's key has no label so the tabs
 * of a single-window setup keep one stable place.
 */
function storageKey(vaultId: string): string | null {
  if (!connection) return null;
  const windows = connection.windows;
  return windows && !windows.isHost
    ? `${STORAGE_PREFIX}:${vaultId}:${windows.label}`
    : `${STORAGE_PREFIX}:${vaultId}`;
}

function readStoredKey(key: string): WorkspaceTabsState | null {
  try {
    const raw = localStorage.getItem(key);
    return raw ? parseWorkspaceTabsState(JSON.parse(raw) as unknown, tabKinds()) : null;
  } catch (error) {
    console.warn("Failed to read workspace tabs:", error);
    return null;
  }
}

function readStoredState(vaultId: string | null): WorkspaceTabsState | null {
  const key = vaultId ? storageKey(vaultId) : null;
  return key && typeof localStorage !== "undefined" ? readStoredKey(key) : null;
}

function persist(state: WorkspaceTabsState): void {
  const key = storageVaultId ? storageKey(storageVaultId) : null;
  if (windowReleased || !key || typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(key, serializeWorkspaceTabsState(state));
  } catch (error) {
    console.warn("Failed to save workspace tabs:", error);
  }
}

function forgetKey(key: string): void {
  try {
    localStorage.removeItem(key);
  } catch (error) {
    console.warn("Failed to forget workspace tabs:", error);
  }
}

function forgetStoredState(): void {
  const key = storageVaultId ? storageKey(storageVaultId) : null;
  if (key && typeof localStorage !== "undefined") forgetKey(key);
}

function closedStorageKey(vaultId: string): string {
  return `${CLOSED_STORAGE_PREFIX}:${vaultId}`;
}

function readSharedClosed(vaultId: string | null): ClosedWorkspaceTab[] {
  if (!vaultId || typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(closedStorageKey(vaultId));
    return raw ? parseClosedWorkspaceTabs(JSON.parse(raw) as unknown, tabKinds()) : [];
  } catch (error) {
    console.warn("Failed to read closed workspace tabs:", error);
    return [];
  }
}

function persistClosed(closed: readonly ClosedWorkspaceTab[]): void {
  if (!storageVaultId || typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(closedStorageKey(storageVaultId), serializeClosedWorkspaceTabs(closed));
  } catch (error) {
    console.warn("Failed to save closed workspace tabs:", error);
  }
}

/** Take up the reopen history other windows saved, so the next change to it builds on theirs. */
function syncClosed(): void {
  const closed = readSharedClosed(storageVaultId);
  if (serializeClosedWorkspaceTabs(closed) !== serializeClosedWorkspaceTabs(tabsState.closed)) {
    tabsState = { ...tabsState, closed };
  }
}

function setState(next: WorkspaceTabsState): boolean {
  if (next === tabsState) return false;
  if (next.closed !== tabsState.closed) persistClosed(next.closed);
  if (addressEditing !== null && addressEditing !== next.activeTabId) addressEditing = null;
  tabsState = next;
  const rescoped = assignPaneScopes();
  persist(tabsState);
  if (rescoped) void restoreActive();
  return true;
}

/** The view stores a tab reads and restores. */
function scopeOf(id: string): WorkspacePaneScope {
  return id === secondaryTabId ? "secondary" : "primary";
}

/**
 * Give the shown tabs their pane scopes. Returns whether a shown tab changed scope, so the tabs must be restored
 * into the stores they now show through. A tab that leaves the secondary stores while it still shows first takes
 * its place from them, so it shows the same place through the primary ones.
 */
function assignPaneScopes(): boolean {
  const host = connection;
  const previous = secondaryTabId;
  const next = host
    ? secondaryScopeTabId(currentTab(), partnerTab(), previous, (location) => host.adapter.paneView(location))
    : null;
  if (next === previous) return false;
  const leaving = previous !== null && isShown(previous)
    ? tabsState.tabs.find((tab) => tab.id === previous) ?? null
    : null;
  const location = host && leaving?.location && !restoring ? host.adapter.read(leaving.location.kind, "secondary") : null;
  if (leaving && location && meaningfulLocation(location)) {
    tabsState = updateWorkspaceTab(tabsState, leaving.id, { location });
  }
  secondaryTabId = next;
  return leaving !== null || next !== null;
}

function currentTab(): WorkspaceTab {
  return activeWorkspaceTab(tabsState);
}

/** The tab shown beside the active one in its split, or null. */
function partnerTab(): WorkspaceTab | null {
  const id = workspaceSplitPartnerId(tabsState, tabsState.activeTabId);
  return id ? tabsState.tabs.find((tab) => tab.id === id) ?? null : null;
}

/** Whether a tab is on screen: the active tab or the tab beside it. */
function isShown(id: string): boolean {
  return id === tabsState.activeTabId || id === workspaceSplitPartnerId(tabsState, tabsState.activeTabId);
}

/**
 * Current names for a tab's item and project. Calendar and tabs without a project carry no project name. A name that
 * is not loaded is left out so the cached one stays; without a cached one, the view the item is in names the tab.
 */
function tabNames(
  adapter: WorkspaceLocationAdapter,
  tab: WorkspaceTab,
): Partial<Pick<WorkspaceTab, "title" | "projectTitle">> {
  const names: Partial<Pick<WorkspaceTab, "title" | "projectTitle">> = {};
  const location = tab.location;
  if (!location) return { title: null, projectTitle: null };
  const title = location.item
    ? adapter.itemTitle(location) ?? (tab.title === null ? adapter.viewTitle(location) : null)
    : null;
  if (!location.item || title !== null) names.title = title;
  const projectId = location.kind === "calendar" ? null : location.projectId;
  const projectTitle = projectId ? adapter.projectName(projectId) : null;
  if (!projectId || projectTitle !== null) names.projectTitle = projectTitle;
  return names;
}

/** What changes in a tab that goes to `location`. A cached title names only the place it was cached for. */
function movedTab(
  adapter: WorkspaceLocationAdapter,
  tab: WorkspaceTab,
  location: WorkspaceTabLocation,
): Partial<Pick<WorkspaceTab, "location" | "title" | "projectTitle">> {
  if (sameTabLocation(tab.location, location)) return { location, ...tabNames(adapter, tab) };
  return { location, title: null, ...tabNames(adapter, { ...tab, location, title: null }) };
}

/** Stop any pending restore so the recording effect adopts what the stores show now, which the panes then present. */
function cancelRestore(): void {
  restoreSequence += 1;
  restoring = false;
  presentShownTabs();
}

/** The active tab and the tab beside it. */
function shownTabs(): WorkspaceTab[] {
  const partner = partnerTab();
  return partner ? [currentTab(), partner] : [currentTab()];
}

/** Let every pane present its own tab, and remember what they present for the next restore to hold. */
function presentShownTabs(): void {
  heldKinds = null;
  settledKinds = {};
  for (const tab of shownTabs()) settledKinds[scopeOf(tab.id)] = tab.location?.kind ?? null;
}

/** Let the pane of one shown tab present it, once the stores of its scope show the place of the tab. */
function presentShownTab(tab: WorkspaceTab): void {
  const scope = scopeOf(tab.id);
  settledKinds[scope] = tab.location?.kind ?? null;
  if (!heldKinds || !(scope in heldKinds)) return;
  const stillHeld = { ...heldKinds };
  delete stillHeld[scope];
  heldKinds = stillHeld;
}

/**
 * What the panes present while the shown tabs restore: a pane keeps the kind it presented, and a pane that presented
 * nothing stays empty. A new tab has no place to restore, so its pane presents it at once.
 */
function kindsHeldForRestore(): PresentedKinds {
  const held: PresentedKinds = {};
  for (const tab of shownTabs()) {
    const scope = scopeOf(tab.id);
    held[scope] = tab.location ? settledKinds[scope] ?? null : null;
  }
  return held;
}

/** The kind the pane of a shown tab presents, or null for the empty area of a new tab. */
function presentedKind(tabId: string): View | null {
  const tab = tabsState.tabs.find((candidate) => candidate.id === tabId);
  if (!tab?.location) return null;
  const scope = scopeOf(tabId);
  return heldKinds && scope in heldKinds ? heldKinds[scope] ?? null : tab.location.kind;
}

/**
 * Show the active tab and the tab beside it. The partner goes first, so the active tab's own location wins
 * wherever the two touch the same stores.
 */
function restoreActive(): Promise<void> {
  latestRestore = restoreShownTabs();
  return latestRestore;
}

async function restoreShownTabs(): Promise<void> {
  const host = connection;
  if (!host) return;
  const tab = currentTab();
  const partner = partnerTab();
  const sequence = ++restoreSequence;
  restoring = true;
  heldKinds = kindsHeldForRestore();
  if (tab.location) navigation?.commit(tab.location.kind);
  const isCurrent = () => sequence === restoreSequence && tabsState.activeTabId === tab.id;
  const partnerIsCurrent = () => isCurrent() && partnerTab()?.id === partner?.id;
  const present = (shown: WorkspaceTab) => {
    if (sequence === restoreSequence) presentShownTab(shown);
  };
  const applyPlaces = async () => {
    if (partner?.location) {
      await host.adapter.apply(partner.location, partnerIsCurrent, scopeOf(partner.id), () => present(partner));
    }
    if (tab.location && isCurrent()) {
      await host.adapter.apply(tab.location, isCurrent, scopeOf(tab.id), () => present(tab));
    }
  };
  const applied = applyPlaces();
  try {
    await holdForRead(applied, TAB_PLACE_HOLD_LIMIT_MS);
    if (sequence === restoreSequence) presentShownTabs();
    await applied;
  } catch (error) {
    console.error("Failed to restore workspace tab:", error);
  } finally {
    if (sequence === restoreSequence) restoring = false;
  }
}

function commitState(next: WorkspaceTabsState): void {
  const previousActive = tabsState.activeTabId;
  if (setState(next) && next.activeTabId !== previousActive) void restoreActive();
}

/**
 * Adopt what the stores show into the active tab. Navigation never leaves the tab it happens in, like a browser
 * tab.
 */
function recordLocation(tab: WorkspaceTab, location: WorkspaceTabLocation): void {
  if (!connection) return;
  setState(updateWorkspaceTab(tabsState, tab.id, movedTab(connection.adapter, tab, location)));
}

/** Adopt what the stores show into the tab beside the active one. */
function recordPartnerLocation(partnerId: string, location: WorkspaceTabLocation): void {
  const partner = partnerTab();
  if (!connection || partner?.id !== partnerId) return;
  setState(updateWorkspaceTab(tabsState, partnerId, movedTab(connection.adapter, partner, location)));
}

function meaningfulLocation(location: WorkspaceTabLocation): WorkspaceTabLocation | null {
  return location.projectId || location.item ? location : null;
}

/** The kinds a tab can show in this window. */
function tabKinds(): readonly View[] {
  return connection?.tabKinds ?? availableAppViews();
}

/** Hand a kind no tab can show to the shell, which leaves the tabs as they are. Returns whether it was one. */
function showedOutsideTabs(host: WorkspaceTabsConnection, kind: View): boolean {
  if (tabKinds().includes(kind)) return false;
  host.showOutsideTabs?.(kind);
  return true;
}

/**
 * Land a navigation request in the tab it happened in, like a browser tab: the tab beside the active one when the
 * request changed the stores that tab shows through and it shows the kind, else the active tab, which takes the kind
 * in place. The views already changed the stores, so the tab adopts them instead of restoring its own location.
 */
function routeNavigation(kind: View, scope?: WorkspacePaneScope): boolean {
  const host = connection;
  if (!host) return false;
  if (showedOutsideTabs(host, kind)) return true;
  navigationRequests += 1;
  const current = currentTab();
  const partner = partnerTab();
  if (scope !== undefined && scopeOf(current.id) !== scope && partner?.location?.kind === kind && scopeOf(partner.id) === scope) {
    focusPane(partner.id);
    return true;
  }
  if (current.location?.kind !== kind) {
    const read = host.adapter.read(kind, scope);
    cancelRestore();
    setState(updateWorkspaceTab(tabsState, current.id, { location: read && meaningfulLocation(read) ? read : kindLocation(kind) }));
    presentShownTabs();
  }
  return navigation?.commit(kind) ?? false;
}

/**
 * The pane scope whose stores should take a navigation: the scope of the active tab, which the navigation lands in.
 * Pass the scope to {@link navigateIn} after changing its stores.
 */
function navigationScope(): WorkspacePaneScope {
  return scopeOf(currentTab().id);
}

/** Navigate to a kind after changing its stores in `scope`, so the request lands in a tab showing through them. */
function navigateIn(kind: View, scope: WorkspacePaneScope): boolean {
  return connection ? routeNavigation(kind, scope) : getNavigation().navigate(kind);
}

/** Where a tab is now: the live stores for a tab on screen, else its recorded location. */
function liveLocation(tab: WorkspaceTab): WorkspaceTabLocation | null {
  if (!tab.location || !isShown(tab.id) || restoring) return tab.location;
  return connection?.adapter.read(tab.location.kind, scopeOf(tab.id)) ?? tab.location;
}

/** Whether this window holds a tab: it is in its strip and has not moved to another window. */
function holds(tabId: string): boolean {
  return tabsState.tabs.some((tab) => tab.id === tabId) && !departedTabIds.has(tabId);
}

/**
 * Adopt a tab another window offers, shown at once, then tell that window to drop its copy. A full strip
 * leaves the tab where it is. A tab this window already holds is only confirmed, so a repeated offer cannot
 * duplicate it.
 */
function adoptTransfer(transfer: TabWindowTransfer): void {
  const windows = connection?.windows;
  const id = transfer.tab.id;
  if (!windows || transfer.vaultId !== storageVaultId) return;
  const existing = tabsState.tabs.find((tab) => tab.id === id);
  const target = arrivalTarget(dragState, id);
  if (existing) {
    departedTabIds.delete(id);
    commitState(activateWorkspaceTab(tabsState, existing.id));
  } else if (canAddWorkspaceTab(tabsState)) {
    departedTabIds.delete(id);
    const inserted = insertWorkspaceTab(tabsState, transfer.tab, "end");
    commitState(target ? placeWorkspaceTabs(inserted, [id], target) : inserted);
  } else {
    return;
  }
  requestedTabIds.delete(id);
  dispatchDrag({ type: "arrived", tabId: id });
  stopAwaitingArrival();
  void windows.release(transfer.sourceLabel, transfer.vaultId, id).catch((error: unknown) => {
    console.error("Failed to confirm a moved tab:", error);
  });
}

/**
 * Drop a tab that now lives in another window, closing this window when it was the last one. A window whose
 * last tab leaves during a drag it started only leaves the screen until the drag ends, because closing it
 * would end the drag.
 */
function releaseTab(tabId: string, vaultId: string): void {
  const host = connection;
  if (!host || vaultId !== storageVaultId || !holds(tabId)) return;
  departedTabIds.add(tabId);
  const next = takeWorkspaceTab(tabsState, tabId);
  if (next) {
    commitState(next);
  } else if (ownsTabDrag(dragState) && host.windows) {
    dispatchDrag({ type: "leftEmpty" });
    void host.windows.minimize().catch((error: unknown) => {
      console.error("Failed to minimize a window whose last tab left:", error);
    });
  } else {
    host.requestWindowClose();
  }
}

/** Replace or forget the group another window drags, with any wait for its arrival. */
function setVisitingGroup(next: VisitingGroup | null): void {
  if (visitingGroupTimer !== null) clearTimeout(visitingGroupTimer);
  visitingGroupTimer = null;
  visitingGroup = next;
}

/**
 * Adopt a whole group another window offers, where it was dropped, then tell that window to drop its copy. Without
 * room for every tab the group stays where it is. A group this window already holds is only confirmed.
 */
function adoptGroupTransfer({ sourceLabel, vaultId, moved }: TabGroupTransfer): void {
  const windows = connection?.windows;
  const group = moved.groups[0];
  if (!windows || !group || vaultId !== storageVaultId) return;
  const visiting = visitingGroup?.drag.group.id === group.id ? visitingGroup : null;
  const ids = moved.tabs.map((tab) => tab.id);
  if (!ids.every(holds)) {
    const place = visiting?.phase === "dropped"
      ? visiting.place
      : { anchorIds: [], placement: "after" as const, pinned: false, groupId: group.id };
    const next = adoptWorkspaceTabGroup(tabsState, moved, place, visiting?.drag.group.collapsed ?? false);
    if (next === tabsState) {
      if (visiting) setVisitingGroup(null);
      return;
    }
    for (const id of ids) departedTabIds.delete(id);
    commitState(next);
  }
  if (visiting) setVisitingGroup(null);
  void windows.releaseGroup(sourceLabel, vaultId, group.id, ids).catch((error: unknown) => {
    console.error("Failed to confirm a moved tab group:", error);
  });
}

/** Take tabs that now live in another window out of this one. Returns whether any tab remains here. */
function removeDeparted(ids: readonly string[]): boolean {
  let next: WorkspaceTabsState | null = recordShownTabs();
  for (const id of ids) {
    departedTabIds.add(id);
    next = next && takeWorkspaceTab(next, id);
  }
  if (next) commitState(next);
  return next !== null;
}

/** Drop a group that now lives in another window, once its drag ended, closing this window when nothing else is in it. */
function releaseGroup({ groupId, vaultId, tabIds }: TabGroupRelease): void {
  if (vaultId !== storageVaultId) return;
  const ids = tabIds.filter(holds);
  if (ids.length > 0) {
    if (ownGroupDrag?.groupId === groupId && ownGroupDrag.state.phase === "dragging") {
      for (const id of ids) departedTabIds.add(id);
      ownGroupDrag = { ...ownGroupDrag, state: { phase: "moved", tabIds: ids } };
    } else if (!removeDeparted(ids)) {
      connection?.requestWindowClose();
    }
  }
  if (groupHandoff?.groupId === groupId) groupHandoff.settle();
}

/**
 * Take over the tabs another window saved, forgetting them there. The host window does this at launch when
 * it saved no tabs of its own, because it was hidden when the app quit, so the app reopens as it was left.
 */
function adoptSavedWindow(vaultId: string | null): WorkspaceTabsState | null {
  if (!vaultId || !connection?.windows?.isHost || typeof localStorage === "undefined") return null;
  const prefix = `${STORAGE_PREFIX}:${vaultId}:`;
  for (const label of savedWindowLabels(storageKeys(), prefix)) {
    const key = `${prefix}${label}`;
    const saved = readStoredKey(key);
    forgetKey(key);
    if (saved) return saved;
  }
  return null;
}

function loadForVault(vaultId: string | null, initialTab: WorkspaceTab | null, adoptSaved = false): void {
  storageVaultId = vaultId;
  const initial = initialTab
    ? normalizeWorkspaceTabs({ tabs: [initialTab], activeTabId: initialTab.id, closed: [], splits: [], groups: [] })
    : null;
  const loaded = readStoredState(vaultId)
    ?? (adoptSaved ? adoptSavedWindow(vaultId) : null)
    ?? initial
    ?? defaultWorkspaceTabsState(tabKinds(), createTabId);
  setState({ ...loaded, closed: readSharedClosed(vaultId) });
}

/**
 * Start saving a hidden host window's tabs again once it is back on screen. It hid when the user closed it
 * while other windows stayed open, and shows again when the app needs it, for example on a second launch.
 */
function reviveHostWindow(): void {
  if (!windowReleased || !connection?.windows?.isHost) return;
  windowReleased = false;
  persist(tabsState);
}

function connectWindows(host: WorkspaceTabsConnection): () => void {
  const windows = host.windows;
  if (!windows) return () => undefined;
  const onFocus = () => {
    syncClosed();
    reviveHostWindow();
  };
  const onVisibilityChange = () => {
    if (document.visibilityState === "visible") reviveHostWindow();
  };
  const onStorage = (event: StorageEvent) => {
    if (storageVaultId && event.key === closedStorageKey(storageVaultId)) syncClosed();
  };
  window.addEventListener("focus", onFocus);
  window.addEventListener("storage", onStorage);
  document.addEventListener("visibilitychange", onVisibilityChange);
  const unlisten = windows.listen({
    transfer: adoptTransfer,
    release: (release) => releaseTab(release.tabId, release.vaultId),
    claim: (claim) => {
      void offerClaimedTab(claim).catch((error: unknown) => {
        console.error("Failed to move a dragged tab:", error);
      });
    },
    dragStarted: (started) => {
      if (started.vaultId !== storageVaultId) return;
      requestedTabIds.delete(started.tab.id);
      dispatchDrag({ type: "remoteBegun", drag: started });
    },
    dragEnded: (ended) => {
      if (ended.vaultId === storageVaultId) concludeDrag(ended);
    },
    groupDragStarted: (started) => {
      if (started.vaultId === storageVaultId) setVisitingGroup({ phase: "dragged", drag: started });
    },
    groupDragEnded: (ended) => {
      // A group dropped here keeps its place until it arrives.
      if (visitingGroup?.phase === "dragged" && visitingGroup.drag.group.id === ended.groupId) setVisitingGroup(null);
    },
    groupClaim: (request) => {
      void offerClaimedGroup(request).catch((error: unknown) => {
        console.error("Failed to move a dragged tab group:", error);
      });
    },
    groupTransfer: adoptGroupTransfer,
    groupRelease: releaseGroup,
    raised: reviveHostWindow,
  });
  return () => {
    window.removeEventListener("focus", onFocus);
    window.removeEventListener("storage", onStorage);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    unlisten();
  };
}

/**
 * Bind the tabs to this window. Call during the shell component's initialization so the recording
 * effect lives and dies with it.
 */
function connect(host: WorkspaceTabsConnection): void {
  connection = host;
  windowReleased = false;
  departedTabIds.clear();
  navigation = registerNavigationRouter(routeNavigation);
  // The view the app starts on may be one the tabs leave out, and a blank tab would keep it.
  const [firstKind] = tabKinds();
  if (firstKind && !tabKinds().includes(getNavigation().current)) navigation.commit(firstKind);
  loadForVault(activeVaultIdentity(), host.initialTab ?? null, true);
  const cleanups = [connectWindows(host)];
  cleanups.push(onActiveVaultIdentityChange((_previous, next) => {
    if (next === storageVaultId) return;
    resetDrag();
    loadForVault(next, null);
    void restoreActive();
  }));
  void restoreActive();

  $effect(() => {
    if (restoring) return;
    const tab = currentTab();
    const partner = partnerTab();
    const location = tab.location ? host.adapter.read(tab.location.kind, scopeOf(tab.id)) : null;
    const partnerLocation = partner?.location ? host.adapter.read(partner.location.kind, scopeOf(partner.id)) : null;
    untrack(() => {
      if (location) recordLocation(tab, location);
      if (partner && partnerLocation) recordPartnerLocation(partner.id, partnerLocation);
    });
  });

  // Keep cached names current, including renames of what inactive tabs point at. A name that is not
  // loaded keeps the cached one.
  $effect(() => {
    const names = tabsState.tabs.map((tab) => ({ id: tab.id, ...tabNames(host.adapter, tab) }));
    untrack(() => {
      let next = tabsState;
      for (const { id, ...patch } of names) next = updateWorkspaceTab(next, id, patch);
      setState(next);
    });
  });

  $effect(() => () => {
    cleanups.forEach((cleanup) => cleanup());
    resetDrag();
    navigation?.unregister();
    navigation = null;
    if (connection === host) {
      connection = null;
      addressEditing = null;
    }
  });
}

function activate(id: string): void {
  if (id === tabsState.activeTabId) return;
  if (id === partnerTab()?.id) focusPane(id);
  else commitState(activateWorkspaceTab(tabsState, id));
}

/**
 * Make the tab beside the active one active. Both already show, so nothing is restored and whatever the user
 * started in that pane carries on.
 */
function focusPane(id: string): void {
  const tab = partnerTab();
  if (tab?.id !== id) return;
  cancelRestore();
  setState(activateWorkspaceTab(tabsState, id));
  presentShownTabs();
  if (tab.location) navigation?.commit(tab.location.kind);
}

/** Whether a tab can show beside the active tab: any other tab of this window can. */
function canOpenInSplit(id: string): boolean {
  return connection !== null && id !== tabsState.activeTabId && tabsState.tabs.some((tab) => tab.id === id);
}

/** Record where the shown tabs are, so a change of split keeps what they show. */
function recordShownTabs(): WorkspaceTabsState {
  let next = tabsState;
  for (const tab of [currentTab(), partnerTab()]) {
    if (tab) next = updateWorkspaceTab(next, tab.id, { location: liveLocation(tab) });
  }
  return next;
}

/** Show a tab beside the active one, replacing the tab shown there, if any. */
function openInSplit(id: string): void {
  if (!canOpenInSplit(id)) return;
  const recorded = recordShownTabs();
  cancelRestore();
  setState(splitWorkspaceTabs(recorded, recorded.activeTabId, id));
  void restoreActive();
}

/** Whether a new tab can open in this window. */
function canAddTab(): boolean {
  return connection !== null && canAddWorkspaceTab(tabsState);
}

/**
 * Open a new tab that has not gone anywhere yet, like a browser's new tab: it shows an empty area and its address
 * field takes the keyboard. Ctrl+T opens it after the active tab and the new tab button at the end of the strip.
 */
function newTab(position: WorkspaceTabInsertPosition = "after-active"): void {
  if (!canAddTab() || connection?.interceptNewTab?.()) return;
  const tab = createWorkspaceTab(createTabId(), null);
  commitState(insertWorkspaceTab(tabsState, tab, position));
  addressFocusRequest += 1;
}

/** Open a new tab beside the active one in a split view, with its address field taking the keyboard. */
function openNewInSplit(): void {
  if (!canAddTab() || connection?.interceptNewTab?.()) return;
  const tab = createWorkspaceTab(createTabId(), null);
  const recorded = recordShownTabs();
  cancelRestore();
  const inserted = insertWorkspaceTab(recorded, tab, "after-active", false);
  setState(activateWorkspaceTab(splitWorkspaceTabs(inserted, inserted.activeTabId, tab.id), tab.id));
  addressFocusRequest += 1;
  void restoreActive();
}

/**
 * Take the active tab to a place, like typing an address into a browser tab. The address field closes and the place
 * restores into the stores the tab shows through.
 */
function navigate(location: WorkspaceTabLocation): void {
  const host = connection;
  if (!host || showedOutsideTabs(host, location.kind)) return;
  navigationRequests += 1;
  const tab = currentTab();
  addressEditing = null;
  cancelRestore();
  setState(updateWorkspaceTab(tabsState, tab.id, movedTab(host.adapter, tab, location)));
  void restoreActive();
}

/**
 * Show the active tab's address field and give it the keyboard, like F6 or Ctrl+L in a browser. A new tab already
 * shows it, so its field only takes the keyboard again.
 */
function editAddress(): void {
  if (!connection) return;
  const tab = currentTab();
  if (tab.location) addressEditing = tab.id;
  addressFocusRequest += 1;
}

/** Put the active tab's label back in place of its address field. A new tab keeps its field. */
function closeAddress(): void {
  addressEditing = null;
}

/** The address field the strip shows in the active tab's slot, or null while the tab shows its label. */
function shownAddress(): WorkspaceTabAddress | null {
  if (!connection) return null;
  const tab = currentTab();
  if (tab.location && addressEditing !== tab.id) return null;
  return { tabId: tab.id, focusRequest: addressFocusRequest };
}

/**
 * Reload a tab like a browser tab: a shown tab's view mounts anew and its place restores into it, and a tab that is not
 * on screen shows, which loads it fresh. A new tab has nothing to reload.
 */
function reload(id: string = tabsState.activeTabId): void {
  const tab = tabsState.tabs.find((candidate) => candidate.id === id);
  if (!connection || !tab?.location) return;
  if (!isShown(id)) {
    activate(id);
    return;
  }
  setState(recordShownTabs());
  cancelRestore();
  paneReloads[scopeOf(id)] += 1;
  void restoreActive();
}

/** Open a copy of a tab right after it, showing what the tab shows now. */
function duplicate(id: string): void {
  if (!canAddTab()) return;
  const recorded = recordShownTabs();
  commitState(duplicateWorkspaceTab(recorded, id, createTabId()));
}

/** Pin or unpin a tab. */
function setPinned(id: string, pinned: boolean): void {
  if (!connection) return;
  const next = setWorkspaceTabPinned(recordShownTabs(), id, pinned);
  const previousPartner = partnerTab()?.id;
  setState(next);
  if (partnerTab()?.id !== previousPartner) void restoreActive();
}

/**
 * Put tabs, with their split partners, in a new group, by default of the next unused color. The group sits where the
 * first of them was. Returns the group's id, or null when no tab was grouped.
 */
function createGroup(
  ids: string | readonly string[],
  title = "",
  color: WorkspaceTabGroup["color"] = nextWorkspaceTabGroupColor(tabsState.groups),
): string | null {
  if (!connection) return null;
  const group = { id: createTabId(), title, color, collapsed: false };
  return setState(createWorkspaceTabGroup(tabsState, typeof ids === "string" ? [ids] : ids, group)) ? group.id : null;
}

/** Open a new tab at the end of a group, expanding it when it is collapsed. */
function newTabInGroup(groupId: string): void {
  const lastId = workspaceTabGroupTabIds(tabsState, groupId).at(-1);
  if (lastId) newTab({ afterId: lastId });
}

/**
 * Collapse a group to its label, or expand it. Collapsing a group that holds every tab the strip shows opens a new
 * tab outside it, since the active tab always shows; with a full strip the group stays expanded.
 */
function setGroupCollapsed(groupId: string, collapsed: boolean): void {
  const group = tabsState.groups.find((candidate) => candidate.id === groupId);
  if (!connection || !group || group.collapsed === collapsed) return;
  const recorded = recordShownTabs();
  const next = setWorkspaceTabGroupCollapsed(recorded, groupId, collapsed);
  if (next !== recorded) {
    commitState(next);
    return;
  }
  if (!canAddTab() || connection.interceptNewTab?.()) return;
  const withTab = insertWorkspaceTab(recorded, createWorkspaceTab(createTabId(), null), "end");
  commitState(setWorkspaceTabGroupCollapsed(withTab, groupId, collapsed));
  addressFocusRequest += 1;
}

/** Close several tabs; closing every tab asks to close this window, or leaves a new tab where the host keeps one. */
function closeMany(ids: readonly string[]): void {
  const host = connection;
  if (!host || ids.length === 0) return;
  syncClosed();
  if (host.emptyWindow === "new-tab") {
    commitState(closeWorkspaceTabsToNewTab(recordShownTabs(), ids, createWorkspaceTab(createTabId(), null)));
    return;
  }
  const next = closeWorkspaceTabs(recordShownTabs(), ids);
  if (next === null) host.requestWindowClose();
  else commitState(next);
}

/** Close one side of the split a tab belongs to, the first (left or top) or the second. */
function closeSplitSide(id: string, side: 0 | 1): void {
  const split = workspaceTabSplit(tabsState, id);
  if (split) close(split.tabIds[side]);
}

/**
 * Show the neighbor of the active tab `id` while it is dragged out of the strip. Its place is recorded first,
 * because only the shown tab reads it from the live stores.
 */
function showNeighborOf(id: string): void {
  const tab = tabsState.tabs.find((candidate) => candidate.id === id);
  if (!tab || id !== tabsState.activeTabId) return;
  const recorded = updateWorkspaceTab(tabsState, id, { location: liveLocation(tab) });
  commitState(showWorkspaceTabNeighbor(recorded, id));
}

/** Show the nearest tab outside a group while the group is dragged out of the strip. */
function showOutsideGroup(groupId: string): void {
  if (!connection) return;
  const recorded = recordShownTabs();
  commitState(showWorkspaceTabOutsideGroup(recorded, groupId));
}

export interface OpenWorkspaceLocationOptions {
  /** Leave the current tab in front. */
  background?: boolean;
}

/**
 * Open a place in a new tab, like a link opened in a new browser tab, even when another tab already shows it.
 */
function openLocation(location: WorkspaceTabLocation, options: OpenWorkspaceLocationOptions = {}): void {
  const host = connection;
  if (!host || showedOutsideTabs(host, location.kind)) return;
  const created = createWorkspaceTab(createTabId(), location);
  const tab = { ...created, ...tabNames(host.adapter, created) };
  const activeId = tabsState.activeTabId;
  if (options.background) {
    const position = lastBackgroundOpen?.fromId === activeId ? { afterId: lastBackgroundOpen.tabId } : "after-active";
    const next = insertWorkspaceTab(tabsState, tab, position, false);
    if (setState(next)) lastBackgroundOpen = { fromId: activeId, tabId: tab.id };
    return;
  }
  navigationRequests += 1;
  commitState(insertWorkspaceTab(tabsState, tab, "after-active"));
}

/** Close a tab. Closing the last one asks to close this window, which closes the app when it is the last, or leaves a new tab where the host keeps one. */
function close(id: string): void {
  const host = connection;
  if (!host) return;
  syncClosed();
  const next = closeWorkspaceTab(tabsState, id);
  if (next !== null) commitState(next);
  else if (host.emptyWindow === "new-tab") {
    commitState(closeWorkspaceTabsToNewTab(tabsState, [id], createWorkspaceTab(createTabId(), null)));
  } else host.requestWindowClose();
}

function reopen(closedIndex = 0): void {
  syncClosed();
  const reopened = connection && reopenWorkspaceTab(tabsState, createTabId, closedIndex);
  if (reopened) commitState(reopened.state);
}

/** Whether a tab may move into a new window of its own, which a window's last tab may not. */
function detachBlock(id: string): WorkspaceTabDetachBlock | null {
  if (!connection?.windows || !tabsState.tabs.some((tab) => tab.id === id)) return "unsupported";
  return tabsState.tabs.length <= 1 ? "last-tab" : null;
}

/** Save pending edits before tabs leave this window. Returns whether they may leave. */
async function saveBeforeDeparture(host: WorkspaceTabsConnection): Promise<boolean> {
  try {
    await host.flushPendingEdits?.();
    return true;
  } catch (error) {
    // A held Notes edit keeps the tabs here; the notice leads the user to the page that waits for a choice.
    if (reportNotesHeldEditFailure(error)) return false;
    throw error;
  }
}

/** Take a tab out of this window with its live location, after saving its pending edits. */
async function prepareDeparture(id: string): Promise<WorkspaceTab | null> {
  const host = connection;
  const tab = tabsState.tabs.find((candidate) => candidate.id === id);
  if (!host || !tab || !(await saveBeforeDeparture(host))) return null;
  const location = liveLocation(tab);
  setState(updateWorkspaceTab(tabsState, id, { location }));
  return tabsState.tabs.find((candidate) => candidate.id === id) ?? null;
}

/**
 * Run one move of a tab out of this window, refusing to start a second move of the same tab meanwhile. The
 * last tab may move to another window, which then closes this one.
 */
async function depart(id: string, move: (windows: WorkspaceTabWindows) => Promise<void>): Promise<void> {
  const windows = connection?.windows;
  if (!windows || detachBlock(id) === "unsupported" || departingTabIds.has(id)) return;
  departingTabIds.add(id);
  try {
    await move(windows);
  } finally {
    departingTabIds.delete(id);
  }
}

/** Move a tab into a new window of its own, opening it at `position` when given. */
function detach(id: string, position: ScreenPoint | null = null): Promise<void> {
  if (detachBlock(id)) return Promise.resolve();
  return depart(id, async (windows) => {
    const tab = await prepareDeparture(id);
    if (!tab) return;
    await windows.open(tab, position);
    const next = takeWorkspaceTab(tabsState, id);
    if (next) {
      departedTabIds.add(id);
      commitState(next);
    }
  });
}

/** Whether a group can move to a window of its own: it cannot without other windows or when it holds every tab. */
function canDetachGroup(groupId: string): boolean {
  return Boolean(connection?.windows) && tabsState.tabs.some((tab) => tab.groupId !== groupId);
}

/**
 * Move a group, with its name, color, and splits, into a new window, opening it at `position` when given. The new
 * window loads the group as the tabs it saved, showing `shownTabId`, or the tab shown here when the group holds it. The
 * tabs leave this window once that one is open.
 */
async function detachGroup(
  groupId: string,
  { position = null, shownTabId = null }: { position?: ScreenPoint | null; shownTabId?: string | null } = {},
): Promise<void> {
  const host = connection;
  const windows = host?.windows;
  const vaultId = storageVaultId;
  const ids = workspaceTabGroupTabIds(tabsState, groupId);
  if (!host || !windows || !vaultId || !canDetachGroup(groupId) || ids.some((id) => departingTabIds.has(id))) return;
  for (const id of ids) departingTabIds.add(id);
  try {
    if (!(await saveBeforeDeparture(host))) return;
    const moved = movedGroupState(groupId, shownTabId);
    if (!moved) return;
    const label = windows.createLabel();
    const key = `${STORAGE_PREFIX}:${vaultId}:${label}`;
    localStorage.setItem(key, serializeWorkspaceTabsState(moved));
    try {
      await windows.reopen(label, { focus: true, position });
    } catch (error) {
      forgetKey(key);
      throw error;
    }
    if (!removeDeparted(moved.tabs.map((tab) => tab.id))) host.requestWindowClose();
  } finally {
    for (const id of ids) departingTabIds.delete(id);
  }
}

/** A group with its live locations as another window takes it over, showing `shownTabId` when the group holds it. */
function movedGroupState(groupId: string, shownTabId: string | null): WorkspaceTabsState | null {
  const recorded = recordShownTabs();
  const shown = shownTabId !== null && workspaceTabGroupTabIds(recorded, groupId).includes(shownTabId);
  return workspaceTabGroupWindowState(shown ? { ...recorded, activeTabId: shownTabId } : recorded, groupId);
}

/**
 * Start dragging a group by its label, held at `grab`, telling the other windows so they can draw it and take its
 * drop. `shownTabId` is the group's tab on screen, which shows again wherever the group lands.
 */
function beginGroupDrag(groupId: string, grab: TabDragGrab, shownTabId: string | null): void {
  const windows = connection?.windows;
  const vaultId = storageVaultId;
  const group = tabsState.groups.find((candidate) => candidate.id === groupId);
  if (!windows || !vaultId || !group) return;
  ownGroupDrag = { groupId, shownTabId, state: { phase: "dragging" } };
  void connection?.flushPendingEdits?.().catch((error: unknown) => {
    if (!reportNotesHeldEditFailure(error)) console.error("Failed to save pending edits before a tab group drag:", error);
  });
  const tabCount = workspaceTabGroupTabIds(tabsState, groupId).length;
  void windows.announceGroupDrag(vaultId, group, tabCount, grab).catch((error: unknown) => {
    console.error("Failed to announce a tab group drag:", error);
  });
}

/** End the group drag started here, letting go of the group when another window took it meanwhile. */
function endGroupDrag(groupId: string): void {
  if (ownGroupDrag?.groupId !== groupId || ownGroupDrag.state.phase === "ended") return;
  const { state } = ownGroupDrag;
  ownGroupDrag = { ...ownGroupDrag, state: { phase: "ended" } };
  const windows = connection?.windows;
  if (windows && storageVaultId) {
    void windows.announceGroupDragEnd(storageVaultId, groupId).catch((error: unknown) => {
      console.error("Failed to announce the end of a tab group drag:", error);
    });
  }
  if (state.phase === "moved" && !removeDeparted(state.tabIds)) connection?.requestWindowClose();
}

/**
 * Settle a group whose drag ended outside this window. A window that took the drop asks for the group within a short
 * wait and gets it; otherwise the group opens in a new window at `position`, unless it holds every tab of this one.
 */
async function tearOffGroup(groupId: string, position: ScreenPoint | null, shownTabId: string | null): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, TEAR_OFF_SETTLE_MS));
  if (groupHandoff?.groupId === groupId) await groupHandoff.settled;
  else if (workspaceTabGroupTabIds(tabsState, groupId).some(holds)) await detachGroup(groupId, { position, shownTabId });
}

/**
 * Offer the group dragged from here to the window it was dropped on. Its tabs cannot start another move until that
 * window has them or the wait for it runs out.
 */
async function offerClaimedGroup({ sourceLabel, vaultId, groupId }: TabGroupClaim): Promise<void> {
  const host = connection;
  const ids = workspaceTabGroupTabIds(tabsState, groupId);
  if (!host?.windows || vaultId !== storageVaultId || ownGroupDrag?.groupId !== groupId || groupHandoff) return;
  if (ids.length === 0 || !ids.every(holds) || ids.some((id) => departingTabIds.has(id))) return;
  const { shownTabId } = ownGroupDrag;
  let settle: () => void = () => undefined;
  const settled = new Promise<void>((resolve) => { settle = resolve; });
  groupHandoff = { groupId, settled, settle };
  for (const id of ids) departingTabIds.add(id);
  const timer = setTimeout(settle, TAB_ARRIVAL_TIMEOUT_MS);
  try {
    const moved = (await saveBeforeDeparture(host)) ? movedGroupState(groupId, shownTabId) : null;
    if (!moved) return;
    await host.windows.offerGroup(sourceLabel, vaultId, moved);
    await settled;
  } finally {
    clearTimeout(timer);
    settle();
    groupHandoff = null;
    for (const id of ids) departingTabIds.delete(id);
  }
}

/** Whether this window's strip has room for the whole group another window drags. */
function canReceiveGroup(): boolean {
  return visitingGroup !== null && canAddWorkspaceTabs(tabsState, visitingGroup.drag.tabCount);
}

/** Take another window's dragged group, dropped here at `place`. Returns whether this window can take it. */
function claimGroup(place: WorkspaceTabsPlace): boolean {
  const windows = connection?.windows;
  if (!windows || visitingGroup?.phase !== "dragged" || !canReceiveGroup()) return false;
  const { drag } = visitingGroup;
  setVisitingGroup({ phase: "dropped", drag, place });
  visitingGroupTimer = setTimeout(() => setVisitingGroup(null), TAB_ARRIVAL_TIMEOUT_MS);
  void windows.claimGroup(drag.sourceLabel, drag.vaultId, drag.group.id).catch((error: unknown) => {
    console.error("Failed to ask for a dragged tab group:", error);
    setVisitingGroup(null);
  });
  return true;
}

/**
 * Move a tab dropped outside every window into a new window there. It waits briefly first, so a drop the
 * engine misreports while another window takes the tab cannot move it twice.
 */
async function tearOff(id: string, position: ScreenPoint | null): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, TEAR_OFF_SETTLE_MS));
  if (departedTabIds.has(id) || requestedTabIds.has(id)) return;
  await detach(id, position);
}

/**
 * Start dragging a tab held at `grab`, telling the other windows so they can draw it as it passes over them.
 * Returns what the drag carries, or null when tabs cannot leave this window.
 */
function beginDrag(id: string, grab: TabDragGrab): TabWindowDrag | null {
  const windows = connection?.windows;
  const found = tabsState.tabs.find((candidate) => candidate.id === id);
  const vaultId = storageVaultId;
  if (!found) return null;
  const tab = { ...found, location: liveLocation(found) };
  requestedTabIds.delete(id);
  dispatchDrag({ type: "begun", drag: { sourceLabel: windows?.label ?? null, tab, ...grab } });
  if (!windows || !vaultId) return null;
  void connection?.flushPendingEdits?.().catch((error: unknown) => {
    if (!reportNotesHeldEditFailure(error)) console.error("Failed to save pending edits before a tab drag:", error);
  });
  void windows.announceDrag(vaultId, tab, grab).catch((error: unknown) => {
    console.error("Failed to announce a tab drag:", error);
  });
  return { sourceLabel: windows.label, vaultId, tabId: id };
}

/**
 * End the drag of `tabId` as this window saw it end, on its drag source or by a drop on it, and tell the other
 * windows how it ended. Returns that end, or null when this window already heard of it, so each window acts on
 * a drag's end once.
 */
function finishDrag(tabId: string, outcome: TabDragOutcome): TabDragEnd | null {
  dispatchDrag({ type: "sourceEnded", tabId });
  if (dragState.live?.tab.id !== tabId) {
    closeIfLeftEmpty();
    return null;
  }
  const windows = connection?.windows;
  const vaultId = storageVaultId;
  if (windows && vaultId) {
    void windows.announceDragEnd(vaultId, tabId, outcome).catch((error: unknown) => {
      console.error("Failed to announce the end of a tab drag:", error);
    });
  }
  const end = { tabId, ...outcome };
  settleDrag(end);
  return end;
}

/** Act on the end of a drag another window saw end, unless this window already heard of it. */
function concludeDrag(ended: TabWindowDragEnded): void {
  if (dragState.live?.tab.id !== ended.tabId) return;
  const end = { tabId: ended.tabId, accepted: ended.accepted, screen: ended.screen };
  settleDrag(end);
  dragEndListener?.(end);
}

/** Forget a drag that ended. A tab dropped here that has not arrived keeps its place until it does. */
function settleDrag(end: TabDragEnd): void {
  dispatchDrag({ type: "settled", tabId: end.tabId });
  closeIfLeftEmpty();
}

/** Close this window once the drag it started ended, when its last tab left during that drag. */
function closeIfLeftEmpty(): void {
  if (dragState.own.phase !== "closePending") return;
  dispatchDrag({ type: "closed" });
  connection?.requestWindowClose();
}

/** Forget any drag under way, as when this window changes vault or disconnects. */
function resetDrag(): void {
  dispatchDrag({ type: "reset" });
  stopAwaitingArrival();
  setVisitingGroup(null);
  ownGroupDrag = null;
  groupHandoff?.settle();
}

/** Apply a tab drag event to this window's drag state. */
function dispatchDrag(event: TabDragEvent): void {
  dragState = transitionTabDrag(dragState, event);
}

function stopAwaitingArrival(): void {
  if (arrivalTimer !== null) clearTimeout(arrivalTimer);
  arrivalTimer = null;
}

/** Give up on a tab dropped here that has not arrived in time. */
function awaitArrival(tabId: string): void {
  stopAwaitingArrival();
  arrivalTimer = setTimeout(() => {
    arrivalTimer = null;
    dispatchDrag({ type: "arrivalTimedOut", tabId });
  }, TAB_ARRIVAL_TIMEOUT_MS);
}

/**
 * Ask for the dragged tab `tabId`, to show it next to `target` or at the end as soon as it arrives. While the
 * drag goes on the request repeats only now and then, until the window holding the tab lets it go; a drop
 * always asks. Returns whether this window can take the tab: it cannot without other windows or with a full
 * strip.
 */
function claim(
  tabId: string,
  target: TabDropTarget,
  { dropped = false }: { dropped?: boolean } = {},
): boolean {
  const windows = connection?.windows;
  const vaultId = storageVaultId;
  if (!windows || !vaultId) return false;
  if (holds(tabId)) return true;
  if (!canAddWorkspaceTab(tabsState)) return false;
  const now = performance.now();
  const ask = shouldAskForTab(dragState, tabId, dropped, now);
  dispatchDrag({ type: "claimed", tabId, target, dropped, askedAt: ask ? now : null });
  if (dropped) awaitArrival(tabId);
  if (!ask) return true;
  void windows.claim(vaultId, tabId).catch((error: unknown) => {
    console.error("Failed to ask for a dragged tab:", error);
  });
  return true;
}

/** Offer a dragged tab this window holds to the window that claimed it, with its live location and saved edits. */
function offerClaimedTab(request: TabWindowClaim): Promise<void> {
  if (request.vaultId !== storageVaultId || !holds(request.tabId)) return Promise.resolve();
  return depart(request.tabId, async (windows) => {
    const tab = await prepareDeparture(request.tabId);
    if (!tab || !holds(tab.id)) return;
    requestedTabIds.add(tab.id);
    await windows.offer(request.sourceLabel, request.vaultId, tab);
  });
}

/**
 * Remember the tabs the user closes with this window in the shared reopen history and stop saving its tabs.
 * Call right before the window closes or hides.
 */
function releaseWindow(): void {
  if (!connection?.windows || windowReleased) return;
  syncClosed();
  const tabs = tabsState.tabs
    .filter((tab) => !departedTabIds.has(tab.id))
    .map((tab) => ({ ...tab, location: liveLocation(tab) }));
  setState(rememberClosedWorkspaceTabs(tabsState, tabs));
  windowReleased = true;
  forgetStoredState();
  if (connection.windows.isHost) resetHiddenHostWindow();
}

/**
 * Give the host window fresh tabs as it hides, so it comes back as if newly opened, ready for whatever brings
 * it back, such as a notification that opens an item.
 */
function resetHiddenHostWindow(): void {
  departedTabIds.clear();
  cancelRestore();
  setState({ ...defaultWorkspaceTabsState(tabKinds(), createTabId), closed: tabsState.closed });
  void restoreActive();
}

/** Count the other app windows on screen, or zero when this is the only window the tabs know of. */
async function otherOpenWindows(): Promise<number> {
  return (await connection?.windows?.otherOpenWindows()) ?? 0;
}

function storageKeys(): string[] {
  const keys: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (key !== null) keys.push(key);
  }
  return keys;
}

/**
 * Reopen the other windows that were open when the app last quit, each with the tabs it saved. Saved
 * tabs that are no longer usable are forgotten instead of opening an empty window. Host window only.
 */
async function restoreWindows(): Promise<void> {
  const windows = connection?.windows;
  if (!windows?.isHost || !storageVaultId || typeof localStorage === "undefined") return;
  const prefix = `${STORAGE_PREFIX}:${storageVaultId}:`;
  for (const label of savedWindowLabels(storageKeys(), prefix)) {
    const key = `${prefix}${label}`;
    if (!readStoredKey(key)) {
      forgetKey(key);
      continue;
    }
    try {
      await windows.reopen(label);
    } catch (error) {
      console.error(`Failed to reopen window ${label}:`, error);
    }
  }
}

export function getWorkspaceTabs() {
  return {
    get tabs(): readonly WorkspaceTab[] {
      return tabsState.tabs;
    },
    get activeTabId(): string {
      return tabsState.activeTabId;
    },
    get activeTab(): WorkspaceTab {
      return currentTab();
    },
    get closed(): readonly ClosedWorkspaceTab[] {
      return tabsState.closed;
    },
    /**
     * Whether the shown tabs are restoring their places into the view stores. A view that follows a store, such as
     * a project's Notes following the selected project, waits until it ends so it does not replace the place being restored.
     */
    get restoring(): boolean {
      return restoring;
    },
    /**
     * The kind the pane of a shown tab presents, or null for the empty area of a new tab. It is the kind of the tab,
     * except while the tab restores its place: until the stores show that place, at most for
     * {@link TAB_PLACE_HOLD_LIMIT_MS}, the pane keeps the kind it presented, so the place of the tab shown before never
     * shows as the place of this one.
     */
    presentedKind,
    /** The kinds a tab can show in this window. */
    get kinds(): readonly View[] {
      return tabKinds();
    },
    /** Whether this window shows workspace tabs at all. */
    get canOpenTabs(): boolean {
      return connection !== null;
    },
    /** The address field shown in the active tab's slot, or null while that tab shows its label. */
    get address(): WorkspaceTabAddress | null {
      return shownAddress();
    },
    /** Whether a new tab can open in this window. */
    get canAddTab(): boolean {
      return canAddTab();
    },
    /** The tab drag under way in this vault, from this window or another, for this strip to draw as it passes over. */
    get liveDrag(): LiveTabDrag | null {
      return liveDrag;
    },
    /** Whether this window's strip has room for a tab from another window. */
    get canReceiveTab(): boolean {
      return canAddWorkspaceTab(tabsState);
    },
    /** The group another window drags or just dropped here, for this strip to draw. */
    get visitingGroup(): VisitingGroup | null {
      return visitingGroup;
    },
    /** Whether this window's strip has room for all of {@link visitingGroup}. */
    get canReceiveGroup(): boolean {
      return canReceiveGroup();
    },
    /** The split the active tab shows in, or null. */
    get split(): WorkspaceTabSplit | null {
      return workspaceTabSplit(tabsState, tabsState.activeTabId);
    },
    /** This window's tab groups. */
    get groups(): readonly WorkspaceTabGroup[] {
      return tabsState.groups;
    },
    /** How many times each pane scope's view was reloaded, which keys the mounted view. */
    get paneReloads(): Readonly<Record<WorkspacePaneScope, number>> {
      return paneReloads;
    },
    /** How many navigation requests took the active tab somewhere, which a shell watches to show the tabs. */
    get navigationRequests(): number {
      return navigationRequests;
    },
    /** The ids of the tabs after a tab and its split, which "Close tabs to the right" closes. */
    tabIdsAfter(id: string): string[] {
      return workspaceTabIdsAfter(tabsState, id);
    },
    /** The ids of a group's tabs, in strip order. */
    groupTabIds(groupId: string): string[] {
      return workspaceTabGroupTabIds(tabsState, groupId);
    },
    /** The tab shown beside the active one, or null. */
    get partnerTab(): WorkspaceTab | null {
      return partnerTab();
    },
    /** The split a tab belongs to, or null. */
    splitOf(id: string): WorkspaceTabSplit | null {
      return workspaceTabSplit(tabsState, id);
    },
    /** The view stores a shown tab reads and restores. */
    paneScope: scopeOf,
    /** Settles once the shown tabs finish restoring their locations into the view stores. */
    whenRestored(): Promise<void> {
      return latestRestore;
    },
    navigationScope,
    navigateIn,
    holds,
    connect,
    activate,
    focusPane,
    canOpenInSplit,
    openInSplit,
    openNewInSplit,
    newTab,
    navigate,
    editAddress,
    closeAddress,
    closeSplitSide,
    unsplit(id: string): void {
      setState(unsplitWorkspaceTab(tabsState, id));
    },
    swapSplit(id: string): void {
      setState(swapWorkspaceSplit(tabsState, id));
    },
    setSplitOrientation(id: string, orientation: WorkspaceSplitOrientation): void {
      setState(setWorkspaceSplitOrientation(tabsState, id, orientation));
    },
    resizeSplit(id: string, ratio: number): void {
      setState(resizeWorkspaceSplit(tabsState, id, ratio));
    },
    reload,
    duplicate,
    setPinned,
    createGroup,
    newTabInGroup,
    setGroupCollapsed,
    canDetachGroup,
    detachGroup,
    beginGroupDrag,
    endGroupDrag,
    tearOffGroup,
    claimGroup,
    closeMany,
    editGroup(groupId: string, patch: Partial<Pick<WorkspaceTabGroup, "title" | "color">>): void {
      setState(editWorkspaceTabGroup(tabsState, groupId, patch));
    },
    /** Add a tab to a group, or take it out of its group with `groupId` null. */
    setGroup(id: string, groupId: string | null): void {
      setState(setWorkspaceTabGroup(tabsState, id, groupId));
    },
    ungroup(groupId: string): void {
      setState(ungroupWorkspaceTabGroup(tabsState, groupId));
    },
    closeGroup(groupId: string): void {
      closeMany(workspaceTabGroupTabIds(tabsState, groupId));
    },
    showNeighborOf,
    showOutsideGroup,
    openLocation,
    close,
    reopen,
    /** Whether {@link place} would move anything. */
    wouldMove(ids: readonly string[], place: WorkspaceTabsPlace): boolean {
      return placeWorkspaceTabs(tabsState, ids, place) !== tabsState;
    },
    /**
     * Move tabs as one run beside others, taking the place's pinning and group. `restoredGroup` brings back the group
     * they return to when it was dropped with its last tab.
     */
    place(ids: readonly string[], place: WorkspaceTabsPlace, restoredGroup: WorkspaceTabGroup | null = null): void {
      setState(placeWorkspaceTabs(tabsState, ids, place, restoredGroup));
    },
    activateRelative(direction: -1 | 1): void {
      const id = relativeWorkspaceTabId(tabsState, direction);
      if (id) activate(id);
    },
    activateAt(index: number): void {
      const id = workspaceTabIdAtPosition(tabsState, index);
      if (id) activate(id);
    },
    detachBlock,
    detach,
    tearOff,
    beginDrag,
    finishDrag,
    claim,
    /** Act on the ends of drags this window hears of from another window. Returns a cleanup. */
    onDragEnd(listener: (end: TabDragEnd) => void): () => void {
      dragEndListener = listener;
      return () => {
        if (dragEndListener === listener) dragEndListener = null;
      };
    },
    releaseWindow,
    otherOpenWindows,
    restoreWindows,
  };
}

export type WorkspaceTabs = ReturnType<typeof getWorkspaceTabs>;
