import { describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeMember } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";
import {
  applyPeopleEdit,
  assigneeCandidates,
  assigneeChangeFor,
  assigneeEntries,
  assigneePeople,
  assigneeStack,
  assigneeToggle,
  assigneeTrigger,
  assigneeFailureReason,
  beginAgentsRead,
  IDLE_AGENTS_READ,
  settleAgentsRead,
  formerAssignees,
  IDLE_ASSIGNEE_CHANGE,
  peopleEditTouchesMember,
  personFieldMembers,
  personFieldOutsideNames,
  personFieldValueUpdate,
  personLabel,
  ownPeople,
  settleAssigneeChange,
  type AssigneeChange,
  type OwnPerson,
  type OwnPersonRead,
  type PeopleEdit,
  type ProjectAgentsRead,
} from "./assignees";
import type { ProjectCustomFieldPersonEntry, ProjectTaskAgent, ProjectTaskPerson } from "./types";

const scope = { kind: "project", rootKey: "p1" } as const;
const own: OwnPerson = { personId: "person:own", personKey: "key-own" };

function member(personId: string, overrides: Partial<ScopeMember> = {}): ScopeMember {
  return {
    personKey: `key-${personId}`,
    personId,
    name: personId,
    hue: 40,
    nameSource: "contact",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_edit",
    capabilities: [],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...overrides,
  };
}

function access(overrides: Partial<ScopeAccess> = {}): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: ["edit_tasks"],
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

function assignee(personId: string): ProjectTaskPerson {
  return { taskId: "t1", role: "assignee", kind: "person", participantId: personId, createdAt: "2026-11-27T10:00:00.000Z" };
}

const team = access({
  members: [
    member("person:ana"),
    member("person:own", { isSelf: true, name: "Me" }),
    member("person:gone", { status: "removed" }),
  ],
});

describe("assignee candidates", () => {
  it("lists the active members of a shared project with the viewer first", () => {
    const candidates = assigneeCandidates(team, own);
    expect(candidates.people.map((person) => person.personId)).toEqual(["person:own", "person:ana"]);
    expect(candidates.known.map((person) => person.personId)).toEqual(["person:ana", "person:own", "person:gone"]);
    expect(candidates.block).toBeNull();
  });

  it("blocks changes in a shared project without the task editing capability", () => {
    expect(assigneeCandidates(access({ ...team, ownCapabilities: ["comment"] }), own).block).toBe("no_edit_access");
  });

  it("offers only the viewer in a project that is not shared, and nobody before an identity exists", () => {
    const privateAccess = access({ sharing: "private", members: [] });
    expect(assigneeCandidates(privateAccess, own)).toMatchObject({ people: [{ personId: "person:own", isSelf: true, name: null }], block: null });
    expect(assigneeCandidates(privateAccess, null)).toEqual({ people: [], known: [], agents: [], block: "no_identity" });
  });
});

describe("assignee entries", () => {
  const candidates = assigneeCandidates(team, own);

  it("matches assignees to people and marks who can no longer be assigned", () => {
    const entries = assigneeEntries([assignee("person:ana"), assignee("person:gone"), assignee("person:stranger")], candidates);
    expect(entries.map((entry) => [entry.participantId, entry.kind === "person" ? (entry.person?.name ?? null) : null, entry.assignable])).toEqual([
      ["person:ana", "person:ana", true],
      ["person:gone", "person:gone", false],
      ["person:stranger", null, false],
    ]);
    expect(formerAssignees(entries).map((entry) => entry.participantId)).toEqual(["person:gone", "person:stranger"]);
  });

  it("toggles to unassign only someone already assigned", () => {
    expect(assigneeToggle([assignee("person:ana")], "person:ana")).toBe("unassign");
    expect(assigneeToggle([assignee("person:ana")], "person:own")).toBe("assign");
  });
});

