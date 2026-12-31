import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeMember, SoleAdminChannel } from "$lib/api/collaboration";
import { adminCandidates, channelAdminView, channelsWithoutSuccessors, successorsForLeave } from "./channel-admins";

function member(personKey: string, overrides: Partial<ScopeMember> = {}): ScopeMember {
  return {
    personKey,
    personId: `person:${personKey}`,
    name: personKey,
    hue: 10,
    nameSource: "member",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_edit",
    capabilities: ["comment"],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...overrides,
  };
}

function channel(members: ScopeMember[], overrides: Partial<ScopeAccess> = {}): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: ["comment"],
    isOwner: false,
    members,
    invitations: [],
    restricted: true,
    anchoredHere: false,
    isChild: true,
    childSpacesOpen: true,
    invitationsReady: true,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
    ...overrides,
  };
}

const owner = (personKey: string, isSelf = false) => member(personKey, { source: "owner", channelAdmin: true, isSelf, level: "owner" });

describe("channelAdminView", () => {
  it("lets an admin change admins and remove people other than the owner", () => {
    const view = channelAdminView(channel([owner("ada"), member("me", { isSelf: true, channelAdmin: true }), member("bo")]));
    expect(view?.viewerIsAdmin).toBe(true);
    expect(view?.people.map(({ personKey, admin, canChangeAdmin, canRemove }) => ({ personKey, admin, canChangeAdmin, canRemove }))).toEqual([
      { personKey: "ada", admin: true, canChangeAdmin: false, canRemove: false },
      { personKey: "bo", admin: false, canChangeAdmin: true, canRemove: true },
    ]);
    expect(view?.leaveNeedsSuccessor).toBe(false);
  });

  it("gives a person who is not an admin no changes and a plain leave", () => {
    const view = channelAdminView(channel([owner("ada"), member("me", { isSelf: true }), member("bo")]));
    expect(view?.people.every((person) => !person.canChangeAdmin && !person.canRemove)).toBe(true);
    expect(view?.leaveNeedsSuccessor).toBe(false);
    expect(view?.successors).toEqual([]);
  });

  it("asks the last admin who could take the channel over to name another", () => {
    const timedAdmin = member("bo", { channelAdmin: true, accessEndsAt: "2030-01-01T00:00:00Z" as ScopeMember["accessEndsAt"] });
    const view = channelAdminView(channel([owner("me", true), timedAdmin, member("cy")]));
    expect(view?.leaveNeedsSuccessor).toBe(true);
    expect(view?.successors.map((person) => person.personKey)).toEqual(["bo", "cy"]);
  });

  it("offers no changes while the channel is frozen", () => {
    const view = channelAdminView(channel([member("me", { isSelf: true, channelAdmin: true }), member("bo")], { channelFrozen: true }));
    expect(view?.frozen).toBe(true);
    expect(view?.people[0]?.canChangeAdmin).toBe(false);
    expect(view?.people[0]?.canRemove).toBe(false);
  });

  it("leaves out people who are not active and ignores scopes that are not private channels", () => {
    const view = channelAdminView(channel([owner("me", true), member("gone", { status: "removed" })]));
    expect(view?.people).toEqual([]);
    expect(channelAdminView(channel([owner("me", true)], { restricted: false }))).toBeNull();
    expect(channelAdminView(channel([owner("me", true)], { sharing: "private", members: [] }))).toBeNull();
    expect(channelAdminView(channel([owner("ada")]))).toBeNull();
  });
});

describe("successorsForLeave", () => {
  const blockers: SoleAdminChannel[] = [
    { channelId: "c1", name: "Design", people: [{ personKey: "bo", name: "Bo" }], candidates: [] },
    { channelId: "c2", name: null, people: [{ personKey: "cy", name: null }, { personKey: "di", name: "Di" }], candidates: [] },
    { channelId: "c3", name: "Solo", people: [], candidates: [{ personKey: "ed", name: "Ed" }] },
  ];

  it("sends one successor per channel once every channel has a pick", () => {
    expect(successorsForLeave(blockers, { c1: "bo", c2: "di", c3: "ed" })).toEqual([
      { channelId: "c1", personKey: "bo" },
      { channelId: "c2", personKey: "di" },
      { channelId: "c3", personKey: "ed" },
    ]);
    expect(successorsForLeave([], {})).toEqual([]);
  });

  it("waits while a channel has no pick or a pick it neither lists nor may add", () => {
    expect(successorsForLeave(blockers, { c1: "bo", c2: "di" })).toBeNull();
    expect(successorsForLeave(blockers, { c1: "bo", c2: "bo", c3: "ed" })).toBeNull();
    expect(successorsForLeave(blockers, { c1: "ed", c2: "di", c3: "ed" })).toBeNull();
  });

  it("names the channels with nobody to succeed the viewer, inside them or in the project", () => {
    const empty = { channelId: "c4", name: "Alone", people: [], candidates: [] };
    expect(channelsWithoutSuccessors([...blockers, empty]).map((blocker) => blocker.channelId)).toEqual(["c4"]);
  });
});

describe("adminCandidates", () => {
  it("offers active project members outside the channel whose access never ends and whom the viewer has not blocked", () => {
    const project = [
      member("me", { isSelf: true }),
      member("bo"),
      member("cy", { name: null }),
      member("di", { accessEndsAt: "2027-01-01T00:00:00Z" }),
      member("ed", { status: "removed" }),
      member("fy"),
      member("gu"),
    ];
    expect(adminCandidates(project, new Set(["bo"]), new Set(["gu"]))).toEqual([
      { personKey: "cy", name: null },
      { personKey: "fy", name: "fy" },
    ]);
    expect(adminCandidates([], new Set(), new Set())).toEqual([]);
  });
});
