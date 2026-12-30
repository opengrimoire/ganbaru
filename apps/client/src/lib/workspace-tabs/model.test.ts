import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import {
  activateWorkspaceTab,
  activeWorkspaceTab,
  adoptWorkspaceTabGroup,
  closeWorkspaceTab,
  createWorkspaceTab,
  sameTabSurface,
  DEFAULT_SPLIT_RATIO,
  defaultWorkspaceTabsState,
  insertWorkspaceTab,
  kindLocation,
  MAX_CLOSED_WORKSPACE_TABS,
  MAX_WORKSPACE_TABS,
  MIN_SPLIT_RATIO,
  moveWorkspaceTab,
  normalizeWorkspaceTabs,
  parseClosedWorkspaceTabs,
  parseWorkspaceTabGroupWindow,
  parseWorkspaceTabLocation,
  parseWorkspaceTabsState,
  relativeWorkspaceTabId,
  rememberClosedWorkspaceTabs,
  reopenWorkspaceTab,
  resizeWorkspaceSplit,
  savedWindowLabels,
  serializeClosedWorkspaceTabs,
  serializeWorkspaceTabsState,
  setWorkspaceSplitOrientation,
  showWorkspaceTabNeighbor,
  splitWorkspaceTabs,
  swapWorkspaceSplit,
  tabProjectIds,
  takeWorkspaceTab,
  unsplitWorkspaceTab,
  updateWorkspaceTab,
  closeWorkspaceTabs,
  closeWorkspaceTabsToNewTab,
  expandedWorkspaceTabs,
  setWorkspaceTabGroupCollapsed,
  workspaceTabGroupWindowState,
  createWorkspaceTabGroup,
  duplicateWorkspaceTab,
  editWorkspaceTabGroup,
  nextWorkspaceTabGroupColor,
  placeWorkspaceTabs,
  setWorkspaceTabGroup,
  setWorkspaceTabPinned,
  ungroupWorkspaceTabGroup,
  WORKSPACE_TAB_GROUP_COLORS,
  workspaceTabGroup,
  workspaceTabIdsAfter,
  workspaceTabIdAtPosition,
  secondaryScopeTabId,
  workspaceSplitPartnerId,
  type ClosedWorkspaceTab,
  type WorkspaceTab,
  type WorkspaceTabLocation,
  type WorkspaceTabsState,
} from "./model";

const ALL_KINDS: View[] = ["calendar", "projects", "notes", "chat"];

function idFactory(prefix = "new"): () => string {
  let next = 0;
  return () => `${prefix}-${++next}`;
}

function tab(id: string, kind: View, overrides: Partial<WorkspaceTab> = {}): WorkspaceTab {
  return { ...createWorkspaceTab(id, kindLocation(kind)), ...overrides };
}

function state(tabs: WorkspaceTab[], activeTabId = tabs[0].id): WorkspaceTabsState {
  return { tabs, activeTabId, closed: [], splits: [], groups: [] };
}

/** A closed kind tab remembered at a strip position, most recent first when listed. */
function closedAt(kind: View, index: number): ClosedWorkspaceTab {
  return { location: kindLocation(kind), title: null, projectTitle: null, index };
}

function ids(value: WorkspaceTabsState): string[] {
  return value.tabs.map((entry) => entry.id);
}

const projectA: WorkspaceTabLocation = { kind: "projects", projectId: "a", item: null };
const projectB: WorkspaceTabLocation = { kind: "projects", projectId: "b", item: null };
const pageOne: WorkspaceTabLocation = {
  kind: "notes",
  projectId: "a",
  item: { type: "notes-page", id: "page-1" },
};

describe("projects held by tabs", () => {
  it("lists the projects of Projects tabs, shown or not, and no other kind", () => {
    const tabs = [
      tab("a", "projects", { location: projectA }), tab("page", "notes", { location: pageOne }),
      tab("b", "projects", { location: projectB }), tab("none", "projects"),
    ];
    expect(tabProjectIds(tabs)).toEqual(["a", "b"]);
  });
});

describe("workspace tab defaults", () => {
  it("opens only Calendar on first use", () => {
    const initial = defaultWorkspaceTabsState(ALL_KINDS, idFactory());
    expect(initial.tabs.map((entry) => entry.location?.kind)).toEqual(["calendar"]);
    expect(initial.activeTabId).toBe(initial.tabs[0].id);
  });

  it("falls back to the first available kind when no default kind exists", () => {
    const initial = defaultWorkspaceTabsState(["notes", "chat"], idFactory());
    expect(initial.tabs.map((entry) => entry.location?.kind)).toEqual(["notes"]);
  });
});

describe("opening and updating workspace tabs", () => {
  it("inserts after the active tab and activates the new tab", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")]);
    const next = insertWorkspaceTab(current, tab("c", "notes"), "after-active");
    expect(ids(next)).toEqual(["a", "c", "b"]);
    expect(next.activeTabId).toBe("c");
    expect(ids(insertWorkspaceTab(current, tab("c", "notes"), "end"))).toEqual(["a", "b", "c"]);
  });

  it("inserts in the background after a given tab without changing the active tab", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]);
    const first = insertWorkspaceTab(current, tab("x", "chat"), "after-active", false);
    expect(ids(first)).toEqual(["a", "x", "b", "c"]);
    expect(first.activeTabId).toBe("a");
    const second = insertWorkspaceTab(first, tab("y", "chat"), { afterId: "x" }, false);
    expect(ids(second)).toEqual(["a", "x", "y", "b", "c"]);
    expect(second.activeTabId).toBe("a");
  });

  it("falls back to after the active tab when the anchor tab is gone", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")]);
    expect(ids(insertWorkspaceTab(current, tab("x", "chat"), { afterId: "missing" }))).toEqual(["a", "x", "b"]);
  });

  it("refuses new tabs at the tab limit", () => {
    const full = state(Array.from({ length: MAX_WORKSPACE_TABS }, (_, index) => tab(`t${index}`, "notes")));
    expect(insertWorkspaceTab(full, tab("extra", "chat"), "end")).toBe(full);
  });

  it("returns the same state when an update changes nothing", () => {
    const current = state([tab("a", "projects", { location: projectA })]);
    expect(updateWorkspaceTab(current, "a", { location: { ...projectA } })).toBe(current);
    expect(updateWorkspaceTab(current, "missing", { title: "x" })).toBe(current);
    expect(updateWorkspaceTab(current, "a", { location: projectB }).tabs[0].location).toEqual(projectB);
  });
});

