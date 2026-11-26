import { describe, expect, it } from "vitest";
import type { ReceivedInvitation, SharedScope } from "$lib/api/collaboration";
import { can, indexSharedScopes, sharedBadge, sharedBadgeLabel, sharedWithMe } from "./shared-scopes-model";

function root(overrides: Partial<SharedScope> = {}): SharedScope {
  return {
    kind: "notes_page",
    rootKey: "n1",
    sharing: "shared",
    isOwner: false,
    ownStatus: "active",
    ownCapabilities: ["comment"],
    otherPeople: 1,
    title: "Trip plans",
    heldWithoutParent: false,
    contextTitle: null,
    ...overrides,
  };
}

function invitation(overrides: Partial<ReceivedInvitation> = {}): ReceivedInvitation {
  return {
    id: "0123456789abcdef0123456789abcdef",
    title: "Garden",
    inviterKey: "a".repeat(43),
    inviterName: "Ada",
    scopeKind: "project",
    capabilities: ["comment"],
    accessEndsAt: null,
    expiresAt: "2026-12-01T10:00:00.000Z" as ReceivedInvitation["expiresAt"],
    state: "accepted",
    held: false,
    verificationCode: null,
    join: { status: "waiting", end: null, onThisDevice: true },
    ...overrides,
  };
}

const page = { kind: "notes_page", rootKey: "n1" } as const;

describe("can", () => {
  it("allows everything on a private root", () => {
    expect(can(indexSharedScopes([]), page, "manage_space")).toEqual({ allowed: true });
    expect(can(indexSharedScopes([root({ rootKey: "other" })]), page, "edit_notes")).toEqual({ allowed: true });
  });

  it("allows what the active person holds and refuses the rest as not granted", () => {
    const index = indexSharedScopes([root()]);
    expect(can(index, page, "comment")).toEqual({ allowed: true });
    expect(can(index, page, "edit_notes")).toEqual({ allowed: false, reason: "not_granted" });
  });

  it("keeps the same key apart across kinds", () => {
    const index = indexSharedScopes([root({ kind: "notes_folder" })]);
    expect(can(index, page, "edit_notes")).toEqual({ allowed: true });
  });

  it.each([
    ["a finishing share", root({ sharing: "pending", ownStatus: null, ownCapabilities: [] }), "pending"],
    ["ended access", root({ ownStatus: "expired", ownCapabilities: [] }), "expired"],
    ["a removed person", root({ ownStatus: "removed", ownCapabilities: [] }), "removed"],
    ["a person the space does not list", root({ ownStatus: null, ownCapabilities: [] }), "not_member"],
    ["a person still being admitted", root({ ownStatus: "pending", ownCapabilities: [] }), "not_member"],
  ] as const)("refuses %s", (_label, shared, reason) => {
    expect(can(indexSharedScopes([shared]), page, "comment")).toEqual({ allowed: false, reason });
  });
});

describe("sharedBadge", () => {
  it("marks owned and joined roots with the count of other people", () => {
    expect(sharedBadge(indexSharedScopes([root({ isOwner: true, otherPeople: 3 })]), page)).toEqual({ owned: true, otherPeople: 3, pending: false });
    expect(sharedBadge(indexSharedScopes([root()]), page)).toEqual({ owned: false, otherPeople: 1, pending: false });
  });

  it("marks a finishing share and hides private and removed roots", () => {
    expect(sharedBadge(indexSharedScopes([root({ sharing: "pending", ownStatus: null })]), page)?.pending).toBe(true);
    expect(sharedBadge(indexSharedScopes([]), page)).toBeNull();
    expect(sharedBadge(indexSharedScopes([root({ ownStatus: "removed" })]), page)).toBeNull();
  });
});

describe("sharedBadgeLabel", () => {
  it("says a share is finishing before saying who shared it", () => {
    expect(sharedBadgeLabel({ owned: true, otherPeople: 0, pending: true })).toBe("finishing");
    expect(sharedBadgeLabel({ owned: false, otherPeople: 2, pending: true })).toBe("finishing");
  });

  it("tells a root the person shares from one shared with them", () => {
    expect(sharedBadgeLabel({ owned: true, otherPeople: 2, pending: false })).toBe("sharedByYou");
    expect(sharedBadgeLabel({ owned: false, otherPeople: 2, pending: false })).toBe("sharedWithYou");
  });
});

describe("sharedWithMe", () => {
  it("is empty without joined roots or joining invitations, so no heading shows", () => {
    expect(sharedWithMe([], [], ["project"])).toEqual([]);
    expect(sharedWithMe([root({ kind: "project", isOwner: true })], [], ["project"])).toEqual([]);
  });

  it("lists joined and ended roots of the sidebar's kinds and leaves out removed, pending, and other kinds", () => {
    const rows = sharedWithMe(
      [
        root({ rootKey: "n1" }),
        root({ rootKey: "n2", ownStatus: "expired" }),
        root({ rootKey: "n3", ownStatus: "removed" }),
        root({ rootKey: "n4", sharing: "pending", ownStatus: null }),
        root({ kind: "notes_folder", rootKey: "f1", heldWithoutParent: true, contextTitle: "Garden" }),
        root({ kind: "chat_channel", rootKey: "c1" }),
      ],
      [],
      ["notes_page", "notes_folder"],
    );
    expect(rows.map((row) => [row.rootKey, row.status])).toEqual([
      ["n1", "joined"],
      ["n2", "ended"],
      ["f1", "joined"],
    ]);
    expect(rows[2].contextTitle).toBe("Garden");
  });

  it("adds accepted invitations still joining after the joined roots, with nothing to open yet", () => {
    const rows = sharedWithMe(
      [root({ kind: "project", rootKey: "p1" })],
      [
        invitation(),
        invitation({ id: "1".repeat(32), state: "pending", join: null }),
        invitation({ id: "2".repeat(32), join: { status: "joined", end: null, onThisDevice: true } }),
        invitation({ id: "3".repeat(32), scopeKind: "chat_channel" }),
        invitation({ id: "4".repeat(32), scopeKind: null }),
      ],
      ["project"],
    );
    expect(rows.map((row) => [row.key, row.status, row.rootKey])).toEqual([
      ["root:project:p1", "joined", "p1"],
      ["joining:0123456789abcdef0123456789abcdef", "joining", null],
    ]);
    expect(rows[1].title).toBe("Garden");
  });
});
