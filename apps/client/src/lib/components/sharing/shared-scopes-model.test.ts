import { describe, expect, it } from "vitest";
import type { ReceivedInvitation, SharedScope } from "$lib/api/collaboration";
import { can, indexSharedScopes, listsSharedShells, sharedBadge, sharedBadgeLabel, sharedWithMe, sharedWithMeEntries } from "./shared-scopes-model";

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
const ALLOWED = { state: "allowed" } as const;

describe("can", () => {
  it("answers unknown before a trusted list exists, so a write guard fails closed", () => {
    expect(can(null, [page], "comment")).toEqual({ state: "unknown" });
    expect(can(null, [{ kind: "project", rootKey: "p1" }], "manage_space")).toEqual({ state: "unknown" });
  });

  it("allows everything on an item with no shared root in its chain", () => {
    expect(can(indexSharedScopes([]), [page], "manage_space")).toEqual(ALLOWED);
    expect(can(indexSharedScopes([root({ rootKey: "other" })]), [page, { kind: "notes_folder", rootKey: "f1" }], "edit_notes")).toEqual(ALLOWED);
  });

  it("allows what the active person holds and refuses the rest as not granted", () => {
    const index = indexSharedScopes([root()]);
    expect(can(index, [page], "comment")).toEqual(ALLOWED);
    expect(can(index, [page], "edit_notes")).toEqual({ state: "refused", reason: "not_granted" });
  });

  it("answers a descendant from the shared root its chain reaches", () => {
    const index = indexSharedScopes([root({ kind: "project", rootKey: "p1", ownCapabilities: ["comment"] })]);
    const child = [{ kind: "notes_page", rootKey: "n9" }, { kind: "notes_folder", rootKey: "f9" }, { kind: "project", rootKey: "p1" }] as const;
    expect(can(index, child, "comment")).toEqual(ALLOWED);
    expect(can(index, child, "edit_notes")).toEqual({ state: "refused", reason: "not_granted" });
  });

  it("lets the nearest shared root decide when the chain names more than one", () => {
    const index = indexSharedScopes([
      root({ kind: "notes_folder", rootKey: "f1", ownStatus: "expired", ownCapabilities: [] }),
      root({ kind: "project", rootKey: "p1", ownCapabilities: ["edit_notes"] }),
    ]);
    const chain = [page, { kind: "notes_folder", rootKey: "f1" }, { kind: "project", rootKey: "p1" }] as const;
    expect(can(index, chain, "edit_notes")).toEqual({ state: "refused", reason: "expired" });
  });

  it("keeps the same key apart across kinds", () => {
    const index = indexSharedScopes([root({ kind: "notes_folder" })]);
    expect(can(index, [page], "edit_notes")).toEqual(ALLOWED);
  });

  it.each([
    ["a finishing share", root({ sharing: "pending", ownStatus: null, ownCapabilities: [] }), "pending"],
    ["ended access", root({ ownStatus: "expired", ownCapabilities: [] }), "expired"],
    ["a removed person", root({ ownStatus: "removed", ownCapabilities: [] }), "removed"],
    ["a person the space does not list", root({ ownStatus: null, ownCapabilities: [] }), "not_member"],
    ["a person still being admitted", root({ ownStatus: "pending", ownCapabilities: [] }), "not_member"],
  ] as const)("refuses %s", (_label, shared, reason) => {
    expect(can(indexSharedScopes([shared]), [page], "comment")).toEqual({ state: "refused", reason });
  });
});

describe("sharedBadge", () => {
  it("marks owned and joined roots with the count of other people", () => {
    expect(sharedBadge(indexSharedScopes([root({ isOwner: true, otherPeople: 3 })]), page)).toEqual({ owned: true, otherPeople: 3, pending: false });
    expect(sharedBadge(indexSharedScopes([root()]), page)).toEqual({ owned: false, otherPeople: 1, pending: false });
  });

  it("leaves an own root unmarked while nobody else has access, such as after sharing stops", () => {
    expect(sharedBadge(indexSharedScopes([root({ isOwner: true, otherPeople: 0 })]), page)).toBeNull();
    expect(sharedBadge(indexSharedScopes([root({ isOwner: true, otherPeople: 0, sharing: "pending" })]), page)?.pending).toBe(true);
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

describe("sharedWithMeEntries", () => {
  const rows = sharedWithMe(
    [
      root({ rootKey: "here" }),
      root({ rootKey: "elsewhere" }),
      root({ rootKey: "shell", heldWithoutParent: true }),
      root({ rootKey: "gone", ownStatus: "expired", heldWithoutParent: true }),
      root({ rootKey: "gone-elsewhere", ownStatus: "expired" }),
    ],
    [invitation({ scopeKind: "notes_page" })],
    ["notes_page"],
  );

  it("opens rows this sidebar holds, leaves rows another sidebar holds to it, and keeps every ended row as text", () => {
    const entries = sharedWithMeEntries(rows, (row) => row.rootKey === "here");
    expect(entries.map((entry) => [entry.row.key, entry.action, entry.action === "inform" ? entry.note : null])).toEqual([
      ["root:notes_page:here", "open", null],
      ["root:notes_page:shell", "inform", "notOpenable"],
      ["root:notes_page:gone", "inform", "ended"],
      ["root:notes_page:gone-elsewhere", "inform", "ended"],
      ["joining:0123456789abcdef0123456789abcdef", "inform", "joining"],
    ]);
  });

  it("never opens an ended row, even one this sidebar holds", () => {
    const entries = sharedWithMeEntries(rows, () => true);
    expect(entries.filter((entry) => entry.row.status === "ended").map((entry) => entry.action)).toEqual(["inform", "inform"]);
    expect(entries.filter((entry) => entry.action === "open").map((entry) => entry.row.rootKey)).toEqual(["here", "elsewhere", "shell"]);
  });

  it("lists roots held without their parent only in the one sidebar that lists them", () => {
    const home = sharedWithMeEntries(rows, (row) => row.heldWithoutParent || row.rootKey === "here", true);
    expect(home.filter((entry) => entry.row.heldWithoutParent).map((entry) => [entry.row.rootKey, entry.action])).toEqual([
      ["shell", "open"],
      ["gone", "inform"],
    ]);
    const other = sharedWithMeEntries(rows, (row) => row.heldWithoutParent || row.rootKey === "elsewhere", false);
    expect(other.map((entry) => entry.row.key)).toEqual([
      "root:notes_page:elsewhere",
      "root:notes_page:gone-elsewhere",
      "joining:0123456789abcdef0123456789abcdef",
    ]);
  });
});

describe("listsSharedShells", () => {
  it("places shared pages held without their project in the first sidebar project only", () => {
    expect(listsSharedShells("p1", "p1")).toBe(true);
    expect(listsSharedShells("p2", "p1")).toBe(false);
  });

  it("places them in the unscoped Notes home only when the vault has no projects", () => {
    expect(listsSharedShells(null, null)).toBe(true);
    expect(listsSharedShells(null, "p1")).toBe(false);
    expect(listsSharedShells("p1", null)).toBe(false);
  });
});
