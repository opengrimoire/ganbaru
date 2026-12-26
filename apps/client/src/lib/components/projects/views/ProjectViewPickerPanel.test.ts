// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectViewActions } from "$lib/components/projects/view-actions.svelte";
import type { ProjectContentViewType, ProjectView, ProjectViewType } from "$lib/projects/types";
import { projectViewsFor } from "$lib/projects/views";
import ProjectViewPickerPanel from "./ProjectViewPickerPanel.svelte";

const store = vi.hoisted(() => ({
  views: [] as ProjectView[],
  contentViewTypes: ["notes", "chat"] as ProjectContentViewType[],
  addView: vi.fn(),
}));

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    get views() { return store.views; },
    get contentViewTypes() { return store.contentViewTypes; },
    activeViewId: "view-1",
    viewsForProject: (projectId: string) => projectViewsFor(store.views, projectId, store.contentViewTypes),
    addView: store.addView,
    isViewStarred: () => false,
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/stores/workspace-tabs.svelte", () => ({
  getWorkspaceTabs: () => ({ canOpenTabs: false, openLocation: () => undefined }),
}));

const PROJECT_ID = "project-a";
const onSelectView = vi.fn();
const onClose = vi.fn();
let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function view(id: string, viewType: ProjectViewType, name?: string): ProjectView {
  return { id, projectId: PROJECT_ID, viewType, orderKey: id, name, createdAt: "", updatedAt: "" };
}

function render(structureEditable = true): void {
  const actions: ProjectViewActions = {
    views: store.views,
    structureEditable,
    reordering: false,
    removeCandidate: null,
    viewName: (entry) => entry.name ?? entry.viewType,
    siblingIds: () => [],
    canMove: () => false,
    moveTo: () => Promise.resolve(),
    move: () => undefined,
    rename: () => undefined,
    toggleStar: () => undefined,
    requestRemove: () => undefined,
    cancelRemove: () => undefined,
    confirmRemove: () => undefined,
  };
  component = mount(ProjectViewPickerPanel, {
    target,
    props: { projectId: PROJECT_ID, actions, maxHeight: 400, onSelectView, onClose },
  });
  flushSync();
}

function element<T extends HTMLElement>(selector: string): T {
  const match = target.querySelector<T>(selector);
  if (!match) throw new Error(`No ${selector}`);
  return match;
}

function click(selector: string): void {
  element(selector).click();
  flushSync();
}

async function submitCreator(): Promise<void> {
  click("[data-project-view-creator] button[type=\"submit\"]");
  await tick();
  await tick();
  flushSync();
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  store.views = [view("view-1", "dashboard"), view("view-2", "list", "Backlog")];
  store.addView.mockReset();
  onSelectView.mockReset();
  onClose.mockReset();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("ProjectViewPickerPanel", () => {
  it("shows the digit shortcut on the first nine views only", () => {
    store.views = Array.from({ length: 11 }, (_, index) => view(`view-${index + 1}`, "list", `View ${index + 1}`));
    render();
    const labels = [...target.querySelectorAll<HTMLElement>("[data-project-view-id]")]
      .map((row) => row.querySelector("[data-project-view-shortcut]")?.textContent ?? null);
    expect(labels).toEqual([...Array.from({ length: 9 }, (_, index) => `Ctrl + ${index + 1}`), null, null]);
  });

  it("opens a pressed view and closes", () => {
    render();
    click('[data-project-view-id="view-2"]');
    expect(onClose).toHaveBeenCalledOnce();
    expect(onSelectView).toHaveBeenCalledWith(expect.objectContaining({ id: "view-2" }));
  });

  it("adds a view of the type picked from the button beside the name, then opens it", async () => {
    store.addView.mockImplementation(async () => {
      store.views = [...store.views, view("view-3", "kanban", "Sprint")];
      return "view-3";
    });
    render();
    click("[data-project-add-view-button]");
    click("[data-project-view-type-button]");
    click('[data-project-add-view="kanban"]');
    const input = element<HTMLInputElement>("[data-project-view-creator] input");
    input.value = "  Sprint ";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await submitCreator();
    expect(store.addView).toHaveBeenCalledWith(PROJECT_ID, "kanban", "Sprint");
    expect(onSelectView).toHaveBeenCalledWith(expect.objectContaining({ id: "view-3" }));
  });

  it("leaves a view added without a name unnamed, so it follows its type", async () => {
    store.addView.mockResolvedValue("view-3");
    render();
    click("[data-project-add-view-button]");
    await submitCreator();
    expect(store.addView).toHaveBeenCalledWith(PROJECT_ID, expect.any(String), null);
  });

  it("keeps the name and shows the error when adding fails", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    store.addView.mockRejectedValue(new Error("disk full"));
    render();
    click("[data-project-add-view-button]");
    const input = element<HTMLInputElement>("[data-project-view-creator] input");
    input.value = "Sprint";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await submitCreator();
    expect(element("[data-project-view-creator]").textContent).toContain("Could not add view.");
    expect(element<HTMLInputElement>("[data-project-view-creator] input").value).toBe("Sprint");
    expect(onSelectView).not.toHaveBeenCalled();
    logged.mockRestore();
  });

  it("does not open the creator for people who cannot change the project's views", () => {
    render(false);
    click("[data-project-add-view-button]");
    expect(target.querySelector("[data-project-view-creator]")).toBeNull();
  });
});
