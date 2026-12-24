import { describe, expect, it } from "vitest";
import type { ProjectTaskViewPage, ProjectTaskViewRequest } from "$lib/projects/types";
import { KeptTaskPages, LIST_RANGE_PAGE_SIZE_MAX, loadedRangePageSize } from "./kept-pages";

function request(projectId: string, overrides: Partial<ProjectTaskViewRequest> = {}): ProjectTaskViewRequest {
  return { projectId, view: "list", pageSize: 100, columnCursors: {}, search: "", ...overrides } as ProjectTaskViewRequest;
}

function page(projectId: string): ProjectTaskViewPage {
  return { projectId, view: "list", tasks: [] } as unknown as ProjectTaskViewPage;
}

describe("kept task pages", () => {
  it("answers the same query whatever cursor it was read with, and no other query", () => {
    const pages = new KeptTaskPages();
    const kept = page("a");
    pages.keep(request("a"), kept, false, pages.revision);
    expect(pages.find(request("a", { cursor: "100" }))).toBe(kept);
    expect(pages.find(request("a", { search: "x" }))).toBeNull();
    expect(pages.find(request("b"))).toBeNull();
  });

  it("answers a page read again with every loaded row as the same query", () => {
    const pages = new KeptTaskPages();
    const kept = page("a");
    pages.keep(request("a", { pageSize: 500 }), kept, false, pages.revision);
    expect(pages.find(request("a"))).toBe(kept);
  });

  it("does not keep a page read before a change", () => {
    const pages = new KeptTaskPages();
    const revision = pages.revision;
    pages.invalidate(["a"]);
    pages.keep(request("a"), page("a"), false, revision);
    expect(pages.find(request("a"))).toBeNull();
  });

  it("does not keep an appended page once the pages before it were forgotten", () => {
    const pages = new KeptTaskPages();
    pages.keep(request("a"), page("a"), false, pages.revision);
    pages.invalidate(["a"]);
    pages.keep(request("a", { cursor: "100" }), page("a"), true, pages.revision);
    expect(pages.find(request("a"))).toBeNull();
  });

  it("forgets named projects, all projects, or those outside a set", () => {
    const pages = new KeptTaskPages();
    const held = (): string[] => ["a", "b", "c"].filter((id) => pages.find(request(id)) !== null);
    const fill = (): void => {
      for (const id of ["a", "b", "c"]) pages.keep(request(id), page(id), false, pages.revision);
    };
    fill();
    pages.invalidate(["b"]);
    expect(held()).toEqual(["a", "c"]);
    pages.retain(new Set(["c"]));
    expect(held()).toEqual(["c"]);
    fill();
    pages.invalidate();
    expect(held()).toEqual([]);
  });
});

describe("loadedRangePageSize", () => {
  it("reads every loaded row in whole pages", () => {
    expect(loadedRangePageSize(500, 100)).toBe(500);
    expect(loadedRangePageSize(430, 100)).toBe(500);
  });

  it("reads at least one page", () => {
    expect(loadedRangePageSize(0, 100)).toBe(100);
  });

  it("stays within the most rows one read returns", () => {
    expect(loadedRangePageSize(LIST_RANGE_PAGE_SIZE_MAX * 3, 100)).toBe(LIST_RANGE_PAGE_SIZE_MAX);
  });
});
