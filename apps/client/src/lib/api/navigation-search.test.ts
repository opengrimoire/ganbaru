import { describe, expect, it } from "vitest";
import { isMissingSearchSession, parseNameMatches, parseSearchResults, searchPlaceKey } from "./navigation-search";

const result = {
  key: "page:n1",
  kind: "page",
  id: "n1",
  title: "Café notes",
  route: [
    { key: "group:g1", kind: "group", title: "Work", highlights: [] },
    { key: "project:p1", kind: "project", title: "Launch", highlights: [[0, 6]] },
  ],
  projectId: "p1",
  highlights: [[0, 4]],
  dimmed: false,
};

describe("navigation search client", () => {
  it("accepts well-formed results", () => {
    expect(parseSearchResults({ results: [result] })).toEqual({ results: [result] });
    expect(parseSearchResults({ results: [{ ...result, projectId: null }] }).results[0]?.projectId).toBeNull();
  });

  it("refuses unknown kinds, bad routes, and inverted highlights", () => {
    expect(() => parseSearchResults({ results: [{ ...result, kind: "notes" }] })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, route: ["Work"] }] })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, route: [{ ...result.route[0], kind: "kind" }] }] }))
      .toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, highlights: [[4, 1]] }] })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, highlights: [[0.5, 1]] }] })).toThrow();
    expect(() => parseSearchResults({ results: "none" })).toThrow();
    expect(() => parseSearchResults(null)).toThrow();
  });

  it("keys places as the index does and recognizes a dropped session", () => {
    expect(searchPlaceKey("project", "p1")).toBe("project:p1");
    expect(isMissingSearchSession("navigation search session not found")).toBe(true);
    expect(isMissingSearchSession(new Error("invalid navigation search request: query too long"))).toBe(false);
  });
});

describe("name matches", () => {
  it("accepts a list of ids and refuses anything else", () => {
    expect(parseNameMatches(["b", "a"])).toEqual(["b", "a"]);
    expect(() => parseNameMatches(["a", 1])).toThrow();
    expect(() => parseNameMatches({ results: [] })).toThrow();
  });
});
