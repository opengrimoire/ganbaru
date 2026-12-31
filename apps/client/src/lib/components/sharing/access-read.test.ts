import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeMember } from "$lib/api/collaboration";
import { IDLE_ACCESS_READ, beginAccessRead, settleAccessRead, shareEntryView } from "./access-read";

function access(overrides: Partial<ScopeAccess> = {}): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: [],
    isOwner: true,
    members: [],
    invitations: [],
    restricted: false,
    anchoredHere: true,
    childSpacesOpen: false,
    invitationsReady: true,
    isChild: false,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
    ...overrides,
  };
}

function member(personKey: string, overrides: Partial<ScopeMember> = {}): ScopeMember {
  return {
    personKey,
    personId: `person:${personKey}`,
    name: personKey,
    hue: 10,
    nameSource: "contact",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_view",
    capabilities: [],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...overrides,
  };
}

const page = { kind: "notes_page", rootKey: "n1" } as const;
const other = { kind: "notes_page", rootKey: "n2" } as const;

describe("access read", () => {
  it("lands the answer of the newest read for the same scope", () => {
    const loading = beginAccessRead(IDLE_ACCESS_READ, page, 1);
    expect(settleAccessRead(loading, page, 1, { ok: true, access: access() })).toMatchObject({ phase: "loaded", scope: page });
  });

  it("drops an answer for an older token or another scope", () => {
    const first = beginAccessRead(IDLE_ACCESS_READ, page, 1);
    const second = beginAccessRead(first, other, 2);
    expect(settleAccessRead(second, page, 1, { ok: true, access: access() })).toBe(second);
    expect(settleAccessRead(second, other, 1, { ok: true, access: access() })).toBe(second);
    const loaded = settleAccessRead(second, other, 2, { ok: false, code: "failed" });
    expect(loaded).toEqual({ phase: "failed", scope: other, code: "failed" });
    expect(settleAccessRead(loaded, other, 2, { ok: true, access: access() })).toBe(loaded);
  });

  it("keeps the last answer on screen while the same scope reloads, but not across scopes", () => {
    const loaded = settleAccessRead(beginAccessRead(IDLE_ACCESS_READ, page, 1), page, 1, { ok: true, access: access() });
    const reloading = beginAccessRead(loaded, page, 2);
    expect(shareEntryView(reloading).showButton).toBe(true);
    expect(shareEntryView(beginAccessRead(reloading, page, 3)).access).not.toBeNull();
    expect(shareEntryView(beginAccessRead(loaded, other, 2)).access).toBeNull();
  });
});

describe("share entry view", () => {
  const loaded = (value: ScopeAccess) => settleAccessRead(beginAccessRead(IDLE_ACCESS_READ, page, 1), page, 1, { ok: true, access: value });

  it("hides the button for a private scope something blocks, and shows it when nothing does", () => {
    expect(shareEntryView(loaded(access({ sharing: "private", isOwner: false, shareBlock: "not_shareable" }))).showButton).toBe(false);
    expect(shareEntryView(loaded(access({ sharing: "private", isOwner: false }))).showButton).toBe(true);
    expect(shareEntryView(loaded(access({ sharing: "pending", isOwner: false }))).showButton).toBe(true);
  });

  it("shows a failure with a retry, except on a device that never shares", () => {
    const failed = (code: "failed" | "desktop_only") => settleAccessRead(beginAccessRead(IDLE_ACCESS_READ, page, 1), page, 1, { ok: false, code });
    expect(shareEntryView(failed("failed"))).toMatchObject({ failure: "failed", showButton: false });
    expect(shareEntryView(failed("desktop_only"))).toMatchObject({ failure: null, showButton: false });
    expect(shareEntryView(IDLE_ACCESS_READ)).toMatchObject({ failure: null, showButton: false, people: [] });
  });

  it("keeps a failure in place while its retry runs, then clears it once the answer lands", () => {
    const failed = settleAccessRead(beginAccessRead(IDLE_ACCESS_READ, page, 1), page, 1, { ok: false, code: "failed" });
    const retrying = beginAccessRead(failed, page, 2);
    expect(shareEntryView(retrying)).toMatchObject({ failure: "failed", showButton: false, access: null });
    expect(shareEntryView(settleAccessRead(retrying, page, 2, { ok: true, access: access() }))).toMatchObject({ failure: null, showButton: true });
    expect(shareEntryView(beginAccessRead(failed, other, 2))).toMatchObject({ failure: null });
  });

  it("shows no failure while a loaded scope reloads", () => {
    expect(shareEntryView(beginAccessRead(loaded(access()), page, 2))).toMatchObject({ failure: null, showButton: true });
  });

  it("stacks the other active people and counts the ones it leaves out", () => {
    const members = [
      member("self", { isSelf: true }),
      member("a"),
      member("b", { status: "expired" }),
      member("c"),
      member("d", { status: "removed" }),
      member("e"),
      member("f"),
    ];
    const view = shareEntryView(loaded(access({ members })));
    expect(view.people.map((person) => person.personKey)).toEqual(["a", "c", "e"]);
    expect(view.morePeople).toBe(1);
    expect(shareEntryView(loaded(access({ members })), 5).morePeople).toBe(0);
  });
});
