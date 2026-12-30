// @vitest-environment jsdom

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { availableAppViews } from "$lib/navigation";
import type { TabWindowHandlers, WorkspaceTabWindows } from "$lib/windows/tab-windows";
import {
  kindLocation,
  MAX_WORKSPACE_TABS,
  WORKSPACE_TAB_GROUP_COLORS,
  type WorkspaceTab,
  type WorkspaceTabLocation,
  type WorkspaceTabsState,
} from "$lib/workspace-tabs/model";
import type { WorkspaceLocationAdapter, WorkspaceTabs } from "./workspace-tabs.svelte";

/** Each test connects to a vault of its own, so no tabs carry over from the one before. */
let VAULT_ID = "vault-0";
let vaultCount = 0;
const GRAB = { grabX: 4, grabY: 6, width: 120 };
const NO_SCREEN = { accepted: false, screen: null };
const ACCEPTED = { accepted: true, screen: null };

interface FakeWindows extends WorkspaceTabWindows {
  handlers: TabWindowHandlers;
}

function fakeWindows(label = "tab-window-a"): FakeWindows {
  const windows: FakeWindows = {
    label,
    isHost: false,
    handlers: {
      transfer: () => undefined,
      release: () => undefined,
      claim: () => undefined,
      dragStarted: () => undefined,
      dragEnded: () => undefined,
      groupDragStarted: () => undefined,
      groupDragEnded: () => undefined,
      groupClaim: () => undefined,
      groupTransfer: () => undefined,
      groupRelease: () => undefined,
      raised: () => undefined,
    },
    createLabel: () => "tab-window-new",
    open: vi.fn(async () => undefined),
    reopen: vi.fn(async () => undefined),
    offer: vi.fn(async () => undefined),
    release: vi.fn(async () => undefined),
    claim: vi.fn(async () => undefined),
    announceDrag: vi.fn(async () => undefined),
    announceDragEnd: vi.fn(async () => undefined),
    announceGroupDrag: vi.fn(async () => undefined),
    announceGroupDragEnd: vi.fn(async () => undefined),
    claimGroup: vi.fn(async () => undefined),
    offerGroup: vi.fn(async () => undefined),
    releaseGroup: vi.fn(async () => undefined),
    otherOpenWindows: vi.fn(async () => 1),
    minimize: vi.fn(async () => undefined),
    listen(handlers) {
      windows.handlers = handlers;
      return () => undefined;
    },
  };
  return windows;
}

const adapter: WorkspaceLocationAdapter = {
  read: () => null,
  itemTitle: () => null,
  viewTitle: () => null,
  projectName: () => null,
  paneView: (location) => location.kind,
  apply: async () => undefined,
};

/** What a test changes in the connection. */
type ConnectionOverrides = Partial<Parameters<WorkspaceTabs["connect"]>[0]>;

interface Harness {
  tabs: WorkspaceTabs;
  windows: FakeWindows | undefined;
  requestWindowClose: ReturnType<typeof vi.fn>;
}

let cleanups: (() => void)[] = [];

async function connect(withWindows = true, overrides: ConnectionOverrides = {}): Promise<Harness> {
  const { setActiveVaultIdentity } = await import("$lib/vault/active-vault");
  setActiveVaultIdentity(VAULT_ID);
  const { getWorkspaceTabs } = await import("./workspace-tabs.svelte");
  const tabs = getWorkspaceTabs();
  const windows = withWindows ? fakeWindows() : undefined;
  const requestWindowClose = vi.fn();
  cleanups.push($effect.root(() => {
    tabs.connect({ adapter, windows, requestWindowClose, flushPendingEdits: async () => undefined, ...overrides });
  }));
  flushSync();
  return { tabs, windows, requestWindowClose };
}

/** Two tabs, so either may leave without closing the window. */
function openSecondTab(tabs: WorkspaceTabs): [WorkspaceTab, WorkspaceTab] {
  const kinds = availableAppViews();
  const other = kinds.find((kind) => kind !== tabs.activeTab.location?.kind) ?? kinds[0];
  tabs.openLocation(kindLocation(other));
  const [first, second] = tabs.tabs;
  if (!first || !second) throw new Error("expected two tabs");
  return [first, second];
}

function foreignTab(id: string, base: WorkspaceTab): WorkspaceTab {
  return { ...base, id };
}

