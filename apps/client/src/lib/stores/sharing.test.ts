import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeAccess, ScopeMember, ScopeRef } from "$lib/api/collaboration";
import { SHARE_FINISH_TIMEOUT_MS } from "$lib/components/sharing/sharing-flow";

const api = vi.hoisted(() => ({
  adoptEarlierShare: vi.fn(),
  createInvitationCode: vi.fn(),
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

const clipboard = vi.hoisted(() => ({ writeTextToClipboard: vi.fn() }));
const sync = vi.hoisted(() => ({ syncNow: vi.fn() }));

vi.mock("$lib/api/collaboration", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/api/collaboration")>();
  return { ...original, ...api };
});

vi.mock("$lib/utils/clipboard", () => clipboard);
vi.mock("$lib/api/sync", () => sync);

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

function access(overrides: Partial<ScopeAccess> = {}): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: [],
    isOwner: true,
    members: [],
    invitations: [],
    restricted: false,
    anchoredHere: true,
    childSpacesOpen: true,
    isChild: false,
    shareBlock: null,
    earlierShares: [],
    channelFrozen: false,
    ...overrides,
  };
}

const privateAccess = (): ScopeAccess => access({ sharing: "private", isOwner: false });

function member(personKey: string, isSelf: boolean, name: string | null): ScopeMember {
  return {
    personKey,
    personId: `person:${personKey}`,
    name,
    hue: 120,
    nameSource: name === null ? "unknown" : "contact",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_view",
    capabilities: [],
    accessEndsAt: null,
    isSelf,
    channelAdmin: false,
    foundedPrivateChannels: 0,
  };
}

const counts = { pages: 1, databases: 0, outsideLinks: 0, tasks: 2, channels: 0, files: 0, assetBytes: 0, capped: false, earlierShares: [] };

const projectOne = { scope: { kind: "project", rootKey: "p1" }, title: "Garden" } as const;
const insideGarden = { ...projectOne, parent: { title: "Garden", foundable: true } } as const;
const projectTwo = { scope: { kind: "project", rootKey: "p2" }, title: "Kitchen" } as const;

const invite = (membership: "inherit" | "restricted" | null, keepSeparate: ScopeRef[] = []) =>
  ({ kind: "invite", personKey: "k", level: "can_comment", accessEndsAt: null, share: membership === null ? null : { membership, keepSeparate } }) as const;

