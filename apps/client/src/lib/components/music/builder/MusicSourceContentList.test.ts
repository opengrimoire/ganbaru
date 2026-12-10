// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalRootBinding } from "$lib/music/library/contracts";
import type { MusicSourceBrowserNode } from "$lib/music/sources/browser";
import MusicSourceContentList from "./MusicSourceContentList.svelte";

function node(patch: Partial<MusicSourceBrowserNode> & Pick<MusicSourceBrowserNode, "id" | "kind" | "name">): MusicSourceBrowserNode {
  return {
    pathName: patch.name,
    sourceType: "local",
    deviceId: null,
    collectionId: null,
    rootId: null,
    relativePath: "",
    directItems: [],
    itemIds: [],
    children: [],
    issueCount: 0,
    ...patch,
  };
}

describe("MusicSourceContentList", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      disconnect(): void {}
    });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    vi.unstubAllGlobals();
    component = null;
    target = null;
  });

  async function render(
    folders: MusicSourceBrowserNode[],
    bindings: LocalRootBinding[],
    onAddFolder: (() => void) | null,
    sourceActions: { onRemoveSource?: (collectionId: string) => void; onRepairSource?: (collectionId: string) => void } = {},
  ): Promise<HTMLDivElement> {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicSourceContentList, {
      target,
      props: {
        folders,
        items: [],
        bindings,
        onOpenFolder: vi.fn(),
        onAddFolder,
        ...sourceActions,
        onTogglePlayback: vi.fn(),
        onShowLocation: vi.fn(async () => undefined),
        onSnooze: vi.fn(async () => undefined),
        onRemoveSnooze: vi.fn(async () => undefined),
      },
    });
    await tick();
    return target;
  }

  it("marks device groups that link no folder and leaves the others plain", async () => {
    const linked = node({ id: "group-desk", kind: "group", name: "Local music on desk", deviceId: "desk", children: [node({ id: "c", kind: "collection", name: "OST" })] });
    const empty = node({ id: "group-phone", kind: "group", name: "Local music on phone", deviceId: "phone" });
    const view = await render([linked, empty], [], null);

    const marks = [...view.querySelectorAll<HTMLElement>("[data-app-tooltip]")];
    expect(marks.map((mark) => mark.dataset.appTooltip)).toEqual(["No music folder is linked on that device yet."]);
    expect(marks[0]?.closest('[role="listitem"]')?.textContent).toContain("Local music on phone");
  });

  it("shows where this device keeps a folder after its name, but not for another device's folder", async () => {
    const here = node({ id: "here", kind: "collection", name: "OST", rootId: "root-1" });
    const there = node({ id: "there", kind: "collection", name: "Live", rootId: "root-1", deviceId: "phone" });
    const view = await render([here, there], [{ rootId: "root-1", folderPath: "/media/disk/OST", status: "available" }], null);

    const rows = [...view.querySelectorAll('[role="listitem"]')].map((row) => row.textContent ?? "");
    expect(rows[0]).toContain("OST (/media/disk/OST)");
    expect(rows[1]).not.toContain("/media/disk/OST");
  });

  it("ends with a row to add a folder, worded for the first folder when there is none", async () => {
    const onAddFolder = vi.fn();
    const view = await render([], [], onAddFolder);

    const add = view.querySelector<HTMLButtonElement>('button[aria-label="Select your music folder location"]');
    add?.click();
    expect(onAddFolder).toHaveBeenCalledOnce();
    await unmount(component!);
    component = null;
    target?.remove();

    const withFolder = await render([node({ id: "c", kind: "collection", name: "OST" })], [], vi.fn());
    const rows = withFolder.querySelectorAll('[role="listitem"]');
    expect(rows).toHaveLength(2);
    expect(rows[1]?.querySelector("button")?.getAttribute("aria-label")).toBe("Select another folder location");
  });

  it("offers removal from a source row menu, and repair only when the folder is missing here", async () => {
    const onRemoveSource = vi.fn();
    const onRepairSource = vi.fn();
    const linked = node({ id: "linked", kind: "collection", name: "OST", collectionId: "collection-1", rootId: "root-1" });
    const missing = node({ id: "missing", kind: "collection", name: "Live", collectionId: "collection-2", rootId: "root-2" });
    const group = node({ id: "group", kind: "group", name: "Local music on phone", deviceId: "phone" });
    const view = await render([linked, missing, group], [
      { rootId: "root-1", folderPath: "/music/OST", status: "available" },
      { rootId: "root-2", folderPath: null, status: "unbound" },
    ], null, { onRemoveSource, onRepairSource });

    expect(view.querySelectorAll('button[aria-haspopup="menu"]')).toHaveLength(2);
    view.querySelector<HTMLButtonElement>('button[aria-label="Actions for OST"]')?.click();
    await tick();
    expect([...document.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent)).toEqual(["Remove source"]);
    document.querySelector<HTMLButtonElement>('[role="menuitem"]')?.click();
    await tick();
    expect(onRemoveSource).toHaveBeenCalledWith("collection-1");

    view.querySelector<HTMLButtonElement>('button[aria-label="Actions for Live"]')?.click();
    await tick();
    const items = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(items.map((item) => item.textContent)).toEqual(["Repair", "Remove source"]);
    items[0]?.click();
    expect(onRepairSource).toHaveBeenCalledWith("collection-2");
  });
});
