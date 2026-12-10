import { describe, expect, it, vi } from "vitest";
import type { SearchQuery, SearchResult, SearchResults } from "$lib/api/navigation-search";
import { SearchDraftController, type SearchDraftHost } from "./draft.svelte";

function result(kind: SearchResult["kind"], id: string, hasChildren = false): SearchResult {
  return { key: `${kind}:${id}`, kind, id, title: id, path: [], projectId: null, highlights: [], dimmed: false, hasChildren };
}

const FIELD = { caretAtStart: true, caretAtEnd: true };
const NO_MODIFIERS = { altKey: false, ctrlKey: false, metaKey: false, shiftKey: false };

/** A host whose searches answer only when the test says so. */
function fakeHost() {
  const searches: { request: SearchQuery; resolve: (answer: SearchResults) => void; reject: (error: unknown) => void }[] = [];
  let finishOpen: ((error?: unknown) => void) | null = null;
  const host = {
    search: vi.fn((request: SearchQuery) => new Promise<SearchResults>((resolve, reject) => {
      searches.push({ request, resolve, reject });
    })),
    boosts: vi.fn(() => [{ key: "page:n1", weight: 3 }]),
    kindResults: () => [result("kind", "calendar")],
    listedTabIds: (): readonly string[] => [],
    activateTab: vi.fn(),
    create: vi.fn<SearchDraftHost["create"]>(() => new Promise<void>((resolve, reject) => {
      finishOpen = (error) => (error ? reject(error) : resolve());
    })),
    open: vi.fn<SearchDraftHost["open"]>(() => new Promise<void>((resolve, reject) => {
      finishOpen = (error) => (error ? reject(error) : resolve());
    })),
    close: vi.fn(),
  } satisfies SearchDraftHost;
  const answer = async (index: number, results: SearchResult[], scopeMissing = false) => {
    searches[index]?.resolve({ results, scopeMissing });
    await Promise.resolve();
    await Promise.resolve();
  };
  const settleOpen = async (error?: unknown) => {
    finishOpen?.(error);
    await Promise.resolve();
    await Promise.resolve();
  };
  return { host, searches, answer, settleOpen };
}

describe("search draft controller", () => {
  it("lists a create row after the results of typed text and creates from it", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, []);
    draft.setQuery("Launch plan");
    await answer(1, [result("project", "launch")]);
    expect(draft.state.rows.map((row) => row.key)).toEqual(["project:launch", "create:project:Launch plan"]);
    draft.pick(1);
    expect(host.create).toHaveBeenCalledWith({ type: "project", name: "Launch plan", groupId: null }, expect.any(Function));
    expect(draft.opening).toMatchObject({ type: "opening", key: "create:project:Launch plan" });
    await settleOpen();
    expect(host.close).toHaveBeenCalledTimes(1);
  });

  it("lists recent places and the kinds before anything is typed, with boosts for the text", async () => {
    const { host, searches, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    expect(searches[0]?.request).toMatchObject({ query: "", scope: null, boosts: [{ key: "page:n1", weight: 3 }] });
    await answer(0, [result("page", "n1")]);
    expect(draft.state.rows.map((row) => row.key)).toEqual(["page:n1", "kind:calendar"]);
  });

  it("opens the row a digit names, with what was typed, then closes", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, [result("page", "n1")]);
    expect(draft.handleKey({ key: "2", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(host.open).toHaveBeenCalledWith(result("kind", "calendar"), "", expect.any(Function));
    expect(draft.opening).toMatchObject({ type: "opening", key: "kind:calendar" });
    draft.pick(0);
    expect(host.open).toHaveBeenCalledTimes(1);
    await settleOpen();
    expect(host.close).toHaveBeenCalledTimes(1);
  });

  it("picks from the text just typed when Enter comes before its answer", async () => {
    const { host, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, [result("page", "recent")]);
    draft.setQuery("road");
    expect(draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(host.open).not.toHaveBeenCalled();
    await answer(1, [result("page", "roadmap")]);
    expect(host.open).toHaveBeenCalledWith(result("page", "roadmap"), "road", expect.any(Function));
  });

  it("searches inside a group or folder instead of opening it", async () => {
    const { host, searches, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("work");
    await answer(1, [result("group", "work", true)]);
    draft.pick(0);
    expect(host.open).not.toHaveBeenCalled();
    expect(searches[2]?.request).toMatchObject({ query: "", scope: "group:work" });
  });

  it("keeps a place that failed to open, and opens it again on retry", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, [result("page", "n1")]);
    draft.pick(0);
    await settleOpen(new Error("no access"));
    expect(draft.opening).toEqual({ type: "failed", key: "page:n1", error: new Error("no access") });
    expect(host.close).not.toHaveBeenCalled();
    draft.retryOpen();
    expect(host.open).toHaveBeenCalledTimes(2);
  });

  it("tells a place still opening that it no longer counts once disposed, and takes nothing more", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, [result("page", "n1")]);
    draft.pick(0);
    const isCurrent = host.open.mock.calls[0]?.[2];
    expect(isCurrent?.()).toBe(true);
    draft.dispose();
    expect(isCurrent?.()).toBe(false);
    await settleOpen();
    expect(host.close).not.toHaveBeenCalled();
  });

  it("switches to an open tab listed before anything is typed", async () => {
    const { host, answer } = fakeHost();
    host.listedTabIds = () => ["t1"];
    const draft = new SearchDraftController(host);
    await answer(0, []);
    draft.pick(1);
    expect(host.activateTab).toHaveBeenCalledWith("t1");
    expect(host.close).toHaveBeenCalledTimes(1);
    expect(host.open).not.toHaveBeenCalled();
  });

  it("clears the text with Escape, then closes", async () => {
    const { host, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    await answer(0, []);
    draft.setQuery("x");
    draft.handleKey({ key: "Escape", ...NO_MODIFIERS }, FIELD);
    expect(draft.state.query).toBe("");
    draft.handleKey({ key: "Escape", ...NO_MODIFIERS }, FIELD);
    expect(host.close).toHaveBeenCalledTimes(1);
  });
});
