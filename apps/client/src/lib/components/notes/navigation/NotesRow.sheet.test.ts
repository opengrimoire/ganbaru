// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRichText } from "$lib/notes/blocks/factory";
import type { NotesFolder, NotesPage } from "$lib/notes/types";
import NotesFolderRow from "./NotesFolderRow.svelte";
import NotesPageRow from "./NotesPageRow.svelte";

vi.mock("$lib/components/ui/picker-presentation", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/components/ui/picker-presentation")>()),
  TOUCH_MENUS: true,
}));

const MENU_HEIGHT = 420;
/** The destination list is imported on first use, which includes compiling it in a cold run. */
const DESTINATIONS_LOAD_TIMEOUT_MS = 15_000;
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

describe("Notes row actions on touch", { timeout: 20_000 }, () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(MENU_HEIGHT);
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  function sheet(): HTMLElement | null {
    return document.querySelector<HTMLElement>("[role='dialog']");
  }

  function row(label: string): HTMLButtonElement | undefined {
    return [...(sheet()?.querySelectorAll<HTMLButtonElement>(".menu-item") ?? [])]
      .find((item) => item.textContent?.trim() === label);
  }

  async function openActions(): Promise<void> {
    await tick();
    target.querySelector<HTMLButtonElement>(".explorer-row-action")?.click();
    await tick();
  }

  async function searchField(): Promise<HTMLInputElement> {
    return await vi.waitFor(() => {
      const input = sheet()?.querySelector<HTMLInputElement>(".notes-destination-picker input");
      if (!input) throw new Error("destinations did not load");
      return input;
    }, { timeout: DESTINATIONS_LOAD_TIMEOUT_MS });
  }

  function mountPage(onMove: () => void): void {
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
        moveTargets: [{
          key: "page-b",
          title: "Page B",
          path: [],
          depth: 0,
          recent: false,
          parent: { type: "page_id", page_id: "page-b" },
          pageId: "page-b",
        }],
        onMove,
        onArchive: vi.fn(),
        onTrash: vi.fn(),
      },
    });
  }

  it("gives the whole sheet to the page destinations without making it shorter", async () => {
    const onMove = vi.fn();
    mountPage(onMove);
    await openActions();
    expect(row("Duplicate")).toBeDefined();
    expect(sheet()?.style.minHeight).toBe("");

    row("Move into note")?.click();
    await searchField();
    expect(row("Duplicate")).toBeUndefined();
    expect(sheet()?.querySelector("[data-action-sheet-back]")?.textContent?.trim()).toBe("Move into note");
    expect(sheet()?.getAttribute("style")).toContain(`${MENU_HEIGHT}px`);

    sheet()?.querySelector<HTMLButtonElement>('[role="option"]')?.click();
    await tick();
    expect(onMove).toHaveBeenCalledWith({ type: "page_id", page_id: "page-b" });
  });

  it("goes back to the actions on Escape in the destination search, and closes on the next one", async () => {
    mountPage(vi.fn());
    await openActions();
    row("Move into note")?.click();
    const input = await searchField();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await tick();
    expect(sheet()?.querySelector("[data-action-sheet-back]")).toBeNull();
    expect(row("Duplicate")).toBeDefined();

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await tick();
    expect(sheet()).toBeNull();
  });

  it("gives the whole sheet to the folder destinations and returns from its title", async () => {
    component = mount(NotesFolderRow, {
      target,
      props: {
        folder,
        depth: 0,
        collapsed: false,
        moveTargets: [{ key: "root", title: "Root", path: [], depth: 0, recent: false, folderId: null }],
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
    await openActions();
    const rootRows = sheet()?.querySelectorAll(".menu-item").length;
    [...(sheet()?.querySelectorAll<HTMLButtonElement>(".menu-item") ?? [])]
      .find((item) => item.textContent?.includes("Move"))?.click();
    await searchField();

    sheet()?.querySelector<HTMLButtonElement>("[data-action-sheet-back]")?.click();
    await tick();
    expect(sheet()?.querySelector(".notes-destination-picker")).toBeNull();
    expect(sheet()?.querySelectorAll(".menu-item")).toHaveLength(rootRows ?? 0);
  });
});
