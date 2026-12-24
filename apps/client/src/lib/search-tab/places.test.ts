import { describe, expect, it } from "vitest";
import { sameSearchClientPlaces, searchClientPlaces, type SearchPlaceSources } from "./places";

function sources(overrides: Partial<SearchPlaceSources> = {}): SearchPlaceSources {
  return {
    apps: [{ id: "calendar", title: "Calendar" }],
    groups: [{ id: "g1", name: "Work" }],
    projects: [
      { id: "p1", name: "Launch", groupId: "g1", status: "active" },
      { id: "p2", name: "Old", groupId: "gone", status: "archived" },
    ],
    views: [
      { id: "v1", projectId: "p1", viewType: "list", title: "List" },
      { id: "v2", projectId: "p1", viewType: "chat", title: "Team" },
      { id: "v3", projectId: "p1", viewType: "notes", title: "Notes" },
      { id: "v4", projectId: "missing", viewType: "list", title: "Stray" },
    ],
    channels: [
      { id: "c1", projectId: "p1", name: "planning" },
      { id: "c2", projectId: "p2", name: "archive" },
      { id: "c3", projectId: "missing", name: "stray" },
    ],
    ...overrides,
  };
}

describe("search tab places", () => {
  it("lists app areas, groups, projects, views, and channels with the places that hold them", () => {
    expect(searchClientPlaces(sources())).toEqual([
      { kind: "app", id: "calendar", title: "Calendar", parent: null, hosts: null, dimmed: false },
      { kind: "group", id: "g1", title: "Work", parent: null, hosts: null, dimmed: false },
      { kind: "project", id: "p1", title: "Launch", parent: "group:g1", hosts: null, dimmed: false },
      { kind: "project", id: "p2", title: "Old", parent: null, hosts: null, dimmed: true },
      { kind: "view", id: "v1", title: "List", parent: "project:p1", hosts: null, dimmed: false },
      { kind: "view", id: "v2", title: "Team", parent: "project:p1", hosts: "chat", dimmed: false },
      { kind: "view", id: "v3", title: "Notes", parent: "project:p1", hosts: "notes", dimmed: false },
      { kind: "channel", id: "c1", title: "#planning", parent: "view:v2", hosts: null, dimmed: false },
      { kind: "channel", id: "c2", title: "#archive", parent: "project:p2", hosts: null, dimmed: false },
    ]);
  });

  it("tells changed place lists from unchanged ones", () => {
    const first = searchClientPlaces(sources());
    expect(sameSearchClientPlaces(first, searchClientPlaces(sources()))).toBe(true);
    const renamed = searchClientPlaces(sources({ groups: [{ id: "g1", name: "Job" }] }));
    expect(sameSearchClientPlaces(first, renamed)).toBe(false);
    expect(sameSearchClientPlaces(first, first.slice(1))).toBe(false);
  });
});