describe("workspace tab drags", () => {
  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    vi.useFakeTimers();
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
    vi.useRealTimers();
  });

  it("starts a drag that every window hears of and ends it once", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);

    const drag = tabs.beginDrag(first.id, GRAB);

    expect(drag).toEqual({ sourceLabel: "tab-window-a", vaultId: VAULT_ID, tabId: first.id });
    expect(tabs.liveDrag?.tab.id).toBe(first.id);
    expect(tabs.liveDrag?.sourceLabel).toBe("tab-window-a");
    expect(windows?.announceDrag).toHaveBeenCalledWith(VAULT_ID, expect.objectContaining({ id: first.id }), GRAB);

    expect(tabs.finishDrag(first.id, NO_SCREEN)).toEqual({ tabId: first.id, ...NO_SCREEN });
    expect(tabs.liveDrag).toBeNull();
    expect(windows?.announceDragEnd).toHaveBeenCalledWith(VAULT_ID, first.id, NO_SCREEN);
    expect(tabs.finishDrag(first.id, NO_SCREEN)).toBeNull();
    expect(windows?.announceDragEnd).toHaveBeenCalledTimes(1);
  });

  it("draws a drag without windows but carries nothing", async () => {
    const { tabs } = await connect(false);

    expect(tabs.beginDrag(tabs.activeTab.id, GRAB)).toBeNull();
    expect(tabs.liveDrag?.sourceLabel).toBeNull();
    expect(tabs.beginDrag("missing", GRAB)).toBeNull();
  });

  it("follows a drag another window started and acts on its end once", async () => {
    const { tabs, windows } = await connect();
    const listener = vi.fn();
    tabs.onDragEnd(listener);
    const dragged = foreignTab("foreign", tabs.activeTab);

    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: "other-vault", tab: dragged, ...GRAB });
    expect(tabs.liveDrag).toBeNull();
    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tab: dragged, ...GRAB });
    expect(tabs.liveDrag?.tab.id).toBe("foreign");

    const ended = { sourceLabel: "tab-window-b", vaultId: VAULT_ID, tabId: "foreign", ...ACCEPTED };
    windows?.handlers.dragEnded(ended);
    windows?.handlers.dragEnded(ended);

    expect(tabs.liveDrag).toBeNull();
    expect(listener).toHaveBeenCalledOnce();
    expect(listener).toHaveBeenCalledWith({ tabId: "foreign", ...ACCEPTED });
  });

  it("asks for a dragged tab now and then while it passes, and always on a drop", async () => {
    const { tabs, windows } = await connect();

    expect(tabs.claim("foreign", null)).toBe(true);
    expect(tabs.claim("foreign", null)).toBe(true);
    expect(windows?.claim).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(200);
    expect(tabs.claim("foreign", null)).toBe(true);
    expect(windows?.claim).toHaveBeenCalledTimes(2);

    expect(tabs.claim("foreign", null, { dropped: true })).toBe(true);
    expect(windows?.claim).toHaveBeenCalledTimes(3);
  });

  it("cannot take a dragged tab without windows, and holds its own tab already", async () => {
    const solo = await connect(false);
    expect(solo.tabs.claim("foreign", null)).toBe(false);
    for (const cleanup of cleanups) cleanup();
    cleanups = [];

    const { tabs, windows } = await connect();
    expect(tabs.claim(tabs.activeTab.id, null)).toBe(true);
    expect(windows?.claim).not.toHaveBeenCalled();
  });

  it("places a claimed tab at its target when it arrives and confirms the move", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);
    const arriving = foreignTab("foreign", first);

    tabs.claim("foreign", { anchorIds: [first.id], placement: "before", pinned: false, groupId: null });
    windows?.handlers.transfer({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tab: arriving });

    expect(tabs.tabs.map(({ id }) => id).indexOf("foreign")).toBe(0);
    expect(windows?.release).toHaveBeenCalledWith("tab-window-b", VAULT_ID, "foreign");
  });

  it("keeps a dropped tab's target after its drag ends until the tab arrives", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);
    const dragged = foreignTab("foreign", first);
    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tab: dragged, ...GRAB });

    tabs.claim("foreign", { anchorIds: [first.id], placement: "before", pinned: false, groupId: null }, { dropped: true });
    windows?.handlers.dragEnded({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tabId: "foreign", ...ACCEPTED });
    windows?.handlers.transfer({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tab: dragged });

    expect(tabs.tabs[0]?.id).toBe("foreign");
  });

  it("forgets a hovered tab's target when its drag ends without a drop here", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);
    const dragged = foreignTab("foreign", first);
    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tab: dragged, ...GRAB });

    tabs.claim("foreign", { anchorIds: [first.id], placement: "before", pinned: false, groupId: null });
    windows?.handlers.dragEnded({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tabId: "foreign", ...NO_SCREEN });
    windows?.handlers.transfer({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tab: dragged });

    expect(tabs.tabs.at(-1)?.id).toBe("foreign");
  });

  it("gives up a dropped tab's target once it has not arrived in time", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);
    const dragged = foreignTab("foreign", first);

    tabs.claim("foreign", { anchorIds: [first.id], placement: "before", pinned: false, groupId: null }, { dropped: true });
    const { TAB_ARRIVAL_TIMEOUT_MS } = await import("./workspace-tabs.svelte");
    vi.advanceTimersByTime(TAB_ARRIVAL_TIMEOUT_MS);
    windows?.handlers.transfer({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tab: dragged });

    expect(tabs.tabs.at(-1)?.id).toBe("foreign");
  });

  it("hides the window whose last tab left during its own drag and closes it when the drag ends", async () => {
    const { tabs, windows, requestWindowClose } = await connect();
    const only = tabs.activeTab;
    tabs.beginDrag(only.id, GRAB);

    windows?.handlers.release({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tabId: only.id });

    expect(windows?.minimize).toHaveBeenCalledOnce();
    expect(requestWindowClose).not.toHaveBeenCalled();
    expect(tabs.holds(only.id)).toBe(false);

    tabs.finishDrag(only.id, ACCEPTED);
    expect(requestWindowClose).toHaveBeenCalledOnce();
  });

  it("closes the emptied window when its own drag ends even after another drag replaced the drawn one", async () => {
    const { tabs, windows, requestWindowClose } = await connect();
    const only = tabs.activeTab;
    tabs.beginDrag(only.id, GRAB);
    windows?.handlers.release({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tabId: only.id });
    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tab: foreignTab("foreign", only), ...GRAB });

    expect(tabs.finishDrag(only.id, ACCEPTED)).toBeNull();
    expect(requestWindowClose).toHaveBeenCalledOnce();
    expect(tabs.liveDrag?.tab.id).toBe("foreign");
  });

  it("closes the window at once when its last tab leaves outside a drag", async () => {
    const { tabs, windows, requestWindowClose } = await connect();

    windows?.handlers.release({ sourceLabel: "tab-window-b", targetLabel: "tab-window-a", vaultId: VAULT_ID, tabId: tabs.activeTab.id });

    expect(windows?.minimize).not.toHaveBeenCalled();
    expect(requestWindowClose).toHaveBeenCalledOnce();
  });

  it("leaves a torn-off tab to the window that asked for it", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);

    windows?.handlers.claim({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tabId: first.id });
    await vi.waitFor(() => expect(windows?.offer).toHaveBeenCalledOnce());
    const tearing = tabs.tearOff(first.id, null);
    await vi.advanceTimersByTimeAsync(300);
    await tearing;

    expect(windows?.open).not.toHaveBeenCalled();
  });

  it("tears off a dropped tab into a window of its own after a short wait", async () => {
    const { tabs, windows } = await connect();
    const [first] = openSecondTab(tabs);

    const tearing = tabs.tearOff(first.id, { x: 10, y: 20 });
    await vi.advanceTimersByTimeAsync(300);
    await tearing;

    expect(windows?.open).toHaveBeenCalledWith(expect.objectContaining({ id: first.id }), { x: 10, y: 20 });
    expect(tabs.holds(first.id)).toBe(false);
  });

  it("leaves readers of the drawn drag alone while a hovered tab is claimed", async () => {
    const { tabs, windows } = await connect();
    windows?.handlers.dragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, tab: foreignTab("foreign", tabs.activeTab), ...GRAB });
    let reads = 0;
    cleanups.push($effect.root(() => {
      $effect(() => {
        void tabs.liveDrag;
        reads += 1;
      });
    }));
    flushSync();
    const before = reads;

    tabs.claim("foreign", null);
    vi.advanceTimersByTime(200);
    tabs.claim("foreign", null);
    flushSync();

    expect(reads).toBe(before);
  });

  it("forgets a drag under way when the vault changes", async () => {
    const { tabs } = await connect();
    const [first] = openSecondTab(tabs);
    tabs.beginDrag(first.id, GRAB);

    const { setActiveVaultIdentity } = await import("$lib/vault/active-vault");
    setActiveVaultIdentity("another-vault");

    expect(tabs.liveDrag).toBeNull();
  });
});

