import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeInvitation, ScopeMember } from "$lib/api/collaboration";
import { capabilitiesForLevel } from "$lib/components/contacts/model";
import { buildAccessView, clampEndsAt, memberChangesWait, grantableLevelsFor, groupAccessRows, inviteLevelFor, projectGuests, readOnlyRow } from "./access-list";

function member(partial: Partial<ScopeMember> & { personKey: string }): ScopeMember {
  return {
    personId: `person:${partial.personKey}`,
    name: partial.personKey,
    hue: 10,
    nameSource: "contact",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_edit",
    capabilities: ["comment", "edit_tasks", "edit_notes"],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...partial,
  };
}

function invitation(partial: Partial<ScopeInvitation> & { id: string; inviteeKey: string }): ScopeInvitation {
  return { name: null, hue: 20, capabilities: ["comment"], state: "pending", expiresAt: null, ...partial };
}

function access(partial: Partial<ScopeAccess>): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: ["manage_members", "invite", "manage_space"],
    isOwner: false,
    members: [],
    invitations: [],
    restricted: false,
    anchoredHere: true,
    childSpacesOpen: true,
    invitationsReady: true,
    isChild: false,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
    ...partial,
  };
}

describe("buildAccessView", () => {
  it("orders owner, direct, pending, invited, inherited, then expired", () => {
    const view = buildAccessView(
      access({
        members: [
          member({ personKey: "expired", status: "expired" }),
          member({ personKey: "inherited", source: "inherited" }),
          member({ personKey: "direct" }),
          member({ personKey: "pending", status: "pending", level: null }),
          member({ personKey: "owner", source: "owner", level: "owner" }),
        ],
        invitations: [invitation({ id: "a".repeat(32), inviteeKey: "invited" })],
      }),
    );
    expect(view.rows.map((row) => row.personKey)).toEqual(["owner", "direct", "pending", "invited", "inherited", "expired"]);
  });

  it("omits removed people and invitations that are not pending or already became members", () => {
    const view = buildAccessView(
      access({
        members: [member({ personKey: "gone", status: "removed" }), member({ personKey: "joined" })],
        invitations: [
          invitation({ id: "a".repeat(32), inviteeKey: "joined" }),
          invitation({ id: "b".repeat(32), inviteeKey: "revoked", state: "revoked" }),
          invitation({ id: "c".repeat(32), inviteeKey: "accepted", state: "accepted" }),
        ],
      }),
    );
    expect(view.rows.map((row) => row.personKey)).toEqual(["joined"]);
  });

  it("lets a manager change and remove people added here, but never the owner or inherited people", () => {
    const view = buildAccessView(
      access({
        members: [
          member({ personKey: "owner", source: "owner", level: "owner" }),
          member({ personKey: "direct" }),
          member({ personKey: "inherited", source: "inherited" }),
        ],
      }),
    );
    const byKey = Object.fromEntries(view.rows.map((row) => [row.personKey, row.actions]));
    expect(byKey.direct).toEqual({ setLevel: true, setEndDate: true, remove: true, withdraw: false, restore: false, transfer: "none" });
    expect(byKey.owner).toEqual({ setLevel: false, setEndDate: false, remove: false, withdraw: false, restore: false, transfer: "none" });
    expect(byKey.inherited).toEqual({ setLevel: false, setEndDate: false, remove: false, withdraw: false, restore: false, transfer: "none" });
  });

  it("gives a member who cannot manage no actions except leaving", () => {
    const view = buildAccessView(
      access({
        ownCapabilities: ["comment"],
        members: [member({ personKey: "me", isSelf: true }), member({ personKey: "other" })],
      }),
    );
    const byKey = Object.fromEntries(view.rows.map((row) => [row.personKey, row.actions]));
    expect(byKey.me).toEqual({ setLevel: false, setEndDate: false, remove: true, withdraw: false, restore: false, transfer: "none" });
    expect(byKey.other.remove).toBe(false);
    expect(view.canInvite).toBe(false);
    expect(view.canManageMembers).toBe(false);
  });

  it("does not let a manager change their own level", () => {
    const view = buildAccessView(access({ members: [member({ personKey: "me", isSelf: true })] }));
    expect(view.rows[0].actions.setLevel).toBe(false);
    expect(view.rows[0].actions.remove).toBe(true);
  });

  it("offers withdrawing a pending invitation to someone who may invite", () => {
    const rows = buildAccessView(access({ invitations: [invitation({ id: "a".repeat(32), inviteeKey: "x" })] })).rows;
    expect(rows[0]).toMatchObject({ kind: "invited", invitationId: "a".repeat(32) });
    expect(rows[0].actions.withdraw).toBe(true);
  });

  it("derives permissions from capabilities, with the owner holding all", () => {
    expect(buildAccessView(access({ ownCapabilities: ["invite"] }))).toMatchObject({
      canInvite: true,
      canManageMembers: false,
    });
    expect(buildAccessView(access({ ownCapabilities: [], isOwner: true }))).toMatchObject({
      canInvite: true,
      canManageMembers: true,
      canStopSharing: false,
    });
  });

  it("offers to stop sharing only while someone was given access or is invited", () => {
    const alone = buildAccessView(access({ isOwner: true, members: [], invitations: [] }));
    expect(alone).toMatchObject({ canStopSharing: false, sharedWithOthers: false });
    const invited = buildAccessView(access({ isOwner: true, members: [], invitations: [invitation({ id: "a".repeat(32), inviteeKey: "x" })] }));
    expect(invited).toMatchObject({ canStopSharing: true, sharedWithOthers: true });
  });

  it("lets the first invite share a private scope at any level, from this device", () => {
    const view = buildAccessView(
      access({ sharing: "private", ownCapabilities: [], members: [], invitations: [], anchoredHere: false }),
    );
    expect(view).toMatchObject({ rows: [], canInvite: true, anchoredHere: true, canStopSharing: false, canTransfer: false });
    expect(view.grantableLevels).toEqual(["can_view", "can_comment", "can_edit", "full_access"]);
  });

  it("offers no invite while a share is still finishing", () => {
    expect(buildAccessView(access({ sharing: "pending", members: [], invitations: [] })).canInvite).toBe(false);
  });

  it("offers restoring an expired person instead of a level change", () => {
    const [row] = buildAccessView(access({ members: [member({ personKey: "old", status: "expired" })] })).rows;
    expect(row.actions).toMatchObject({ setLevel: false, setEndDate: false, restore: true, remove: true });
  });

  it("carries the expiry of an invitation", () => {
    const [row] = buildAccessView(
      access({ invitations: [invitation({ id: "a".repeat(32), inviteeKey: "x", expiresAt: "2026-12-05T00:00:00.000Z" })] }),
    ).rows;
    expect(row.expiresAt).toBe("2026-12-05T00:00:00.000Z");
  });

  it("shows general access only for a child space, read-only with its fixed mode", () => {
    expect(buildAccessView(access({ members: [member({ personKey: "a" })] })).showGeneralAccess).toBe(false);
    expect(buildAccessView(access({ members: [member({ personKey: "a", source: "inherited" })] })).showGeneralAccess).toBe(false);
    expect(buildAccessView(access({ restricted: true, isChild: true }))).toMatchObject({ showGeneralAccess: true, restricted: true });
    expect(buildAccessView(access({ isChild: true }))).toMatchObject({ showGeneralAccess: true, restricted: false });
  });

  it("offers no way to flip the membership of a space", () => {
    expect(Object.keys(buildAccessView(access({ isChild: true, isOwner: true })))).not.toContain("canRestrict");
  });

  it("captions an inherited person with the parent title and keeps null when it is unknown", () => {
    const view = buildAccessView(
      access({
        members: [
          member({ personKey: "a", source: "inherited", parentTitle: "Garden" }),
          member({ personKey: "b", source: "inherited", parentTitle: null }),
          member({ personKey: "c", parentTitle: "Ignored" }),
        ],
      }),
    );
    const byKey = Object.fromEntries(view.rows.map((row) => [row.personKey, row.parentTitle]));
    expect(byKey).toEqual({ a: "Garden", b: null, c: null });
    expect(view.parentTitle).toBe("Garden");
    expect(buildAccessView(access({ members: [member({ personKey: "b", source: "inherited" })] })).parentTitle).toBeNull();
  });

  it("shows general access on a child scope even with nobody inherited yet", () => {
    expect(buildAccessView(access({ isChild: true })).showGeneralAccess).toBe(true);
  });

  it("offers ownership transfer only to the owner, ready for full access and disabled below it", () => {
    const members = [
      member({ personKey: "full", level: "full_access", capabilities: ["comment"] }),
      member({ personKey: "edit" }),
      member({ personKey: "inheritedFull", source: "inherited", level: "full_access" }),
      member({ personKey: "me", level: "full_access", isSelf: true }),
    ];
    const asOwner = buildAccessView(access({ isOwner: true, ownCapabilities: [], members }));
    const byKey = Object.fromEntries(asOwner.rows.map((row) => [row.personKey, row.actions.transfer]));
    expect(byKey).toEqual({ full: "ready", edit: "needsFullAccess", inheritedFull: "none", me: "none" });
    expect(asOwner.canTransfer).toBe(true);
    const asManager = buildAccessView(access({ members }));
    expect(asManager.rows.every((row) => row.actions.transfer === "none")).toBe(true);
    expect(asManager.canTransfer).toBe(false);
  });

  it("limits the grantable levels to the viewer's own capabilities", () => {
    expect(grantableLevelsFor(access({ isOwner: true, ownCapabilities: [] }))).toEqual(["can_view", "can_comment", "can_edit", "full_access"]);
    expect(grantableLevelsFor(access({ ownCapabilities: ["comment", "manage_members"] }))).toEqual(["can_view", "can_comment"]);
    expect(grantableLevelsFor(access({ ownCapabilities: [] }))).toEqual(["can_view"]);
  });

  it("reports the viewer's own end date and the anchoring flag", () => {
    const view = buildAccessView(
      access({
        anchoredHere: false,
        childSpacesOpen: true,
        invitationsReady: true,
        members: [member({ personKey: "me", isSelf: true, accessEndsAt: "2026-12-05T00:00:00.000Z" })],
      }),
    );
    expect(view.ownAccessEndsAt).toBe("2026-12-05T00:00:00.000Z");
    expect(view.anchoredHere).toBe(false);
    expect(buildAccessView(access({ isOwner: true })).ownAccessEndsAt).toBeNull();
  });

  it("never lets a granted end outlast the viewer's own end", () => {
    const own = "2026-12-05T00:00:00.000Z";
    expect(clampEndsAt(null, null)).toBeNull();
    expect(clampEndsAt("2027-01-01T00:00:00.000Z", null)).toBe("2027-01-01T00:00:00.000Z");
    expect(clampEndsAt(null, own)).toBe(own);
    expect(clampEndsAt("2027-01-01T00:00:00.000Z", own)).toBe(own);
    expect(clampEndsAt("2026-12-01T00:00:00.000Z", own)).toBe("2026-12-01T00:00:00.000Z");
  });

  it("shows an asked-for access as applied and says it waits until the list reflects it", () => {
    const read = access({ members: [member({ personKey: "bob", level: "can_comment", capabilities: ["comment"] }), member({ personKey: "carol" })] });
    const view = buildAccessView(read, { bob: { kind: "access", capabilities: capabilitiesForLevel("can_view"), accessEndsAt: null } });
    expect(view.rows.find((row) => row.personKey === "bob")).toMatchObject({ level: "can_view", capabilities: [], waiting: "access" });
    expect(view.rows.find((row) => row.personKey === "carol")).toMatchObject({ level: "can_edit", waiting: null });
  });

  it("shows a restored person active again and a person on the way out with no further change", () => {
    const now = Date.parse("2026-12-04T12:00:00Z");
    const read = access({ members: [member({ personKey: "bob", status: "expired" }), member({ personKey: "carol" })] });
    const view = buildAccessView(read, {
      bob: { kind: "access", capabilities: ["comment"], accessEndsAt: "2026-12-10T00:00:00Z" },
      carol: { kind: "remove" },
    }, now);
    expect(view.rows.find((row) => row.personKey === "bob")).toMatchObject({ kind: "direct", waiting: "access" });
    expect(view.rows.find((row) => row.personKey === "carol")).toMatchObject({
      waiting: "remove",
      actions: { setLevel: false, setEndDate: false, remove: false, withdraw: false, restore: false, transfer: "none" },
    });
  });
});