describe("closing workspace tabs", () => {
  it("activates the right neighbor, else the left one", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")], "b");
    expect(closeWorkspaceTab(current, "b")?.activeTabId).toBe("c");
    const last = state([tab("a", "calendar"), tab("b", "projects")], "b");
    expect(closeWorkspaceTab(last, "b")?.activeTabId).toBe("a");
    expect(closeWorkspaceTab(current, "a")?.activeTabId).toBe("b");
  });

  it("refuses to close the window's last tab", () => {
    expect(closeWorkspaceTab(state([tab("a", "calendar")]), "a")).toBeNull();
  });

  it("remembers the tabs of a closed window after the current strip", () => {
    const current = state([tab("a", "calendar"), tab("b", "notes")]);
    const next = rememberClosedWorkspaceTabs(current, [
      { ...tab("x", "projects"), location: projectB },
      tab("y", "chat"),
    ]);
    expect(ids(next)).toEqual(["a", "b"]);
    expect(next.closed.map((entry) => [entry.location?.kind, entry.index])).toEqual([["chat", 2], ["projects", 2]]);
    expect(next.closed[1].location).toEqual(projectB);
    expect(rememberClosedWorkspaceTabs(current, [])).toBe(current);
  });

  it("keeps a bounded reopen history with the newest first", () => {
    let current = state(Array.from({ length: MAX_CLOSED_WORKSPACE_TABS + 3 }, (_, index) => tab(`t${index}`, "notes")));
    for (let index = 0; index < MAX_CLOSED_WORKSPACE_TABS + 2; index += 1) {
      current = closeWorkspaceTab(current, `t${index}`) ?? current;
    }
    expect(current.closed).toHaveLength(MAX_CLOSED_WORKSPACE_TABS);
    expect(current.closed[0].index).toBe(0);
  });

  it("reopens closed tabs at their original positions, clamped to the current strip", () => {
    const current = {
      ...state([tab("a", "calendar")]),
      closed: [closedAt("chat", 3), closedAt("notes", 2), closedAt("projects", 1)],
    };
    const createId = idFactory();
    const first = reopenWorkspaceTab(current, createId);
    expect(first?.tab.location?.kind).toBe("chat");
    expect(first?.state.tabs.map((entry) => entry.location?.kind)).toEqual(["calendar", "chat"]);
    const second = first && reopenWorkspaceTab(first.state, createId);
    expect(second?.state.tabs.map((entry) => entry.location?.kind)).toEqual(["calendar", "chat", "notes"]);
    expect(second?.state.activeTabId).toBe(second?.tab.id);
    expect(second?.state.closed).toHaveLength(1);
  });

  it("reopens a chosen history entry and reports when nothing is left", () => {
    const current = { ...state([tab("a", "calendar")]), closed: [closedAt("notes", 2), closedAt("projects", 1)] };
    expect(reopenWorkspaceTab(current, idFactory(), 1)?.tab.location?.kind).toBe("projects");
    expect(reopenWorkspaceTab(state([tab("a", "calendar")]), idFactory())).toBeNull();
  });
});

describe("arranging workspace tabs", () => {
  it("moves a tab before or after a target", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]);
    expect(ids(moveWorkspaceTab(current, "a", "c", "after"))).toEqual(["b", "c", "a"]);
    expect(ids(moveWorkspaceTab(current, "c", "a", "before"))).toEqual(["c", "a", "b"]);
    expect(moveWorkspaceTab(current, "a", "b", "before")).toBe(current);
    expect(moveWorkspaceTab(current, "a", "missing", "before")).toBe(current);
  });

  it("cycles through tabs in both directions", () => {
    const current = state([tab("a", "calendar"), tab("b", "chat"), tab("c", "notes")], "c");
    expect(relativeWorkspaceTabId(current, 1)).toBe("a");
    expect(relativeWorkspaceTabId(current, -1)).toBe("b");
  });

  it("selects tabs by position, with the ninth position meaning the last tab", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]);
    expect(workspaceTabIdAtPosition(current, 1)).toBe("b");
    expect(workspaceTabIdAtPosition(current, 4)).toBeNull();
    expect(workspaceTabIdAtPosition(current, 8)).toBe("c");
  });
});

describe("tabs leaving for another window", () => {
  it("removes the tab without remembering it and moves focus to a neighbor", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")], "b");
    const next = takeWorkspaceTab(current, "b");
    expect(next && ids(next)).toEqual(["a", "c"]);
    expect(next?.activeTabId).toBe("c");
    expect(next && activeWorkspaceTab(next).id).toBe("c");
    expect(next?.closed).toEqual([]);
  });

  it("keeps focus when an inactive tab leaves and reports when nothing would be left", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")], "a");
    expect(takeWorkspaceTab(current, "b")?.activeTabId).toBe("a");
    expect(takeWorkspaceTab(current, "missing")).toBe(current);
    expect(takeWorkspaceTab(state([tab("a", "calendar")]), "a")).toBeNull();
  });

  it("shows the next tab, else the previous one, while the active tab is pulled out, keeping its slot", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")], "b");
    const middle = showWorkspaceTabNeighbor(current, "b");
    expect(ids(middle)).toEqual(["a", "b", "c"]);
    expect(middle.activeTabId).toBe("c");
    expect(showWorkspaceTabNeighbor({ ...current, activeTabId: "c" }, "c").activeTabId).toBe("b");
  });

  it("leaves the state alone for an inactive tab or one alone in its window", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")], "a");
    expect(showWorkspaceTabNeighbor(current, "b")).toBe(current);
    const single = state([tab("a", "calendar")]);
    expect(showWorkspaceTabNeighbor(single, "a")).toBe(single);
  });
});

describe("workspace pane scopes", () => {
  const projectNotes: WorkspaceTabLocation = { kind: "projects", projectId: "a", item: { type: "project-view", id: "notes-view" } };
  const paneView = (location: WorkspaceTabLocation): View => (
    location.item?.type === "project-view" && location.item.id === "notes-view" ? "notes" : location.kind
  );
  const first = tab("one", "notes", { location: pageOne });
  const second = tab("two", "notes", { location: pageOne });

  it("gives no tab secondary stores without a partner or when the shown tabs use different stores", () => {
    expect(secondaryScopeTabId(first, null, null, paneView)).toBeNull();
    expect(secondaryScopeTabId(first, tab("cal", "calendar"), "cal", paneView)).toBeNull();
  });

  it("gives the partner secondary stores, leaving the primary ones with the tab that showed first", () => {
    expect(secondaryScopeTabId(first, second, null, paneView)).toBe("two");
    expect(secondaryScopeTabId(first, second, "gone", paneView)).toBe("two");
  });

  it("keeps secondary stores on the tab that has them when the other pane takes focus", () => {
    expect(secondaryScopeTabId(second, first, "two", paneView)).toBe("two");
  });

  it("gives secondary stores to a project's Notes beside Notes on its own", () => {
    const inProject = tab("project", "projects", { location: projectNotes });
    expect(secondaryScopeTabId(first, inProject, null, paneView)).toBe("project");
  });

  it("gives the partner secondary stores when both views follow the selected project", () => {
    expect(secondaryScopeTabId(first, tab("tasks", "projects", { location: projectA }), null, paneView)).toBe("tasks");
    expect(secondaryScopeTabId(tab("talk", "chat"), first, null, paneView)).toBe("one");
  });
});

