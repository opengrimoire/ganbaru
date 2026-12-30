// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, tick, unmount, type Snippet } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NotesChildDatabaseBlock, NotesDatabaseView, NotesFolder, NotesNavigationDatabase, NotesPage } from "$lib/notes/types";
import { applyBlockUpdate } from "$lib/notes/blocks/factory";
import { createProvisionalNotesPage } from "$lib/notes/pages/creation";
import type { SidebarSortOrder } from "$lib/utils/sidebar-order";
import MobileTopBarLeading from "$lib/components/mobile/MobileTopBarLeading.svelte";
import { createWorkspaceTab, kindLocation } from "$lib/workspace-tabs/model";
import NotesWorkspaceHeader from "./NotesWorkspaceHeader.svelte";

const notesState = vi.hoisted(() => ({
  store: {
    viewMode: "pages" as const,
    allPages: [] as NotesPage[],
    get navigationPages(): NotesPage[] { return this.allPages; },
    linkResolutionPages: [] as NotesPage[],
    folders: [] as NotesFolder[],
    sidebarPageIdsWithChildren: [] as string[],
    navigationDatabases: [] as NotesNavigationDatabase[],
    favoriteFolderIds: [] as string[],
    favoritePageIds: [] as string[],
    sidebarOrderForProject: vi.fn((_projectId: string | null): SidebarSortOrder => "name-asc"),
    sidebarOrderOverride: vi.fn((_projectId: string | null): SidebarSortOrder | null => null),
    setProjectSidebarOrder: vi.fn(),
    customOrderForProject: vi.fn((_projectId: string | null): readonly string[] => []),
    setCustomSiblingOrder: vi.fn(),
    selectedDatabaseBlockId: null as string | null,
    selectedDatabaseBlock: null as NotesChildDatabaseBlock | null,
    closeDatabase: vi.fn(),
    openDatabase: vi.fn(async () => true),
    loadNavigationChildren: vi.fn(async () => undefined),
    selectPage: vi.fn(async (_pageId: string) => undefined),
    pageTitleDraftForPage: vi.fn((_pageId: string) => null),
    createPage: vi.fn(async () => undefined),
  },
}));

const databaseViews = vi.hoisted(() => vi.fn<() => Promise<NotesDatabaseView[]>>());
vi.mock("$lib/api/notes", () => ({ listNotesDatabaseViews: databaseViews }));

vi.mock("$lib/stores/notes.svelte", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const selection = new SvelteMap<string, NotesChildDatabaseBlock | null>([["database", null]]);
  Object.defineProperty(notesState.store, "selectedDatabaseBlock", {
    get: () => selection.get("database") ?? null,
    set: (block: NotesChildDatabaseBlock | null) => selection.set("database", block),
  });
  return { useNotesWorkspace: () => notesState.store };
});

vi.mock("$lib/stores/viewport.svelte", () => ({
  getViewport: () => ({ width: 1200, height: 800 }),
}));

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    customEmojis: [],
    visibleGroups: () => [group],
    projectsForGroup: () => [project],
    projectsForGroupIncludingInactive: () => [project],
    isProjectStarred: () => false,
    projectById: (id: string | null) => id === project.id ? project : undefined,
    groupById: (id: string | null) => id === group.id ? group : undefined,
    views: projectViews,
    contentViewTypes: ["notes", "chat"],
    activeViewId: null,
    viewsForProject: (projectId: string) => projectViews.filter((entry) => entry.projectId === projectId),
    isViewStarred: () => false,
    selectView: vi.fn(),
    selectProject: vi.fn(async () => undefined),
    addView: vi.fn(),
  });
  return { getProjects, useProjects: getProjects, getProjectsStore: getProjects };
});

const group = {
  id: "group-1",
  name: "Routine",
  orderKey: "a0",
  collapsed: false,
  createdAt: "2026-07-26T12:00:00.000Z",
  updatedAt: "2026-07-26T12:00:00.000Z",
};

const project = {
  id: "project-1",
  groupId: group.id,
  name: "Learning",
  orderKey: "a0",
  status: "active" as const,
  defaultEventName: null,
  defaultEventTimeMode: "timed" as const,
  defaultEventDurationMinutes: null,
  defaultPomodoroMode: "preset" as const,
  defaultIdleSettingsSource: "global" as const,
  defaultIdlePauseEnabled: true,
  defaultIdleThresholdMinutes: 5 as const,
  createdAt: "2026-07-26T12:00:00.000Z",
  updatedAt: "2026-07-26T12:00:00.000Z",
};