describe("tab group drags between windows", () => {
  const FROM_B = { sourceLabel: "tab-window-b", targetLabel: "tab-window-a" };
  const foreignGroup = { id: "foreign-group", title: "Work", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    vi.useFakeTimers();
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
    vi.useRealTimers();
  });

  /** A window with the group of two tabs that window B drags, as B sends it. */
  function foreignWindow(base: WorkspaceTab): WorkspaceTabsState {
    const tabs = ["f1", "f2"].map((id) => ({ ...foreignTab(id, base), groupId: foreignGroup.id }));
    return { tabs, activeTabId: "f2", closed: [], splits: [], groups: [foreignGroup] };
  }

  function startForeignDrag(windows: FakeWindows, tabCount = 2): void {
    windows.handlers.groupDragStarted({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, group: foreignGroup, tabCount, ...GRAB });
  }

  /** A window that drags a group of one of its two tabs, or of both. */
  async function draggingGroup(requested: { wholeWindow?: boolean } = {}) {
    const { tabs, windows, requestWindowClose } = await connect();
    const [first, second] = openSecondTab(tabs);
    const groupId = tabs.createGroup(requested.wholeWindow ? [first.id, second.id] : second.id);
    if (!groupId || !windows) throw new Error("expected a group and windows");
    tabs.beginGroupDrag(groupId, GRAB, second.id);
    return { tabs, windows, requestWindowClose, groupId, first, second };
  }

  it("takes a group dropped here at its place once it arrives, and confirms it", async () => {
    const { tabs, windows } = await connect();
    const [first, second] = openSecondTab(tabs);
    if (!windows) throw new Error("expected windows");
    startForeignDrag(windows);
    expect(tabs.visitingGroup?.phase).toBe("dragged");

    expect(tabs.claimGroup({ anchorIds: [second.id], placement: "before", pinned: false, groupId: foreignGroup.id })).toBe(true);
    expect(windows.claimGroup).toHaveBeenCalledWith("tab-window-b", VAULT_ID, foreignGroup.id);
    windows.handlers.groupDragEnded({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, groupId: foreignGroup.id });
    expect(tabs.visitingGroup?.phase).toBe("dropped");

    windows.handlers.groupTransfer({ ...FROM_B, vaultId: VAULT_ID, moved: foreignWindow(first) });
    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id, "f1", "f2", second.id]);
    expect(tabs.activeTabId).toBe("f2");
    expect(tabs.visitingGroup).toBeNull();
    expect(windows.releaseGroup).toHaveBeenCalledWith("tab-window-b", VAULT_ID, foreignGroup.id, ["f1", "f2"]);
  });

  it("forgets a group that was not dropped here, belongs to another vault, or never arrives", async () => {
    const { tabs, windows } = await connect();
    if (!windows) throw new Error("expected windows");
    windows.handlers.groupDragStarted({ sourceLabel: "tab-window-b", vaultId: "other", group: foreignGroup, tabCount: 2, ...GRAB });
    expect(tabs.visitingGroup).toBeNull();

    startForeignDrag(windows);
    windows.handlers.groupDragEnded({ sourceLabel: "tab-window-b", vaultId: VAULT_ID, groupId: foreignGroup.id });
    expect(tabs.visitingGroup).toBeNull();

    startForeignDrag(windows);
    tabs.claimGroup({ anchorIds: [], placement: "after", pinned: false, groupId: foreignGroup.id });
    const { TAB_ARRIVAL_TIMEOUT_MS } = await import("./workspace-tabs.svelte");
    vi.advanceTimersByTime(TAB_ARRIVAL_TIMEOUT_MS);
    expect(tabs.visitingGroup).toBeNull();
  });

  it("refuses a group it has no room for", async () => {
    const { tabs, windows } = await connect();
    if (!windows) throw new Error("expected windows");
    startForeignDrag(windows, MAX_WORKSPACE_TABS);
    expect(tabs.canReceiveGroup).toBe(false);
    expect(tabs.claimGroup({ anchorIds: [], placement: "after", pinned: false, groupId: foreignGroup.id })).toBe(false);
    expect(windows.claimGroup).not.toHaveBeenCalled();
  });

  it("gives the group to the window it was dropped on, letting go of it when the drag ends", async () => {
    const { tabs, windows, groupId, first, second } = await draggingGroup();
    expect(windows.announceGroupDrag).toHaveBeenCalledWith(VAULT_ID, expect.objectContaining({ id: groupId }), 1, GRAB);

    windows.handlers.groupClaim({ ...FROM_B, vaultId: VAULT_ID, groupId });
    await vi.waitFor(() => expect(windows.offerGroup).toHaveBeenCalledOnce());
    expect(windows.offerGroup).toHaveBeenCalledWith("tab-window-b", VAULT_ID, expect.objectContaining({ activeTabId: second.id }));
    windows.handlers.groupRelease({ ...FROM_B, vaultId: VAULT_ID, groupId, tabIds: [second.id] });
    expect(tabs.groupTabIds(groupId)).toEqual([second.id]);

    tabs.endGroupDrag(groupId);
    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
    expect(windows.announceGroupDragEnd).toHaveBeenCalledWith(VAULT_ID, groupId);
    expect(windows.reopen).not.toHaveBeenCalled();
  });

  it("leaves the group to a window that asks for it after the drag ended", async () => {
    const { tabs, windows, groupId, first, second } = await draggingGroup();
    tabs.endGroupDrag(groupId);
    const tearing = tabs.tearOffGroup(groupId, null, second.id);
    windows.handlers.groupClaim({ ...FROM_B, vaultId: VAULT_ID, groupId });
    await vi.advanceTimersByTimeAsync(300);
    windows.handlers.groupRelease({ ...FROM_B, vaultId: VAULT_ID, groupId, tabIds: [second.id] });
    await tearing;

    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
    expect(windows.reopen).not.toHaveBeenCalled();
  });

  it("opens the group in a window of its own when no window asks for it", async () => {
    const { tabs, windows, groupId, first, second } = await draggingGroup();
    tabs.endGroupDrag(groupId);
    const tearing = tabs.tearOffGroup(groupId, { x: 10, y: 20 }, second.id);
    await vi.advanceTimersByTimeAsync(300);
    await tearing;

    expect(windows.reopen).toHaveBeenCalledWith("tab-window-new", { focus: true, position: { x: 10, y: 20 } });
    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
  });

  it("closes the window when its drag ends and the group held every tab", async () => {
    const { tabs, windows, requestWindowClose, groupId, first, second } = await draggingGroup({ wholeWindow: true });
    windows.handlers.groupClaim({ ...FROM_B, vaultId: VAULT_ID, groupId });
    await vi.waitFor(() => expect(windows.offerGroup).toHaveBeenCalledOnce());
    windows.handlers.groupRelease({ ...FROM_B, vaultId: VAULT_ID, groupId, tabIds: [first.id, second.id] });
    expect(requestWindowClose).not.toHaveBeenCalled();

    tabs.endGroupDrag(groupId);
    expect(requestWindowClose).toHaveBeenCalledOnce();
  });

  it("keeps a group the other window could not take", async () => {
    const { tabs, windows, groupId, second } = await draggingGroup();
    windows.handlers.groupClaim({ ...FROM_B, vaultId: VAULT_ID, groupId });
    await vi.waitFor(() => expect(windows.offerGroup).toHaveBeenCalledOnce());
    tabs.endGroupDrag(groupId);
    const tearing = tabs.tearOffGroup(groupId, null, second.id);
    const { TAB_ARRIVAL_TIMEOUT_MS } = await import("./workspace-tabs.svelte");
    await vi.advanceTimersByTimeAsync(TAB_ARRIVAL_TIMEOUT_MS);
    await tearing;

    expect(tabs.groupTabIds(groupId)).toEqual([second.id]);
    expect(tabs.holds(second.id)).toBe(true);
    expect(windows.reopen).not.toHaveBeenCalled();
  });
});

