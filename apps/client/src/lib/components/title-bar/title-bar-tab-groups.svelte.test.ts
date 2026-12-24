// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { availableAppViews } from "$lib/navigation";
import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import type { TabWindowHandlers, WorkspaceTabWindows } from "$lib/windows/tab-windows";
import { kindLocation, WORKSPACE_TAB_GROUP_COLORS } from "$lib/workspace-tabs/model";
import TitleBarTabs from "./TitleBarTabs.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: () => Promise.resolve(null) }));

const tabs = getWorkspaceTabs();
let vaultCount = 0;
let cleanups: (() => void)[] = [];
/** What the mounted window hears from the other windows. */
let handlers: TabWindowHandlers | null = null;

function fakeWindows(): WorkspaceTabWindows {
  const done = () => Promise.resolve();
  return {
    label: "view-a",
    isHost: false,
    createLabel: () => "view-new",
    open: vi.fn(done),
    reopen: vi.fn(done),
    offer: vi.fn(done),
    release: vi.fn(done),
    claim: vi.fn(done),
    announceDrag: vi.fn(done),
    announceDragEnd: vi.fn(done),
    announceGroupDrag: vi.fn(done),
    announceGroupDragEnd: vi.fn(done),
    claimGroup: vi.fn(done),
    offerGroup: vi.fn(done),
    releaseGroup: vi.fn(done),
    otherOpenWindows: () => Promise.resolve(1),
    minimize: vi.fn(done),
    listen: (listeners) => {
      handlers = listeners;
      return () => undefined;
    },
  };
}

/** Mount the strip over three tabs, the last two in a group. */
function mountStrip() {
  vaultCount += 1;
  setActiveVaultIdentity(`strip-vault-${vaultCount}`);
  const windows = fakeWindows();
  cleanups.push($effect.root(() => {
    tabs.connect({
      adapter: {
        read: () => null,
        itemTitle: () => null,
        viewTitle: () => null,
        projectName: () => null,
        paneView: (location) => location.kind,
        apply: async () => undefined,
      },
      windows,
      requestWindowClose: () => undefined,
      flushPendingEdits: async () => undefined,
    });
  }));
  flushSync();
  const [second, third] = availableAppViews().filter((kind) => kind !== tabs.activeTab.location?.kind);
  if (!second || !third) throw new Error("expected three views");
  tabs.openLocation(kindLocation(second));
  tabs.openLocation(kindLocation(third));
  const ids = tabs.tabs.map((tab) => tab.id);
  const groupId = tabs.createGroup(ids.slice(1));
  if (!groupId) throw new Error("expected a group");

  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(TitleBarTabs, {
    target,
    props: { pomodoroMenuOpen: false, onVolumeWheel: () => undefined, onOpenContextMenu: () => undefined, trackEnd: undefined },
  });
  cleanups.push(() => {
    void unmount(component);
    target.remove();
  });
  flushSync();
  const label = target.querySelector<HTMLElement>(".titlebar-group-label");
  if (!label) throw new Error("expected a group label");
  return { windows, target, label, ids, groupId };
}

/** jsdom has no drag events, so one is a mouse event with the drag's data on it. */
function drag(type: string, types: string[], point: MouseEventInit = {}): MouseEvent {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, ...point });
  const data = {
    types,
    setData: (mime: string) => { types.push(mime); },
    setDragImage: () => undefined,
    effectAllowed: "none",
    dropEffect: "none",
  };
  Object.defineProperty(event, "dataTransfer", { value: data });
  return event;
}

/** jsdom has no layout, so every label and tab is 100 px wide with no gap. */
function stubLayout(): void {
  const slotOf = (element: HTMLElement) => [...document.querySelectorAll("[data-strip-key]")].indexOf(element) * 100;
  vi.spyOn(HTMLElement.prototype, "offsetParent", "get").mockReturnValue(document.body);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(100);
  vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) { return slotOf(this); });
  cleanups.push(() => vi.restoreAllMocks());
}

const OFF_BAR = { clientX: 300, clientY: 400, screenX: 500, screenY: 600 };

beforeEach(() => {
  localStorage.clear();
  // jsdom has no web animations, which the strip slides its tabs with.
  Object.assign(Element.prototype, { getAnimations: () => [], animate: () => ({ finished: Promise.resolve() }) });
});