const projectViews = [
  { id: "view-list", projectId: project.id, viewType: "list" as const, orderKey: "a", name: "Study plan", createdAt: "", updatedAt: "" },
  { id: "view-notes", projectId: project.id, viewType: "notes" as const, orderKey: "b", name: "Notebook", createdAt: "", updatedAt: "" },
];

const folder: NotesFolder = {
  object: "folder",
  id: "folder-1",
  project_id: project.id,
  parent_folder_id: null,
  name: "Lessons",
  created_time: "2026-07-26T12:00:00.000Z",
  last_edited_time: "2026-07-26T12:00:00.000Z",
};

const page: NotesPage = {
  object: "page",
  id: "page-1",
  created_time: "2026-07-26T12:00:00.000Z",
  last_edited_time: "2026-07-26T12:00:00.000Z",
  parent: { type: "workspace", workspace: true },
  folder_id: folder.id,
  in_trash: false,
  archived: false,
  icon: null,
  cover: null,
  project_id: project.id,
  properties: {},
  url: null,
  public_url: null,
  source_provider: null,
  source_object_id: null,
  source_workspace_id: null,
  source_last_edited_time: null,
};

/** The written label of a breadcrumb button, without the initials its avatar draws. */
function buttonLabel(button: HTMLElement): string {
  const copy = button.cloneNode(true) as HTMLElement;
  for (const avatar of copy.querySelectorAll(".picture-avatar")) avatar.remove();
  return copy.textContent?.trim() ?? "";
}

