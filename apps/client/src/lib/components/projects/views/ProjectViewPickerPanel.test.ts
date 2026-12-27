// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectContentViewType, ProjectView, ProjectViewType } from "$lib/projects/types";
import { projectViewsFor } from "$lib/projects/views";
import { loadProjectViewElements } from "./project-view-elements-loader";
import ProjectViewPickerPanel from "./ProjectViewPickerPanel.svelte";

const store = vi.hoisted(() => ({
  views: [] as ProjectView[],
  contentViewTypes: ["notes", "chat"] as ProjectContentViewType[],
  activeViewId: "view-1",
  managerCount: 0,
  addView: vi.fn(),
  selectChannel: vi.fn(async () => undefined),
  listsMissing: false,
}));

vi.mock("./project-view-elements-loader", async (original) => {
  const actual = await original<typeof import("./project-view-elements-loader")>();
  return {
    readProjectViewElements: (viewType: ProjectContentViewType) =>
      store.listsMissing ? null : actual.readProjectViewElements(viewType),
    loadProjectViewElements: (viewType: ProjectContentViewType) =>
      store.listsMissing ? Promise.reject(new Error("offline")) : actual.loadProjectViewElements(viewType),
  };
});

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    get views() { return store.views; },
    get contentViewTypes() { return store.contentViewTypes; },
    get activeViewId() { return store.activeViewId; },
    viewsForProject: (projectId: string) => projectViewsFor(store.views, projectId, store.contentViewTypes),
    addView: store.addView,
    isViewStarred: () => false,
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/projects/edit-access", async (original) => ({
  ...await original<typeof import("$lib/projects/edit-access")>(),
  projectEditAccess: () => ({ structure: store.managerCount === 0 }),
}));

vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({ read: () => ({ phase: "idle" }), ensure: () => undefined }),
}));

vi.mock("$lib/stores/workspace-tabs.svelte", () => ({
  getWorkspaceTabs: () => ({ canOpenTabs: false, openLocation: () => undefined }),
}));

vi.mock("$lib/stores/place-opener", () => ({ openPlaceInTab: vi.fn() }));

vi.mock("$lib/stores/notes.svelte", () => ({
  useNotesWorkspace: () => ({ ensureLoaded: async () => undefined }),
}));

vi.mock("$lib/components/notes/navigation/NotesHierarchyPickerPanel.svelte", () => ({ default: () => ({}) }));

vi.mock("$lib/stores/chat.svelte", () => ({
  useChat: () => ({
    loaded: true,
    error: null,
    selectedChannelId: null,
    ensureLoaded: async () => undefined,
    ensureProjectChannels: async () => undefined,
    listedChannelsForProject: () => [{ id: "channel-1", projectId: "project-a", name: "general", isDefault: true }],
    listedArchivedChannelsForProject: () => [],
    selectChannel: store.selectChannel,
  }),
}));

vi.mock("$lib/stores/chat/sidebar-order.svelte", () => ({
  getChatSidebarOrder: () => ({
    sortChannels: (_projectId: string, channels: unknown[]) => channels,
    isChannelStarred: () => false,
  }),
}));

const PROJECT_ID = "project-a";
const onSelectView = vi.fn();
const onClose = vi.fn();
let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function view(id: string, viewType: ProjectViewType, name?: string): ProjectView {
  return { id, projectId: PROJECT_ID, viewType, orderKey: id, name, createdAt: "", updatedAt: "" };
}