describe("opening places in tabs", () => {
  const page = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page" } } as const;

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
  });

  it("opens a new tab even when another tab already shows the place, like a browser", async () => {
    const { tabs } = await connect();
    tabs.openLocation(page);
    const shown = tabs.activeTab.id;
    openSecondTab(tabs);
    const count = tabs.tabs.length;

    tabs.openLocation(page);

    expect(tabs.tabs).toHaveLength(count + 1);
    expect(tabs.activeTabId).not.toBe(shown);
    expect(tabs.activeTab.location).toEqual(page);
  });

  it("adds a background tab even when a tab already shows the place, leaving the current one in front", async () => {
    const { tabs } = await connect();
    tabs.openLocation(page);
    const shown = tabs.activeTab.id;
    const count = tabs.tabs.length;

    tabs.openLocation(page, { background: true });

    expect(tabs.tabs).toHaveLength(count + 1);
    expect(tabs.activeTabId).toBe(shown);
    expect(tabs.tabs.filter((tab) => tab.location?.item?.id === "page")).toHaveLength(2);
  });
});

describe("new tabs and the address field", () => {
  const page = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page" } } as const;

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
  });

  afterEach(() => {
    cleanups.forEach((cleanup) => cleanup());
    cleanups = [];
  });

  it("opens a blank new tab after the active one, showing its address field", async () => {
    const { tabs } = await connect();
    const [first, second] = openSecondTab(tabs);
    tabs.activate(first.id);

    tabs.newTab("after-active");

    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id, tabs.activeTabId, second.id]);
    expect(tabs.activeTab.location).toBeNull();
    expect(tabs.address?.tabId).toBe(tabs.activeTabId);
  });

  it("puts a new tab from the button after every other tab", async () => {
    const { tabs } = await connect();
    const [first] = openSecondTab(tabs);
    tabs.activate(first.id);

    tabs.newTab("end");

    expect(tabs.tabs.at(-1)?.id).toBe(tabs.activeTabId);
  });

  it("takes the new tab to a place in place, and puts the label back", async () => {
    const { tabs } = await connect();
    tabs.newTab();
    const blank = tabs.activeTabId;
    const count = tabs.tabs.length;

    tabs.navigate(page);

    expect(tabs.tabs).toHaveLength(count);
    expect(tabs.activeTabId).toBe(blank);
    expect(tabs.activeTab.location).toEqual(page);
    expect(tabs.address).toBeNull();
  });

  it("counts navigations and places opened in front, but not blank, background, or switched tabs", async () => {
    const { tabs } = await connect();
    const [first] = openSecondTab(tabs);
    const before = tabs.navigationRequests;
    tabs.activate(first.id);
    tabs.newTab();
    tabs.openLocation(page, { background: true });
    expect(tabs.navigationRequests).toBe(before);

    tabs.navigate(page);
    tabs.openLocation(page);

    expect(tabs.navigationRequests).toBe(before + 2);
  });

  it("shows the address field of a tab with a place only while it is being edited", async () => {
    const { tabs } = await connect();
    tabs.openLocation(page);
    expect(tabs.address).toBeNull();

    tabs.editAddress();
    expect(tabs.address?.tabId).toBe(tabs.activeTabId);

    tabs.closeAddress();
    expect(tabs.address).toBeNull();
  });

  it("stops editing the address when another tab comes to the front", async () => {
    const { tabs } = await connect();
    const [first, second] = openSecondTab(tabs);
    tabs.editAddress();

    tabs.activate(tabs.activeTabId === first.id ? second.id : first.id);

    expect(tabs.address).toBeNull();
  });

  it("keeps a new tab's address field when the field is dismissed", async () => {
    const { tabs } = await connect();
    tabs.newTab();

    tabs.closeAddress();

    expect(tabs.address?.tabId).toBe(tabs.activeTabId);
  });

  it("does not remember a blank tab as closed", async () => {
    const { tabs } = await connect();
    openSecondTab(tabs);
    const closedCount = tabs.closed.length;
    tabs.newTab();

    tabs.close(tabs.activeTabId);

    expect(tabs.closed).toHaveLength(closedCount);
  });
});