async function sharing() {
  const { getSharing } = await import("./sharing.svelte");
  return getSharing();
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

let changed: () => void = () => undefined;

beforeEach(() => {
  vi.resetAllMocks();
  api.onCollaborationChanged.mockImplementation((listener: () => void) => {
    changed = listener;
    return Promise.resolve(() => undefined);
  });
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
    api.loadScopeAccess.mockReturnValueOnce(first.promise).mockResolvedValueOnce(access({ restricted: true }));
    const store = await sharing();
    store.open(projectOne);
    store.open(projectTwo);
    await settle();
    first.resolve(access());
    await settle();
    expect(store.state).toMatchObject({ phase: "ready", target: projectTwo });
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("shows a failed load in place and loads again on retry", async () => {
    api.loadScopeAccess.mockRejectedValueOnce({ code: "relay_unavailable", message: "down" }).mockResolvedValueOnce(access());
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(store.state).toMatchObject({ phase: "loadFailed", error: { code: "relay_unavailable" } });
    expect(store.canRetry).toBe(true);
    store.retry();
    expect(store.state.phase).toBe("loading");
    await settle();
    expect(store.state.phase).toBe("ready");
    store.close();
  });

  it("removes a person and shows the list read afterwards", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockResolvedValueOnce(access({ restricted: true }));
    api.removeMember.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    const done = store.submit({ kind: "remove", personKey: "k" });
    expect(store.state.phase).toBe("submitting");
    expect(await done).toBe("done");
    expect(api.removeMember).toHaveBeenCalledWith(projectOne.scope, "k");
    expect(store.state.phase).toBe("ready");
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("closes and confirms with a toast when the viewer leaves", async () => {
    api.loadScopeAccess.mockResolvedValue(access({ members: [member("me", true, null)] }));
    api.removeMember.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(await store.submit({ kind: "remove", personKey: "me" })).toBe("left");
    expect(store.state.phase).toBe("closed");
    expect(store.toast).toMatchObject({ kind: "left", title: "Garden" });
    store.dismissToast(store.toast?.id ?? -1);
    expect(store.toast).toBeNull();
  });

  it("invites with the preset capabilities of the chosen level and the scope title", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit(invite(null));
    expect(api.issueInvitation).toHaveBeenCalledWith(projectOne.scope, "k", { title: "Garden", capabilities: ["comment"], accessEndsAt: null });
    expect(api.shareScope).not.toHaveBeenCalled();
    store.close();
  });

  it("shares a private scope with its first invite once the summary is shown", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access());
    api.shareSummary.mockResolvedValue(counts);
    api.shareScope.mockResolvedValue({ earlierShares: [], removedAgents: 0 });
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(store.summary).toEqual(counts);
    await store.submit(invite("inherit"));
    expect(api.shareScope).toHaveBeenCalledWith(projectOne.scope, []);
    expect(api.issueInvitation).toHaveBeenCalled();
    expect(store.access?.sharing).toBe("shared");
    store.close();
  });

  it("says how many local agents a project share took off its tasks", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access());
    api.shareSummary.mockResolvedValue(counts);
    api.shareScope.mockResolvedValue({ earlierShares: [], removedAgents: 2 });
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit(invite("inherit"));
    expect(store.toast).toMatchObject({ kind: "agentsRemoved", count: 2 });
    store.close();
  });

  it("keeps the chosen earlier shares out of a project share and shows what it did until the list says", async () => {
    const plan = { kind: "notes_page", rootKey: "n1", title: "Plan", others: 2, effect: "joins" } as const;
    const planRef: ScopeRef = { kind: "notes_page", rootKey: "n1" };
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access({ sharing: "pending" }));
    api.shareSummary.mockResolvedValue({ ...counts, earlierShares: [plan] });
    api.shareScope.mockResolvedValue({ earlierShares: [{ ...plan, effect: "kept_separate" }], removedAgents: 0 });
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    store.setKeepSeparate(planRef, true);
    expect(store.keepSeparate).toEqual([planRef]);
    await store.submit(invite("inherit", [planRef]));
    expect(api.shareScope).toHaveBeenCalledWith(projectOne.scope, [planRef]);
    expect(store.earlierShares).toEqual([{ ...plan, effect: "kept_separate" }]);
    store.close();
  });

  it("asks an earlier share the project share left out to join again", async () => {
    const plan = { kind: "notes_page", rootKey: "n1", title: "Plan", others: 2, effect: "not_joined" } as const;
    const planRef: ScopeRef = { kind: "notes_page", rootKey: "n1" };
    api.loadScopeAccess.mockResolvedValueOnce(access({ earlierShares: [plan] })).mockResolvedValue(access({ earlierShares: [{ ...plan, effect: "requested" }] }));
    api.adoptEarlierShare.mockResolvedValue({ ...plan, effect: "requested" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "adoptEarlier", share: planRef });
    expect(api.adoptEarlierShare).toHaveBeenCalledWith(projectOne.scope, planRef);
    expect(store.earlierShares).toEqual([{ ...plan, effect: "requested" }]);
    expect(await store.submit({ kind: "adoptEarlier", share: planRef })).toBe("ignored");
    store.close();
  });

  it("founds a restricted child through the restricted command", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access({ restricted: true, isChild: true }));
    api.shareSummary.mockResolvedValue(counts);
    api.setScopeRestricted.mockResolvedValue(undefined);
    api.issueInvitation.mockResolvedValue({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(insideGarden);
    await settle();
    store.chooseMembership("restricted");
    await store.submit(invite("restricted"));
    expect(api.setScopeRestricted).toHaveBeenCalledWith(projectOne.scope, true);
    expect(api.shareScope).not.toHaveBeenCalled();
    store.close();
  });

  it("retries a failed invite after a successful first share without sharing again", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access());
    api.shareSummary.mockResolvedValue(counts);
    api.shareScope.mockResolvedValue({ earlierShares: [], removedAgents: 0 });
    api.issueInvitation.mockRejectedValueOnce({ code: "relay_unavailable", message: "down" }).mockResolvedValueOnce({ id: "a".repeat(32), expiresAt: null, delivered: true, text: "" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit(invite("inherit"));
    expect(store.access?.sharing).toBe("shared");
    expect(store.failure).toMatchObject({ request: invite("inherit"), retry: invite(null), error: { code: "relay_unavailable" } });
    store.retry();
    await settle();
    expect(api.shareScope).toHaveBeenCalledTimes(1);
    expect(api.issueInvitation).toHaveBeenCalledTimes(2);
    expect(store.failure).toBeNull();
    store.close();
  });

  it("keeps a summary failure on its own line and reads it again on retry", async () => {
    api.loadScopeAccess.mockResolvedValue(privateAccess());
    api.shareSummary.mockRejectedValueOnce({ code: "failed", message: "x" }).mockResolvedValueOnce(counts);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(store.state).toMatchObject({ phase: "ready", summary: { status: "failed" } });
    store.retrySummary();
    await settle();
    expect(store.summary).toEqual(counts);
    store.close();
  });

  it("offers no retry for a refusal and keeps the list", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.removeMember.mockRejectedValue({ code: "not_permitted", message: "no" });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "remove", personKey: "k" });
    expect(store.failure?.error.code).toBe("not_permitted");
    expect(store.canRetry).toBe(false);
    store.retry();
    expect(api.removeMember).toHaveBeenCalledTimes(1);
    store.dismissResult();
    expect(store.failure).toBeNull();
    store.close();
  });

  it("retries only the read when the change landed but the list could not be read", async () => {
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockRejectedValueOnce({ code: "failed", message: "x" }).mockResolvedValueOnce(access({ restricted: true }));
    api.removeMember.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "remove", personKey: "k" });
    expect(store.failure).toMatchObject({ request: { kind: "remove" }, retry: { kind: "reload" } });
    store.retry();
    await settle();
    expect(api.removeMember).toHaveBeenCalledTimes(1);
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("copies an issued code and confirms with a toast", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.createInvitationCode.mockResolvedValue({ text: "secret", expiresAt: null });
    clipboard.writeTextToClipboard.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "issueCode", level: "can_view", accessEndsAt: null, share: null, delivery: "copy" });
    expect(clipboard.writeTextToClipboard).toHaveBeenCalledWith("secret");
    expect(store.toast).toMatchObject({ kind: "codeCopied" });
    expect(store.state).toMatchObject({ result: { kind: "none" } });
    store.close();
  });

  it("keeps a code on screen when the clipboard refuses it", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.createInvitationCode.mockResolvedValue({ text: "secret", expiresAt: null });
    clipboard.writeTextToClipboard.mockRejectedValue(new Error("denied"));
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "issueCode", level: "can_view", accessEndsAt: null, share: null, delivery: "copy" });
    expect(store.state).toMatchObject({ result: { kind: "codeShown", text: "secret" } });
    store.close();
  });

  it("leaves a code made for the list of codes off the clipboard", async () => {
    api.loadScopeAccess.mockResolvedValue(access());
    api.createInvitationCode.mockResolvedValue({ text: "secret", expiresAt: null });
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "issueCode", level: "can_edit", accessEndsAt: null, share: null, delivery: "list" });
    expect(api.createInvitationCode).toHaveBeenLastCalledWith(expect.anything(), expect.anything(), null);
    expect(clipboard.writeTextToClipboard).not.toHaveBeenCalled();
    await store.submit({ kind: "issueCode", level: "full_access", accessEndsAt: null, share: null, delivery: "list" });
    const fullAccessExpiry = api.createInvitationCode.mock.lastCall?.[2];
    expect(typeof fullAccessExpiry).toBe("string");
    expect(Date.parse(String(fullAccessExpiry)) - Date.now()).toBeGreaterThan(23 * 3_600_000);
    expect(Date.parse(String(fullAccessExpiry)) - Date.now()).toBeLessThanOrEqual(24 * 3_600_000);
    expect(store.state).toMatchObject({ result: { kind: "none" } });
    store.close();
  });

  it("names the person in the toast after offering ownership", async () => {
    api.loadScopeAccess.mockResolvedValue(access({ members: [member("k", false, "Ana")] }));
    api.transferOwnership.mockResolvedValue(undefined);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    await store.submit({ kind: "transferOwnership", personKey: "k" });
    expect(store.toast).toMatchObject({ kind: "ownershipOffered", name: "Ana" });
    store.close();
  });

  it("ignores changes while sharing is finishing", async () => {
    api.loadScopeAccess.mockResolvedValue(access({ sharing: "pending" }));
    const store = await sharing();
    store.open(projectOne);
    await settle();
    expect(await store.submit(invite(null))).toBe("ignored");
    expect(api.issueInvitation).not.toHaveBeenCalled();
    store.close();
  });

  it("reads the list again after a change event that arrived during a change", async () => {
    const removal = deferred<undefined>();
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockResolvedValueOnce(access()).mockResolvedValueOnce(access({ restricted: true }));
    api.removeMember.mockReturnValue(removal.promise);
    const store = await sharing();
    store.open(projectOne);
    await settle();
    const done = store.submit({ kind: "remove", personKey: "k" });
    changed();
    removal.resolve(undefined);
    await done;
    await settle();
    expect(api.loadScopeAccess).toHaveBeenCalledTimes(3);
    expect(store.access?.restricted).toBe(true);
    store.close();
  });

  it("lets only the latest quiet refresh land", async () => {
    const older = deferred<ScopeAccess>();
    api.loadScopeAccess.mockResolvedValueOnce(access()).mockReturnValueOnce(older.promise).mockResolvedValueOnce(access({ restricted: true }));
    const store = await sharing();
    store.open(projectOne);
    await settle();
    changed();
    changed();
    await settle();
    older.resolve(access());
    await settle();
    expect(store.access?.restricted).toBe(true);
    store.close();
  });
});

