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
  shareSummary: vi.fn(),
  stopSharingScope: vi.fn(),
  transferOwnership: vi.fn(),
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
  return {
    sharing: "shared",
    ownCapabilities: [],
    isOwner: true,
    members: [],
    invitations: [],
    restricted,
    anchoredHere: true,
    childSpacesOpen: true,
    isChild: false,
  };
}

function privateAccess(): ScopeAccess {
  return { ...access(), sharing: "private", isOwner: false };
}

const counts = { pages: 1, tasks: 2, channels: 0, files: 0, assetBytes: 0 };

const projectOne = { scope: { kind: "project", rootKey: "p1" }, title: "Garden" } as const;
const insideGarden = { ...projectOne, parent: { title: "Garden", foundable: true } } as const;
const insideElsewhere = { ...projectOne, parent: { title: "Garden", foundable: false } } as const;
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

  it("founds a restricted child through the restricted command and uses the access it returns", async () => {
    api.loadScopeAccess.mockResolvedValue(privateAccess());
    api.shareSummary.mockResolvedValue(counts);
    api.setScopeRestricted.mockResolvedValue({ ...access(true), isChild: true });
    const store = await sharing();
    store.open(insideGarden);
    await settle();
    expect(store.choice).toEqual({ kind: "choose", parentTitle: "Garden" });
    store.chooseMembership("restricted");
    expect(store.membership).toBe("restricted");
    store.submit({ kind: "share", membership: store.membership });
    await settle();
    expect(api.setScopeRestricted).toHaveBeenCalledWith(insideGarden.scope, true);
    expect(api.shareScope).not.toHaveBeenCalled();
    expect(api.loadScopeAccess).toHaveBeenCalledTimes(1);
    expect(store.access).toMatchObject({ restricted: true, isChild: true });
    store.close();
  });

  it("founds an inherit child through the share command", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValueOnce({ ...access(), isChild: true });
    api.shareSummary.mockResolvedValue(counts);
    api.shareScope.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(insideGarden);
    await settle();
    store.submit({ kind: "share", membership: store.membership });
    await settle();
    expect(api.shareScope).toHaveBeenCalledWith(insideGarden.scope);
    expect(api.setScopeRestricted).not.toHaveBeenCalled();
    store.close();
  });

  it("explains and does not share a scope inside a shared space while founding is closed", async () => {
    api.loadScopeAccess.mockResolvedValue({ ...privateAccess(), childSpacesOpen: false });
    api.shareSummary.mockResolvedValue(counts);
    const store = await sharing();
    store.open(insideGarden);
    await settle();
    expect(store.choice).toEqual({ kind: "closed" });
    store.chooseMembership("restricted");
    store.submit({ kind: "share", membership: "inherit" });
    await settle();
    expect(api.shareScope).not.toHaveBeenCalled();
    expect(api.setScopeRestricted).not.toHaveBeenCalled();
    expect(store.state.phase).toBe("summary");
    store.close();
  });

  it("never founds or flips from a device that cannot found the child", async () => {
    api.loadScopeAccess.mockResolvedValue(privateAccess());
    api.shareSummary.mockResolvedValue(counts);
    const store = await sharing();
    store.open(insideElsewhere);
    await settle();
    expect(store.choice).toEqual({ kind: "blocked", parentTitle: "Garden" });
    store.chooseMembership("restricted");
    expect(store.membership).toBe("inherit");
    store.submit({ kind: "share", membership: "inherit" });
    store.submit({ kind: "share", membership: "restricted" });
    await settle();
    expect(api.shareScope).not.toHaveBeenCalled();
    expect(api.setScopeRestricted).not.toHaveBeenCalled();
    expect(store.state.phase).toBe("summary");
    store.close();
  });

  it("keeps the restricted choice when founding fails and retries the same command", async () => {
    api.loadScopeAccess.mockResolvedValue(privateAccess());
    api.shareSummary.mockResolvedValue(counts);
    api.setScopeRestricted.mockRejectedValueOnce({ code: "not_permitted", message: "x" }).mockResolvedValueOnce({ ...access(true), isChild: true });
    const store = await sharing();
    store.open(insideGarden);
    await settle();
    store.chooseMembership("restricted");
    store.submit({ kind: "share", membership: "restricted" });
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", error: { code: "not_permitted" } });
    store.retry();
    await settle();
    expect(api.setScopeRestricted).toHaveBeenCalledTimes(2);
    expect(store.state.phase).toBe("ready");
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

  it("reads what a first share would share before Share becomes active, then shares", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValueOnce(access());
    api.shareSummary.mockResolvedValue(counts);
    api.shareScope.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(api.shareSummary).toHaveBeenCalledWith(projectOne.scope);
    expect(store.state.phase).toBe("summary");
    expect(store.summary).toEqual(counts);
    store.submit({ kind: "share", membership: "inherit" });
    await settle();
    expect(api.shareScope).toHaveBeenCalledWith(projectOne.scope);
    expect(store.state.phase).toBe("ready");
    store.close();
  });

  it("shows a failed summary in place and reads it again on retry", async () => {
    api.loadScopeAccess.mockResolvedValue(privateAccess());
    api.shareSummary.mockRejectedValueOnce({ code: "failed", message: "x" }).mockResolvedValueOnce(counts);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", error: { code: "failed" } });
    store.submit({ kind: "share", membership: "inherit" });
    expect(api.shareScope).not.toHaveBeenCalled();
    store.retry();
    await settle();
    expect(store.state.phase).toBe("summary");
    store.close();
  });

  it("does not repeat a command that succeeded when only the reload failed", async () => {
    api.loadScopeAccess
      .mockResolvedValueOnce(access())
      .mockRejectedValueOnce({ code: "relay_unavailable", message: "down" })
      .mockResolvedValueOnce(access(true));
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "invite", personKey: "k", level: "can_view", accessEndsAt: null });
    await settle();
    expect(store.state).toMatchObject({ phase: "failed", retry: { kind: "reload" } });
    store.retry();
    await settle();
    expect(api.issueInvitation).toHaveBeenCalledTimes(1);
    expect(store.state.phase).toBe("ready");
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("sends an end date with the capabilities the person holds, even a custom set", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.setMemberAccess.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "setEndDate", personKey: "k", capabilities: ["comment", "invite"], accessEndsAt: "2026-12-05T00:00:00.000Z" });
    await settle();
    expect(api.setMemberAccess).toHaveBeenCalledWith(projectOne.scope, "k", ["comment", "invite"], "2026-12-05T00:00:00.000Z");
    store.close();
  });

  it("offers ownership and notes that the offer was sent", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.transferOwnership.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.submit({ kind: "transferOwnership", personKey: "k" });
    await settle();
    expect(api.transferOwnership).toHaveBeenCalledWith(projectOne.scope, "k");
    expect(store.notice).toEqual({ kind: "ownershipOffered", personKey: "k" });
    store.close();
  });

  it("lets only the latest quiet refresh land when reads finish out of order", async () => {
    let notify: () => void = () => undefined;
    api.onCollaborationChanged.mockImplementation(async (handler: () => void) => {
      notify = handler;
      return () => undefined;
    });
    const older = deferred<ScopeAccess>();
    const newer = deferred<ScopeAccess>();
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockReturnValueOnce(older.promise).mockReturnValueOnce(newer.promise);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    notify();
    notify();
    newer.resolve(access(true));
    await settle();
    older.resolve(access(false));
    await settle();
    expect(store.access?.restricted).toBe(true);
    store.close();
  });
});
