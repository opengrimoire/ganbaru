import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeMember } from "$lib/api/collaboration";
import { capabilitiesForLevel } from "$lib/components/contacts/model";
import {
  NO_REQUESTED_CHANGES,
  memberWithAccess,
  requestedChangeOf,
  settleRequestedChanges,
  withRequestedChange,
  type RequestedChanges,
} from "./requested-changes";

function member(partial: Partial<ScopeMember> & { personKey: string }): ScopeMember {
  return {
    personId: `person:${partial.personKey}`,
    name: partial.personKey,
    hue: 10,
    nameSource: "contact",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_comment",
    capabilities: ["comment"],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...partial,
  };
}

function access(members: ScopeMember[]): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: ["manage_members"],
    isOwner: true,
    members,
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
  };
}

const END = "2026-12-10T12:00:00Z";

describe("requestedChangeOf", () => {
  it("reads a level change as the level's capabilities with the end it keeps", () => {
    expect(requestedChangeOf({ kind: "setLevel", personKey: "bob", level: "can_edit", accessEndsAt: END })).toEqual({
      personKey: "bob",
      change: { kind: "access", capabilities: capabilitiesForLevel("can_edit"), accessEndsAt: END },
    });
  });

  it("reads an end date change and a removal", () => {
    expect(requestedChangeOf({ kind: "setEndDate", personKey: "bob", capabilities: ["comment"], accessEndsAt: null })?.change)
      .toEqual({ kind: "access", capabilities: ["comment"], accessEndsAt: null });
    expect(requestedChangeOf({ kind: "remove", personKey: "bob" })?.change).toEqual({ kind: "remove" });
  });

  it("ignores requests that change no member", () => {
    expect(requestedChangeOf({ kind: "withdraw", invitationId: "a".repeat(32) })).toBeNull();
    expect(requestedChangeOf({ kind: "stopSharing" })).toBeNull();
  });
});

describe("withRequestedChange", () => {
  it("replaces an earlier change to the same person and keeps others", () => {
    const first = withRequestedChange(NO_REQUESTED_CHANGES, { kind: "setLevel", personKey: "bob", level: "can_edit", accessEndsAt: null });
    const second = withRequestedChange(first, { kind: "remove", personKey: "carol" });
    const third = withRequestedChange(second, { kind: "remove", personKey: "bob" });
    expect(third).toEqual({ bob: { kind: "remove" }, carol: { kind: "remove" } });
  });

  it("returns the same changes for a request that changes no member", () => {
    expect(withRequestedChange(NO_REQUESTED_CHANGES, { kind: "reload" })).toBe(NO_REQUESTED_CHANGES);
  });
});

describe("settleRequestedChanges", () => {
  it("drops an access the list shows, whatever order the capabilities come in", () => {
    const changes: RequestedChanges = { bob: { kind: "access", capabilities: ["edit_notes", "comment", "edit_tasks"], accessEndsAt: null } };
    const read = access([member({ personKey: "bob", capabilities: ["comment", "edit_tasks", "edit_notes"] })]);
    expect(settleRequestedChanges(changes, read)).toEqual({});
  });

  it("keeps an access while the list shows another level or end", () => {
    const changes: RequestedChanges = { bob: { kind: "access", capabilities: ["comment"], accessEndsAt: END } };
    expect(settleRequestedChanges(changes, access([member({ personKey: "bob", capabilities: [] })]))).toBe(changes);
    expect(settleRequestedChanges(changes, access([member({ personKey: "bob", accessEndsAt: null })]))).toBe(changes);
  });

  it("compares ends as instants rather than as text", () => {
    const changes: RequestedChanges = { bob: { kind: "access", capabilities: ["comment"], accessEndsAt: END } };
    const read = access([member({ personKey: "bob", accessEndsAt: "2026-12-10T12:00:00.000Z" })]);
    expect(settleRequestedChanges(changes, read)).toEqual({});
  });

  it("keeps a restored access while the list still shows the person as expired", () => {
    const changes: RequestedChanges = { bob: { kind: "access", capabilities: ["comment"], accessEndsAt: null } };
    expect(settleRequestedChanges(changes, access([member({ personKey: "bob", status: "expired" })]))).toBe(changes);
  });

  it("drops a removal once the person is removed or gone, and any change to a person no longer listed", () => {
    const changes: RequestedChanges = {
      bob: { kind: "remove" },
      carol: { kind: "remove" },
      dave: { kind: "access", capabilities: [], accessEndsAt: null },
      erin: { kind: "remove" },
    };
    const read = access([member({ personKey: "bob", status: "removed" }), member({ personKey: "erin" })]);
    expect(settleRequestedChanges(changes, read)).toEqual({ erin: { kind: "remove" } });
  });
});

describe("memberWithAccess", () => {
  const now = Date.parse("2026-12-04T12:00:00Z");

  it("shows the new capabilities, their level, and the new end", () => {
    const shown = memberWithAccess(member({ personKey: "bob" }), { kind: "access", capabilities: capabilitiesForLevel("can_edit"), accessEndsAt: END }, now);
    expect(shown).toMatchObject({ level: "can_edit", accessEndsAt: END, status: "active" });
    expect(shown.capabilities).toEqual(capabilitiesForLevel("can_edit"));
  });

  it("names no level for a custom set", () => {
    expect(memberWithAccess(member({ personKey: "bob" }), { kind: "access", capabilities: ["edit_notes"], accessEndsAt: null }, now).level).toBeNull();
  });

  it("turns an expired person active only when the new end has not passed", () => {
    const expired = member({ personKey: "bob", status: "expired" });
    expect(memberWithAccess(expired, { kind: "access", capabilities: ["comment"], accessEndsAt: END }, now).status).toBe("active");
    expect(memberWithAccess(expired, { kind: "access", capabilities: ["comment"], accessEndsAt: null }, now).status).toBe("active");
    expect(memberWithAccess(expired, { kind: "access", capabilities: ["comment"], accessEndsAt: "2026-12-01T00:00:00Z" }, now).status).toBe("expired");
  });
});
