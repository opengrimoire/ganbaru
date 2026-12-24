import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import {
  MAX_WORKSPACE_TABS,
  WORKSPACE_TAB_GROUP_COLORS,
  createWorkspaceTab,
  kindLocation,
  type WorkspaceTab,
} from "$lib/workspace-tabs/model";
import {
  MAIN_WINDOW_LABEL,
  createTabWindowLabel,
  dragEndedOutsideWindow,
  isTabWindowLabel,
  parseTabGroupClaim,
  parseTabGroupDragEnded,
  parseTabGroupDragStarted,
  parseTabGroupRelease,
  parseTabGroupTransfer,
  parseTabWindowClaim,
  parseTabWindowDragEnded,
  parseTabWindowDragStarted,
  parseTabWindowRelease,
  parseTabWindowSearch,
  parseTabWindowTransfer,
  tabWindowUrl,
  tearOffWindowPosition,
} from "./tab-windows";

const KINDS: readonly View[] = ["calendar", "projects", "notes", "chat"];
const SECONDARY = "view-11111111-1111-4111-8111-111111111111";

function tab(id: string, kind: View): WorkspaceTab {
  return createWorkspaceTab(id, kindLocation(kind));
}

describe("tab window labels", () => {
  it("creates labels the desktop capability grants", () => {
    const label = createTabWindowLabel(() => "11111111-1111-4111-8111-111111111111");
    expect(label).toBe(SECONDARY);
    expect(isTabWindowLabel(label)).toBe(true);
  });

  it("rejects the main label and labels outside the granted pattern", () => {
    expect(isTabWindowLabel(MAIN_WINDOW_LABEL)).toBe(false);
    expect(isTabWindowLabel("view-")).toBe(false);
    expect(isTabWindowLabel("view-a/b")).toBe(false);
    expect(isTabWindowLabel(`view-${"a".repeat(65)}`)).toBe(false);
    expect(isTabWindowLabel("pomodoro-overlay-1")).toBe(false);
    expect(isTabWindowLabel(null)).toBe(false);
  });
});

describe("tab window address", () => {
  it("round-trips the tab a window opens with", () => {
    const notes = tab("tab-1", "notes");
    const url = tabWindowUrl(notes);
    const search = url.slice(url.indexOf("?"));
    expect(new URLSearchParams(search).get("view")).toBe("notes");
    expect(parseTabWindowSearch(search, KINDS)).toEqual(notes);
  });

  it("opens an empty address when there is no tab", () => {
    expect(tabWindowUrl(null)).toBe("/");
    expect(parseTabWindowSearch("", KINDS)).toBeNull();
  });

  it("ignores malformed tabs and kinds this window cannot show", () => {
    expect(parseTabWindowSearch("?tab=%7B", KINDS)).toBeNull();
    expect(parseTabWindowSearch("?tab=%7B%7D", KINDS)).toBeNull();
    const chat = tabWindowUrl(tab("tab-1", "chat"));
    expect(parseTabWindowSearch(chat.slice(chat.indexOf("?")), ["calendar", "notes"])).toBeNull();
  });
});

describe("tab window messages", () => {
  const route = { targetLabel: MAIN_WINDOW_LABEL, sourceLabel: SECONDARY, vaultId: "vault-1" };

  it("accepts a transfer between two windows", () => {
    const notes = tab("tab-1", "notes");
    expect(parseTabWindowTransfer({ ...route, tab: notes }, KINDS)).toEqual({ ...route, tab: notes });
  });

  it("rejects messages a window sends to itself or without a vault", () => {
    const notes = tab("tab-1", "notes");
    expect(parseTabWindowTransfer({ ...route, sourceLabel: MAIN_WINDOW_LABEL, tab: notes }, KINDS)).toBeNull();
    expect(parseTabWindowTransfer({ ...route, vaultId: "", tab: notes }, KINDS)).toBeNull();
    expect(parseTabWindowRelease({ ...route, targetLabel: SECONDARY, tabId: "tab-1" })).toBeNull();
  });

  it("rejects messages from windows outside the granted labels", () => {
    expect(parseTabWindowRelease({ ...route, sourceLabel: "settings", tabId: "tab-1" })).toBeNull();
    expect(parseTabWindowRelease({ ...route, targetLabel: "pomodoro-overlay-1", tabId: "tab-1" })).toBeNull();
  });

  it("rejects a transfer whose tab is invalid or unavailable", () => {
    expect(parseTabWindowTransfer({ ...route, tab: { id: "tab-1" } }, KINDS)).toBeNull();
    expect(parseTabWindowTransfer({ ...route, tab: tab("tab-1", "chat") }, ["calendar"])).toBeNull();
  });

  it("requires a tab id on a release", () => {
    expect(parseTabWindowRelease({ ...route, tabId: "tab-1" })).toEqual({ ...route, tabId: "tab-1" });
    expect(parseTabWindowRelease({ ...route, tabId: "" })).toBeNull();
    expect(parseTabWindowRelease({ ...route })).toBeNull();
  });
});

