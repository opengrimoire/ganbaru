import { describe, expect, it, vi } from "vitest";
import { createWorkspaceLocationAdapter, type WorkspaceLocationStores } from "./location-adapter";
import type { WorkspaceTabLocation } from "./model";

interface FakeView {
  id: string;
  projectId: string;
  shows?: "notes" | "chat";
}

function fakeStores(options: {
  projectId?: string | null;
  projects?: string[];
  views?: FakeView[];
  pageId?: string | null;
  channelId?: string | null;
  replyThreadTabId?: string | null;
} = {}) {
  const state = {
    projectId: options.projectId ?? null,
    viewIds: {} as Record<string, string>,
    pageId: options.pageId ?? null,
    channelId: options.channelId ?? null,
    replyThreadTabId: options.replyThreadTabId ?? null,
  };
  const knownProjects = new Set(options.projects ?? []);
  const views = options.views ?? [];
  const stores = {
    projects: {
      get selectedProjectId() { return state.projectId; },
      get activeViewId() { return state.projectId ? state.viewIds[state.projectId] ?? null : null; },
      ensureLoaded: vi.fn(async () => undefined),
      hasProject: (id: string) => knownProjects.has(id),
      projectName: (id: string) => (knownProjects.has(id) ? `Project ${id}` : null),
      viewName: (projectId: string, viewId: string) => (
        views.some((view) => view.projectId === projectId && view.id === viewId) ? `View ${viewId}` : null
      ),
      viewsForProject: (id: string) => views.filter((view) => view.projectId === id),
      contentView: (projectId: string, viewId: string) => (
        views.find((view) => view.projectId === projectId && view.id === viewId)?.shows ?? null
      ),
      prepareProject: vi.fn(async (_id: string) => undefined),
      selectProject: vi.fn(async (id: string) => { state.projectId = id; }),
      selectView: vi.fn((view: FakeView) => { state.viewIds[view.projectId] = view.id; }),
    },
    notes: {
      get selectedPageId() { return state.pageId; },
      selectPage: vi.fn(async (id: string, onSelected: () => void) => {
        state.pageId = id;
        onSelected();
      }),
      pageTitle: (id: string) => (id === "page" ? "Page title" : null),
    },
    chat: {
      get selectedChannelId() { return state.channelId; },
      get replyThreadTabId() { return state.replyThreadTabId; },
      selectChannel: vi.fn(async (id: string, onSelected: () => void) => {
        state.channelId = id;
        state.replyThreadTabId = null;
        onSelected();
      }),
      showReplyThreadTab: vi.fn(async (channelId: string, replyThreadId: string, onSelected: () => void) => {
        state.channelId = channelId;
        state.replyThreadTabId = replyThreadId;
        onSelected();
      }),
      channelName: (projectId: string, id: string) => (projectId === "p1" && id === "channel" ? "general" : null),
      replyThreadTitle: (projectId: string, channelId: string) => (
        projectId === "p1" && channelId === "channel" ? "Thread in #general" : null
      ),
    },
  } satisfies WorkspaceLocationStores<FakeView>;
  return { state, stores };
}