describe("workspace split views", () => {
  const strip = () => state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes"), tab("d", "chat")], "a");

  it("shows the added tab beside the current one, next to it in the strip, keeping the current tab active", () => {
    const next = splitWorkspaceTabs(strip(), "a", "c");
    expect(ids(next)).toEqual(["a", "c", "b", "d"]);
    expect(next.activeTabId).toBe("a");
    expect(next.splits).toEqual([{ tabIds: ["a", "c"], orientation: "side-by-side", ratio: DEFAULT_SPLIT_RATIO }]);
    expect(workspaceSplitPartnerId(next, "c")).toBe("a");
  });

  it("replaces the partner of a tab already split, keeping its side and layout", () => {
    const stacked = setWorkspaceSplitOrientation(resizeWorkspaceSplit(splitWorkspaceTabs(strip(), "b", "a"), "a", 0.3), "a", "stacked");
    expect(ids(stacked)).toEqual(["b", "a", "c", "d"]);
    const next = splitWorkspaceTabs(stacked, "a", "d");
    expect(ids(next)).toEqual(["b", "d", "a", "c"]);
    expect(next.splits).toEqual([{ tabIds: ["d", "a"], orientation: "stacked", ratio: 0.3 }]);
  });

  it("takes an added tab out of the split it was in", () => {
    const first = splitWorkspaceTabs(strip(), "a", "b");
    const next = splitWorkspaceTabs({ ...first, activeTabId: "c" }, "c", "b");
    expect(next.splits.map((split) => split.tabIds)).toEqual([["c", "b"]]);
    expect(ids(next)).toEqual(["a", "c", "b", "d"]);
  });

  it("refuses a tab paired with itself or a missing tab", () => {
    const current = strip();
    expect(splitWorkspaceTabs(current, "a", "a")).toBe(current);
    expect(splitWorkspaceTabs(current, "a", "missing")).toBe(current);
  });

  it("swaps the sides and the strip order, mirroring the ratio", () => {
    const split = resizeWorkspaceSplit(splitWorkspaceTabs(strip(), "a", "b"), "b", 0.3);
    const next = swapWorkspaceSplit(split, "a");
    expect(ids(next)).toEqual(["b", "a", "c", "d"]);
    expect(next.splits[0]).toMatchObject({ tabIds: ["b", "a"], ratio: 0.7 });
  });

  it("keeps the ratio within bounds and ignores tabs outside a split", () => {
    const split = splitWorkspaceTabs(strip(), "a", "b");
    expect(resizeWorkspaceSplit(split, "a", 0.01).splits[0].ratio).toBe(MIN_SPLIT_RATIO);
    expect(resizeWorkspaceSplit(split, "a", 0.99).splits[0].ratio).toBe(1 - MIN_SPLIT_RATIO);
    expect(resizeWorkspaceSplit(split, "a", Number.NaN).splits[0].ratio).toBe(DEFAULT_SPLIT_RATIO);
    expect(resizeWorkspaceSplit(split, "c", 0.3)).toBe(split);
    expect(swapWorkspaceSplit(split, "d")).toBe(split);
    expect(setWorkspaceSplitOrientation(split, "a", "side-by-side")).toBe(split);
  });

  it("ends a split without moving its tabs", () => {
    const next = unsplitWorkspaceTab(splitWorkspaceTabs(strip(), "a", "c"), "c");
    expect(next.splits).toEqual([]);
    expect(ids(next)).toEqual(["a", "c", "b", "d"]);
  });

  it("moves a split as one block and never drops a tab between its two tabs", () => {
    const split = splitWorkspaceTabs(strip(), "a", "b");
    expect(ids(moveWorkspaceTab(split, "b", "d", "after"))).toEqual(["c", "d", "a", "b"]);
    expect(ids(moveWorkspaceTab(split, "d", "a", "after"))).toEqual(["a", "b", "d", "c"]);
    expect(ids(moveWorkspaceTab(split, "d", "b", "before"))).toEqual(["d", "a", "b", "c"]);
    expect(moveWorkspaceTab(split, "a", "b", "after")).toBe(split);
  });

  it("opens new tabs after the whole split", () => {
    const split = splitWorkspaceTabs(strip(), "a", "b");
    expect(ids(insertWorkspaceTab(split, tab("e", "notes"), "after-active"))).toEqual(["a", "b", "e", "c", "d"]);
    expect(ids(insertWorkspaceTab(split, tab("e", "notes"), { afterId: "a" }))).toEqual(["a", "b", "e", "c", "d"]);
  });

  it("ends the split when one of its tabs closes, focusing the other one", () => {
    const split = splitWorkspaceTabs(strip(), "a", "b");
    const next = closeWorkspaceTab({ ...split, activeTabId: "b" }, "b");
    expect(next?.splits).toEqual([]);
    expect(next?.activeTabId).toBe("a");
    expect(next?.closed[0].location.kind).toBe("projects");
  });

  it("reopens a tab after a split instead of between its tabs", () => {
    const split = splitWorkspaceTabs(state([tab("a", "calendar"), tab("b", "projects")]), "a", "b");
    const reopened = reopenWorkspaceTab({ ...split, closed: [closedAt("notes", 1)] }, idFactory());
    expect(reopened && ids(reopened.state)).toEqual(["a", "b", "new-1"]);
    expect(reopened?.state.splits).toHaveLength(1);
  });

  it("drops splits that point at missing tabs or claim a tab twice, and rejoins separated ones", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]);
    const normalized = normalizeWorkspaceTabs({
      ...current,
      splits: [
        { tabIds: ["a", "c"], orientation: "side-by-side", ratio: 0.5 },
        { tabIds: ["c", "b"], orientation: "side-by-side", ratio: 0.5 },
        { tabIds: ["b", "missing"], orientation: "side-by-side", ratio: 0.5 },
        { tabIds: ["b", "b"], orientation: "side-by-side", ratio: 0.5 },
      ],
    });
    expect(normalized.splits.map((split) => split.tabIds)).toEqual([["a", "c"]]);
    expect(ids(normalized)).toEqual(["a", "c", "b"]);
    expect(normalizeWorkspaceTabs(normalized)).toBe(normalized);
  });
});