describe("tab window claims", () => {
  const claim = { sourceLabel: MAIN_WINDOW_LABEL, vaultId: "vault-1", tabId: "tab-1" };

  it("asks every other window for a dragged tab by id", () => {
    expect(parseTabWindowClaim(claim, SECONDARY)).toEqual(claim);
    expect(parseTabWindowClaim({ ...claim, tabId: 1 }, SECONDARY)).toBeNull();
    expect(parseTabWindowClaim({ ...claim, vaultId: "" }, SECONDARY)).toBeNull();
  });

  it("ignores a window's own claims", () => {
    expect(parseTabWindowClaim(claim, MAIN_WINDOW_LABEL)).toBeNull();
  });
});

describe("tab window drag announcements", () => {
  const started = { sourceLabel: SECONDARY, vaultId: "vault-1", tab: tab("tab-1", "notes"), grabX: 40, grabY: 12, width: 200 };

  it("reads a drag another window started, with the tab it draws", () => {
    expect(parseTabWindowDragStarted(JSON.parse(JSON.stringify(started)) as unknown, KINDS, MAIN_WINDOW_LABEL)).toEqual(started);
  });

  it("ignores announcements from the same window", () => {
    expect(parseTabWindowDragStarted(started, KINDS, SECONDARY)).toBeNull();
    const ended = { sourceLabel: SECONDARY, vaultId: "vault-1", tabId: "tab-1", accepted: false, screen: null };
    expect(parseTabWindowDragEnded(ended, SECONDARY)).toBeNull();
  });

  it("rejects tabs of unavailable kinds and invalid grab points", () => {
    expect(parseTabWindowDragStarted(started, ["calendar"], MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragStarted({ ...started, grabX: -1 }, KINDS, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragStarted({ ...started, width: Number.NaN }, KINDS, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragStarted({ ...started, grabY: "12" }, KINDS, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragStarted({ ...started, vaultId: "" }, KINDS, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragStarted(null, KINDS, MAIN_WINDOW_LABEL)).toBeNull();
  });

  it("reads how a drag ended and where, when the window that saw it end knows", () => {
    const ended = { sourceLabel: SECONDARY, vaultId: "vault-1", tabId: "tab-1", accepted: false, screen: { x: 320, y: 48 } };
    expect(parseTabWindowDragEnded(ended, MAIN_WINDOW_LABEL)).toEqual(ended);
    expect(parseTabWindowDragEnded({ ...ended, accepted: true, screen: null }, MAIN_WINDOW_LABEL))
      .toEqual({ ...ended, accepted: true, screen: null });
  });

  it("rejects drag ends without an outcome or with a malformed position", () => {
    const ended = { sourceLabel: SECONDARY, vaultId: "vault-1", tabId: "tab-1", accepted: true, screen: null };
    expect(parseTabWindowDragEnded({ ...ended, tabId: 4 }, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragEnded({ ...ended, accepted: "yes" }, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragEnded({ ...ended, screen: undefined }, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragEnded({ ...ended, screen: { x: Number.NaN, y: 0 } }, MAIN_WINDOW_LABEL)).toBeNull();
    expect(parseTabWindowDragEnded({ ...ended, screen: { x: 1 } }, MAIN_WINDOW_LABEL)).toBeNull();
  });
});

describe("tab group messages", () => {
  const route = { targetLabel: MAIN_WINDOW_LABEL, sourceLabel: SECONDARY, vaultId: "vault-1" };
  const group = { id: "g", title: "Work", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
  const started = { sourceLabel: SECONDARY, vaultId: "vault-1", group, tabCount: 2, grabX: 4, grabY: 6, width: 60 };

  it("reads a group drag another window started and ended", () => {
    expect(parseTabGroupDragStarted(JSON.parse(JSON.stringify(started)) as unknown, MAIN_WINDOW_LABEL)).toEqual(started);
    const ended = { sourceLabel: SECONDARY, vaultId: "vault-1", groupId: "g" };
    expect(parseTabGroupDragEnded(ended, MAIN_WINDOW_LABEL)).toEqual(ended);
    expect(parseTabGroupDragStarted(started, SECONDARY)).toBeNull();
    expect(parseTabGroupDragEnded(ended, SECONDARY)).toBeNull();
    expect(parseTabGroupDragEnded({ ...ended, groupId: "" }, MAIN_WINDOW_LABEL)).toBeNull();
  });

  it("rejects a group drag with a malformed group, size, or grab point", () => {
    for (const change of [{ group: { id: "g" } }, { tabCount: 0 }, { tabCount: 1.5 }, { tabCount: MAX_WORKSPACE_TABS + 1 }, { grabX: -1 }]) {
      expect(parseTabGroupDragStarted({ ...started, ...change }, MAIN_WINDOW_LABEL)).toBeNull();
    }
  });

  it("accepts a transfer only with a whole group", () => {
    const tabs = [{ ...tab("g1", "notes"), groupId: "g" }, { ...tab("g2", "chat"), groupId: "g" }];
    const moved = { tabs, activeTabId: "g2", closed: [], splits: [], groups: [group] };
    expect(parseTabGroupTransfer({ ...route, moved }, KINDS)).toEqual({ ...route, moved });
    expect(parseTabGroupTransfer({ ...route, moved }, ["notes"])).toBeNull();
    expect(parseTabGroupTransfer({ ...route, sourceLabel: MAIN_WINDOW_LABEL, moved }, KINDS)).toBeNull();
    expect(parseTabGroupTransfer({ ...route }, KINDS)).toBeNull();
  });

  it("requires the group on a claim and its tabs on a release", () => {
    expect(parseTabGroupClaim({ ...route, groupId: "g" })).toEqual({ ...route, groupId: "g" });
    expect(parseTabGroupClaim(route)).toBeNull();
    expect(parseTabGroupRelease({ ...route, groupId: "g", tabIds: ["g1"] })).toEqual({ ...route, groupId: "g", tabIds: ["g1"] });
    expect(parseTabGroupRelease({ ...route, groupId: "g", tabIds: [] })).toBeNull();
    expect(parseTabGroupRelease({ ...route, groupId: "g", tabIds: ["g1", 2] })).toBeNull();
  });
});

describe("tab tear-off", () => {
  const viewport = { width: 800, height: 600 };
  const inside = { clientX: 120, clientY: 14, screenX: 420, screenY: 214 };

  it("treats a drag whose end point lies outside the viewport as having left the window", () => {
    expect(dragEndedOutsideWindow(inside, viewport, 1)).toBe(false);
    expect(dragEndedOutsideWindow({ ...inside, clientY: 640, screenY: 840 }, viewport, 1)).toBe(true);
    expect(dragEndedOutsideWindow({ ...inside, clientX: -30, screenX: 270 }, viewport, 1)).toBe(true);
    expect(dragEndedOutsideWindow({ ...inside, clientX: 800 }, viewport, 1)).toBe(true);
  });

  it("trusts the drag entry count even when the end point looks inside", () => {
    expect(dragEndedOutsideWindow(inside, viewport, 0)).toBe(true);
  });

  it("uses the drag entry count alone when the engine reports no end point", () => {
    const unreported = { clientX: 0, clientY: 0, screenX: 0, screenY: 0 };
    expect(dragEndedOutsideWindow(unreported, viewport, 0)).toBe(true);
    expect(dragEndedOutsideWindow(unreported, viewport, 2)).toBe(false);
  });

  it("places a torn-off window so the pointer sits over its tab strip", () => {
    expect(tearOffWindowPosition(500.4, 300.6)).toEqual({ x: 404, y: 285 });
  });

  it("opens centered when the drag end has no screen position", () => {
    expect(tearOffWindowPosition(0, 0)).toBeNull();
    expect(tearOffWindowPosition(Number.NaN, 10)).toBeNull();
  });
});