describe("workspace location adapter", () => {
  it("reads Calendar as the bare kind and the other kinds with their project and item", () => {
    const { state, stores } = fakeStores({ projectId: "p1", pageId: "page", channelId: "channel" });
    state.viewIds.p1 = "v1";
    const adapter = createWorkspaceLocationAdapter(stores);

    expect(adapter.read("calendar")).toEqual({ kind: "calendar", projectId: null, item: null });
    expect(adapter.read("projects")).toEqual({ kind: "projects", projectId: "p1", item: { type: "project-view", id: "v1" } });
    expect(adapter.read("notes")).toEqual({ kind: "notes", projectId: "p1", item: { type: "notes-page", id: "page" } });
    expect(adapter.read("chat")).toEqual({ kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "channel" } });
  });

  it("names loaded projects and nothing for unknown ones", () => {
    const { stores } = fakeStores({ projects: ["p1"] });
    const adapter = createWorkspaceLocationAdapter(stores);

    expect(adapter.projectName("p1")).toBe("Project p1");
    expect(adapter.projectName("gone")).toBeNull();
  });

  it("titles items with the view, page, or channel name, and nothing for unknown items or locations without one", () => {
    const { stores } = fakeStores({ projects: ["p1"], views: [{ id: "v1", projectId: "p1" }] });
    const adapter = createWorkspaceLocationAdapter(stores);

    expect(adapter.itemTitle({ kind: "projects", projectId: "p1", item: { type: "project-view", id: "v1" } }))
      .toBe("View v1");
    expect(adapter.itemTitle({ kind: "notes", projectId: null, item: { type: "notes-page", id: "page" } }))
      .toBe("Page title");
    expect(adapter.itemTitle({ kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "channel" } }))
      .toBe("general");
    expect(adapter.itemTitle({ kind: "projects", projectId: "p2", item: { type: "project-view", id: "v1" } }))
      .toBeNull();
    expect(adapter.itemTitle({ kind: "chat", projectId: "p1", item: null })).toBeNull();
  });

  it("reads no item while nothing is selected", () => {
    const { stores } = fakeStores();
    const adapter = createWorkspaceLocationAdapter(stores);

    expect(adapter.read("projects")).toEqual({ kind: "projects", projectId: null, item: null });
    expect(adapter.read("chat")).toEqual({ kind: "chat", projectId: null, item: null });
  });

  it("restores the project and then its view", async () => {
    const { state, stores } = fakeStores({
      projectId: "p1",
      projects: ["p1", "p2"],
      views: [{ id: "v2", projectId: "p2" }, { id: "v3", projectId: "p2" }],
    });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "projects", projectId: "p2", item: { type: "project-view", id: "v3" } }, () => true);

    expect(state.projectId).toBe("p2");
    expect(state.viewIds.p2).toBe("v3");
  });

  it("leaves the stores alone for a project that no longer exists", async () => {
    const { state, stores } = fakeStores({ projectId: "p1", projects: ["p1"] });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "chat", projectId: "gone", item: { type: "chat-channel", id: "c" } }, () => true);

    expect(state.projectId).toBe("p1");
    expect(stores.chat.selectChannel).not.toHaveBeenCalled();
  });

  it("skips a view that is not in the restored project", async () => {
    const { state, stores } = fakeStores({ projects: ["p1"], views: [{ id: "other", projectId: "p2" }] });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "projects", projectId: "p1", item: { type: "project-view", id: "other" } }, () => true);

    expect(state.projectId).toBe("p1");
    expect(stores.projects.selectView).not.toHaveBeenCalled();
  });

  it("stops before selecting anything once the restore is superseded", async () => {
    const { stores } = fakeStores({ projects: ["p1"] });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "notes", projectId: "p1", item: { type: "notes-page", id: "page" } }, () => false);

    expect(stores.projects.selectProject).not.toHaveBeenCalled();
    expect(stores.notes.selectPage).not.toHaveBeenCalled();
  });

  it("does not reselect a page or channel that is already open", async () => {
    const { stores } = fakeStores({ projectId: "p1", projects: ["p1"], pageId: "page", channelId: "channel" });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "notes", projectId: "p1", item: { type: "notes-page", id: "page" } }, () => true);
    await adapter.apply({ kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "channel" } }, () => true);

    expect(stores.projects.ensureLoaded).not.toHaveBeenCalled();
    expect(stores.notes.selectPage).not.toHaveBeenCalled();
    expect(stores.chat.selectChannel).not.toHaveBeenCalled();
  });

  it("reads, titles, and restores a reply thread shown on its own", async () => {
    const thread = { type: "chat-reply-thread" as const, id: "reply", channelId: "channel" };
    const { state, stores } = fakeStores({ projectId: "p1", projects: ["p1"], channelId: "channel" });
    const adapter = createWorkspaceLocationAdapter(stores);

    expect(adapter.itemTitle({ kind: "chat", projectId: "p1", item: thread })).toBe("Thread in #general");
    expect(adapter.itemTitle({ kind: "chat", projectId: "p1", item: { ...thread, channelId: "other" } })).toBeNull();

    await adapter.apply({ kind: "chat", projectId: "p1", item: thread }, () => true);
    expect(stores.chat.showReplyThreadTab).toHaveBeenCalledWith("channel", "reply", expect.any(Function));
    expect(adapter.read("chat")).toEqual({ kind: "chat", projectId: "p1", item: thread });

    await adapter.apply({ kind: "chat", projectId: "p1", item: thread }, () => true);
    expect(stores.chat.showReplyThreadTab).toHaveBeenCalledTimes(1);

    await adapter.apply({ kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "channel" } }, () => true);
    expect(stores.chat.selectChannel).toHaveBeenCalledWith("channel", expect.any(Function));
    expect(state.replyThreadTabId).toBeNull();
    expect(adapter.read("chat")).toEqual({ kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "channel" } });
  });

  it("restores a page without a project", async () => {
    const { state, stores } = fakeStores();
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "notes", projectId: null, item: { type: "notes-page", id: "page" } }, () => true);

    expect(state.pageId).toBe("page");
  });

  it("reads the page or channel a project's Notes or Chat view shows with the view, and titles the tab after it", () => {
    const views: FakeView[] = [
      { id: "notes-view", projectId: "p1", shows: "notes" },
      { id: "chat-view", projectId: "p1", shows: "chat" },
      { id: "tasks", projectId: "p1" },
    ];
    const { state, stores } = fakeStores({ projectId: "p1", projects: ["p1"], views, pageId: "page", channelId: "channel" });
    const adapter = createWorkspaceLocationAdapter(stores);

    state.viewIds.p1 = "notes-view";
    const notes = adapter.read("projects")!;
    expect(notes.item).toEqual({ type: "project-view", id: "notes-view", place: { type: "notes-page", id: "page" } });
    expect(adapter.itemTitle(notes)).toBe("Page title");

    state.viewIds.p1 = "chat-view";
    state.replyThreadTabId = "thread";
    expect(adapter.read("projects")?.item).toEqual({
      type: "project-view",
      id: "chat-view",
      place: { type: "chat-reply-thread", id: "thread", channelId: "channel" },
    });

    state.viewIds.p1 = "tasks";
    const tasks = adapter.read("projects")!;
    expect(tasks.item).toEqual({ type: "project-view", id: "tasks" });
    expect(adapter.itemTitle(tasks)).toBe("View tasks");
  });

  it("leaves a project's Notes or Chat view untitled until the place it shows is loaded, and names the view apart", () => {
    const views: FakeView[] = [{ id: "notes-view", projectId: "p1", shows: "notes" }];
    const { stores } = fakeStores({ projects: ["p1"], views });
    const adapter = createWorkspaceLocationAdapter(stores);

    const unloaded: WorkspaceTabLocation = {
      kind: "projects",
      projectId: "p1",
      item: { type: "project-view", id: "notes-view", place: { type: "notes-page", id: "unloaded" } },
    };

    expect(adapter.itemTitle(unloaded)).toBeNull();
    expect(adapter.viewTitle(unloaded)).toBe("View notes-view");
    expect(adapter.viewTitle({ kind: "notes", projectId: "p1", item: { type: "notes-page", id: "page" } })).toBeNull();
  });

  it("restores the place a Notes or Chat view shows, then the view and the project", async () => {
    const views: FakeView[] = [{ id: "notes-view", projectId: "p1", shows: "notes" }];
    const { state, stores } = fakeStores({ projects: ["p1"], views });
    const order: string[] = [];
    stores.projects.selectProject.mockImplementation(async (id: string) => {
      order.push("project");
      state.projectId = id;
    });
    stores.notes.selectPage.mockImplementation(async (id: string, onSelected: () => void) => {
      order.push("page");
      state.pageId = id;
      onSelected();
    });
    stores.projects.selectView.mockImplementation((view: FakeView) => {
      order.push("view");
      state.viewIds[view.projectId] = view.id;
    });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({
      kind: "projects",
      projectId: "p1",
      item: { type: "project-view", id: "notes-view", place: { type: "notes-page", id: "page" } },
    }, () => true);

    expect(order).toEqual(["page", "view", "project"]);
  });

  it("stops before selecting the view once a place restore is superseded", async () => {
    const views: FakeView[] = [{ id: "chat-view", projectId: "p1", shows: "chat" }];
    const { stores } = fakeStores({ projectId: "p1", projects: ["p1"], views });
    let current = true;
    stores.chat.selectChannel.mockImplementation(async () => { current = false; });
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({
      kind: "projects",
      projectId: "p1",
      item: { type: "project-view", id: "chat-view", place: { type: "chat-channel", id: "channel" } },
    }, () => current);

    expect(stores.chat.selectChannel).toHaveBeenCalledWith("channel", expect.any(Function));
    expect(stores.projects.selectView).not.toHaveBeenCalled();
  });

  it("keeps the project and view until the place is selected, and reports the location shown in that step", async () => {
    const views: FakeView[] = [{ id: "chat-view", projectId: "p2", shows: "chat" }];
    const { state, stores } = fakeStores({ projectId: "p1", projects: ["p1", "p2"], views, channelId: "old" });
    let select: () => void = () => undefined;
    let finishLoading: () => void = () => undefined;
    stores.chat.selectChannel.mockImplementation((id: string, onSelected: () => void) => {
      select = () => {
        state.channelId = id;
        onSelected();
      };
      return new Promise<void>((resolve) => { finishLoading = resolve; });
    });
    const onShown = vi.fn();
    const adapter = createWorkspaceLocationAdapter(stores);

    const applied = adapter.apply({
      kind: "projects",
      projectId: "p2",
      item: { type: "project-view", id: "chat-view", place: { type: "chat-channel", id: "channel" } },
    }, () => true, "primary", onShown);
    await vi.waitFor(() => expect(stores.chat.selectChannel).toHaveBeenCalled());

    expect(stores.projects.prepareProject).toHaveBeenCalledWith("p2");
    expect(state).toMatchObject({ projectId: "p1", channelId: "old", viewIds: {} });
    expect(onShown).not.toHaveBeenCalled();

    select();

    expect(state).toMatchObject({ projectId: "p2", channelId: "channel", viewIds: { p2: "chat-view" } });
    await vi.waitFor(() => expect(onShown).toHaveBeenCalledTimes(1));

    finishLoading();
    await applied;
    expect(stores.projects.selectProject).toHaveBeenCalledTimes(1);
    expect(onShown).toHaveBeenCalledTimes(1);
  });

  it("shows the project and view of a location whose place cannot be read, and reports the failure", async () => {
    const views: FakeView[] = [{ id: "notes-view", projectId: "p2", shows: "notes" }];
    const { state, stores } = fakeStores({ projectId: "p1", projects: ["p1", "p2"], views, pageId: "old" });
    stores.notes.selectPage.mockRejectedValue(new Error("gone"));
    const onShown = vi.fn();
    const adapter = createWorkspaceLocationAdapter(stores);

    await expect(adapter.apply({
      kind: "projects",
      projectId: "p2",
      item: { type: "project-view", id: "notes-view", place: { type: "notes-page", id: "page" } },
    }, () => true, "primary", onShown)).rejects.toThrow("gone");

    expect(state).toMatchObject({ projectId: "p2", pageId: "old", viewIds: { p2: "notes-view" } });
    expect(onShown).toHaveBeenCalledTimes(1);
  });

  it("reports Calendar and a place already open as shown", async () => {
    const { stores } = fakeStores({ projectId: "p1", projects: ["p1"], pageId: "page" });
    const onShown = vi.fn();
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "calendar", projectId: null, item: null }, () => true, "primary", onShown);
    await adapter.apply({ kind: "notes", projectId: "p1", item: { type: "notes-page", id: "page" } }, () => true, "primary", onShown);

    expect(onShown).toHaveBeenCalledTimes(2);
  });

  it("never reports a location shown whose project no longer exists", async () => {
    const { stores } = fakeStores({ projectId: "p1", projects: ["p1"] });
    const onShown = vi.fn();
    const adapter = createWorkspaceLocationAdapter(stores);

    await adapter.apply({ kind: "projects", projectId: "gone", item: null }, () => true, "primary", onShown);

    expect(onShown).not.toHaveBeenCalled();
  });
});

describe("workspace pane views", () => {
  it("renders a project's Notes or Chat view as that kind", () => {
    const { stores } = fakeStores({
      views: [{ id: "board", projectId: "p1" }, { id: "docs", projectId: "p1", shows: "notes" }],
    });
    const adapter = createWorkspaceLocationAdapter(stores);
    const projectView = (id: string) => ({ kind: "projects" as const, projectId: "p1", item: { type: "project-view" as const, id } });

    expect(adapter.paneView(projectView("docs"))).toBe("notes");
    expect(adapter.paneView(projectView("board"))).toBe("projects");
    expect(adapter.paneView(projectView("missing"))).toBe("projects");
    expect(adapter.paneView({ kind: "projects", projectId: null, item: null })).toBe("projects");
    expect(adapter.paneView({ kind: "chat", projectId: "p1", item: null })).toBe("chat");
  });
});
