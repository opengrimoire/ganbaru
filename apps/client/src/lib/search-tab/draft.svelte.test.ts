import { describe, expect, it, vi } from "vitest";
import type { SearchQuery, SearchResult, SearchResults } from "$lib/api/navigation-search";
import { SearchDraftController, type SearchDraftHost } from "./draft.svelte";

function result(kind: SearchResult["kind"], id: string, title = id): SearchResult {
  return { key: `${kind}:${id}`, kind, id, title, route: [], projectId: null, highlights: [], dimmed: false };
}

const FIELD = { caretAtEnd: true };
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
    recents: (): readonly string[] => [],
    listedTabIds: (): readonly string[] => [],
    activateTab: vi.fn(),
    open: vi.fn<SearchDraftHost["open"]>(() => new Promise<void>((resolve, reject) => {
      finishOpen = (error) => (error ? reject(error) : resolve());
    })),
    close: vi.fn(),
  } satisfies SearchDraftHost;
  const answer = async (index: number, results: SearchResult[]) => {
    searches[index]?.resolve({ results });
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
  it("lists nothing and searches nothing before anything is typed when no place was picked yet", () => {
    const { host, searches } = fakeHost();
    const draft = new SearchDraftController(host);
    expect(searches).toHaveLength(0);
    expect(draft.state).toMatchObject({ rows: [], answeredQuery: "", pending: null });
  });

  it("lists the recent places, then the open tabs, before anything is typed", async () => {
    const { host, searches, answer } = fakeHost();
    host.recents = () => ["page:n2", "page:n1"];
    host.listedTabIds = () => ["t1"];
    const draft = new SearchDraftController(host);
    expect(searches[0]?.request).toEqual({ query: "", boosts: [], recents: ["page:n2", "page:n1"], limit: 8 });
    await answer(0, [result("page", "n2"), result("page", "n1")]);
    expect(draft.state.rows.map((row) => row.key)).toEqual(["page:n2", "page:n1", "tab:t1"]);
  });

  it("opens no recent place with Enter until a key highlights one", async () => {
    const { host, answer } = fakeHost();
    host.recents = () => ["page:n1"];
    const draft = new SearchDraftController(host);
    draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD);
    await answer(0, [result("page", "n1")]);
    draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD);
    expect(host.open).not.toHaveBeenCalled();
    draft.handleKey({ key: "ArrowDown", ...NO_MODIFIERS }, FIELD);
    draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD);
    expect(host.open).toHaveBeenCalledWith(result("page", "n1"), "", expect.any(Function));
  });

  it("lists the recent places again once the text is cleared", async () => {
    const { host, searches, answer } = fakeHost();
    host.recents = () => ["page:n1"];
    const draft = new SearchDraftController(host);
    draft.setQuery("x");
    draft.setQuery("");
    expect(searches.map(({ request }) => request.query)).toEqual(["", "x", ""]);
    await answer(1, [result("page", "x")]);
    expect(draft.state.rows).toEqual([]);
    await answer(2, [result("page", "n1")]);
    expect(draft.state.rows.map((row) => row.key)).toEqual(["page:n1"]);
  });

  it("searches what is typed, with boosts for the text", async () => {
    const { host, searches, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("n");
    expect(searches[0]?.request).toMatchObject({ query: "n", boosts: [{ key: "page:n1", weight: 3 }] });
    await answer(0, [result("page", "n1")]);
    expect(draft.state.rows.map((row) => row.key)).toEqual(["page:n1"]);
  });

  it("types digits instead of picking rows", async () => {
    const { host, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("n");
    await answer(0, [result("page", "n1")]);
    expect(draft.handleKey({ key: "1", ...NO_MODIFIERS }, FIELD)).toBe(false);
    expect(host.open).not.toHaveBeenCalled();
  });

  it("opens the highlighted row with Enter and what was typed, then closes", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("n");
    await answer(0, [result("page", "n1"), result("page", "n2")]);
    draft.handleKey({ key: "ArrowDown", ...NO_MODIFIERS }, FIELD);
    expect(draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(host.open).toHaveBeenCalledWith(result("page", "n2"), "n", expect.any(Function));
    expect(draft.opening).toMatchObject({ type: "opening", key: "page:n2" });
    draft.pick(0);
    expect(host.open).toHaveBeenCalledTimes(1);
    await settleOpen();
    expect(host.close).toHaveBeenCalledTimes(1);
  });

  it("takes the top pick's completion with Tab and holds Tab when there is none", async () => {
    const { host, searches, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("pla");
    await answer(0, [result("view", "v1", "Planning")]);
    expect(draft.completion).toBe("nning");
    expect(draft.handleKey({ key: "Tab", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(draft.state.query).toBe("planning");
    expect(searches[1]?.request).toMatchObject({ query: "planning" });
    expect(draft.completion).toBe("");
    expect(draft.handleKey({ key: "Tab", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(draft.state.query).toBe("planning");
  });

  it("picks from the text just typed when Enter comes before its answer", async () => {
    const { host, answer } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("road");
    expect(draft.handleKey({ key: "Enter", ...NO_MODIFIERS }, FIELD)).toBe(true);
    expect(host.open).not.toHaveBeenCalled();
    await answer(0, [result("page", "roadmap")]);
    expect(host.open).toHaveBeenCalledWith(result("page", "roadmap"), "road", expect.any(Function));
  });

  it("keeps a place that failed to open, and opens it again on retry", async () => {
    const { host, answer, settleOpen } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("n");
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
    draft.setQuery("n");
    await answer(0, [result("page", "n1")]);
    draft.pick(0);
    const isCurrent = host.open.mock.calls[0]?.[2];
    expect(isCurrent?.()).toBe(true);
    draft.dispose();
    expect(isCurrent?.()).toBe(false);
    await settleOpen();
    expect(host.close).not.toHaveBeenCalled();
  });

  it("switches to an open tab listed before anything is typed", () => {
    const { host } = fakeHost();
    host.listedTabIds = () => ["t1"];
    const draft = new SearchDraftController(host);
    draft.pick(0);
    expect(host.activateTab).toHaveBeenCalledWith("t1");
    expect(host.close).toHaveBeenCalledTimes(1);
    expect(host.open).not.toHaveBeenCalled();
  });

  it("clears the text with Escape, then closes", () => {
    const { host } = fakeHost();
    const draft = new SearchDraftController(host);
    draft.setQuery("x");
    draft.handleKey({ key: "Escape", ...NO_MODIFIERS }, FIELD);
    expect(draft.state.query).toBe("");
    draft.handleKey({ key: "Escape", ...NO_MODIFIERS }, FIELD);
    expect(host.close).toHaveBeenCalledTimes(1);
  });
});