describe("tab menu actions", () => {
  const page = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page" } } as const;

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
  });

  afterEach(() => {
    cleanups.forEach((cleanup) => cleanup());
    cleanups = [];
  });

  it("opens a new tab beside the active one with its address field ready", async () => {
    const { tabs } = await connect();
    const active = tabs.activeTabId;

    tabs.openNewInSplit();

    expect(tabs.activeTabId).not.toBe(active);
    expect(tabs.activeTab.location).toBeNull();
    expect(tabs.address?.tabId).toBe(tabs.activeTabId);
    expect(tabs.splitOf(active)).not.toBeNull();
  });

  it("remounts the shown pane on reload and leaves a new tab alone", async () => {
    const { tabs } = await connect();
    tabs.openLocation(page);
    const scope = tabs.paneScope(tabs.activeTabId);
    const before = tabs.paneReloads[scope];

    tabs.reload();
    expect(tabs.paneReloads[scope]).toBe(before + 1);

    tabs.newTab();
    const blankScope = tabs.paneScope(tabs.activeTabId);
    const blankBefore = tabs.paneReloads[blankScope];
    tabs.reload();
    expect(tabs.paneReloads[blankScope]).toBe(blankBefore);
  });

  it("shows a hidden tab instead of reloading it", async () => {
    const { tabs } = await connect();
    const [first, second] = openSecondTab(tabs);
    const hidden = tabs.activeTabId === first.id ? second.id : first.id;

    tabs.reload(hidden);

    expect(tabs.activeTabId).toBe(hidden);
  });

  it("duplicates a tab right after it, keeping its place", async () => {
    const { tabs } = await connect();
    tabs.openLocation(page);
    const original = tabs.activeTabId;

    tabs.duplicate(original);

    const index = tabs.tabs.findIndex((tab) => tab.id === original);
    expect(tabs.tabs[index + 1]?.location).toEqual(page);
    expect(tabs.activeTabId).toBe(tabs.tabs[index + 1]?.id);
  });

  it("moves a pinned tab to the start and takes it out of its group", async () => {
    const { tabs } = await connect();
    const [, second] = openSecondTab(tabs);
    const groupId = tabs.createGroup(second.id);
    expect(groupId).not.toBeNull();

    tabs.setPinned(second.id, true);

    expect(tabs.tabs[0]?.id).toBe(second.id);
    expect(tabs.tabs[0]?.pinned).toBe(true);
    expect(tabs.tabs[0]?.groupId).toBeNull();
    expect(tabs.groups).toHaveLength(0);
  });

  it("collapses the active group onto a tab outside it, opening a new one when there is none", async () => {
    const { tabs } = await connect();
    const [first, second] = openSecondTab(tabs);
    const groupId = tabs.createGroup(second.id);
    if (!groupId) throw new Error("expected a group");

    tabs.setGroupCollapsed(groupId, true);
    expect(tabs.activeTabId).toBe(first.id);
    expect(tabs.groups[0]?.collapsed).toBe(true);

    tabs.setGroupCollapsed(groupId, false);
    tabs.setGroup(first.id, groupId);
    tabs.setGroupCollapsed(groupId, true);
    expect(tabs.tabs).toHaveLength(3);
    expect(tabs.activeTab).toMatchObject({ location: null, groupId: null });
    expect(tabs.groups[0]?.collapsed).toBe(true);
  });

  it("opens a new tab at the end of a group, expanding it", async () => {
    const { tabs } = await connect();
    const [first] = openSecondTab(tabs);
    const groupId = tabs.createGroup(first.id);
    if (!groupId) throw new Error("expected a group");
    tabs.setGroupCollapsed(groupId, true);

    tabs.newTabInGroup(groupId);

    expect(tabs.tabs[1]).toMatchObject({ location: null, groupId });
    expect(tabs.activeTabId).toBe(tabs.tabs[1]?.id);
    expect(tabs.groups[0]?.collapsed).toBe(false);
  });

  it("moves a group to a new window and keeps it here when the window does not open", async () => {
    const { tabs, windows } = await connect();
    const [first, second] = openSecondTab(tabs);
    const groupId = tabs.createGroup(second.id);
    if (!groupId || !windows) throw new Error("expected a group and windows");

    vi.mocked(windows.reopen).mockRejectedValueOnce(new Error("no window"));
    await expect(tabs.detachGroup(groupId)).rejects.toThrow("no window");
    expect(tabs.tabs).toHaveLength(2);

    await tabs.detachGroup(groupId);
    expect(windows.reopen).toHaveBeenLastCalledWith("tab-window-new", { focus: true, position: null });
    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
    expect(tabs.groups).toHaveLength(0);
  });

  it("opens a dragged group's window where it was dropped, showing the tab that was shown before the drag", async () => {
    const { tabs, windows } = await connect();
    const [first, second] = openSecondTab(tabs);
    tabs.newTab("end");
    const third = tabs.activeTab;
    const groupId = tabs.createGroup([second.id, third.id]);
    if (!groupId || !windows) throw new Error("expected a group and windows");

    tabs.showOutsideGroup(groupId);
    expect(tabs.activeTabId).toBe(first.id);

    const position = { x: 40, y: 60 };
    await tabs.detachGroup(groupId, { position, shownTabId: third.id });
    expect(windows.reopen).toHaveBeenLastCalledWith("tab-window-new", { focus: true, position });
    const saved = Object.entries(localStorage).find(([key]) => key.endsWith(`:${VAULT_ID}:tab-window-new`))?.[1] as string;
    expect(JSON.parse(saved)).toMatchObject({ activeTabId: third.id, groups: [{ id: groupId }] });
    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
  });

  it("cannot move a group that holds every tab of its window", async () => {
    const { tabs } = await connect();
    const [first, second] = openSecondTab(tabs);
    const groupId = tabs.createGroup(first.id);
    if (!groupId) throw new Error("expected a group");
    expect(tabs.canDetachGroup(groupId)).toBe(true);
    tabs.setGroup(second.id, groupId);
    expect(tabs.canDetachGroup(groupId)).toBe(false);
  });

  it("closes the tabs after a tab and keeps the window when some remain", async () => {
    const { tabs, requestWindowClose } = await connect();
    const [first] = openSecondTab(tabs);
    tabs.newTab("end");

    tabs.closeMany(tabs.tabIdsAfter(first.id));

    expect(tabs.tabs.map((tab) => tab.id)).toEqual([first.id]);
    expect(requestWindowClose).not.toHaveBeenCalled();
  });
});

