import { describe, expect, it } from "vitest";
import { sameSearchClientPlaces, searchClientPlaces, type SearchPlaceSources } from "./places";

function sources(overrides: Partial<SearchPlaceSources> = {}): SearchPlaceSources {
  return {
    kinds: ["calendar", "notes"],
    kindTitle: (kind) => (kind === "calendar" ? "Calendar" : "Notes"),
    groups: [{ id: "g1", name: "Work" }],
    projects: [
      { id: "p1", name: "Launch", groupId: "g1", status: "active" },
      { id: "p2", name: "Old", groupId: "gone", status: "archived" },
    ],
    channels: [
      { id: "c1", projectId: "p1", name: "planning" },
      { id: "c2", projectId: "missing", name: "stray" },
    ],
    ...overrides,
  };
}

describe("search tab places", () => {
  it("lists kinds, groups, projects, and channels with the places that hold them", () => {
    expect(searchClientPlaces(sources())).toEqual([
      { kind: "kind", id: "calendar", title: "Calendar", parent: null, dimmed: false },
      { kind: "kind", id: "notes", title: "Notes", parent: null, dimmed: false },
      { kind: "group", id: "g1", title: "Work", parent: null, dimmed: false },
      { kind: "project", id: "p1", title: "Launch", parent: "group:g1", dimmed: false },
      { kind: "project", id: "p2", title: "Old", parent: null, dimmed: true },
      { kind: "channel", id: "c1", title: "planning", parent: "project:p1", dimmed: false },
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
