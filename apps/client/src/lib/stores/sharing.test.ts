import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeAccess } from "$lib/api/collaboration";

const api = vi.hoisted(() => ({
  issueInvitation: vi.fn(),
  loadScopeAccess: vi.fn(),
  onCollaborationChanged: vi.fn(),
  removeMember: vi.fn(),
  setMemberAccess: vi.fn(),
  setScopeRestricted: vi.fn(),
  shareScope: vi.fn(),
  stopSharingScope: vi.fn(),
  withdrawInvitation: vi.fn(),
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

function access(restricted = false): ScopeAccess {
  return { sharing: "shared", ownCapabilities: [], isOwner: true, members: [], invitations: [], restricted };
}

const projectOne = { scope: { kind: "project", rootKey: "p1" }, title: "Garden" } as const;
const projectTwo = { scope: { kind: "project", rootKey: "p2" }, title: "Kitchen" } as const;

async function sharing() {
  const { getSharing } = await import("./sharing.svelte");
  return getSharing();
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

beforeEach(() => {
  vi.resetAllMocks();
  api.onCollaborationChanged.mockResolvedValue(() => undefined);
});

describe("sharing store", () => {
  it("loads the access list for the opened scope", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    const store = await sharing();
    store.open(projectOne);
    expect(store.state.phase).toBe("loading");
    await settle();
    expect(store.state.phase).toBe("ready");
    expect(api.loadScopeAccess).toHaveBeenCalledWith(projectOne.scope);
    store.close();
  });

  it("drops the result of a scope that was replaced while loading", async () => {
    const first = deferred<ScopeAccess>();
    api.loadScopeAccess.mockReturnValueOnce(first.promise).mockResolvedValueOnce(access(true));
    const store = await sharing();
    store.open(projectOne);
    store.open(projectTwo);
    await settle();
    first.resolve(access(false));
    await settle();
    expect(store.state).toMatchObject({ phase: "ready", target: projectTwo });
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("shows a failed load in place and loads again on retry", async () => {
    api.loadScopeAccess
      .mockRejectedValueOnce({ code: "relay_unavailable", message: "down" })
      .mockResolvedValueOnce(access());
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", retry: null, error: { code: "relay_unavailable" } });
    store.retry();
    expect(store.state.phase).toBe("loading");
    await settle();
    expect(store.state.phase).toBe("ready");
    store.close();
  });

  it("removes a person and shows the list read afterwards", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockResolvedValueOnce(access(true));
    api.removeMember.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "remove", personKey: "k" });
    expect(store.state.phase).toBe("submitting");
    await settle();
    expect(api.removeMember).toHaveBeenCalledWith(projectOne.scope, "k");
    expect(store.state.phase).toBe("ready");
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("invites with the preset capabilities of the chosen level and the scope title", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "invite", personKey: "k", level: "can_comment", accessEndsAt: null });
    await settle();
    expect(api.issueInvitation).toHaveBeenCalledWith(projectOne.scope, "k", {
      title: "Garden",
      capabilities: ["comment"],
      accessEndsAt: null,
    });
    store.close();
  });

  it("uses the access that the restricted command returns without another read", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.setScopeRestricted.mockResolvedValue(access(true));
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "setRestricted", restricted: true });
    await settle();
    expect(api.setScopeRestricted).toHaveBeenCalledWith(projectOne.scope, true);
    expect(api.loadScopeAccess).toHaveBeenCalledTimes(1);
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("keeps the list on a failed change and runs the same change again on retry", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.stopSharingScope
      .mockRejectedValueOnce({ code: "has_child_spaces", message: "children" })
      .mockResolvedValueOnce(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "stopSharing" });
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", retry: { kind: "stopSharing" }, error: { code: "has_child_spaces" } });
    expect(store.access).not.toBeNull();
    store.retry();
    await settle();
    expect(api.stopSharingScope).toHaveBeenCalledTimes(2);
    expect(store.state.phase).toBe("ready");
    store.close();
  });

  it("ignores a second change while one runs", async () => {
    const pending = deferred<void>();
    api.loadScopeAccess.mockResolvedValue(access());
    api.removeMember.mockReturnValue(pending.promise);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "remove", personKey: "a" });
    store.submit({ kind: "remove", personKey: "b" });
    pending.resolve();
    await settle();
    expect(api.removeMember).toHaveBeenCalledTimes(1);
    store.close();
  });

  it("refreshes a ready list when collaboration changes and ignores a refresh failure", async () => {
    let notify: () => void = () => undefined;
    api.onCollaborationChanged.mockImplementation(async (handler: () => void) => {
      notify = handler;
      return () => undefined;
    });
    api.loadScopeAccess
      .mockResolvedValueOnce(access())
      .mockResolvedValueOnce(access(true))
      .mockRejectedValueOnce(new Error("offline"));
    const store = await sharing();
    store.open(projectOne);
    await settle();
    notify();
    await settle();
    expect(store.access?.restricted).toBe(true);
    notify();
    await settle();
    expect(store.state.phase).toBe("ready");
    store.close();
  });

  it("stops listening and ignores results after closing", async () => {
    const unlisten = vi.fn();
    api.onCollaborationChanged.mockResolvedValue(unlisten);
    const pending = deferred<ScopeAccess>();
    api.loadScopeAccess.mockReturnValue(pending.promise);
    const store = await sharing();
    store.open(projectOne);
    store.close();
    pending.resolve(access());
    await settle();
    expect(store.state.phase).toBe("closed");
    expect(unlisten).toHaveBeenCalledTimes(1);
  });
});
