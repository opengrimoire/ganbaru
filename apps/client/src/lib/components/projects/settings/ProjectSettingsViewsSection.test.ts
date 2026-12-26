// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectView, ProjectViewType } from "$lib/projects/types";
import { projectViewsFor } from "$lib/projects/views";
import ProjectSettingsViewsSection from "./ProjectSettingsViewsSection.svelte";

const store = vi.hoisted(() => ({
  views: [] as ProjectView[],
  starredViewIds: [] as string[],
  addView: vi.fn(),
  renameView: vi.fn(),
  reorderViews: vi.fn(),
  setViewStarred: vi.fn(),
}));

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    get views() { return store.views; },
    activeViewId: "list",
    contentViewTypes: ["notes", "chat"],
    addView: store.addView,
    viewsForProject: (projectId: string) => projectViewsFor(store.views, projectId, ["notes", "chat"]),
    renameView: store.renameView,
    reorderViews: store.reorderViews,
    removeView: vi.fn(),
    isViewStarred: (viewId: string) => store.starredViewIds.includes(viewId),
    setViewStarred: store.setViewStarred,
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({ read: () => ({ phase: "idle" }), ensure: () => undefined }),
}));

const PROJECT_ID = "project-a";
const onError = vi.fn();
let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function view(id: string, viewType: ProjectViewType, orderKey: string, name?: string): ProjectView {
  return { id, projectId: PROJECT_ID, viewType, orderKey, name, createdAt: "", updatedAt: "" };
}

function render(draftDirty = false): void {
  component = mount(ProjectSettingsViewsSection, { target, props: { projectId: PROJECT_ID, draftDirty, onError } });
  flushSync();
}

function row(viewId: string): HTMLElement {
  const match = target.querySelector<HTMLElement>(`[data-project-settings-view="${viewId}"]`);
  if (!match) throw new Error(`No row for ${viewId}`);
  return match;
}

function rename(viewId: string, name: string): HTMLInputElement {
  const input = row(viewId).querySelector("input");
  if (!input) throw new Error("No name field");
  input.value = name;
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  flushSync();
  return input;
}

function press(viewId: string, key: string): void {
  row(viewId).querySelector("button")?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  flushSync();
}

function clickLast(viewId: string): void {
  row(viewId).querySelector<HTMLButtonElement>("button:last-of-type")?.click();
  flushSync();
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  store.views = [view("overview", "dashboard", "a"), view("list", "list", "b", "Work"), view("notes", "notes", "c")];
  store.starredViewIds = [];
  store.addView.mockReset().mockResolvedValue("new");
  store.renameView.mockReset().mockResolvedValue(undefined);
  store.reorderViews.mockReset().mockResolvedValue(undefined);
  store.setViewStarred.mockReset();
  onError.mockReset();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("project settings views", () => {
  it("renames once with Enter, and clearing a name goes back to the view type", () => {
    render();
    const input = rename("list", "  Errands ");
    input.dispatchEvent(new FocusEvent("blur"));
    expect(store.renameView.mock.calls).toEqual([["list", "Errands"]]);

    expect(rename("list", "").value).toBe("Tasks");
    expect(store.renameView).toHaveBeenLastCalledWith("list", "");
  });

  it("shows why a rename failed and restores the stored name", async () => {
    store.renameView.mockRejectedValue(new Error("disk"));
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    render();
    const input = rename("list", "Errands");
    await vi.waitFor(() => expect(onError).toHaveBeenLastCalledWith("Could not rename view."));
    await vi.waitFor(() => expect(input.value).toBe("Work"));
    logged.mockRestore();
  });

  it("moves a view only among views with the same favorite state", () => {
    store.starredViewIds = ["notes"];
    render();
    press("notes", "ArrowDown");
    press("overview", "ArrowUp");
    expect(store.reorderViews).not.toHaveBeenCalled();
    press("overview", "ArrowDown");
    expect(store.reorderViews.mock.calls).toEqual([[PROJECT_ID, ["list", "overview", "notes"]]]);
  });

  it("does not offer to remove the open view while the settings hold unsaved changes", () => {
    render(true);
    clickLast("list");
    expect(onError).toHaveBeenLastCalledWith("Save or discard your changes before removing the open view.");
    expect(document.querySelector("[role=\"alertdialog\"], [role=\"dialog\"]")).toBeNull();
    clickLast("notes");
    expect(document.querySelector("[role=\"alertdialog\"], [role=\"dialog\"]")).not.toBeNull();
  });

  function newRow<T extends HTMLElement>(selector: string): T {
    const match = target.querySelector<T>(`[data-project-settings-new-view] ${selector}`);
    if (!match) throw new Error(`No ${selector} in the new view row`);
    return match;
  }

  async function submitNew(name: string): Promise<void> {
    const input = newRow<HTMLInputElement>("input");
    input.value = name;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    for (let turn = 0; turn < 5; turn += 1) await tick();
    flushSync();
  }

  it("adds a view of the picked type and clears the row for the next one", async () => {
    render();
    newRow("[data-project-view-type-button]").click();
    flushSync();
    document.querySelector<HTMLElement>('[data-project-add-view="kanban"]')?.click();
    flushSync();
    expect(document.activeElement).toBe(newRow("input"));
    await submitNew(" Sprint ");
    expect(store.addView.mock.calls).toEqual([[PROJECT_ID, "kanban", "Sprint"]]);
    expect(newRow<HTMLInputElement>("input").value).toBe("");
  });

  it("does not offer a second Notes view", () => {
    render();
    newRow("[data-project-view-type-button]").click();
    flushSync();
    const disabled = [...document.querySelectorAll("[data-project-add-view][aria-disabled]")];
    expect(disabled.map((item) => item.getAttribute("data-project-add-view"))).toEqual(["notes"]);
  });

  it("offers the new view row in a project without views", () => {
    store.views = [];
    render();
    expect(newRow("input")).not.toBeNull();
  });

  it("keeps the typed name and shows why adding failed", async () => {
    store.addView.mockRejectedValue(new Error("disk"));
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    render();
    await submitNew("Sprint");
    expect(onError).toHaveBeenLastCalledWith("Could not add view.");
    expect(newRow<HTMLInputElement>("input").value).toBe("Sprint");
    logged.mockRestore();
  });
});
