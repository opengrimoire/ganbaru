import { describe, expect, it, vi } from "vitest";
import type { SearchClientPlace, SearchResults } from "$lib/api/navigation-search";
import { SearchSession, type SearchSessionApi } from "./session";

const MISSING = new Error("navigation search session not found");
const EMPTY: SearchResults = { results: [] };

function fakeApi() {
  let resolveOpen: (() => void) | null = null;
  const api = {
    open: vi.fn<SearchSessionApi["open"]>(async () => undefined),
    update: vi.fn<SearchSessionApi["update"]>(async () => undefined),
    query: vi.fn<SearchSessionApi["query"]>(async () => EMPTY),
    close: vi.fn<SearchSessionApi["close"]>(async () => undefined),
    isMissing: (error: unknown) => error === MISSING,
  } satisfies SearchSessionApi;
  const holdOpen = () => {
    api.open.mockImplementationOnce(() => new Promise<void>((resolve) => { resolveOpen = resolve; }));
    return () => resolveOpen?.();
  };
  return { api, holdOpen };
}

function session(api: SearchSessionApi, places: SearchClientPlace[] = []) {
  return new SearchSession("s1", {
    places: () => places,
    weights: () => [{ key: "project:p1", weight: 2 }],
    untitled: () => "Untitled",
  }, api);
}

describe("search sessions", () => {
  it("opens once on the first search, even when searches overlap", async () => {
    const { api, holdOpen } = fakeApi();
    const release = holdOpen();
    const search = session(api);
    const first = search.search({ query: "a", boosts: [] });
    const second = search.search({ query: "ab", boosts: [] });
    release();
    await Promise.all([first, second]);
    expect(api.open).toHaveBeenCalledTimes(1);
    expect(api.open).toHaveBeenCalledWith("s1", [], [{ key: "project:p1", weight: 2 }], "Untitled");
    expect(api.query).toHaveBeenCalledTimes(2);
  });

  it("reopens a session the backend evicted and searches again", async () => {
    const { api } = fakeApi();
    api.query.mockRejectedValueOnce(MISSING);
    const results = await session(api).search({ query: "a", boosts: [] });
    expect(results).toBe(EMPTY);
    expect(api.open).toHaveBeenCalledTimes(2);
    expect(api.query).toHaveBeenCalledTimes(2);
  });

  it("retries opening after a failed open", async () => {
    const { api } = fakeApi();
    api.open.mockRejectedValueOnce(new Error("disk"));
    const search = session(api);
    await expect(search.search({ query: "a", boosts: [] })).rejects.toThrow("disk");
    await expect(search.search({ query: "a", boosts: [] })).resolves.toBe(EMPTY);
    expect(api.open).toHaveBeenCalledTimes(2);
  });

  it("leaves places to the open while closed, and sends them once open", async () => {
    const { api } = fakeApi();
    const search = session(api);
    await search.updatePlaces();
    expect(api.update).not.toHaveBeenCalled();
    await search.prepare();
    await search.updatePlaces();
    expect(api.update).toHaveBeenCalledWith("s1", []);
  });

  it("answers a search started during a place update only after the update lands", async () => {
    const { api } = fakeApi();
    const search = session(api);
    await search.prepare();
    let finishUpdate: () => void = () => undefined;
    api.update.mockImplementationOnce(() => new Promise<void>((resolve) => { finishUpdate = resolve; }));
    const update = search.updatePlaces();
    const answer = search.search({ query: "a", boosts: [] });
    await Promise.resolve();
    await Promise.resolve();
    expect(api.query).not.toHaveBeenCalled();
    finishUpdate();
    await Promise.all([update, answer]);
    expect(api.query).toHaveBeenCalledTimes(1);
  });

  it("still searches the earlier places when a place update fails", async () => {
    const { api } = fakeApi();
    const search = session(api);
    await search.prepare();
    api.update.mockRejectedValueOnce(new Error("disk"));
    const update = search.updatePlaces();
    const answer = search.search({ query: "a", boosts: [] });
    await expect(update).rejects.toThrow("disk");
    await expect(answer).resolves.toBe(EMPTY);
  });

  it("sends places that changed while the session was opening before it counts as open", async () => {
    const { api, holdOpen } = fakeApi();
    const release = holdOpen();
    const places: SearchClientPlace[] = [];
    const search = session(api, places);
    const prepared = search.prepare();
    places.push({ kind: "project", id: "p1", title: "Late", parent: null, hosts: null, dimmed: false });
    await search.updatePlaces();
    expect(api.update).not.toHaveBeenCalled();
    release();
    await prepared;
    expect(api.update).toHaveBeenCalledTimes(1);
    expect(api.update.mock.calls[0]?.[1]).toHaveLength(1);
    await search.search({ query: "late", boosts: [] });
    expect(api.update).toHaveBeenCalledTimes(1);
  });

  it("closes an open session, and one still opening once it opens", async () => {
    const { api, holdOpen } = fakeApi();
    const open = session(api);
    await open.prepare();
    open.dispose();
    expect(api.close).toHaveBeenCalledTimes(1);

    const release = holdOpen();
    const opening = session(api);
    const prepared = opening.prepare();
    opening.dispose();
    expect(api.close).toHaveBeenCalledTimes(1);
    release();
    await prepared;
    expect(api.close).toHaveBeenCalledTimes(2);
    await expect(opening.search({ query: "a", boosts: [] })).rejects.toThrow("search session closed");
  });
});