describe("inviteLevelFor", () => {
  it("invites at the default level when the viewer may grant it", () => {
    expect(inviteLevelFor(["can_view", "can_comment", "can_edit", "full_access"])).toBe("can_edit");
  });

  it("caps the default at the highest level below it the viewer may grant", () => {
    expect(inviteLevelFor(["can_view", "can_comment"])).toBe("can_comment");
    expect(inviteLevelFor(["can_view"])).toBe("can_view");
  });

  it("falls back to the lowest grantable level when none is below the default, and to none without levels", () => {
    expect(inviteLevelFor(["full_access"])).toBe("full_access");
    expect(inviteLevelFor([])).toBeNull();
  });
});

describe("readOnlyRow", () => {
  it("turns off every change a row offered and keeps what it shows", () => {
    const view = buildAccessView(access({ isOwner: true, members: [member({ personKey: "ana" })] }));
    const row = view.rows.find((entry) => entry.personKey === "ana");
    expect(row?.actions.remove).toBe(true);
    if (row === undefined) return;
    const shown = readOnlyRow(row);
    expect(shown.actions).toEqual({ setLevel: false, setEndDate: false, remove: false, withdraw: false, restore: false, transfer: "none" });
    expect(shown.level).toBe(row.level);
  });
});

describe("groupAccessRows", () => {
  it("groups people with access, people still joining or invited, and ended access, leaving out empty groups", () => {
    const view = buildAccessView(
      access({
        members: [
          member({ personKey: "expired", status: "expired" }),
          member({ personKey: "inherited", source: "inherited" }),
          member({ personKey: "pending", status: "pending", level: null }),
          member({ personKey: "owner", source: "owner", level: "owner" }),
        ],
        invitations: [invitation({ id: "a".repeat(32), inviteeKey: "invited" })],
      }),
    );
    expect(groupAccessRows(view.rows).map((group) => [group.kind, group.rows.map((row) => row.personKey)])).toEqual([
      ["active", ["owner", "inherited"]],
      ["waiting", ["pending", "invited"]],
      ["ended", ["expired"]],
    ]);
    expect(groupAccessRows(buildAccessView(access({ members: [member({ personKey: "solo" })] })).rows).map((group) => group.kind)).toEqual(["active"]);
    expect(groupAccessRows([])).toEqual([]);
  });
});