describe("workspace tab persistence", () => {
  it("round-trips split views and drops malformed ones", () => {
    const split = setWorkspaceSplitOrientation(
      splitWorkspaceTabs(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]), "a", "c"),
      "a",
      "stacked",
    );
    const raw = JSON.parse(serializeWorkspaceTabsState(split)) as Record<string, unknown>;
    expect(parseWorkspaceTabsState(raw, ALL_KINDS)?.splits).toEqual(split.splits);
    const malformed = parseWorkspaceTabsState({
      ...raw,
      splits: [
        { tabIds: ["a"], orientation: "stacked", ratio: 0.5 },
        { tabIds: ["a", "b"], orientation: "diagonal", ratio: 0.5 },
        { tabIds: ["b", "missing"], orientation: "stacked", ratio: 0.5 },
        { tabIds: ["b", "c"], orientation: "stacked", ratio: 3 },
      ],
    }, ALL_KINDS);
    expect(malformed?.splits).toEqual([{ tabIds: ["b", "c"], orientation: "stacked", ratio: 1 - MIN_SPLIT_RATIO }]);
    expect(parseWorkspaceTabsState({ ...raw, splits: "split" }, ALL_KINDS)?.splits).toEqual([]);
  });

  it("round-trips a window's tabs and active tab, leaving the shared reopen history out", () => {
    const current: WorkspaceTabsState = {
      tabs: [
        tab("a", "calendar"),
        createWorkspaceTab("b", pageOne, { title: "Page", projectTitle: "Alpha" }),
      ],
      activeTabId: "b",
      closed: [{ location: projectA, title: "A", projectTitle: "Alpha", index: 1 }],
      splits: [],
      groups: [],
    };
    const parsed = parseWorkspaceTabsState(JSON.parse(serializeWorkspaceTabsState(current)), ALL_KINDS);
    expect(parsed?.tabs).toEqual(current.tabs);
    expect(parsed?.activeTabId).toBe("b");
    expect(parsed?.closed).toEqual([]);
  });

  it("round-trips the shared reopen history", () => {
    const closed: ClosedWorkspaceTab[] = [
      { location: projectA, title: "A", projectTitle: "Alpha", index: 1 },
      { location: kindLocation("calendar"), title: null, projectTitle: null, index: 0 },
    ];
    expect(parseClosedWorkspaceTabs(JSON.parse(serializeClosedWorkspaceTabs(closed)), ALL_KINDS)).toEqual(closed);
  });

  it("keeps only valid, available entries of the reopen history, up to its limit", () => {
    const valid = { location: kindLocation("calendar"), index: 0 };
    expect(parseClosedWorkspaceTabs([
      valid,
      { location: kindLocation("chat"), index: 0 },
      { location: kindLocation("notes"), index: -1 },
      "closed",
    ], ["calendar", "notes"])).toHaveLength(1);
    expect(parseClosedWorkspaceTabs(Array.from({ length: 20 }, () => valid), ALL_KINDS))
      .toHaveLength(MAX_CLOSED_WORKSPACE_TABS);
    expect(parseClosedWorkspaceTabs({ closed: [valid] }, ALL_KINDS)).toEqual([]);
  });

  it("drops duplicate, unavailable, and malformed tabs", () => {
    const parsed = parseWorkspaceTabsState({
      tabs: [
        { id: "a", location: kindLocation("calendar") },
        { id: "a", location: kindLocation("notes") },
        { id: "b", location: kindLocation("chat") },
        { id: "c", location: { kind: "bogus", projectId: null, item: null } },
        { id: "", location: kindLocation("notes") },
      ],
      activeTabId: "b",
    }, ["calendar", "projects", "notes"]);
    expect(parsed?.tabs.map((entry) => entry.id)).toEqual(["a"]);
    expect(parsed?.activeTabId).toBe("a");
    expect(parsed?.closed).toEqual([]);
  });

  it("drops the splits and groups that lose their tabs to an unavailable kind", () => {
    const group = { id: "g", name: "Planning", color: 1, collapsed: false };
    const raw = {
      tabs: [
        { id: "a", location: kindLocation("calendar"), groupId: "g" },
        { id: "b", location: kindLocation("projects") },
      ],
      activeTabId: "a",
      splits: [{ tabIds: ["a", "b"], orientation: "stacked", ratio: 0.5 }],
      groups: [group],
    };
    const parsed = parseWorkspaceTabsState(raw, ["projects", "notes"]);
    expect(parsed?.tabs.map((entry) => entry.id)).toEqual(["b"]);
    expect(parsed?.activeTabId).toBe("b");
    expect(parsed?.splits).toEqual([]);
    expect(parsed?.groups).toEqual([]);
    expect(parseWorkspaceTabsState(raw, ["notes"])).toBeNull();
  });

  it("returns null when no usable tab remains", () => {
    expect(parseWorkspaceTabsState({ tabs: [] }, ALL_KINDS)).toBeNull();
    expect(parseWorkspaceTabsState("tabs", ALL_KINDS)).toBeNull();
  });
});

describe("workspace tab locations", () => {
  it("keeps a reply thread with its channel and rejects one without a valid channel", () => {
    const location = { kind: "chat", projectId: "a", item: { type: "chat-reply-thread", id: "r", channelId: "c" } };
    expect(parseWorkspaceTabLocation(location)).toEqual(location);
    expect(parseWorkspaceTabLocation({ ...location, item: { type: "chat-reply-thread", id: "r" } })).toBeNull();
    expect(parseWorkspaceTabLocation({ ...location, item: { type: "chat-reply-thread", id: "r", channelId: "" } }))
      .toBeNull();
    expect(parseWorkspaceTabLocation({ ...location, item: { type: "chat-reply-thread", id: "", channelId: "c" } }))
      .toBeNull();
    expect(parseWorkspaceTabLocation({ ...location, kind: "notes" })).toBeNull();
  });

  it("round-trips a reply thread tab", () => {
    const thread: WorkspaceTabLocation = {
      kind: "chat",
      projectId: "a",
      item: { type: "chat-reply-thread", id: "r", channelId: "c" },
    };
    const threadTab = createWorkspaceTab("t", thread, { title: "Thread", projectTitle: null });
    const parsed = parseWorkspaceTabsState(JSON.parse(serializeWorkspaceTabsState(state([threadTab]))), ALL_KINDS);
    expect(parsed?.tabs).toEqual([threadTab]);
  });

  it("keeps the page or channel a project view shows and rejects a malformed one", () => {
    const location = {
      kind: "projects",
      projectId: "a",
      item: { type: "project-view", id: "v", place: { type: "notes-page", id: "p" } },
    };
    expect(parseWorkspaceTabLocation(location)).toEqual(location);
    expect(parseWorkspaceTabLocation({ ...location, item: { type: "project-view", id: "v", place: null } }))
      .toEqual({ kind: "projects", projectId: "a", item: { type: "project-view", id: "v" } });
    expect(parseWorkspaceTabLocation({ ...location, item: { type: "project-view", id: "v", place: { type: "project-view", id: "w" } } }))
      .toBeNull();
    expect(parseWorkspaceTabLocation({
      ...location,
      item: { type: "project-view", id: "v", place: { type: "chat-reply-thread", id: "r" } },
    })).toBeNull();
  });

  it("moves a tab to another place of a project view", () => {
    const at = (pageId: string): WorkspaceTabLocation => ({
      kind: "projects",
      projectId: "a",
      item: { type: "project-view", id: "v", place: { type: "notes-page", id: pageId } },
    });
    const tab = createWorkspaceTab("t", at("p"));
    expect(updateWorkspaceTab(state([tab]), "t", { location: at("q") }).tabs[0]?.location).toEqual(at("q"));
  });

  it("rejects item types that do not belong to the kind", () => {
    expect(parseWorkspaceTabLocation({ kind: "chat", projectId: "a", item: { type: "notes-page", id: "p" } }))
      .toBeNull();
    expect(parseWorkspaceTabLocation({ kind: "notes", projectId: "a", item: { type: "project-view", id: "v" } }))
      .toBeNull();
    expect(parseWorkspaceTabLocation({ kind: "projects", projectId: "a", item: { type: "notes-page", id: "p" } }))
      .toBeNull();
  });

  it("normalizes Calendar locations and rejects unknown kinds", () => {
    expect(parseWorkspaceTabLocation({ kind: "calendar", projectId: "a" })).toEqual(kindLocation("calendar"));
    expect(parseWorkspaceTabLocation({ kind: "diary" })).toBeNull();
    expect(parseWorkspaceTabLocation({ kind: "notes", projectId: 4 })).toBeNull();
    expect(parseWorkspaceTabLocation({ kind: "notes", projectId: "x".repeat(2_000) })).toBeNull();
  });
});

