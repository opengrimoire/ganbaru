import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeInvitation, ScopeMember } from "$lib/api/collaboration";
import { buildAccessView } from "./access-list";

function member(partial: Partial<ScopeMember> & { personKey: string }): ScopeMember {
  return {
    name: partial.personKey,
    hue: 10,
    nameSource: "contact",
    status: "active",
    source: "direct",
    level: "can_edit",
    capabilities: ["comment", "edit_tasks", "edit_notes"],
    accessEndsAt: null,
    isSelf: false,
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
    expect(byKey.direct).toEqual({ setLevel: true, setEndDate: true, remove: true, withdraw: false });
    expect(byKey.owner).toEqual({ setLevel: false, setEndDate: false, remove: false, withdraw: false });
    expect(byKey.inherited).toEqual({ setLevel: false, setEndDate: false, remove: false, withdraw: false });
  });

  it("gives a member who cannot manage no actions except leaving", () => {
    const view = buildAccessView(
      access({
        ownCapabilities: ["comment"],
        members: [member({ personKey: "me", isSelf: true }), member({ personKey: "other" })],
      }),
    );
    const byKey = Object.fromEntries(view.rows.map((row) => [row.personKey, row.actions]));
    expect(byKey.me).toEqual({ setLevel: false, setEndDate: false, remove: true, withdraw: false });
    expect(byKey.other.remove).toBe(false);
    expect(view.canInvite).toBe(false);
    expect(view.canManageMembers).toBe(false);
    expect(view.canRestrict).toBe(false);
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
      canRestrict: false,
    });
    expect(buildAccessView(access({ ownCapabilities: [], isOwner: true }))).toMatchObject({
      canInvite: true,
      canManageMembers: true,
      canRestrict: true,
      canStopSharing: true,
    });
  });

  it("grants nothing on a private scope", () => {
    const view = buildAccessView(access({ sharing: "private", ownCapabilities: [], members: [], invitations: [] }));
    expect(view).toMatchObject({ rows: [], canInvite: false, canRestrict: false, canStopSharing: false });
  });

  it("shows general access only where people come from a parent or the list is explicit", () => {
    expect(buildAccessView(access({ members: [member({ personKey: "a" })] })).showGeneralAccess).toBe(false);
    expect(buildAccessView(access({ members: [member({ personKey: "a", source: "inherited" })] })).showGeneralAccess).toBe(true);
    expect(buildAccessView(access({ restricted: true })).showGeneralAccess).toBe(true);
  });
});
