import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SharedScope } from "$lib/api/collaboration";

const api = vi.hoisted(() => ({
  listSharedScopes: vi.fn(),
  onCollaborationChanged: vi.fn(),
}));

vi.mock("$lib/api/collaboration", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/api/collaboration")>();
  return { ...original, ...api };
});

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve: (value: T) => void = () => undefined;
  let reject: (reason: unknown) => void = () => undefined;
  const promise = new Promise<T>((settle, fail) => {
    resolve = settle;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function root(rootKey: string, overrides: Partial<SharedScope> = {}): SharedScope {
  return {
    kind: "project",
    rootKey,
    sharing: "shared",
    isOwner: false,
    ownStatus: "active",
    ownCapabilities: ["comment"],
    otherPeople: 1,
    title: null,
    heldWithoutParent: false,
    contextTitle: null,
    ...overrides,
  };
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

async function load() {
  const store = await import("./shared-scopes.svelte");
  const vault = await import("$lib/vault/active-vault");
  return { store: store.getSharedScopes(), vault };
}

let changed: () => void = () => undefined;

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  api.onCollaborationChanged.mockImplementation((listener: () => void) => {
    changed = listener;
    return Promise.resolve(() => undefined);
  });
});

describe("shared scopes store", () => {
  it("reads the list once when started and answers badges and the guard from it", async () => {
    api.listSharedScopes.mockResolvedValue([root("p1", { isOwner: true, otherPeople: 2 })]);
    const { store } = await load();
    store.start();
    store.start();
    expect(store.state.phase).toBe("loading");
    await settle();
    expect(api.listSharedScopes).toHaveBeenCalledTimes(1);
    expect(store.badge({ kind: "project", rootKey: "p1" })).toEqual({ owned: true, otherPeople: 2, pending: false });
    expect(store.can([{ kind: "project", rootKey: "p1" }], "edit_tasks")).toEqual({ state: "refused", reason: "not_granted" });
    expect(store.can([{ kind: "project", rootKey: "p2" }], "edit_tasks")).toEqual({ state: "allowed" });
  });

  it("reads again on a change and keeps only the newest read", async () => {
    const first = deferred<SharedScope[]>();
    api.listSharedScopes.mockReturnValueOnce(first.promise).mockResolvedValueOnce([root("p2")]);
    const { store } = await load();
    store.start();
    changed();
    await settle();
    first.resolve([root("p1")]);
    await settle();
    expect(store.roots.map((item) => item.rootKey)).toEqual(["p2"]);
  });

  it("shows a failed first read and reads again on retry", async () => {
    api.listSharedScopes.mockRejectedValueOnce({ code: "failed", message: "busy" }).mockResolvedValueOnce([root("p1")]);
    const { store } = await load();
    store.start();
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", code: "failed" });
    expect(store.roots).toEqual([]);
    store.retry();
    await settle();
    expect(store.state.phase).toBe("ready");
    expect(store.roots).toHaveLength(1);
  });

  it("keeps the list on screen when a later read fails and clears the error once one lands", async () => {
    api.listSharedScopes
      .mockResolvedValueOnce([root("p1")])
      .mockRejectedValueOnce({ code: "failed", message: "busy" })
      .mockResolvedValueOnce([root("p1"), root("p2")]);
    const { store } = await load();
    store.start();
    await settle();
    changed();
    await settle();
    expect(store.state).toMatchObject({ phase: "ready", refreshError: "failed" });
    expect(store.roots).toHaveLength(1);
    store.retry();
    await settle();
    expect(store.state).toMatchObject({ phase: "ready", refreshError: null });
    expect(store.roots).toHaveLength(2);
  });

  it("drops the previous vault's list and a read still running for it", async () => {
    const first = deferred<SharedScope[]>();
    api.listSharedScopes.mockResolvedValueOnce([root("p1")]).mockReturnValueOnce(first.promise).mockResolvedValueOnce([root("p9")]);
    const { store, vault } = await load();
    vault.setActiveVaultIdentity("vault-a");
    store.start();
    await settle();
    changed();
    vault.setActiveVaultIdentity("vault-b");
    first.resolve([root("p1"), root("p2")]);
    await settle();
    expect(store.roots.map((item) => item.rootKey)).toEqual(["p9"]);
  });

  it("answers unknown while idle, loading, and after a failed first read, so a write guard fails closed", async () => {
    const first = deferred<SharedScope[]>();
    api.listSharedScopes.mockReturnValueOnce(first.promise);
    const { store } = await load();
    const chain = [{ kind: "project", rootKey: "p1" }] as const;
    expect(store.can(chain, "comment")).toEqual({ state: "unknown" });
    store.start();
    expect(store.can(chain, "comment")).toEqual({ state: "unknown" });
    first.reject({ code: "failed", message: "busy" });
    await settle();
    expect(store.state.phase).toBe("failed");
    expect(store.can(chain, "comment")).toEqual({ state: "unknown" });
  });

  it("answers unknown after a later read fails, even though badges keep the last list", async () => {
    api.listSharedScopes
      .mockResolvedValueOnce([root("p1")])
      .mockRejectedValueOnce({ code: "failed", message: "busy" })
      .mockResolvedValueOnce([root("p1")]);
    const { store } = await load();
    const chain = [{ kind: "project", rootKey: "p1" }] as const;
    store.start();
    await settle();
    expect(store.can(chain, "comment")).toEqual({ state: "allowed" });
    changed();
    await settle();
    expect(store.badge(chain[0])).not.toBeNull();
    expect(store.can(chain, "comment")).toEqual({ state: "unknown" });
    store.retry();
    await settle();
    expect(store.can(chain, "comment")).toEqual({ state: "allowed" });
  });
});