describe("workspace tab limits set by the shell", () => {
  const PHONE_KINDS = availableAppViews().filter((kind) => kind !== "calendar");

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
  });

  it("starts on the first kind its tabs can show", async () => {
    const { getNavigation } = await import("./navigation.svelte");
    getNavigation().navigate("calendar");

    const { tabs } = await connect(false, { tabKinds: PHONE_KINDS });

    expect(tabs.kinds).toEqual(PHONE_KINDS);
    expect(tabs.tabs.map((tab) => tab.location?.kind)).toEqual([PHONE_KINDS[0]]);
    expect(getNavigation().current).toBe(PHONE_KINDS[0]);
  });

  it("hands a kind its tabs leave out to the shell and keeps the tabs as they are", async () => {
    const { getNavigation } = await import("./navigation.svelte");
    const showOutsideTabs = vi.fn();
    const { tabs } = await connect(false, { tabKinds: PHONE_KINDS, showOutsideTabs });
    const before = tabs.tabs;
    const requests = tabs.navigationRequests;

    tabs.navigate(kindLocation("calendar"));
    tabs.openLocation(kindLocation("calendar"));
    tabs.openLocation(kindLocation("calendar"), { background: true });
    getNavigation().navigate("calendar");

    expect(showOutsideTabs.mock.calls).toEqual([["calendar"], ["calendar"], ["calendar"], ["calendar"]]);
    expect(tabs.tabs).toEqual(before);
    expect(tabs.navigationRequests).toBe(requests);
    expect(getNavigation().current).toBe(PHONE_KINDS[0]);
  });

  it("opens no new tab while the shell shows something in its place", async () => {
    let intercepts = true;
    const { tabs } = await connect(false, { interceptNewTab: () => intercepts });

    tabs.newTab();
    tabs.openNewInSplit();
    expect(tabs.tabs).toHaveLength(1);

    intercepts = false;
    tabs.newTab();
    expect(tabs.tabs).toHaveLength(2);
  });
});

