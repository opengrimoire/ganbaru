import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeRef } from "$lib/api/collaboration";

const api = vi.hoisted(() => ({
  getNotesPageSharedRoots: vi.fn<(pageId: string) => Promise<ScopeRef[]>>(),
}));
vi.mock("$lib/api/notes", () => api);

const { getNotesPageRoots } = await import("./notes-page-roots.svelte");

const ROOT: ScopeRef = { kind: "notes_page", rootKey: "root" };

/** Answers each roots read when the test settles it, in the order the reads started. */
function deferredReads(): Array<{ pageId: string; resolve: (roots: ScopeRef[]) => void; reject: (error: unknown) => void }> {
  const reads: Array<{ pageId: string; resolve: (roots: ScopeRef[]) => void; reject: (error: unknown) => void }> = [];
  api.getNotesPageSharedRoots.mockImplementation((pageId) => new Promise((resolve, reject) => {
    reads.push({ pageId, resolve, reject });
  }));
  return reads;
}

let id = 0;
/** A page id no other test has read, since the store keeps reads across tests. */
function freshPage(): string {
  id += 1;
  return `page-${id}`;
}

beforeEach(() => {
  api.getNotesPageSharedRoots.mockReset();
});

describe("notes page roots", () => {
  it("keeps each page's read apart, so one page's answer never lands on another", async () => {
    const reads = deferredReads();
    const store = getNotesPageRoots();
    const [a, b] = [freshPage(), freshPage()];
    store.refresh(a);
    store.refresh(b);
    reads[1].resolve([ROOT]);
    await Promise.resolve();

    expect(store.read(b)).toEqual({ phase: "ready", roots: [ROOT] });
    expect(store.read(a)?.phase).toBe("loading");
  });

  it("keeps the last roots of a page while they are read again, and drops a reply a newer read replaced", async () => {
    const reads = deferredReads();
    const store = getNotesPageRoots();
    const page = freshPage();
    store.refresh(page);
    reads[0].resolve([]);
    await Promise.resolve();

    store.refresh(page);
    store.refresh(page);
    expect(store.read(page)).toMatchObject({ phase: "loading", previous: [] });
    reads[1].resolve([ROOT]);
    await Promise.resolve();
    expect(store.read(page)).toMatchObject({ phase: "loading", previous: [] });
    reads[2].reject(new Error("boom"));
    await Promise.resolve();
    expect(store.read(page)?.phase).toBe("failed");
  });

  it("marks a retry after a failed first read as answered, so the page it showed stays shown", async () => {
    const reads = deferredReads();
    const store = getNotesPageRoots();
    const page = freshPage();
    store.refresh(page);
    expect(store.read(page)).toMatchObject({ phase: "loading", previous: null, answered: false });
    reads[0].reject(new Error("boom"));
    await Promise.resolve();

    store.refresh(page);
    expect(store.read(page)).toMatchObject({ phase: "loading", previous: null, answered: true });
  });

  it("does not start a second read of a page whose read is running", () => {
    deferredReads();
    const store = getNotesPageRoots();
    const page = freshPage();
    store.refresh(page);
    store.ensure(page);
    expect(api.getNotesPageSharedRoots).toHaveBeenCalledTimes(1);
  });

  it("drops the roots of pages no editor shows, keeping the shown ones", async () => {
    const reads = deferredReads();
    const store = getNotesPageRoots();
    const [shown, hidden] = [freshPage(), freshPage()];
    store.refresh(shown);
    store.refresh(hidden);
    reads[0].resolve([]);
    reads[1].resolve([]);
    await Promise.resolve();
    const release = store.retain(shown);

    store.dropUnshown();
    expect(store.read(shown)).toEqual({ phase: "ready", roots: [] });
    expect(store.read(hidden)).toBeNull();

    release();
    store.dropUnshown();
    expect(store.read(shown)).toBeNull();
  });
});
