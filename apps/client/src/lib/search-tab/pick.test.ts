import { describe, expect, it } from "vitest";
import type { SearchResult } from "$lib/api/navigation-search";
import { resolveSearchPick, type SearchPickContext } from "./pick";

function result(overrides: Partial<SearchResult> & Pick<SearchResult, "kind" | "id">): SearchResult {
  return {
    key: `${overrides.kind}:${overrides.id}`,
    title: "Title",
    path: [],
    projectId: null,
    highlights: [],
    dimmed: false,
    hasChildren: false,
    ...overrides,
  };
}

function context(options: { hosted?: Record<string, string>; canAdd?: boolean; kinds?: SearchPickContext["kinds"] } = {}) {
  const added: string[] = [];
  const value: SearchPickContext = {
    hostedViewId: (projectId, viewType) => options.hosted?.[`${projectId}:${viewType}`] ?? null,
    canAddHostedView: (projectId, viewType) => {
      added.push(`${projectId}:${viewType}`);
      return options.canAdd ?? false;
    },
    kinds: options.kinds ?? ["calendar", "projects", "notes", "chat"],
  };
  return { value, added };
}

describe("search picks", () => {
  it("opens a page inside its project's Notes view", () => {
    const { value } = context({ hosted: { "p1:notes": "notes-view" } });
    expect(resolveSearchPick(result({ kind: "page", id: "n1", projectId: "p1" }), value)).toEqual({
      type: "open",
      level: "item",
      location: {
        kind: "projects",
        projectId: "p1",
        item: { type: "project-view", id: "notes-view", place: { type: "notes-page", id: "n1" } },
      },
    });
  });

  it("opens a channel inside its project's Chat view", () => {
    const { value } = context({ hosted: { "p1:chat": "chat-view" } });
    expect(resolveSearchPick(result({ kind: "channel", id: "c1", projectId: "p1" }), value)).toMatchObject({
      type: "open",
      location: { item: { type: "project-view", id: "chat-view", place: { type: "chat-channel", id: "c1" } } },
    });
  });

  it("adds the missing view when the person may, keeping the place on its own as the fallback", () => {
    const { value } = context({ canAdd: true });
    expect(resolveSearchPick(result({ kind: "page", id: "n1", projectId: "p1" }), value)).toEqual({
      type: "add-view",
      projectId: "p1",
      viewType: "notes",
      place: { type: "notes-page", id: "n1" },
      fallback: { kind: "notes", projectId: "p1", item: { type: "notes-page", id: "n1" } },
    });
  });

  it("opens the place on its own when the view is missing and cannot be added", () => {
    const { value } = context();
    expect(resolveSearchPick(result({ kind: "channel", id: "c1", projectId: "p1" }), value)).toEqual({
      type: "open",
      level: "item",
      location: { kind: "chat", projectId: "p1", item: { type: "chat-channel", id: "c1" } },
    });
  });

  it("opens a page without a project in Notes without asking about views", () => {
    const { value, added } = context({ canAdd: true });
    expect(resolveSearchPick(result({ kind: "page", id: "loose" }), value)).toEqual({
      type: "open",
      level: "item",
      location: { kind: "notes", projectId: null, item: { type: "notes-page", id: "loose" } },
    });
    expect(added).toEqual([]);
  });

  it("finds nothing to open for a place this window cannot show", () => {
    const { value } = context({ kinds: ["calendar", "projects"] });
    expect(resolveSearchPick(result({ kind: "page", id: "loose" }), value)).toBeNull();
    expect(resolveSearchPick(result({ kind: "channel", id: "c1", projectId: "p1" }), value)).toBeNull();
    expect(resolveSearchPick(result({ kind: "kind", id: "chat" }), value)).toBeNull();
    const adding = context({ canAdd: true, kinds: ["calendar", "projects"] }).value;
    expect(resolveSearchPick(result({ kind: "page", id: "n1", projectId: "p1" }), adding))
      .toMatchObject({ type: "add-view", fallback: null });
  });

  it("opens kinds and projects, and searches inside groups and folders", () => {
    const { value } = context();
    expect(resolveSearchPick(result({ kind: "kind", id: "calendar" }), value)).toEqual({ type: "kind", kind: "calendar" });
    expect(resolveSearchPick(result({ kind: "kind", id: "diary" }), value)).toBeNull();
    expect(resolveSearchPick(result({ kind: "project", id: "p1" }), value)).toEqual({
      type: "open",
      level: "project",
      location: { kind: "projects", projectId: "p1", item: null },
    });
    expect(resolveSearchPick(result({ kind: "group", id: "g1" }), value)).toEqual({ type: "scope", key: "group:g1" });
    expect(resolveSearchPick(result({ kind: "folder", id: "f1" }), value)).toEqual({ type: "scope", key: "folder:f1" });
  });
});
