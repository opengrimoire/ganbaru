import { describe, expect, it } from "vitest";
import { isMissingSearchSession, parseSearchResults, searchPlaceKey } from "./navigation-search";

const result = {
  key: "page:n1",
  kind: "page",
  id: "n1",
  title: "Café notes",
  path: ["Work", "Launch"],
  projectId: "p1",
  highlights: [[0, 4]],
  dimmed: false,
  hasChildren: true,
};

describe("navigation search client", () => {
  it("accepts well-formed results", () => {
    expect(parseSearchResults({ results: [result], scopeMissing: false })).toEqual({
      results: [result],
      scopeMissing: false,
    });
    expect(parseSearchResults({ results: [{ ...result, projectId: null }], scopeMissing: true }).results[0]?.projectId)
      .toBeNull();
  });

  it("refuses unknown kinds, bad paths, and inverted highlights", () => {
    expect(() => parseSearchResults({ results: [{ ...result, kind: "notes" }], scopeMissing: false })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, path: [1] }], scopeMissing: false })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, highlights: [[4, 1]] }], scopeMissing: false })).toThrow();
    expect(() => parseSearchResults({ results: [{ ...result, highlights: [[0.5, 1]] }], scopeMissing: false }))
      .toThrow();
    expect(() => parseSearchResults({ results: [] })).toThrow();
    expect(() => parseSearchResults(null)).toThrow();
  });

  it("keys places as the index does and recognizes a dropped session", () => {
    expect(searchPlaceKey("project", "p1")).toBe("project:p1");
    expect(isMissingSearchSession("navigation search session not found")).toBe(true);
    expect(isMissingSearchSession(new Error("invalid navigation search request: query too long"))).toBe(false);
  });
});
