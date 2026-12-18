// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRichText } from "$lib/notes/blocks/factory";
import type { NotesRowActionsRequest } from "$lib/notes/navigation/row-actions";
import type { NotesFolder, NotesPage } from "$lib/notes/types";
import NotesFolderRow from "./NotesFolderRow.svelte";
import NotesPageRow from "./NotesPageRow.svelte";

const timestamp = "2026-07-01T12:00:00.000Z";
const page: NotesPage = {
  object: "page",
  id: "page-a",
  created_time: timestamp,
  last_edited_time: timestamp,
  parent: { type: "workspace", workspace: true },
  folder_id: null,
  in_trash: false,
  archived: false,
  icon: null,
  cover: null,
  properties: { title: { id: "title", type: "title", title: [createRichText("Page A")] } },
  url: null,
  public_url: null,
  source_provider: null,
  source_object_id: null,
  source_workspace_id: null,
  source_last_edited_time: null,
};
const folder: NotesFolder = {
  object: "folder",
  id: "folder-a",
  project_id: "project-a",
  parent_folder_id: null,
  name: "Folder A",
  created_time: timestamp,
  last_edited_time: timestamp,
};

describe("Notes row action menus", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = null;
  });

  async function expectToggle(): Promise<void> {
    const trigger = target.querySelector<HTMLButtonElement>(".explorer-row-action");
    expect(trigger).not.toBeNull();
    for (const expectedOpen of [true, false, true]) {
      trigger?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      trigger?.click();
      await tick();
      expect(target.querySelector('[role="menu"]') !== null).toBe(expectedOpen);
      expect(trigger?.getAttribute("aria-expanded")).toBe(String(expectedOpen));
    }
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    await tick();
    expect(target.querySelector('[role="menu"]')).toBeNull();
  }

  function expectOverflowTooltip(): void {
    const label = target.querySelector<HTMLElement>(".explorer-row-label > .truncate");
    if (!label) throw new Error("Notes row label is missing");
    let renderedWidth = 80;
    Object.defineProperties(label, {
      scrollWidth: { configurable: true, get: () => renderedWidth },
      clientWidth: { configurable: true, value: 100 },
    });

    label.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    expect(label.dataset.appTooltip).toBeUndefined();

    renderedWidth = 150;
    label.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    expect(label.dataset.appTooltip).toBe(label.textContent);

    renderedWidth = 100;
    label.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    expect(label.dataset.appTooltip).toBeUndefined();
  }

  it("toggles the page menu and shows its name only when clipped", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(NotesPageRow, {
      target,
      props: {
        page,
        depth: 0,
        hasChildren: false,
        collapsed: false,
        parentStatus: null,
        favorited: false,
        selected: false,
        onSelect: vi.fn(),
        onRename: vi.fn(),
        onToggleCollapsed: vi.fn(),
        onToggleFavorite: vi.fn(),
        onCreateChild: vi.fn(),
        onDuplicate: vi.fn(),
        moveTargets: [],
        onMove: vi.fn(),
        onArchive: vi.fn(),
        onTrash: vi.fn(),
      },
    });
    await tick();
    expectOverflowTooltip();
    await expectToggle();
  });

  it("opens and closes the page and folder menus on requests from the explorer, applying each request once", async () => {
    target = document.createElement("div");
    document.body.append(target);
    const pageProps = $state({
      page,
      depth: 0,
      hasChildren: false,
      collapsed: false,
      parentStatus: null,
      favorited: false,
      selected: false,
      onSelect: vi.fn(),
      onRename: vi.fn(),
      onToggleCollapsed: vi.fn(),
      onToggleFavorite: vi.fn(),
      onCreateChild: vi.fn(),
      onDuplicate: vi.fn(),
      moveTargets: [],
      onMove: vi.fn(),
      onArchive: vi.fn(),
      onTrash: vi.fn(),
      actionsRequest: null as NotesRowActionsRequest | null,
    });
    component = mount(NotesPageRow, { target, props: pageProps });
    await tick();
    expect(target.querySelector('[role="menu"]')).toBeNull();

    pageProps.actionsRequest = { open: true, sequence: 1 };
    await tick();
    expect(target.querySelector('[role="menu"]')).not.toBeNull();

    target.querySelector<HTMLButtonElement>(".explorer-row-action")?.click();
    await tick();
    expect(target.querySelector('[role="menu"]')).toBeNull();
    pageProps.actionsRequest = { ...pageProps.actionsRequest };
    await tick();
    expect(target.querySelector('[role="menu"]')).toBeNull();

    pageProps.actionsRequest = { open: true, sequence: 2 };
    await tick();
    pageProps.actionsRequest = { open: false, sequence: 3 };
    await tick();
    expect(target.querySelector('[role="menu"]')).toBeNull();

    await unmount(component);
    const folderProps = $state({
      folder,
      depth: 0,
      collapsed: false,
      moveTargets: [],
      onActivate: vi.fn(),
      onToggleCollapsed: vi.fn(),
      onToggleFavorite: vi.fn(),
      onCreatePage: vi.fn(),
      onCreateFolder: vi.fn(),
      onRename: vi.fn(),
      onMove: vi.fn(),
      onDelete: vi.fn(),
      actionsRequest: { open: true, sequence: 3 } as NotesRowActionsRequest | null,
    });
    component = mount(NotesFolderRow, { target, props: folderProps });
    await tick();
    // A request older than the row belongs to an earlier copy of it.
    expect(target.querySelector('[role="menu"]')).toBeNull();
    folderProps.actionsRequest = { open: true, sequence: 4 };
    await tick();
    expect(target.querySelector('[role="menu"]')).not.toBeNull();
  });

  it("toggles the folder menu and shows its name only when clipped", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(NotesFolderRow, {
      target,
      props: {
        folder,
        depth: 0,
        collapsed: false,
        moveTargets: [],
        onActivate: vi.fn(),
        onToggleCollapsed: vi.fn(),
        onToggleFavorite: vi.fn(),
        onCreatePage: vi.fn(),
        onCreateFolder: vi.fn(),
        onRename: vi.fn(),
        onMove: vi.fn(),
        onDelete: vi.fn(),
      },
    });
    await tick();
    expectOverflowTooltip();
    await expectToggle();
  });

  it("shows a favorite folder star in the actions slot and toggles it from the menu", async () => {
    const onToggleFavorite = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(NotesFolderRow, {
      target,
      props: {
        folder,
        depth: 0,
        collapsed: false,
        favorited: true,
        moveTargets: [],
        onActivate: vi.fn(),
        onToggleCollapsed: vi.fn(),
        onToggleFavorite,
        onCreatePage: vi.fn(),
        onCreateFolder: vi.fn(),
        onRename: vi.fn(),
        onMove: vi.fn(),
        onDelete: vi.fn(),
      },
    });
    await tick();
    const slot = target.querySelector(".explorer-row-trailing");
    expect([...slot?.children ?? []].map((child) => child.className)).toEqual([
      "explorer-row-star",
      "explorer-icon explorer-row-action",
    ]);

    target.querySelector<HTMLButtonElement>(".explorer-row-action")?.click();
    await tick();
    const unfavorite = [...target.querySelectorAll<HTMLButtonElement>(".menu-item")]
      .find((item) => item.textContent?.includes("Remove from favorites"));
    unfavorite?.click();
    expect(onToggleFavorite).toHaveBeenCalledWith(false);
  });
});