describe("assignee people from an access read", () => {
  const loaded: AccessRead = { phase: "loaded", scope, access: team };
  const ownRead: OwnPersonRead = { phase: "ready", person: own };
  const privateRead: AccessRead = { phase: "loaded", scope, access: access({ sharing: "private" }) };

  it("waits for the read, and for the identity in a project that is not shared", () => {
    expect(assigneePeople({ phase: "idle" }, ownRead)).toEqual({ phase: "loading" });
    expect(assigneePeople(privateRead, { phase: "loading" })).toEqual({ phase: "loading" });
    expect(assigneePeople(privateRead, { phase: "ready", person: null })).toMatchObject({ phase: "ready", candidates: { block: "no_identity" } });
    expect(assigneePeople(loaded, { phase: "loading" })).toMatchObject({ phase: "ready" });
  });

  it("fails instead of reading as no identity when the identity read failed in a project that is not shared", () => {
    expect(assigneePeople(privateRead, { phase: "failed" })).toEqual({ phase: "failed", failure: { source: "identity" } });
    expect(assigneePeople(loaded, { phase: "failed" })).toMatchObject({ phase: "ready", candidates: { block: null } });
  });

  it("keeps the last answer or failure on screen while a reload runs", () => {
    expect(assigneePeople({ phase: "loading", scope, token: 2, previous: { kind: "access", access: team } }, ownRead)).toMatchObject({ phase: "ready" });
    expect(assigneePeople({ phase: "loading", scope, token: 2, previous: { kind: "failure", code: "failed" } }, ownRead)).toEqual({
      phase: "failed",
      failure: { source: "access", code: "failed" },
    });
    expect(assigneePeople({ phase: "failed", scope, code: "relay_unavailable" }, ownRead)).toEqual({
      phase: "failed",
      failure: { source: "access", code: "relay_unavailable" },
    });
  });
});

describe("assignee trigger", () => {
  const assignees = [assignee("person:ana"), assignee("person:gone")];

  it("counts the assignees without naming them while the read waits or after it failed", () => {
    expect(assigneeTrigger({ phase: "loading" }, assignees)).toEqual({ phase: "loading", count: 2 });
    expect(assigneeTrigger({ phase: "failed", failure: { source: "identity" } }, assignees)).toEqual({ phase: "failed", count: 2 });
    expect(assigneeTrigger({ phase: "loading" }, [])).toEqual({ phase: "loading", count: 0 });
  });

  it("names the assignees once the people are read", () => {
    const trigger = assigneeTrigger({ phase: "ready", candidates: assigneeCandidates(team, own) }, assignees);
    expect(trigger.phase === "ready" && trigger.entries.map((entry) => [entry.participantId, entry.kind === "person" ? (entry.person?.name ?? null) : null, entry.assignable])).toEqual([
      ["person:ana", "person:ana", true],
      ["person:gone", "person:gone", false],
    ]);
  });
});

describe("assignee stack", () => {
  it("draws every avatar up to the limit and counts the rest past it", () => {
    expect(assigneeStack([1, 2, 3, 4])).toEqual({ shown: [1, 2, 3, 4], more: 0 });
    expect(assigneeStack([1, 2, 3, 4, 5])).toEqual({ shown: [1, 2, 3], more: 2 });
    expect(assigneeStack([])).toEqual({ shown: [], more: 0 });
  });
});

describe("person labels", () => {
  const known = assigneeCandidates(team, own).known;
  const sources = { ownPersonId: "person:own", known, contacts: [{ id: "person:old", displayName: "Old friend" }] };

  it("names the viewer, then a member, then a contact", () => {
    expect(personLabel("person:own", sources)).toEqual({ name: null, isSelf: true });
    expect(personLabel("person:ana", sources)).toEqual({ name: "person:ana", isSelf: false });
    expect(personLabel("person:old", sources)).toEqual({ name: "Old friend", isSelf: false });
    expect(personLabel("person:nobody", sources)).toBeNull();
  });

  it("keeps an unnamed member known so the interface can say who it is not", () => {
    const unnamed = assigneeCandidates(access({ members: [member("person:quiet", { name: null })] }), own).known;
    expect(personLabel("person:quiet", { ownPersonId: null, known: unnamed, contacts: [] })).toEqual({ name: null, isSelf: false });
  });
});

describe("assignee change", () => {
  const edit: PeopleEdit = { kind: "member", personId: "person:ana", action: "assign" };
  const saving: AssigneeChange = { phase: "saving", taskId: "t1", edit, token: 2 };

  it("lands only the answer of the latest change and keeps a failure for its retry", () => {
    expect(settleAssigneeChange(saving, 2, null)).toBe(IDLE_ASSIGNEE_CHANGE);
    expect(settleAssigneeChange(saving, 2, "failed")).toEqual({ phase: "failed", taskId: "t1", edit, reason: "failed" });
    expect(settleAssigneeChange(saving, 1, "failed")).toBe(saving);
    expect(settleAssigneeChange(IDLE_ASSIGNEE_CHANGE, 2, "failed")).toBe(IDLE_ASSIGNEE_CHANGE);
  });

  it("tells a refused person without access from other failures", () => {
    expect(assigneeFailureReason(new Error("Projects refused (not_assignable): only a person with access"))).toBe("not_assignable");
    expect(assigneeFailureReason(new Error("Projects refused (not_permitted): no edit access"))).toBe("failed");
    expect(assigneeFailureReason(new Error("database is locked"))).toBe("failed");
    expect(settleAssigneeChange(saving, 2, "not_assignable")).toMatchObject({ phase: "failed", reason: "not_assignable" });
  });

  it("reads as idle on a task other than the one it changes", () => {
    expect(assigneeChangeFor(saving, "t1")).toBe(saving);
    expect(assigneeChangeFor(saving, "t2")).toBe(IDLE_ASSIGNEE_CHANGE);
    expect(assigneeChangeFor(saving, null)).toBe(IDLE_ASSIGNEE_CHANGE);
  });
});