describe("finishing a share", () => {
  it("says sharing didn't finish once the bound passes, and a retry runs sync and reads the list again", async () => {
    vi.useFakeTimers();
    try {
      api.loadScopeAccess.mockResolvedValueOnce(access({ sharing: "pending" })).mockResolvedValueOnce(access());
      sync.syncNow.mockResolvedValue(undefined);
      const store = await sharing();
      store.open(projectOne);
      await vi.advanceTimersByTimeAsync(0);
      expect(store.state).toMatchObject({ phase: "ready", result: { kind: "none" } });
      await vi.advanceTimersByTimeAsync(SHARE_FINISH_TIMEOUT_MS - 1);
      expect(store.state).toMatchObject({ result: { kind: "none" } });
      await vi.advanceTimersByTimeAsync(1);
      expect(store.state).toMatchObject({ phase: "ready", result: { kind: "finishStalled" } });
      expect(store.canRetry).toBe(true);
      store.retry();
      expect(store.pending).toEqual({ kind: "finishSharing" });
      await vi.advanceTimersByTimeAsync(0);
      expect(sync.syncNow).toHaveBeenCalledTimes(1);
      expect(store.state).toMatchObject({ phase: "ready", access: { sharing: "shared" }, result: { kind: "none" } });
      store.close();
    } finally {
      vi.useRealTimers();
    }
  });

  it.each(["not_shared", "relay_unavailable"] as const)("bounds a finishing share whose first invite failed with %s", async (code) => {
    vi.useFakeTimers();
    try {
      api.loadScopeAccess.mockResolvedValueOnce(privateAccess()).mockResolvedValue(access({ sharing: "pending" }));
      api.shareSummary.mockResolvedValue(counts);
      api.shareScope.mockResolvedValue({ earlierShares: [], removedAgents: 0 });
      api.issueInvitation.mockRejectedValue({ code, message: "x" });
      const store = await sharing();
      store.open(projectOne);
      await vi.advanceTimersByTimeAsync(0);
      await store.submit(invite("inherit"));
      expect(store.access?.sharing).toBe("pending");
      expect(store.failure?.error.code).toBe(code === "not_shared" ? undefined : code);
      await vi.advanceTimersByTimeAsync(SHARE_FINISH_TIMEOUT_MS);
      expect(store.state).toMatchObject({ phase: "ready", result: { kind: "finishStalled" } });
      store.close();
    } finally {
      vi.useRealTimers();
    }
  });

  it("never reports a stall after the dialog closed or the share finished", async () => {
    vi.useFakeTimers();
    try {
      api.loadScopeAccess.mockResolvedValueOnce(access({ sharing: "pending" })).mockResolvedValueOnce(access());
      const store = await sharing();
      store.open(projectOne);
      await vi.advanceTimersByTimeAsync(0);
      changed();
      await vi.advanceTimersByTimeAsync(SHARE_FINISH_TIMEOUT_MS * 2);
      expect(store.state).toMatchObject({ phase: "ready", access: { sharing: "shared" }, result: { kind: "none" } });
      store.close();
      api.loadScopeAccess.mockResolvedValueOnce(access({ sharing: "pending" }));
      store.open(projectOne);
      await vi.advanceTimersByTimeAsync(0);
      store.close();
      await vi.advanceTimersByTimeAsync(SHARE_FINISH_TIMEOUT_MS * 2);
      expect(store.state.phase).toBe("closed");
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});
