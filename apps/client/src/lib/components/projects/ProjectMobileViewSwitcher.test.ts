// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectContentViewType, ProjectView, ProjectViewType } from "$lib/projects/types";
import { projectViewsFor } from "$lib/projects/views";
import ProjectMobileViewSwitcher from "./ProjectMobileViewSwitcher.svelte";

const store = vi.hoisted(() => ({
  views: [] as ProjectView[],
  contentViewTypes: [] as ProjectContentViewType[],
  activeViewId: null as string | null,
  addView: vi.fn(),
  renameView: vi.fn(),
  reorderViews: vi.fn(),
  removeView: vi.fn(),
  starredViewIds: [] as string[],
}));

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    get views() { return store.views; },
    get contentViewTypes() { return store.contentViewTypes; },
    get activeViewId() { return store.activeViewId; },
    viewsForProject: (projectId: string) => projectViewsFor(store.views, projectId, store.contentViewTypes),
    addView: store.addView,
    renameView: store.renameView,
    reorderViews: store.reorderViews,
    removeView: store.removeView,
    isViewStarred: (viewId: string) => store.starredViewIds.includes(viewId),
    setViewStarred: (viewId: string, starred: boolean) => {
      store.starredViewIds = starred ? [...store.starredViewIds, viewId] : store.starredViewIds.filter((id) => id !== viewId);
    },
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({ read: () => ({ phase: "idle" }), ensure: () => undefined }),
}));

const PROJECT_ID = "project-a";

function view(id: string, viewType: ProjectViewType, orderKey: string, name?: string): ProjectView {
  return { id, projectId: PROJECT_ID, viewType, orderKey, name, createdAt: "", updatedAt: "" };
}

let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function render(onSelectView: (view: ProjectView) => void = () => undefined): void {
  component = mount(ProjectMobileViewSwitcher, { target, props: { projectId: PROJECT_ID, onSelectView } });
  flushSync();
}

function switcher(): HTMLButtonElement {
  const match = target.querySelector<HTMLButtonElement>("[data-project-mobile-view-switcher]");
  if (!match) throw new Error("No view switcher");
  return match;
}

function addViewRow(): HTMLButtonElement {
  const match = document.body.querySelector<HTMLButtonElement>("[data-project-mobile-add-view]");
  if (!match) throw new Error("No add view row");
  return match;
}

