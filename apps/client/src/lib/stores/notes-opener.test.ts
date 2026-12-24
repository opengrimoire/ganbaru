import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import type { PlaceOpenContext } from "$lib/workspace-tabs/place-open";

const PAGE_ID = "11111111-1111-4111-8111-111111111111";
const BLOCK_ID = "22222222-2222-4222-8222-222222222222";

const app = vi.hoisted(() => ({
  activeTabId: "tab",
  scope: "primary",
  notesViewId: null as string | null,
  pageProjectId: vi.fn<(pageId: string) => Promise<string | null>>(),
  navigate: vi.fn<(location: WorkspaceTabLocation) => void>(),
  openNotesLink: vi.fn(async () => true),
  workspaceScopes: [] as string[],
}));

vi.mock("$lib/api/notes/workspace", () => ({ loadNotesPageProjectId: app.pageProjectId }));
vi.mock("./projects.svelte", () => ({ getProjects: () => ({ ensureLoaded: async () => undefined }) }));
vi.mock("./workspace-tabs.svelte", () => ({
  getWorkspaceTabs: () => ({
    get activeTabId() { return app.activeTabId; },
    navigate: app.navigate,
    whenRestored: async () => undefined,
    paneScope: () => app.scope,
  }),
}));
vi.mock("./place-opener", () => ({
  placeOpenContext: (): PlaceOpenContext => ({
    contentViewId: () => app.notesViewId,
    canAddContentView: () => false,
    kinds: ["notes"],
  }),
  runPlaceOpen: async (open: { location: WorkspaceTabLocation }, land: (location: WorkspaceTabLocation) => void) => {
    land(open.location);
    return true;
  },
}));
vi.mock("./notes.svelte", () => ({
  getNotesWorkspace: (scope: string) => {
    app.workspaceScopes.push(scope);
    return { openNotesLink: app.openNotesLink };
  },
}));

import { followNotesLinkHash, openNotesTarget } from "./notes-opener";

beforeEach(() => {
  app.activeTabId = "tab";
  app.scope = "primary";
  app.notesViewId = null;
  app.pageProjectId.mockReset().mockResolvedValue(null);
  app.workspaceScopes.length = 0;
});

afterEach(() => {
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

describe("opening a linked note", () => {
  it("opens a project's note inside that project's Notes view, then goes to the linked block in that pane", async () => {
    app.pageProjectId.mockResolvedValue("project");
    app.notesViewId = "notes-view";
    app.scope = "secondary";
    const target = { pageId: PAGE_ID, blockId: BLOCK_ID };
    expect(await openNotesTarget(target)).toBe(true);
    expect(app.navigate).toHaveBeenCalledExactlyOnceWith({
      kind: "projects",
      projectId: "project",
      item: { type: "project-view", id: "notes-view", place: { type: "notes-page", id: PAGE_ID } },
    });
    expect(app.workspaceScopes).toEqual(["secondary"]);
    expect(app.openNotesLink).toHaveBeenCalledExactlyOnceWith(target);
  });

  it("opens a note without a project in Notes on its own", async () => {
    expect(await openNotesTarget({ pageId: PAGE_ID })).toBe(true);
    expect(app.navigate).toHaveBeenCalledExactlyOnceWith({
      kind: "notes",
      projectId: null,
      item: { type: "notes-page", id: PAGE_ID },
    });
  });

  it("leaves the tab the user moved to alone", async () => {
    app.pageProjectId.mockImplementation(async () => {
      app.activeTabId = "other-tab";
      return null;
    });
    expect(await openNotesTarget({ pageId: PAGE_ID })).toBe(false);
    expect(app.navigate).not.toHaveBeenCalled();
  });
});

describe("following the window's address", () => {
  function stubAddress(hash: string) {
    const replaceState = vi.fn();
    vi.stubGlobal("window", {
      location: { hash, href: `http://localhost/${hash}` },
      history: { state: null, replaceState },
    });
    return replaceState;
  }

  it("opens the note it names once and clears it", async () => {
    const replaceState = stubAddress(`#notes?page=${PAGE_ID}`);
    expect(followNotesLinkHash()).toBe(true);
    expect(String(replaceState.mock.calls[0]?.[2])).toBe("http://localhost/");
    await vi.waitFor(() => expect(app.openNotesLink).toHaveBeenCalledExactlyOnceWith({ pageId: PAGE_ID }));
  });

  it("leaves an address that names no note as it is", () => {
    const replaceState = stubAddress("#other");
    expect(followNotesLinkHash()).toBe(false);
    expect(replaceState).not.toHaveBeenCalled();
    expect(app.pageProjectId).not.toHaveBeenCalled();
  });
});
