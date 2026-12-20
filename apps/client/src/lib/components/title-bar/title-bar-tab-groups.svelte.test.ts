// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { availableAppViews } from "$lib/navigation";
import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import type { WorkspaceTabWindows } from "$lib/windows/tab-windows";
import { kindLocation } from "$lib/workspace-tabs/model";
import TitleBarTabs from "./TitleBarTabs.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: () => Promise.resolve(null) }));

const tabs = getWorkspaceTabs();
let vaultCount = 0;
let cleanups: (() => void)[] = [];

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
    otherOpenWindows: () => Promise.resolve(1),
    minimize: vi.fn(done),
    listen: () => () => undefined,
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
