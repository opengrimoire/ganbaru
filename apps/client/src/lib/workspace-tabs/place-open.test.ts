import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import type { ProjectHostedViewType } from "$lib/projects/types";
import type { WorkspaceTabLocation } from "./model";
import { resolveLocationOpen, resolvePlaceOpen, type PlaceOpenContext } from "./place-open";

const ALL_KINDS: readonly View[] = ["calendar", "projects", "notes", "chat"];

function context(
  views: Partial<Record<ProjectHostedViewType, string>>,
  options: { canAdd?: boolean; kinds?: readonly View[] } = {},
): PlaceOpenContext {
  return {
    hostedViewId: (projectId, viewType) => (projectId === "p" ? views[viewType] ?? null : null),
    canAddHostedView: () => options.canAdd ?? false,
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

describe("resolving where a location opens", () => {
  it("moves a project's page, channel, and reply thread into the project's views", () => {
    const at = (location: WorkspaceTabLocation) => resolveLocationOpen(location, context({ notes: "v", chat: "c" }));
    expect(at({ kind: "notes", projectId: "p", item: page })).toMatchObject({
      location: { kind: "projects", item: { id: "v", place: page } },
    });
    expect(at({ kind: "chat", projectId: "p", item: { type: "chat-channel", id: "h" } })).toMatchObject({
      location: { kind: "projects", item: { id: "c", place: { type: "chat-channel", id: "h" } } },
    });
    expect(at({ kind: "chat", projectId: "p", item: { type: "chat-reply-thread", id: "r", channelId: "h" } }))
      .toMatchObject({ location: { item: { id: "c", place: { type: "chat-reply-thread", id: "r", channelId: "h" } } } });
  });

  it("keeps locations a project view cannot host as they are", () => {
    const folder: WorkspaceTabLocation = { kind: "notes", projectId: "p", item: { type: "notes-folder", id: "f" } };
    const calendar: WorkspaceTabLocation = { kind: "calendar", projectId: null, item: null };
    const loose: WorkspaceTabLocation = { kind: "notes", projectId: null, item: page };
    for (const location of [folder, calendar, loose]) {
      expect(resolveLocationOpen(location, context({ notes: "v" }))).toEqual({ type: "open", location });
    }
  });
});
