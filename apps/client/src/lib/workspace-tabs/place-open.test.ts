import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import type { ProjectContentViewType } from "$lib/projects/types";
import { resolvePlaceOpen, type PlaceOpenContext } from "./place-open";

const ALL_KINDS: readonly View[] = ["calendar", "projects", "notes", "chat"];

function context(
  views: Partial<Record<ProjectContentViewType, string>>,
  options: { canAdd?: boolean; kinds?: readonly View[] } = {},
): PlaceOpenContext {
  return {
    contentViewId: (projectId, viewType) => (projectId === "p" ? views[viewType] ?? null : null),
    canAddContentView: () => options.canAdd ?? false,
    kinds: options.kinds ?? ALL_KINDS,
  };
}

const page = { type: "notes-page", id: "n" } as const;

describe("resolving where a place opens", () => {
  it("opens a project's page inside the project's Notes view", () => {
    expect(resolvePlaceOpen("notes", "p", page, context({ notes: "v" }))).toEqual({
      type: "open",
      location: { kind: "projects", projectId: "p", item: { type: "project-view", id: "v", place: page } },
    });
  });

  it("asks to add a missing view, keeping the place on its own as the fallback", () => {
    expect(resolvePlaceOpen("notes", "p", page, context({}, { canAdd: true }))).toEqual({
      type: "add-view",
      projectId: "p",
      viewType: "notes",
      place: page,
      fallback: { kind: "notes", projectId: "p", item: page },
    });
    expect(resolvePlaceOpen("notes", "p", page, context({}, { canAdd: true, kinds: ["projects"] })))
      .toMatchObject({ type: "add-view", fallback: null });
  });

  it("opens the place on its own when the view is missing and may not be added", () => {
    expect(resolvePlaceOpen("notes", "p", page, context({}))).toEqual({
      type: "open",
      location: { kind: "notes", projectId: "p", item: page },
    });
    expect(resolvePlaceOpen("notes", "p", page, context({}, { kinds: ["projects"] }))).toBeNull();
  });

  it("opens a page without a project in Notes", () => {
    expect(resolvePlaceOpen("notes", null, page, context({ notes: "v" }))).toEqual({
      type: "open",
      location: { kind: "notes", projectId: null, item: page },
    });
  });

  it("opens a project's Notes or Chat home as its view without a place", () => {
    expect(resolvePlaceOpen("chat", "p", null, context({ chat: "c" }))).toEqual({
      type: "open",
      location: { kind: "projects", projectId: "p", item: { type: "project-view", id: "c" } },
    });
  });
});