describe("tab names while the stores load", () => {
  const channel = (id: string): WorkspaceTabLocation => ({
    kind: "projects",
    projectId: "p1",
    item: { type: "project-view", id: "chat-view", place: { type: "chat-channel", id } },
  });

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
  });

  it("keeps the cached name of the same place and drops it when the tab goes to another one", async () => {
    let names: Record<string, string> = { general: "general" };
    const { tabs } = await connect(false, {
      adapter: {
        ...adapter,
        itemTitle: ({ item }) => (item?.type === "project-view" && item.place ? names[item.place.id] ?? null : null),
        viewTitle: () => "Chat",
      },
    });
    tabs.navigate(channel("general"));
    expect(tabs.activeTab.title).toBe("general");

    names = {};
    tabs.navigate(channel("general"));
    expect(tabs.activeTab.title).toBe("general");

    tabs.navigate(channel("other"));
    expect(tabs.activeTab.title).toBe("Chat");

    names = { other: "other" };
    tabs.navigate(channel("other"));
    expect(tabs.activeTab.title).toBe("other");
  });

  it("drops the cached name when the view itself goes to a place whose name is not loaded", async () => {
    let shown = $state.raw(channel("general"));
    const { tabs } = await connect(false, {
      adapter: {
        ...adapter,
        read: () => shown,
        itemTitle: ({ item }) => (item?.type === "project-view" && item.place?.id === "general" ? "general" : null),
        viewTitle: () => "Chat",
      },
    });
    tabs.navigate(channel("general"));
    await tabs.whenRestored();
    expect(tabs.activeTab.title).toBe("general");

    shown = channel("other");
    flushSync();
    expect(tabs.activeTab.location).toEqual(channel("other"));
    expect(tabs.activeTab.title).toBe("Chat");
  });
});