function render(): void {
  component = mount(ProjectViewPickerPanel, {
    target,
    props: { projectId: PROJECT_ID, maxHeight: 400, onSelectView, onClose },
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

function hover(viewId: string): void {
  element(`[data-project-view-id="${viewId}"]`).dispatchEvent(new Event("pointerenter"));
  flushSync();
}

async function settle(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await tick();
  flushSync();
}

async function pickChannel(): Promise<void> {
  hover("view-2");
  await settle();
  const row = [...target.querySelectorAll<HTMLButtonElement>("[data-project-view-elements] button")]
    .find((button) => button.textContent?.includes("general"));
  if (!row) throw new Error("No channel row");
  row.click();
  await settle();
}

async function submitCreator(): Promise<void> {
  click("[data-project-view-creator] button[type=\"submit\"]");
  await tick();
  await tick();
  flushSync();
}

beforeAll(async () => {
  await loadProjectViewElements("chat");
});

beforeEach(() => {
  store.listsMissing = false;
  vi.stubGlobal("ResizeObserver", class {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  });
  target = document.createElement("div");
  document.body.append(target);
  store.views = [view("view-1", "dashboard"), view("view-2", "list", "Backlog")];
  store.activeViewId = "view-1";
  store.managerCount = 0;
  store.addView.mockReset();
  store.selectChannel.mockClear();
  onSelectView.mockReset();
  onClose.mockReset();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
  vi.unstubAllGlobals();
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
    store.managerCount = 1;
    render();
    click("[data-project-add-view-button]");
    expect(target.querySelector("[data-project-view-creator]")).toBeNull();
  });

  it("keeps the arrow's place on every row and shows the arrow on views that hold pages or channels", () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "notes"), view("view-3", "chat")];
    render();
    const rows = [...target.querySelectorAll<HTMLElement>("[data-project-view-id]")];
    expect(rows.map((row) => row.lastElementChild?.hasAttribute("data-project-view-arrow-slot"))).toEqual([true, true, true]);
    expect(rows.map((row) => row.querySelector("[data-project-view-arrow]") !== null)).toEqual([false, true, true]);
  });

  it("shows what a hovered view holds, and closes it over a view that holds nothing", () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    render();
    hover("view-2");
    expect(target.querySelector('[data-project-view-elements="view-2"]')).not.toBeNull();
    hover("view-1");
    expect(target.querySelector("[data-project-view-elements]")).toBeNull();
  });

  it("shows a list that did not load with a retry in its place", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    store.listsMissing = true;
    render();
    hover("view-2");
    await settle();
    const elements = element("[data-project-view-elements]");
    expect(elements.textContent).not.toContain("general");
    store.listsMissing = false;
    const retry = [...elements.querySelectorAll("button")].find((button) => button.getAttribute("aria-label") === "Retry");
    if (!retry) throw new Error("No retry button");
    retry.click();
    await settle();
    expect(elements.textContent).toContain("general");
    logged.mockRestore();
  });

  it("opens the view a channel was picked for", async () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    render();
    await pickChannel();
    expect(store.selectChannel).toHaveBeenCalledWith("channel-1");
    expect(onClose).toHaveBeenCalledOnce();
    expect(onSelectView).toHaveBeenCalledWith(expect.objectContaining({ id: "view-2" }));
  });

  it("only closes after a pick inside the view already open", async () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    store.activeViewId = "view-2";
    render();
    await pickChannel();
    expect(store.selectChannel).toHaveBeenCalledWith("channel-1");
    expect(onClose).toHaveBeenCalledOnce();
    expect(onSelectView).not.toHaveBeenCalled();
  });

  it("still opens the view when the side panel closes before the picked channel is ready", async () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    let finishSelection: () => void = () => undefined;
    store.selectChannel.mockImplementationOnce(() => new Promise<undefined>((resolve) => {
      finishSelection = () => resolve(undefined);
    }));
    render();
    await pickChannel();
    hover("view-1");
    expect(target.querySelector("[data-project-view-elements]")).toBeNull();
    finishSelection();
    await settle();
    expect(onSelectView).toHaveBeenCalledWith(expect.objectContaining({ id: "view-2" }));
  });

  it("moves from a Chat row into its channels with the right arrow", async () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    render();
    element('[data-project-view-id="view-2"]').dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await settle();
    expect(document.activeElement?.closest("[data-project-view-elements]")).not.toBeNull();
  });

  it("returns to the row on Escape", async () => {
    store.views = [view("view-1", "dashboard"), view("view-2", "chat")];
    render();
    hover("view-2");
    await settle();
    element("[data-project-view-elements] button").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(target.querySelector("[data-project-view-elements]")).toBeNull();
    expect(document.activeElement).toBe(element('[data-project-view-id="view-2"]'));
    expect(onClose).not.toHaveBeenCalled();
  });
});