describe("person field entries", () => {
  const ana: ProjectCustomFieldPersonEntry = { kind: "member", personId: "person:ana" };
  const dana: ProjectCustomFieldPersonEntry = { kind: "outside", name: "Dana" };

  it("splits members from outside names in order", () => {
    const entries = [dana, ana, { kind: "outside", name: "Eli" } as const];
    expect(personFieldMembers(entries)).toEqual([{ kind: "person", participantId: "person:ana" }]);
    expect(personFieldOutsideNames(entries)).toEqual(["Dana", "Eli"]);
    expect(personFieldMembers([])).toEqual([]);
  });

  it("adds a person last and takes one off without touching the rest", () => {
    expect(applyPeopleEdit([dana], { kind: "member", personId: "person:ana", action: "assign" })).toEqual([dana, ana]);
    expect(applyPeopleEdit([dana, ana], { kind: "member", personId: "person:ana", action: "unassign" })).toEqual([dana]);
    expect(applyPeopleEdit([dana, ana], { kind: "outside", name: "Dana", action: "unassign" })).toEqual([ana]);
    expect(applyPeopleEdit([ana], { kind: "outside", name: "  Eli  ", action: "assign" })).toEqual([ana, { kind: "outside", name: "Eli" }]);
  });

  it("ignores a repeat, a blank name, and a name that only matches a member", () => {
    expect(applyPeopleEdit([dana], { kind: "outside", name: " Dana ", action: "assign" })).toEqual([dana]);
    expect(applyPeopleEdit([ana], { kind: "member", personId: "person:ana", action: "assign" })).toEqual([ana]);
    expect(applyPeopleEdit([ana], { kind: "outside", name: "   ", action: "assign" })).toEqual([ana]);
    expect(applyPeopleEdit([ana], { kind: "outside", name: "person:ana", action: "unassign" })).toEqual([ana]);
  });

  it("builds a value update that carries only the entries", () => {
    expect(personFieldValueUpdate("t1", "f1", [ana])).toEqual({
      taskId: "t1",
      fieldId: "f1",
      textValue: null,
      numberValue: null,
      dateValue: null,
      checkboxValue: null,
      personEntries: [ana],
      optionIds: [],
    });
    expect(personFieldValueUpdate("t1", "f1", []).personEntries).toEqual([]);
  });

  it("marks only the member an edit changes", () => {
    expect(peopleEditTouchesMember({ kind: "member", personId: "person:ana", action: "assign" }, "person:ana")).toBe(true);
    expect(peopleEditTouchesMember({ kind: "member", personId: "person:ana", action: "assign" }, "person:own")).toBe(false);
    expect(peopleEditTouchesMember({ kind: "outside", name: "person:ana", action: "assign" }, "person:ana")).toBe(false);
  });
});