describe("saved windows", () => {
  it("lists the windows a vault saved tabs for, without the main window or other vaults", () => {
    const keys = [
      "ganbaru.workspace-tabs.v1:vault-a",
      "ganbaru.workspace-tabs.v1:vault-a:view-1",
      "ganbaru.workspace-tabs.v1:vault-a:view-2",
      "ganbaru.workspace-tabs.v1:vault-ab:view-3",
      "ganbaru.workspace-tabs.v1:vault-b:view-4",
      "ganbaru.workspace-tabs.v1:vault-a:view-5:extra",
      "ganbaru.workspace-tabs.v1:vault-a:",
      "other-key",
    ];
    expect(savedWindowLabels(keys, "ganbaru.workspace-tabs.v1:vault-a:")).toEqual(["view-1", "view-2"]);
  });
});

describe("pinned tabs", () => {
  it("moves a pinned tab to the end of the pinned tabs, out of its split and group", () => {
    const grouped = createWorkspaceTabGroup(
      splitWorkspaceTabs(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes"), tab("d", "chat")]), "c", "d"),
      ["c"],
      { id: "g", title: "Work", color: 17, collapsed: false },
    );
    const first = setWorkspaceTabPinned(grouped, "b", true);
    const pinned = setWorkspaceTabPinned(first, "c", true);
    expect(ids(pinned)).toEqual(["b", "c", "a", "d"]);
    expect(pinned.tabs.find((candidate) => candidate.id === "c")).toMatchObject({ pinned: true, groupId: null });
    expect(pinned.splits).toEqual([]);
    expect(workspaceTabGroup(pinned, "d")?.id).toBe("g");
  });

  it("moves an unpinned tab to the start of the other tabs", () => {
    const pinned = setWorkspaceTabPinned(setWorkspaceTabPinned(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]), "b", true), "c", true);
    expect(ids(setWorkspaceTabPinned(pinned, "b", false))).toEqual(["c", "b", "a"]);
    expect(setWorkspaceTabPinned(pinned, "a", false)).toBe(pinned);
  });

  it("pins a new tab that has not gone anywhere yet", () => {
    const current = state([tab("a", "calendar"), createWorkspaceTab("b", null)]);
    expect(ids(setWorkspaceTabPinned(current, "b", true))).toEqual(["b", "a"]);
  });

  it("pins a tab dropped among pinned tabs and unpins one dropped among the others", () => {
    const pinned = setWorkspaceTabPinned(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]), "a", true);
    const dropped = moveWorkspaceTab(pinned, "c", "a", "after");
    expect(ids(dropped)).toEqual(["a", "c", "b"]);
    expect(dropped.tabs[1].pinned).toBe(true);
    expect(moveWorkspaceTab(dropped, "a", "b", "after").tabs.map((candidate) => [candidate.id, candidate.pinned]))
      .toEqual([["c", true], ["b", false], ["a", false]]);
  });
});