afterEach(() => {
  for (const cleanup of cleanups.reverse()) cleanup();
  cleanups = [];
});

describe("title bar tab groups", () => {
  it("ends the group's line at its last tab while that tab is dragged, and at its slot once dropped", () => {
    stubLayout();
    const { target, ids } = mountStrip();
    const last = target.querySelector<HTMLElement>(`[data-strip-key="${ids[2]}"]`);
    const line = () => target.querySelector<HTMLElement>("[data-group-line]")?.style.width;
    const types: string[] = [];

    last?.dispatchEvent(drag("dragstart", types, { clientX: 50 }));
    flushSync();
    expect(line()).toContain("300px");
    last?.dispatchEvent(drag("dragover", types, { clientX: 320 }));
    flushSync();
    expect(line()).toContain("270px");
    last?.dispatchEvent(drag("drop", types, { clientX: 320 }));
    flushSync();
    expect(line()).toContain("300px");
  });

  it("moves a group's label and line with its only tab, and keeps the label within the strip", () => {
    stubLayout();
    const { target, ids, groupId } = mountStrip();
    tabs.place([ids[1]], { anchorIds: [ids[0]], placement: "after", pinned: false, groupId: null });
    flushSync();
    const tab = target.querySelector<HTMLElement>(`[data-strip-key="${ids[2]}"]`);
    const parts = () => [".titlebar-group-label", `[data-strip-key="${ids[2]}"]`, "[data-group-line]"]
      .map((selector) => target.querySelector<HTMLElement>(selector)?.style.translate);
    const types: string[] = [];

    tab?.dispatchEvent(drag("dragstart", types, { clientX: 50 }));
    flushSync();
    tab?.dispatchEvent(drag("dragover", types, { clientX: 320 }));
    flushSync();
    expect(new Set(parts())).toEqual(new Set(["-30px 0"]));
    expect(target.querySelector<HTMLElement>("[data-group-line]")?.style.width).toContain("200px");

    tab?.dispatchEvent(drag("dragover", types, { clientX: 20 }));
    flushSync();
    expect(tabs.tabs.map((shown) => shown.id)).toEqual([ids[2], ids[0], ids[1]]);
    expect(tabs.tabs[0].groupId).toBe(groupId);
    expect(new Set(parts())).toEqual(new Set(["0px 0"]));
  });

  it("moves the group to a new window from its editor", async () => {
    const { windows, target, label, ids } = mountStrip();
    label.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    flushSync();
    const rows = [...target.querySelectorAll<HTMLButtonElement>("[role=dialog] .menu-item")];
    rows[1].click();
    await vi.waitFor(() => expect(tabs.tabs.map((tab) => tab.id)).toEqual([ids[0]]));
    expect(windows.reopen).toHaveBeenCalledWith("view-new", { focus: true, position: null });
    flushSync();
    expect(target.querySelector("[role=dialog]")).toBeNull();
  });

  it("opens a group dropped off the bar in a new window once its drag ends", async () => {
    const { windows, label, ids } = mountStrip();
    const types: string[] = [];
    label.dispatchEvent(drag("dragstart", types));
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types, OFF_BAR));
    flushSync();
    expect(tabs.activeTabId).toBe(ids[0]);
    document.body.dispatchEvent(drag("drop", types, OFF_BAR));
    expect(windows.reopen).not.toHaveBeenCalled();
    expect(label.isConnected).toBe(true);

    label.dispatchEvent(drag("dragend", types, OFF_BAR));
    await vi.waitFor(() => expect(tabs.tabs.map((tab) => tab.id)).toEqual([ids[0]]));
    expect(windows.reopen).toHaveBeenCalledTimes(1);
    expect(windows.announceDrag).not.toHaveBeenCalled();
  });

  it("puts the group back with its tab shown when the drag is cancelled", () => {
    const { windows, label, ids, groupId } = mountStrip();
    const shown = tabs.activeTabId;
    const types: string[] = [];
    label.dispatchEvent(drag("dragstart", types));
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types, OFF_BAR));
    flushSync();
    expect(tabs.activeTabId).not.toBe(shown);

    label.dispatchEvent(drag("dragend", types, { clientX: 300, clientY: 400 }));
    flushSync();
    expect(tabs.tabs.map((tab) => tab.id)).toEqual(ids);
    expect(tabs.groupTabIds(groupId)).toEqual(ids.slice(1));
    expect(tabs.activeTabId).toBe(shown);
    expect(windows.reopen).not.toHaveBeenCalled();
    expect(windows.announceGroupDragEnd).toHaveBeenCalledTimes(1);
  });

  it("tells the other windows once that a drag dropped on its own bar ended", () => {
    const { windows, label, ids, groupId } = mountStrip();
    const types: string[] = [];
    const onBar = { clientX: 0, clientY: 0 };
    label.dispatchEvent(drag("dragstart", types));
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types, onBar));
    document.body.dispatchEvent(drag("drop", types, onBar));
    label.dispatchEvent(drag("dragend", types, onBar));
    flushSync();
    expect(tabs.groupTabIds(groupId)).toEqual(ids.slice(1));
    expect(windows.announceGroupDragEnd).toHaveBeenCalledTimes(1);
    expect(windows.reopen).not.toHaveBeenCalled();
  });

  it("draws another window's group over the bar and keeps its slot from the drop until it arrives", () => {
    const { windows, target, ids } = mountStrip();
    const group = { id: "foreign", title: "Away", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
    const labels = () => [...target.querySelectorAll("[data-strip-key^='label:']")].map((label) => label.textContent?.trim());
    const vaultId = `strip-vault-${vaultCount}`;
    const types = ["application/x-ganbaru-workspace-tab-group"];
    const onBar = { clientX: 0, clientY: 0 };
    handlers?.groupDragStarted({ sourceLabel: "view-b", vaultId, group, tabCount: 1, grabX: 0, grabY: 0, width: 0 });
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types, OFF_BAR));
    flushSync();
    expect(labels()).toHaveLength(1);
    expect(target.textContent).toContain("Away");

    document.body.dispatchEvent(drag("dragover", types, onBar));
    flushSync();
    expect(labels()).toContain("Away");
    document.body.dispatchEvent(drag("drop", types, onBar));
    flushSync();
    expect(windows.claimGroup).toHaveBeenCalledWith("view-b", vaultId, "foreign");
    expect(labels()).toContain("Away");

    const tab = { ...tabs.tabs[0], id: "f1", groupId: "foreign" };
    handlers?.groupTransfer({
      sourceLabel: "view-b",
      targetLabel: "view-a",
      vaultId,
      moved: { tabs: [tab], activeTabId: "f1", closed: [], splits: [], groups: [group] },
    });
    flushSync();
    expect(labels()).toHaveLength(2);
    expect(tabs.tabs).toHaveLength(ids.length + 1);
    expect(tabs.groupTabIds("foreign")).toEqual(["f1"]);
    expect(target.querySelector(".titlebar-tab-floating")).toBeNull();
  });

  it("takes another window's group out of the strip when it leaves the window", () => {
    const { target } = mountStrip();
    const group = { id: "foreign", title: "Away", color: WORKSPACE_TAB_GROUP_COLORS[0], collapsed: false };
    const types = ["application/x-ganbaru-workspace-tab-group"];
    handlers?.groupDragStarted({
      sourceLabel: "view-b", vaultId: `strip-vault-${vaultCount}`, group, tabCount: 1, grabX: 0, grabY: 0, width: 0,
    });
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types));
    flushSync();
    expect(target.querySelectorAll(".titlebar-group-label")).toHaveLength(2);
    document.body.dispatchEvent(drag("dragleave", types));
    flushSync();
    expect(target.querySelectorAll(".titlebar-group-label")).toHaveLength(1);
  });

  it("keeps a group that holds every tab of the window in the strip", () => {
    const { windows, label, ids, groupId } = mountStrip();
    tabs.close(ids[0]);
    flushSync();
    const types: string[] = [];
    label.dispatchEvent(drag("dragstart", types));
    document.body.dispatchEvent(drag("dragenter", types));
    document.body.dispatchEvent(drag("dragover", types, OFF_BAR));
    document.body.dispatchEvent(drag("drop", types, OFF_BAR));
    label.dispatchEvent(drag("dragend", types, OFF_BAR));
    flushSync();
    expect(tabs.groupTabIds(groupId)).toEqual(ids.slice(1));
    expect(windows.reopen).not.toHaveBeenCalled();
  });
});