describe("agents beside people", () => {
  const builderId = `agent:${"0b".repeat(16)}`;
  const retiredId = `agent:${"0c".repeat(16)}`;
  const builder: ProjectTaskAgent = { participantId: builderId, name: "Builder", hue: null, assignable: true };
  const retired: ProjectTaskAgent = { participantId: retiredId, name: null, hue: null, assignable: false };
  const ownRead: OwnPersonRead = { phase: "ready", person: own };
  const loaded: AccessRead = { phase: "loaded", scope, access: team };
  const agentsLoaded: ProjectAgentsRead = { phase: "loaded", agents: [builder, retired] };
  const agentHolder = (participantId: string): ProjectTaskPerson => ({
    taskId: "t1", role: "reviewer", kind: "agent", participantId, createdAt: "2026-12-03T10:00:00.000Z",
  });

  it("waits for the agent read, fails with it, and keeps its last answer through a reload", () => {
    expect(assigneePeople(loaded, ownRead, IDLE_AGENTS_READ)).toEqual({ phase: "loading" });
    expect(assigneePeople(loaded, ownRead, { phase: "failed" })).toEqual({ phase: "failed", failure: { source: "agents" } });
    const reloading = beginAgentsRead(agentsLoaded, 3);
    expect(assigneePeople(loaded, ownRead, reloading)).toMatchObject({ phase: "ready", candidates: { agents: [builder, retired] } });
    expect(assigneePeople({ phase: "idle" }, ownRead, agentsLoaded)).toEqual({ phase: "loading" });
  });

  it("offers only the viewer and their agents on a page nobody shares", () => {
    expect(ownPeople({ phase: "loading" }, agentsLoaded)).toEqual({ phase: "loading" });
    expect(ownPeople({ phase: "failed" }, agentsLoaded)).toEqual({ phase: "failed", failure: { source: "identity" } });
    expect(ownPeople(ownRead, { phase: "failed" })).toEqual({ phase: "failed", failure: { source: "agents" } });
    expect(ownPeople({ phase: "ready", person: null }, agentsLoaded)).toMatchObject({ phase: "ready", candidates: { block: "no_identity", people: [] } });
    const ready = ownPeople(ownRead, agentsLoaded);
    expect(ready).toMatchObject({ phase: "ready", candidates: { block: null, agents: [builder, retired] } });
    expect(ready.phase === "ready" ? ready.candidates.people.map((person) => [person.personId, person.isSelf]) : []).toEqual([[own.personId, true]]);
  });

  it("names whoever holds the edit capability the surface asks for", () => {
    expect(assigneeCandidates(team, own, [], "edit_notes").block).toBe("no_edit_access");
    expect(assigneeCandidates(access({ ownCapabilities: ["edit_notes"] }), own, [], "edit_notes").block).toBeNull();
    expect(assigneePeople(loaded, ownRead, agentsLoaded, "edit_notes")).toMatchObject({ phase: "ready", candidates: { block: "no_edit_access" } });
  });

  it("lands only the latest agent read", () => {
    const first = beginAgentsRead(IDLE_AGENTS_READ, 1);
    const second = beginAgentsRead(first, 2);
    expect(settleAgentsRead(second, 1, { phase: "failed" })).toBe(second);
    expect(settleAgentsRead(second, 2, agentsLoaded)).toBe(agentsLoaded);
  });

  it("matches agents in stored order beside people and keeps an unavailable agent until it is taken off", () => {
    const candidates = assigneeCandidates(team, own, [builder, retired]);
    const entries = assigneeEntries([agentHolder(builderId), assignee("person:ana"), agentHolder(retiredId), agentHolder(`agent:${"0d".repeat(16)}`)], candidates);
    expect(entries.map((entry) => [entry.kind, entry.participantId, entry.assignable])).toEqual([
      ["agent", builderId, true],
      ["person", "person:ana", true],
      ["agent", retiredId, false],
      ["agent", `agent:${"0d".repeat(16)}`, false],
    ]);
    expect(entries[3]).toMatchObject({ agent: null });
    expect(formerAssignees(entries).map((entry) => entry.participantId)).toEqual([retiredId, `agent:${"0d".repeat(16)}`]);
    expect(assigneeToggle([agentHolder(builderId)], builderId)).toBe("unassign");
  });

  it("offers agents in a project that is not shared even before the viewer has an identity", () => {
    const privateAccess = access({ sharing: "private", members: [] });
    expect(assigneeCandidates(privateAccess, null, [builder])).toEqual({ people: [], known: [], agents: [builder], block: "no_identity" });
  });

  it("names an agent from the agent listing", () => {
    const sources = { ownPersonId: "person:own", known: [], contacts: [], agents: [builder, retired] };
    expect(personLabel(builderId, sources)).toEqual({ name: "Builder", isSelf: false });
    expect(personLabel(retiredId, sources)).toEqual({ name: null, isSelf: false });
    expect(personLabel(`agent:${"0d".repeat(16)}`, sources)).toBeNull();
  });

  it("adds, repeats, and takes off agents in a person field without touching members or outside names", () => {
    const ana: ProjectCustomFieldPersonEntry = { kind: "member", personId: "person:ana" };
    const agent: ProjectCustomFieldPersonEntry = { kind: "agent", agentId: builderId };
    const dana: ProjectCustomFieldPersonEntry = { kind: "outside", name: "Dana" };
    expect(applyPeopleEdit([ana, dana], { kind: "agent", agentId: builderId, action: "assign" })).toEqual([ana, dana, agent]);
    expect(applyPeopleEdit([agent], { kind: "agent", agentId: builderId, action: "assign" })).toEqual([agent]);
    expect(applyPeopleEdit([ana, agent, dana], { kind: "agent", agentId: builderId, action: "unassign" })).toEqual([ana, dana]);
    expect(personFieldMembers([agent, dana, ana])).toEqual([
      { kind: "agent", participantId: builderId },
      { kind: "person", participantId: "person:ana" },
    ]);
    expect(peopleEditTouchesMember({ kind: "agent", agentId: builderId, action: "assign" }, builderId)).toBe(true);
    expect(peopleEditTouchesMember({ kind: "agent", agentId: builderId, action: "assign" }, "person:ana")).toBe(false);
  });
});