describe("duplicated tabs", () => {
  it("puts the copy after the tab, or after its split, in the same group and activates it", () => {
    const split = splitWorkspaceTabs(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes")]), "a", "b");
    const grouped = createWorkspaceTabGroup(split, ["a"], { id: "g", title: "", color: 30, collapsed: false });
    const copied = duplicateWorkspaceTab(grouped, "a", "copy");
    expect(ids(copied)).toEqual(["a", "b", "copy", "c"]);
    expect(copied.activeTabId).toBe("copy");
    expect(copied.tabs[2]).toMatchObject({ location: kindLocation("calendar"), groupId: "g" });
    expect(copied.splits).toEqual(grouped.splits);
  });

  it("copies a new tab as another new tab and can leave the current tab in front", () => {
    const current = state([createWorkspaceTab("a", null), tab("b", "calendar")]);
    const copied = duplicateWorkspaceTab(current, "a", "copy", false);
    expect(copied.tabs[1]).toMatchObject({ id: "copy", location: null });
    expect(copied.activeTabId).toBe("a");
  });

  it("does nothing at the tab limit or for a missing tab", () => {
    const full = state(Array.from({ length: MAX_WORKSPACE_TABS }, (_, index) => tab(`t${index}`, "calendar")));
    expect(duplicateWorkspaceTab(full, "t0", "copy")).toBe(full);
    const current = state([tab("a", "calendar")]);
    expect(duplicateWorkspaceTab(current, "missing", "copy")).toBe(current);
  });
});

describe("tab groups", () => {
  const four = () => state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes"), tab("d", "chat")]);

  it("gathers a new group's tabs, with their split partners, where the first of them is", () => {
    const split = splitWorkspaceTabs(four(), "c", "d");
    const grouped = createWorkspaceTabGroup(split, ["d", "a"], { id: "g", title: "  Work  ", color: 17, collapsed: false });
    expect(ids(grouped)).toEqual(["a", "c", "d", "b"]);
    expect(grouped.groups).toEqual([{ id: "g", title: "Work", color: 17, collapsed: false }]);
    expect(grouped.tabs.filter((candidate) => candidate.groupId === "g").map((candidate) => candidate.id))
      .toEqual(["a", "c", "d"]);
    expect(grouped.splits).toHaveLength(1);
  });

  it("refuses a group id already in use or no existing tab", () => {
    const grouped = createWorkspaceTabGroup(four(), ["a"], { id: "g", title: "", color: 30, collapsed: false });
    expect(createWorkspaceTabGroup(grouped, ["b"], { id: "g", title: "", color: 17, collapsed: false })).toBe(grouped);
    expect(createWorkspaceTabGroup(grouped, ["missing"], { id: "h", title: "", color: 17, collapsed: false })).toBe(grouped);
  });

  it("unpins tabs that join a group and groups a new tab", () => {
    const current = state([tab("a", "calendar"), createWorkspaceTab("b", null)]);
    const pinned = setWorkspaceTabPinned(current, "a", true);
    const grouped = createWorkspaceTabGroup(pinned, ["a", "b"], { id: "g", title: "", color: 30, collapsed: false });
    expect(grouped.tabs.map((candidate) => [candidate.pinned, candidate.groupId])).toEqual([[false, "g"], [false, "g"]]);
  });

  it("adds a tab to the end of a group and takes it out to right after the group", () => {
    const grouped = createWorkspaceTabGroup(four(), ["b", "c"], { id: "g", title: "", color: 30, collapsed: false });
    const added = setWorkspaceTabGroup(grouped, "a", "g");
    expect(ids(added)).toEqual(["b", "c", "a", "d"]);
    expect(workspaceTabGroup(added, "a")?.id).toBe("g");
    const removed = setWorkspaceTabGroup(added, "b", null);
    expect(ids(removed)).toEqual(["c", "a", "b", "d"]);
    expect(workspaceTabGroup(removed, "b")).toBeNull();
    expect(setWorkspaceTabGroup(removed, "d", "missing")).toBe(removed);
  });

  it("drops a group whose last tab leaves, closes, or moves away", () => {
    const grouped = createWorkspaceTabGroup(four(), ["b"], { id: "g", title: "", color: 30, collapsed: false });
    expect(setWorkspaceTabGroup(grouped, "b", null).groups).toEqual([]);
    expect(ids(setWorkspaceTabGroup(grouped, "b", null))).toEqual(["a", "b", "c", "d"]);
    expect(closeWorkspaceTab(grouped, "b")?.groups).toEqual([]);
    expect(takeWorkspaceTab(grouped, "b")?.groups).toEqual([]);
  });

  it("adds a tab opened after a grouped tab to the group", () => {
    const grouped = createWorkspaceTabGroup(four(), ["a"], { id: "g", title: "", color: 30, collapsed: false });
    const inserted = insertWorkspaceTab(grouped, createWorkspaceTab("new", null), "after-active");
    expect(workspaceTabGroup(inserted, "new")?.id).toBe("g");
    expect(workspaceTabGroup(insertWorkspaceTab(grouped, createWorkspaceTab("end", null), "end"), "end")).toBeNull();
  });

  it("adds a tab dropped among a group's tabs to the group and removes one dropped outside", () => {
    const grouped = createWorkspaceTabGroup(four(), ["b", "c"], { id: "g", title: "", color: 30, collapsed: false });
    const joined = moveWorkspaceTab(grouped, "d", "b", "after");
    expect(ids(joined)).toEqual(["a", "b", "d", "c"]);
    expect(workspaceTabGroup(joined, "d")?.id).toBe("g");
    const left = moveWorkspaceTab(joined, "b", "a", "before");
    expect(ids(left)).toEqual(["b", "a", "d", "c"]);
    expect(workspaceTabGroup(left, "b")).toBeNull();
  });

  it("keeps a group's tabs together when another tab lands between them", () => {
    const grouped = createWorkspaceTabGroup(four(), ["a", "b"], { id: "g", title: "", color: 30, collapsed: false });
    const reopened = reopenWorkspaceTab(
      { ...grouped, closed: [{ location: kindLocation("calendar"), title: null, projectTitle: null, index: 1 }] },
      () => "r",
    );
    expect(reopened && ids(reopened.state)).toEqual(["a", "b", "r", "c", "d"]);
  });

  it("renames and recolors a group, trimming the title", () => {
    const grouped = createWorkspaceTabGroup(four(), ["a"], { id: "g", title: "Old", color: 30, collapsed: false });
    const edited = editWorkspaceTabGroup(grouped, "g", { title: " New ", color: 3 });
    expect(edited.groups).toEqual([{ id: "g", title: "New", color: 3, collapsed: false }]);
    expect(editWorkspaceTabGroup(edited, "g", { title: "New" })).toBe(edited);
    expect(editWorkspaceTabGroup(edited, "missing", { title: "X" })).toBe(edited);
  });

  it("ungroups tabs in place", () => {
    const grouped = createWorkspaceTabGroup(four(), ["b", "c"], { id: "g", title: "", color: 30, collapsed: false });
    const ungrouped = ungroupWorkspaceTabGroup(grouped, "g");
    expect(ids(ungrouped)).toEqual(["a", "b", "c", "d"]);
    expect(ungrouped.groups).toEqual([]);
    expect(ungrouped.tabs.every((candidate) => candidate.groupId === null)).toBe(true);
  });

  it("picks the first unused color for a new group and cycles once all are used", () => {
    expect(nextWorkspaceTabGroupColor([])).toBe(WORKSPACE_TAB_GROUP_COLORS[0]);
    const used = WORKSPACE_TAB_GROUP_COLORS.map((color, index) => ({ id: `g${index}`, title: "", color, collapsed: false }));
    expect(nextWorkspaceTabGroupColor(used.slice(0, 2))).toBe(WORKSPACE_TAB_GROUP_COLORS[2]);
    expect(WORKSPACE_TAB_GROUP_COLORS).toContain(nextWorkspaceTabGroupColor(used));
  });

  it("splits only tabs pinned alike and in the same group", () => {
    const grouped = createWorkspaceTabGroup(four(), ["a"], { id: "g", title: "", color: 30, collapsed: false });
    const normalized = normalizeWorkspaceTabs({
      ...grouped,
      splits: [{ tabIds: ["a", "b"], orientation: "side-by-side", ratio: 0.5 }],
    });
    expect(normalized.splits).toEqual([]);
    const split = splitWorkspaceTabs(grouped, "a", "c");
    expect(split.splits).toHaveLength(1);
    expect(workspaceTabGroup(split, "c")?.id).toBe("g");
  });

  it("round-trips pins and groups and drops memberships of unknown groups", () => {
    const pinned = setWorkspaceTabPinned(four(), "d", true);
    const grouped = createWorkspaceTabGroup(pinned, ["a", "b"], { id: "g", title: "Work", color: 17, collapsed: false });
    const raw = JSON.parse(serializeWorkspaceTabsState(grouped)) as Record<string, unknown>;
    const parsed = parseWorkspaceTabsState(raw, ALL_KINDS);
    expect(parsed?.tabs).toEqual(grouped.tabs);
    expect(parsed?.groups).toEqual(grouped.groups);
    const unknown = parseWorkspaceTabsState({ ...raw, groups: [{ id: "g", title: "Work", color: 99 }] }, ALL_KINDS);
    expect(unknown?.groups).toEqual([]);
    expect(unknown?.tabs.every((candidate) => candidate.groupId === null)).toBe(true);
    expect(parseWorkspaceTabsState({ ...raw, groups: undefined }, ALL_KINDS)?.groups).toEqual([]);
  });
});

describe("closing several tabs", () => {
  it("closes the tabs after a tab and its split, remembering each at its former position", () => {
    const split = splitWorkspaceTabs(state([tab("a", "calendar"), tab("b", "projects"), tab("c", "notes"), tab("d", "chat")]), "a", "b");
    expect(workspaceTabIdsAfter(split, "a")).toEqual(["c", "d"]);
    const closed = closeWorkspaceTabs(split, workspaceTabIdsAfter(split, "a"));
    expect(closed && ids(closed)).toEqual(["a", "b"]);
    expect(closed?.closed.map((entry) => [entry.location.kind, entry.index])).toEqual([["notes", 2], ["chat", 3]]);
  });

  it("returns null when every tab would close", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")]);
    expect(closeWorkspaceTabs(current, ["a", "b"])).toBeNull();
  });

  it("leaves a new tab in place of every closed tab and remembers them", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")], "b");
    const next = closeWorkspaceTabsToNewTab(current, ["a", "b"], createWorkspaceTab("new", null));
    expect(ids(next)).toEqual(["new"]);
    expect(next.activeTabId).toBe("new");
    expect(next.tabs[0].location).toBeNull();
    expect(next.closed.map((entry) => entry.location.kind)).toEqual(["calendar", "projects"]);
  });

  it("closes as usual while some tab stays open", () => {
    const current = state([tab("a", "calendar"), tab("b", "projects")]);
    const next = closeWorkspaceTabsToNewTab(current, ["b"], createWorkspaceTab("new", null));
    expect(ids(next)).toEqual(["a"]);
  });
});