describe("NotesWorkspaceHeader", () => {
  const mounted: { target: HTMLDivElement; component: ReturnType<typeof mount> }[] = [];

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
  });

  afterEach(async () => {
    while (mounted.length > 0) {
      const entry = mounted.pop();
      if (!entry) continue;
      await unmount(entry.component);
      entry.target.remove();
    }
    notesState.store.allPages = [];
    notesState.store.linkResolutionPages = [];
    notesState.store.folders = [];
    notesState.store.selectedDatabaseBlockId = null;
    notesState.store.selectedDatabaseBlock = null;
    notesState.store.navigationDatabases = [];
    const { notesDatabaseSession } = await import("$lib/notes/database/session.svelte");
    notesDatabaseSession.clear();
    vi.clearAllMocks();
    vi.unstubAllGlobals();
  });

  /** Renders the phone top bar's leading slot, where the header places its context switcher. */
  function mountTopBarLeading(): HTMLDivElement {
    flushSync();
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(MobileTopBarLeading, {
      target,
      props: { tab: createWorkspaceTab("tab-1", kindLocation("notes")), project: null },
    });
    mounted.push({ target, component });
    flushSync();
    return target;
  }

  function setup(
    selectedPage: NotesPage | null = page,
    pages: NotesPage[] = selectedPage ? [selectedPage] : [],
    mobileLayout = false,
    onShowHome = vi.fn(),
    onOpenExplorer: (() => void) | undefined = mobileLayout ? vi.fn() : undefined,
    projectViewSwitcher: Snippet | undefined = undefined,
  ): HTMLDivElement {
    notesState.store.allPages = pages;
    notesState.store.folders = [folder];
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(NotesWorkspaceHeader, {
      target,
      props: {
        mobileLayout,
        selectedProject: project,
        selectedGroup: group,
        selectedProjectId: project.id,
        selectedPage,
        creationFolderId: folder.id,
        showInactiveProjects: false,
        onShowInactiveProjectsChange: vi.fn(),
        onProjectSelected: vi.fn(),
        onShowHome,
        onOpenExplorer,
        projectViewSwitcher,
        projectSettingsOpen: false,
        onToggleProjectSettings: vi.fn(),
      },
    });
    mounted.push({ target, component });
    return target;
  }

  it("places one navigator chevron after the final visible breadcrumb segment", () => {
    const projectHome = setup(null, []);
    expect(projectHome.querySelectorAll("[data-notes-context-chevron]")).toHaveLength(1);
    expect(projectHome.querySelector("[data-notes-context-chevron]")?.closest("button")?.textContent).toContain("Learning");

    const selected = setup();
    expect(selected.querySelectorAll("[data-notes-context-chevron]")).toHaveLength(1);
    expect(selected.querySelector("[data-notes-context-chevron]")?.closest("button")?.textContent).toContain("Untitled");
  });

  it("shows group, project, main note, and sub-note in order", () => {
    const parent = createProvisionalNotesPage({
      id: "main", title: "Main note", first_block_id: "main-body", folder_id: null,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    }).page;
    const child = createProvisionalNotesPage({
      id: "child", title: "Sub-note", first_block_id: "child-body", folder_id: null,
      parent: { type: "page_id", page_id: parent.id }, project_id: parent.project_id,
    }).page;
    const header = setup(child, [parent, child]);
    const labels = Array.from(header.querySelectorAll("button")).map(buttonLabel);
    expect(labels.filter((label) => ["Routine", "Learning", "Main note", "Sub-note"].includes(label)))
      .toEqual(["Routine", "Learning", "Main note", "Sub-note"]);
  });

  it("shows the entire database owner path", () => {
    const loaded = createProvisionalNotesPage({
      id: "owner", title: "Reading", first_block_id: "database", folder_id: folder.id,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    });
    const database = applyBlockUpdate(loaded.blocks.results[0], {
      type: "child_database", child_database: { title: "Book list", database_id: "database" },
    });
    if (database.type !== "child_database") throw new Error("Expected a database fixture");
    notesState.store.selectedDatabaseBlockId = database.id;
    notesState.store.selectedDatabaseBlock = database;
    const header = setup(loaded.page, [loaded.page]);
    const text = header.textContent ?? "";
    const labels = ["Routine", "Learning", "Lessons", "Reading", "Book list"];
    const indices = labels.map((label) => text.indexOf(label));
    expect(indices.every((index) => index >= 0)).toBe(true);
    expect(indices).toEqual([...indices].sort((first, second) => first - second));
    expect(header.querySelector("[aria-current='page']")?.textContent?.trim()).toBe("Book list");
    header.querySelector<HTMLButtonElement>('button[aria-label="Reading"]')!.click();
    expect(notesState.store.closeDatabase).toHaveBeenCalledOnce();
    expect(notesState.store.selectPage).not.toHaveBeenCalled();
  });

  it("shows only the project in the mobile switcher and keeps the note path out of the header", () => {
    const parent = createProvisionalNotesPage({
      id: "main", title: "Main note", first_block_id: "main-body", folder_id: null,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    }).page;
    const child = createProvisionalNotesPage({
      id: "child", title: "Sub-note", first_block_id: "child-body", folder_id: null,
      parent: { type: "page_id", page_id: parent.id }, project_id: parent.project_id,
    }).page;
    const header = setup(child, [parent, child], true);
    const switchers = mountTopBarLeading().querySelectorAll<HTMLButtonElement>("[data-mobile-context-switcher]");
    expect(switchers).toHaveLength(1);
    expect(switchers[0].getAttribute("aria-label")).toContain("Learning");
    expect(header.textContent).not.toContain("Routine");
    expect(header.textContent).not.toContain("Main note");

    switchers[0].click();
    flushSync();
    expect(switchers[0].getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelector("[data-project-sidebar]")).not.toBeNull();
  });

  it("opens the explorer panel from a mobile note and collapses the empty action row at project home", () => {
    const onShowHome = vi.fn();
    const onOpenExplorer = vi.fn();
    const header = setup(page, [page], true, onShowHome, onOpenExplorer);
    expect(header.querySelector('[data-notes-mobile-action-row="visible"]')).not.toBeNull();
    expect(header.querySelector("[data-notes-mobile-back]")).toBeNull();
    header.querySelector<HTMLButtonElement>("[data-notes-mobile-sidebar-button]")!.click();
    expect(onOpenExplorer).toHaveBeenCalledOnce();
    expect(onShowHome).not.toHaveBeenCalled();

    const projectHome = setup(null, [], true);
    expect(projectHome.querySelector('[data-notes-mobile-action-row="collapsed"]')).not.toBeNull();
    expect(projectHome.querySelector("[data-notes-mobile-sidebar-button]")).toBeNull();
    expect(projectHome.querySelector("[data-notes-mobile-back]")).toBeNull();
    expect(projectHome.querySelector('button[aria-label="New note"]')).toBeNull();
  });

  it("keeps the mobile action row at project home inside a project, for the project view switcher", () => {
    const switcher = createRawSnippet(() => ({ render: () => "<button data-test-view-switcher>Views</button>" }));
    const projectHome = setup(null, [], true, vi.fn(), vi.fn(), switcher);
    expect(projectHome.querySelector('[data-notes-mobile-action-row="visible"]')).not.toBeNull();
    expect(projectHome.querySelector("[data-test-view-switcher]")).not.toBeNull();
    expect(projectHome.querySelector("[data-notes-mobile-sidebar-button]")).toBeNull();

    const note = setup(page, [page], true, vi.fn(), vi.fn(), switcher);
    expect(note.querySelector("[data-notes-mobile-sidebar-button]")).not.toBeNull();
    expect(note.querySelector("[data-test-view-switcher]")).not.toBeNull();
  });

  it("returns from a mobile database to its owner note without calling project home", () => {
    const loaded = createProvisionalNotesPage({
      id: "owner", title: "Reading", first_block_id: "database", folder_id: folder.id,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    });
    const database = applyBlockUpdate(loaded.blocks.results[0], {
      type: "child_database", child_database: { title: "Book list", database_id: "database" },
    });
    if (database.type !== "child_database") throw new Error("Expected a database fixture");
    notesState.store.selectedDatabaseBlockId = database.id;
    notesState.store.selectedDatabaseBlock = database;
    const onShowHome = vi.fn();
    const header = setup(loaded.page, [loaded.page], true, onShowHome);
    expect(header.querySelector("[aria-current='page']")?.textContent?.trim()).toBe("Book list");
    header.querySelector<HTMLButtonElement>("[data-notes-mobile-back]")!.click();
    expect(notesState.store.closeDatabase).toHaveBeenCalledOnce();
    expect(onShowHome).not.toHaveBeenCalled();
  });

  it("updates the existing breadcrumb from an acknowledged database rename", () => {
    const loaded = createProvisionalNotesPage({
      id: "owner", title: "Reading", first_block_id: "database", folder_id: folder.id,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    });
    const database = applyBlockUpdate(loaded.blocks.results[0], {
      type: "child_database", child_database: { title: "Book list", database_id: "database" },
    });
    if (database.type !== "child_database") throw new Error("Expected a database fixture");
    notesState.store.selectedDatabaseBlockId = database.id;
    notesState.store.selectedDatabaseBlock = database;
    const header = setup(loaded.page, [loaded.page]);
    const renamed = { ...database, child_database: { ...database.child_database, title: "Reading queue" } };
    flushSync(() => { notesState.store.selectedDatabaseBlock = renamed; });
    expect(header.querySelector("[data-notes-database-breadcrumb]")?.textContent?.trim()).toBe("Reading queue");
  });

  it("branches a note into its databases and preselects a view from the nested hover panels", async () => {
    const owner = createProvisionalNotesPage({
      id: page.id, title: "Reading", first_block_id: "body", folder_id: folder.id,
      parent: page.parent, project_id: page.project_id,
    }).page;
    const database: NotesNavigationDatabase = { id: "database", page_id: owner.id, title: "Book list", data_source_id: "source" };
    notesState.store.navigationDatabases = [database];
    databaseViews.mockResolvedValue([{
      object: "view", id: "board", parent: { type: "database_id", database_id: database.id }, data_source_id: database.data_source_id,
      name: "By category", type: "board", filter: {}, sorts: [], configuration: null, url: null,
      created_time: "2026-09-30T00:00:00Z", last_edited_time: "2026-09-30T00:00:00Z",
      source_provider: null, source_object_id: null, source_workspace_id: null, source_last_edited_time: null,
    }]);
    const header = setup(owner);
    await tick();
    header.querySelector<HTMLButtonElement>('button[aria-label="Reading"]')!.dispatchEvent(new Event("pointerenter"));
    await vi.waitFor(() => expect(header.querySelector('[role="dialog"] button[aria-label="Reading"]')).not.toBeNull());
    expect(header.querySelectorAll('[role="dialog"] input')).toHaveLength(1);
    const noteRows = header.querySelectorAll<HTMLButtonElement>('button[aria-label="Reading"]');
    noteRows[noteRows.length - 1].dispatchEvent(new Event("pointerenter"));
    await vi.waitFor(() => expect(header.querySelector('button[aria-label="Book list"]')).not.toBeNull());
    expect(header.querySelectorAll('[role="dialog"] input')).toHaveLength(1);
    header.querySelector<HTMLButtonElement>('button[aria-label="Book list"]')!.dispatchEvent(new Event("pointerenter"));
    await vi.waitFor(() => expect(header.querySelector('button[aria-label="By category"]')).not.toBeNull());
    expect(header.querySelectorAll('[role="dialog"] input')).toHaveLength(1);
    expect(header.querySelectorAll('.project-picker-panel.fixed input')).toHaveLength(0);
    header.querySelector<HTMLButtonElement>('button[aria-label="By category"]')!.click();
    await vi.waitFor(() => expect(notesState.store.openDatabase).toHaveBeenCalledWith(
      { pageId: owner.id, blockId: database.id }, { followSource: false, viewId: "board" },
    ));
    expect(header.querySelector("[data-notes-database-breadcrumb]")).toBeNull();
    await vi.waitFor(() => expect(header.querySelector("[role='dialog']")).toBeNull());
  });

  it("cascades from the project panel, which has no search, into the project's views", async () => {
    const owner = createProvisionalNotesPage({
      id: page.id, title: "Reading", first_block_id: "body", folder_id: null,
      parent: page.parent, project_id: page.project_id,
    }).page;
    const header = setup(owner);
    await tick();
    const projectTrigger = Array.from(header.querySelectorAll<HTMLButtonElement>("button"))
      .find((button) => buttonLabel(button) === "Learning");
    expect(projectTrigger).toBeDefined();
    projectTrigger!.dispatchEvent(new Event("pointerenter"));
    await vi.waitFor(() => expect(header.querySelector('[role="dialog"]')).not.toBeNull());
    const projectRow = Array.from(header.querySelectorAll<HTMLButtonElement>('[role="dialog"] button'))
      .find((button) => buttonLabel(button) === "Learning");
    expect(projectRow).toBeDefined();
    projectRow!.focus();
    await vi.waitFor(() => expect(document.querySelector('[data-project-navigator-views="project-1"]')).not.toBeNull());
    const viewsPanel = document.querySelector('[data-project-navigator-views="project-1"]');
    expect(viewsPanel?.textContent).toContain("Study plan");
    expect(viewsPanel?.querySelector('[data-project-view-id="view-notes"]')?.getAttribute("aria-haspopup")).toBe("dialog");
    expect(header.querySelectorAll('[role="dialog"] input')).toHaveLength(0);
  });

  it("opens saved views when hovering the database breadcrumb and has no creation button", async () => {
    const loaded = createProvisionalNotesPage({
      id: "owner", title: "Reading", first_block_id: "database", folder_id: folder.id,
      parent: { type: "workspace", workspace: true }, project_id: project.id,
    });
    const database = applyBlockUpdate(loaded.blocks.results[0], {
      type: "child_database", child_database: { title: "Book list", database_id: "database", data_source_id: "source" },
    });
    if (database.type !== "child_database") throw new Error("Expected a database fixture");
    notesState.store.selectedDatabaseBlockId = database.id;
    notesState.store.selectedDatabaseBlock = database;
    notesState.store.navigationDatabases = [{ id: database.id, page_id: loaded.page.id, title: "Book list", data_source_id: "source" }];
    databaseViews.mockResolvedValue([{
      object: "view", id: "list", parent: { type: "database_id", database_id: database.id }, data_source_id: "source",
      name: "Reading queue", type: "list", filter: {}, sorts: [], configuration: null, url: null,
      created_time: "2026-09-30T00:00:00Z", last_edited_time: "2026-09-30T00:00:00Z",
      source_provider: null, source_object_id: null, source_workspace_id: null, source_last_edited_time: null,
    }]);
    const header = setup(loaded.page, [loaded.page]);
    await tick();
    header.querySelector<HTMLButtonElement>("[data-notes-database-breadcrumb]")!.dispatchEvent(new Event("pointerenter"));
    await vi.waitFor(() => expect(databaseViews).toHaveBeenCalledWith("database"));
    await vi.waitFor(() => expect(header.querySelector('button[aria-label="Reading queue"]')).not.toBeNull());
    expect(header.querySelectorAll('[role="dialog"] input')).toHaveLength(1);
    expect(header.querySelectorAll("[data-notes-context-chevron]")).toHaveLength(1);
    expect(header.querySelector('[data-workspace-breadcrumb-terminal-icon="plus"]')).toBeNull();
    expect(header.querySelector('button[aria-keyshortcuts="Control+N Meta+N"]')).toBeNull();
    expect(header.querySelector('button[aria-label="New folder"]')).toBeNull();
    expect(header.querySelector("[data-notes-database-breadcrumb]")?.getAttribute("aria-expanded")).toBe("true");
    header.querySelector<HTMLButtonElement>('button[aria-label="Reading queue"]')!.click();
    await vi.waitFor(() => expect(notesState.store.openDatabase).toHaveBeenCalledWith(
      { pageId: loaded.page.id, blockId: database.id }, { followSource: false, viewId: "list" },
    ));
    await vi.waitFor(() => expect(header.querySelector("[role='dialog']")).toBeNull());
    expect(header.querySelector("[data-notes-database-breadcrumb]")?.textContent?.trim()).toBe("Book list");
    expect(header.querySelector("[data-notes-workspace-header]")?.textContent).not.toContain("Reading queue");
  });
});