describe("projectGuests", () => {
  const project = access({
    members: [member({ personKey: "ana" }), member({ personKey: "left", status: "expired" }), member({ personKey: "gone", status: "removed" })],
  });

  it("lists people who reach items inside the project without being its members, once each with every item", () => {
    const guests = projectGuests(project, [
      { title: "Plan", access: access({ members: [member({ personKey: "ana" }), member({ personKey: "bea", source: "owner" }), member({ personKey: "gone" })] }) },
      { title: "Notes", access: access({ members: [member({ personKey: "bea" }), member({ personKey: "cy", name: null })] }) },
    ]);
    expect(guests.map((guest) => [guest.personKey, guest.name, guest.items])).toEqual([
      ["bea", "bea", ["Plan", "Notes"]],
      ["gone", "gone", ["Plan"]],
      ["cy", null, ["Notes"]],
    ]);
  });

  it("leaves out project members in any state but removed, and people whose access to the item is not active", () => {
    const guests = projectGuests(project, [
      {
        title: "Plan",
        access: access({
          members: [member({ personKey: "left" }), member({ personKey: "joining", status: "pending" }), member({ personKey: "over", status: "expired" })],
        }),
      },
    ]);
    expect(guests).toEqual([]);
    expect(projectGuests(project, [])).toEqual([]);
  });
});

describe("memberChangesWait", () => {
  const waiting = { bob: { kind: "access", capabilities: ["comment"], accessEndsAt: null } } as const;

  it("is true while a change waits for an anchor on another computer", () => {
    const read = access({ anchoredHere: false, members: [member({ personKey: "bob" })] });
    expect(memberChangesWait(buildAccessView(read, waiting))).toBe(true);
    expect(memberChangesWait(buildAccessView(read, { bob: { kind: "remove" } }))).toBe(true);
  });

  it("is false when nothing waits or this computer anchors the scope", () => {
    expect(memberChangesWait(buildAccessView(access({ anchoredHere: false, members: [member({ personKey: "bob" })] })))).toBe(false);
    expect(memberChangesWait(buildAccessView(access({ anchoredHere: true, members: [member({ personKey: "bob" })] }), waiting))).toBe(false);
  });
});