describe("placing runs of tabs", () => {
  const group = { id: "g", title: "Work", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
  const grouped = (): WorkspaceTabsState => ({
    ...state([
      tab("pin", "calendar", { pinned: true }),
      tab("a", "projects"),
      tab("g1", "notes", { groupId: "g" }),
      tab("g2", "chat", { groupId: "g" }),
      tab("b", "projects"),
    ]),
    groups: [group],
  });

  it("drops a tab beside a whole group without joining it", () => {
    const next = placeWorkspaceTabs(grouped(), ["b"], { anchorIds: ["g1", "g2"], placement: "before", pinned: false, groupId: null });
    expect(ids(next)).toEqual(["pin", "a", "b", "g1", "g2"]);
    expect(next.tabs.find((entry) => entry.id === "b")?.groupId).toBeNull();
  });

  it("moves a group's tabs together and keeps their group", () => {
    const next = placeWorkspaceTabs(grouped(), ["g1", "g2"], { anchorIds: ["b"], placement: "after", pinned: false, groupId: "g" });
    expect(ids(next)).toEqual(["pin", "a", "b", "g1", "g2"]);
    expect(next.groups).toEqual([group]);
  });

  it("pins a tab dropped beside a pinned tab and unpins one dropped among the others", () => {
    const pinned = placeWorkspaceTabs(grouped(), ["a"], { anchorIds: ["pin"], placement: "after", pinned: true, groupId: null });
    expect(ids(pinned)).toEqual(["pin", "a", "g1", "g2", "b"]);
    expect(pinned.tabs.find((entry) => entry.id === "a")?.pinned).toBe(true);
    const unpinned = placeWorkspaceTabs(grouped(), ["pin"], { anchorIds: ["b"], placement: "after", pinned: false, groupId: null });
    expect(ids(unpinned)).toEqual(["a", "g1", "g2", "b", "pin"]);
    expect(unpinned.tabs.find((entry) => entry.id === "pin")?.pinned).toBe(false);
  });

  it("keeps a group's last tab leaving it from leaving an empty group behind", () => {
    const single: WorkspaceTabsState = { ...state([tab("a", "projects"), tab("g1", "notes", { groupId: "g" })]), groups: [group] };
    const next = placeWorkspaceTabs(single, ["g1"], { anchorIds: ["a"], placement: "before", pinned: false, groupId: null });
    expect(ids(next)).toEqual(["g1", "a"]);
    expect(next.groups).toEqual([]);
  });

  it("returns the same state when nothing moves or the anchors are the moving tabs", () => {
    const current = grouped();
    expect(placeWorkspaceTabs(current, ["a"], { anchorIds: ["g1", "g2"], placement: "before", pinned: false, groupId: null })).toBe(current);
    expect(placeWorkspaceTabs(current, ["a"], { anchorIds: ["a"], placement: "after", pinned: false, groupId: null })).toBe(current);
  });
});

describe("collapsed tab groups", () => {
  const group = { id: "g", title: "Work", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
  const grouped = (activeTabId = "a"): WorkspaceTabsState => ({
    ...state([
      tab("a", "projects"),
      tab("g1", "notes", { groupId: "g" }),
      tab("g2", "chat", { groupId: "g" }),
      tab("b", "calendar"),
    ], activeTabId),
    groups: [group],
  });
  const collapsed = (): WorkspaceTabsState => setWorkspaceTabGroupCollapsed(grouped(), "g", true);

  it("leaves a collapsed group's tabs out of the shown tabs, the cycle, and the positions", () => {
    const current = collapsed();
    expect(ids(current)).toEqual(["a", "g1", "g2", "b"]);
    expect(expandedWorkspaceTabs(current).map((entry) => entry.id)).toEqual(["a", "b"]);
    expect(relativeWorkspaceTabId(current, 1)).toBe("b");
    expect(workspaceTabIdAtPosition(current, 1)).toBe("b");
    expect(workspaceTabIdAtPosition(current, 2)).toBeNull();
  });

  it("shows the nearest tab outside the group when the active tab's group collapses", () => {
    const next = setWorkspaceTabGroupCollapsed(grouped("g2"), "g", true);
    expect(next.activeTabId).toBe("b");
    expect(next.groups[0].collapsed).toBe(true);
  });

  it("stays expanded while no tab outside it can show", () => {
    const only: WorkspaceTabsState = { ...state([tab("g1", "notes", { groupId: "g" })]), groups: [group] };
    expect(setWorkspaceTabGroupCollapsed(only, "g", true)).toBe(only);
  });

  it("expands when one of its tabs is shown or the active tab joins it", () => {
    expect(activateWorkspaceTab(collapsed(), "g2").groups[0].collapsed).toBe(false);
    expect(setWorkspaceTabGroup(collapsed(), "a", "g").groups[0].collapsed).toBe(false);
  });

  it("stays collapsed through a save and load", () => {
    const raw: unknown = JSON.parse(serializeWorkspaceTabsState(collapsed()));
    expect(parseWorkspaceTabsState(raw, ALL_KINDS)?.groups[0].collapsed).toBe(true);
  });

  it("keeps a palette color outside the new group rotation through a save and load", () => {
    const color = 5;
    expect(WORKSPACE_TAB_GROUP_COLORS).not.toContain(color);
    const raw: unknown = JSON.parse(serializeWorkspaceTabsState(editWorkspaceTabGroup(grouped(), "g", { color })));
    expect(parseWorkspaceTabsState(raw, ALL_KINDS)?.groups[0].color).toBe(color);
  });

  it("shows another shown tab instead of a collapsed group's when the active tab closes", () => {
    expect(closeWorkspaceTab(collapsed(), "a")?.activeTabId).toBe("b");
  });

  it("gives a window of its own only the group's tabs, splits, and label, with a tab shown", () => {
    const split = setWorkspaceTabGroupCollapsed(splitWorkspaceTabs(grouped(), "g1", "g2"), "g", true);
    const moved = workspaceTabGroupWindowState({ ...split, activeTabId: "a" }, "g");
    expect(moved && ids(moved)).toEqual(["g1", "g2"]);
    expect(moved?.splits).toHaveLength(1);
    expect(moved?.activeTabId).toBe("g1");
    expect(moved?.groups).toEqual([group]);
    expect(workspaceTabGroupWindowState(grouped(), "missing")).toBeNull();
  });

  it("brings back a group whose only tab returns to it during a drag", () => {
    const single: WorkspaceTabsState = { ...state([tab("a", "projects"), tab("g1", "notes", { groupId: "g" })]), groups: [group] };
    const left = placeWorkspaceTabs(single, ["g1"], { anchorIds: ["a"], placement: "before", pinned: false, groupId: null });
    expect(left.groups).toEqual([]);
    const back = placeWorkspaceTabs(left, ["g1"], { anchorIds: ["a"], placement: "after", pinned: false, groupId: "g" }, group);
    expect(back.groups).toEqual([group]);
    expect(back.tabs[1]).toMatchObject({ id: "g1", groupId: "g" });
  });
});

describe("groups from another window", () => {
  const group = { id: "g", title: "Work", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
  const moved = (): WorkspaceTabsState => splitWorkspaceTabs(
    { ...state([tab("g1", "notes", { groupId: "g" }), tab("g2", "chat", { groupId: "g" })], "g2"), groups: [group] },
    "g2",
    "g1",
  );
  const here = (): WorkspaceTabsState => state([tab("a", "projects"), tab("b", "calendar")]);
  const between = { anchorIds: ["b"], placement: "before" as const, pinned: false, groupId: "g" };

  it("lands whole where it was dropped, with its split, label, and shown tab", () => {
    const source = moved();
    const next = adoptWorkspaceTabGroup(here(), source, between, false);
    expect(ids(next)).toEqual(["a", ...ids(source), "b"]);
    expect(next.groups).toEqual([group]);
    expect(next.splits).toEqual(source.splits);
    expect(next.activeTabId).toBe("g2");
  });

  it("stays collapsed beside the tab that was shown", () => {
    const next = adoptWorkspaceTabGroup(here(), moved(), between, true);
    expect(next.activeTabId).toBe("a");
    expect(next.groups[0].collapsed).toBe(true);
  });

  it("lands at the end when its place is gone", () => {
    const next = adoptWorkspaceTabGroup(here(), moved(), { ...between, anchorIds: ["gone"] }, false);
    expect(ids(next).slice(0, 2)).toEqual(["a", "b"]);
    expect(next.tabs.slice(2).every((entry) => entry.groupId === "g")).toBe(true);
  });

  it("stays out when the strip lacks room for all of it or already holds it", () => {
    const full = state(Array.from({ length: MAX_WORKSPACE_TABS - 1 }, (_, index) => tab(`t${index}`, "notes")));
    expect(adoptWorkspaceTabGroup(full, moved(), between, false)).toBe(full);
    const held = adoptWorkspaceTabGroup(here(), moved(), between, false);
    expect(adoptWorkspaceTabGroup(held, moved(), between, false)).toBe(held);
  });

  it("is read only when every tab is usable and in the one group", () => {
    const raw = (value: WorkspaceTabsState): unknown => JSON.parse(serializeWorkspaceTabsState(value));
    expect(parseWorkspaceTabGroupWindow(raw(moved()), ALL_KINDS)).toEqual(moved());
    expect(parseWorkspaceTabGroupWindow(raw(moved()), ["notes"])).toBeNull();
    expect(parseWorkspaceTabGroupWindow(raw({ ...moved(), tabs: [...moved().tabs, tab("a", "projects")] }), ALL_KINDS)).toBeNull();
    expect(parseWorkspaceTabGroupWindow(raw(here()), ALL_KINDS)).toBeNull();
    expect(parseWorkspaceTabGroupWindow(null, ALL_KINDS)).toBeNull();
  });
});

describe("sameTabSurface", () => {
  const view = (projectId: string, id: string, place?: { type: "notes-page" | "chat-channel"; id: string }): WorkspaceTabLocation => ({
    kind: "projects",
    projectId,
    item: place ? { type: "project-view", id, place } : { type: "project-view", id },
  });

  it("keeps the surface between two pages or two channels of different projects", () => {
    expect(sameTabSurface(
      view("a", "notes-a", { type: "notes-page", id: "p1" }),
      view("b", "notes-b", { type: "notes-page", id: "p2" }),
    )).toBe(true);
    expect(sameTabSurface(
      view("a", "chat-a", { type: "chat-channel", id: "c1" }),
      view("b", "chat-b", { type: "chat-channel", id: "c2" }),
    )).toBe(true);
  });

  it("changes the surface between a page and a channel, or between different views without a place", () => {
    expect(sameTabSurface(
      view("a", "notes-a", { type: "notes-page", id: "p1" }),
      view("a", "chat-a", { type: "chat-channel", id: "c1" }),
    )).toBe(false);
    expect(sameTabSurface(view("a", "overview-a"), view("b", "overview-b"))).toBe(false);
    expect(sameTabSurface(view("a", "overview-a"), view("a", "tasks-a"))).toBe(false);
    expect(sameTabSurface(view("a", "notes-a"), view("a", "notes-a", { type: "notes-page", id: "p1" }))).toBe(false);
  });

  it("keeps the surface of the same item and changes it across kinds or from a new tab", () => {
    expect(sameTabSurface(view("a", "overview-a"), view("a", "overview-a"))).toBe(true);
    expect(sameTabSurface(
      { kind: "notes", projectId: null, item: { type: "notes-page", id: "p1" } },
      view("a", "notes-a", { type: "notes-page", id: "p2" }),
    )).toBe(false);
    expect(sameTabSurface(null, view("a", "overview-a"))).toBe(false);
    expect(sameTabSurface(null, null)).toBe(true);
  });
});