function openMenu(): HTMLElement | null {
  return document.body.querySelector<HTMLElement>('[role="menu"]');
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  store.views = [view("overview", "dashboard", "1000"), view("list", "list", "2000", "Backlog"), view("notes", "notes", "3000")];
  store.contentViewTypes = ["notes", "chat"];
  store.activeViewId = "list";
  store.addView.mockReset();
  store.renameView.mockReset().mockResolvedValue(undefined);
  store.reorderViews.mockReset().mockResolvedValue(undefined);
  store.removeView.mockReset().mockResolvedValue(undefined);
  store.starredViewIds = [];
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("ProjectMobileViewSwitcher", () => {
  it("names the open view to assistive technology and lists every view with the open one checked", () => {
    render();
    expect(switcher().textContent?.trim()).toBe("");
    expect(switcher().getAttribute("aria-label")).toBe("Backlog");

    switcher().click();
    flushSync();
    const items = [...(openMenu()?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? [])];
    expect(items.map((item) => item.textContent?.trim())).toEqual(["Overview", "Backlog", "Notes"]);
    expect(items.map((item) => item.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
  });

  it("opens a chosen view and closes the menu, but leaves the open view alone", () => {
    const onSelectView = vi.fn();
    render(onSelectView);
    switcher().click();
    flushSync();
    const items = [...(openMenu()?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? [])];
    items[1].click();
    flushSync();
    expect(onSelectView).not.toHaveBeenCalled();
    expect(openMenu()).toBeNull();

    switcher().click();
    flushSync();
    openMenu()?.querySelector<HTMLButtonElement>('[role="menuitemradio"]')?.click();
    flushSync();
    expect(onSelectView).toHaveBeenCalledWith(expect.objectContaining({ id: "overview" }));
    expect(openMenu()).toBeNull();
  });

  it("closes the menu on a second press of its trigger", () => {
    render();
    switcher().click();
    flushSync();
    expect(switcher().getAttribute("aria-expanded")).toBe("true");
    switcher().click();
    flushSync();
    expect(openMenu()).toBeNull();
    expect(switcher().getAttribute("aria-expanded")).toBe("false");
  });

  it("turns the menu into the view types from its last row and goes back to the list", () => {
    render();
    switcher().click();
    flushSync();
    expect(openMenu()?.querySelector(".contents")?.lastElementChild).toBe(addViewRow());
    expect(openMenu()?.querySelector("[data-project-add-view]")).toBeNull();

    addViewRow().click();
    flushSync();
    expect(openMenu()?.getAttribute("aria-label")).toBe("Add view");
    expect(openMenu()?.querySelector('[data-project-add-view="list"]')).not.toBeNull();
    expect(openMenu()?.querySelector('[role="menuitemradio"]')).toBeNull();

    document.body.querySelector<HTMLButtonElement>("[data-action-sheet-back]")?.click();
    flushSync();
    expect(openMenu()?.querySelector("[data-project-add-view]")).toBeNull();
    expect(openMenu()?.querySelectorAll('[role="menuitemradio"]')).toHaveLength(3);
  });

  it("starts from the view list again when the menu reopens", () => {
    render();
    switcher().click();
    flushSync();
    addViewRow().click();
    flushSync();
    switcher().click();
    flushSync();
    switcher().click();
    flushSync();
    expect(openMenu()?.querySelector("[data-project-add-view]")).toBeNull();
    expect(openMenu()?.querySelectorAll('[role="menuitemradio"]')).toHaveLength(3);
  });

  it("leaves out content views the project already has and opens a newly added view", async () => {
    const onSelectView = vi.fn();
    render(onSelectView);
    switcher().click();
    flushSync();
    addViewRow().click();
    flushSync();
    const menu = openMenu();
    expect(menu?.querySelector('[data-project-add-view="notes"]')).toBeNull();
    expect(menu?.querySelector('[data-project-add-view="chat"]')).not.toBeNull();

    store.addView.mockImplementation((projectId: string, viewType: ProjectViewType) => {
      store.views = [...store.views, { ...view("added", viewType, "4000"), projectId }];
      return Promise.resolve("added");
    });
    menu?.querySelector<HTMLButtonElement>('[data-project-add-view="kanban"]')?.click();
    await vi.waitFor(() => expect(onSelectView).toHaveBeenCalled());
    expect(store.addView).toHaveBeenCalledWith(PROJECT_ID, "kanban");
    expect(onSelectView.mock.calls[0][0]).toMatchObject({ id: "added", viewType: "kanban" });
    expect(openMenu()).toBeNull();
  });
  it("turns the menu into a view's actions and goes back to the list", () => {
    render();
    switcher().click();
    flushSync();
    document.body.querySelector<HTMLButtonElement>('[data-project-mobile-view-actions="list"]')?.click();
    flushSync();
    const menu = document.body.querySelector<HTMLElement>('[data-project-mobile-view-menu="list"]');
    expect(openMenu()?.getAttribute("aria-label")).toBe("Backlog");
    expect(menu?.querySelector('[role="menuitemradio"]')).toBeNull();

    document.body.querySelector<HTMLButtonElement>("[data-action-sheet-back]")?.click();
    flushSync();
    expect(document.body.querySelector("[data-project-mobile-view-menu]")).toBeNull();
    expect(openMenu()?.querySelectorAll('[role="menuitemradio"]')).toHaveLength(3);
  });

  it("renames a view in place and moves it only within the list", () => {
    render();
    switcher().click();
    flushSync();
    document.body.querySelector<HTMLButtonElement>('[data-project-mobile-view-actions="overview"]')?.click();
    flushSync();
    const buttons = () => [...(document.body.querySelector("[data-project-mobile-view-menu]")?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const byText = (text: string) => buttons().find((button) => button.textContent?.trim() === text);
    expect(byText("Move up")?.getAttribute("aria-disabled")).toBe("true");
    byText("Move up")?.click();
    expect(store.reorderViews).not.toHaveBeenCalled();
    byText("Move down")?.click();
    expect(store.reorderViews).toHaveBeenCalledWith(PROJECT_ID, ["list", "overview", "notes"]);

    byText("Rename view")?.click();
    flushSync();
    const input = document.body.querySelector<HTMLInputElement>("[data-project-mobile-view-menu] input");
    expect(input?.value).toBe("Overview");
    if (!input) throw new Error("No rename input");
    input.value = "Summary";
    input.dispatchEvent(new Event("input"));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    expect(store.renameView).toHaveBeenCalledWith("overview", "Summary");
    expect(document.body.querySelector("[data-project-mobile-view-menu] input")).toBeNull();
  });

  it("goes back from a view's actions on Escape, after first cancelling a rename", () => {
    render();
    switcher().click();
    flushSync();
    document.body.querySelector<HTMLButtonElement>('[data-project-mobile-view-actions="overview"]')?.click();
    flushSync();
    [...document.body.querySelectorAll<HTMLButtonElement>("[data-project-mobile-view-menu] button")]
      .find((button) => button.textContent?.trim() === "Rename view")
      ?.click();
    flushSync();
    const escape = () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

    escape();
    flushSync();
    expect(document.body.querySelector("[data-project-mobile-view-menu] input")).toBeNull();
    expect(document.body.querySelector("[data-project-mobile-view-menu]")).not.toBeNull();

    escape();
    flushSync();
    expect(document.body.querySelector("[data-project-mobile-view-menu]")).toBeNull();
    expect(openMenu()?.querySelectorAll('[role="menuitemradio"]')).toHaveLength(3);

    escape();
    flushSync();
    expect(openMenu()).toBeNull();
  });

  it("removes a view only after the confirmation", () => {
    render();
    switcher().click();
    flushSync();
    document.body.querySelector<HTMLButtonElement>('[data-project-mobile-view-actions="notes"]')?.click();
    flushSync();
    const remove = [...(document.body.querySelector("[data-project-mobile-view-menu]")?.querySelectorAll<HTMLButtonElement>("button") ?? [])]
      .find((button) => button.textContent?.trim() === "Remove view");
    remove?.click();
    flushSync();
    expect(openMenu()).toBeNull();
    expect(store.removeView).not.toHaveBeenCalled();
    const confirm = [...document.body.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')]
      .find((button) => button.textContent?.trim().startsWith("Remove view"));
    confirm?.click();
    flushSync();
    expect(store.removeView).toHaveBeenCalledWith("notes");
  });
});