describe("what a pane presents while its tab restores its place", () => {
  /** An adapter whose restores wait for the test, each reporting its place as shown when the test says so. */
  function gatedAdapter() {
    let gated = false;
    const pending: Array<{ shown: () => void; settle: () => void; fail: (error: Error) => void }> = [];
    const gatedApply: WorkspaceLocationAdapter["apply"] = (_location, _isCurrent, _scope, onShown) => {
      if (!gated) {
        onShown?.();
        return Promise.resolve();
      }
      return new Promise<void>((resolve, reject) => {
        pending.push({ shown: () => onShown?.(), settle: resolve, fail: reject });
      });
    };
    return {
      adapter: { ...adapter, apply: gatedApply },
      gate: () => { gated = true; },
      get last() {
        const restore = pending.at(-1);
        if (!restore) throw new Error("expected a pending restore");
        return restore;
      },
    };
  }

  /** A window with two tabs of different kinds, the first one active and restored. */
  async function twoRestoredTabs() {
    const gates = gatedAdapter();
    const { tabs } = await connect(false, { adapter: gates.adapter });
    const [first, second] = openSecondTab(tabs);
    tabs.activate(first.id);
    await tabs.whenRestored();
    const firstKind = first.location?.kind;
    const secondKind = second.location?.kind;
    if (!firstKind || !secondKind || firstKind === secondKind) throw new Error("expected two kinds");
    gates.gate();
    return { tabs, gates, first, second, firstKind, secondKind };
  }

  beforeEach(() => {
    vaultCount += 1;
    VAULT_ID = `vault-${vaultCount}`;
    localStorage.clear();
  });

  afterEach(() => {
    vi.useRealTimers();
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
  });

  it("keeps the kind it presented until the stores show the place of the tab", async () => {
    const { tabs, gates, second, firstKind, secondKind } = await twoRestoredTabs();

    tabs.activate(second.id);
    expect(tabs.presentedKind(second.id)).toBe(firstKind);
    expect(tabs.restoring).toBe(true);

    gates.last.shown();
    expect(tabs.presentedKind(second.id)).toBe(secondKind);
    expect(tabs.restoring).toBe(true);

    gates.last.settle();
    await tabs.whenRestored();
    expect(tabs.presentedKind(second.id)).toBe(secondKind);
    expect(tabs.restoring).toBe(false);
  });

  it("presents the tab with its loading state once the hold limit passes", async () => {
    const { tabs, gates, second, firstKind, secondKind } = await twoRestoredTabs();
    const { TAB_PLACE_HOLD_LIMIT_MS } = await import("./workspace-tabs.svelte");
    vi.useFakeTimers();

    tabs.activate(second.id);
    await vi.advanceTimersByTimeAsync(TAB_PLACE_HOLD_LIMIT_MS - 1);
    expect(tabs.presentedKind(second.id)).toBe(firstKind);

    await vi.advanceTimersByTimeAsync(1);
    expect(tabs.presentedKind(second.id)).toBe(secondKind);
    expect(tabs.restoring).toBe(true);

    gates.last.settle();
    await tabs.whenRestored();
    expect(tabs.restoring).toBe(false);
  });

  it("presents the tab when its restore fails", async () => {
    const { tabs, gates, second, secondKind } = await twoRestoredTabs();
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);

    tabs.activate(second.id);
    gates.last.fail(new Error("restore failed"));
    await tabs.whenRestored();

    expect(tabs.presentedKind(second.id)).toBe(secondKind);
    expect(tabs.restoring).toBe(false);
    expect(logged).toHaveBeenCalled();
    logged.mockRestore();
  });

  it("ignores the report of a restore that a later tab switch replaced", async () => {
    const { tabs, gates, first, second, firstKind } = await twoRestoredTabs();

    tabs.activate(second.id);
    const replaced = gates.last;
    tabs.activate(first.id);
    replaced.shown();

    expect(tabs.presentedKind(first.id)).toBe(firstKind);
    expect(tabs.restoring).toBe(true);
  });

  it("presents the empty area of a new tab at once, and keeps it until the stores show its first place", async () => {
    const { tabs, gates, firstKind } = await twoRestoredTabs();

    tabs.newTab();
    expect(tabs.activeTab.location).toBeNull();
    expect(tabs.presentedKind(tabs.activeTabId)).toBeNull();

    tabs.navigate(kindLocation(firstKind));
    expect(tabs.presentedKind(tabs.activeTabId)).toBeNull();

    gates.last.shown();
    expect(tabs.presentedKind(tabs.activeTabId)).toBe(firstKind);
  });
});
