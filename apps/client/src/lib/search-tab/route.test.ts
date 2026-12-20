import { describe, expect, it } from "vitest";
import type { SearchResult, SearchRouteSegment } from "$lib/api/navigation-search";
import { searchRouteLabel, searchRouteSegments } from "./route";

function place(kind: SearchRouteSegment["kind"], title: string, highlights: SearchRouteSegment["highlights"] = []): SearchRouteSegment {
  return { key: `${kind}:${title}`, kind, title, highlights };
}

function note(route: SearchRouteSegment[]): Pick<SearchResult, "title" | "route"> {
  return { title: "Interview plan", route };
}

describe("search result routes", () => {
  it("runs from the group to the result itself, with even separators", () => {
    const result = note([place("group", "Work"), place("project", "Launch"), place("view", "Notes"), place("folder", "Research")]);
    expect(searchRouteLabel(result)).toBe("Work / Launch / Notes / Research / Interview plan");
  });

  it("marks what the search matched in the places that hold the result", () => {
    expect(searchRouteSegments(note([place("project", "Launch", [[0, 3]])]))).toEqual([
      { text: "Lau", match: true },
      { text: "nch", match: false },
      { text: " / ", match: false },
      { text: "Interview plan", match: false },
    ]);
  });

  it("gives no route to a place nothing holds", () => {
    expect(searchRouteSegments({ title: "Calendar", route: [] })).toEqual([]);
    expect(searchRouteLabel({ title: "Calendar", route: [] })).toBe("");
  });
});
