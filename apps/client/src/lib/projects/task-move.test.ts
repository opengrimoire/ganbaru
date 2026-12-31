import { describe, expect, it } from "vitest";
import type { MemberStatus, ScopeAccess, ScopeMember, ScopeRef, ScopeSharingState } from "$lib/api/collaboration";
import type { ProjectTaskCopy } from "$lib/api/project-task-copy";
import type { AccessRead } from "$lib/components/sharing/access-read";
import {
  CLOSED_TASK_MOVE,
  predictedDroppedPeople,
  taskMoveAudience,
  taskMoveDestinations,
  taskMovePeople,
  transitionTaskMove,
  type TaskMoveState,
} from "./task-move";
import type { Project } from "./types";

const TARGET = { taskId: "task-1", sourceProjectId: "project-a" };
const COPY: ProjectTaskCopy = { taskId: "task-2", subtaskIds: ["task-3"], droppedAssignees: ["person-z"], droppedReviewers: [] };
const SCOPE: ScopeRef = { kind: "project", rootKey: "project-a" };

function project(id: string, status: Project["status"] = "active"): Project {
  return {
    id,
    groupId: null,
    name: id,
    color: 8,
    orderKey: "1000",
    status,
    defaultEventName: null,
    defaultEventTimeMode: "timed",
    defaultEventDurationMinutes: 60,
    defaultPomodoroMode: "preset",
    defaultPomodoroPresetKey: "adaptive",
    defaultPomodoroFocusMinutes: undefined,
    defaultPomodoroShortBreakMinutes: undefined,
    defaultPomodoroLongBreakMinutes: undefined,
    defaultPomodoroLongBreakAfterFocusCount: undefined,
    defaultIdleSettingsSource: "global",
    defaultIdlePauseEnabled: true,
    defaultIdleThresholdMinutes: 5,
    focusPlaylistId: undefined,
    breakPlaylistId: undefined,
    workEnvironmentId: undefined,
    blockerRulesetId: undefined,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  };
}

function member(personId: string, status: MemberStatus = "active"): ScopeMember {
  return {
    personKey: `key-${personId}`,
    personId,
    name: personId,
    hue: 0,
    nameSource: "member",
    status,
    source: "direct",
    parentTitle: null,
    level: status === "active" ? "can_edit" : null,
    capabilities: [],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
  };
}

function access(sharing: ScopeSharingState, members: ScopeMember[]): ScopeAccess {
  return {
    sharing,
    ownCapabilities: [],
    isOwner: true,
    members,
    invitations: [],
    restricted: false,
    anchoredHere: false,
    isChild: false,
    childSpacesOpen: false,
    invitationsReady: true,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
  };
}

function loaded(value: ScopeAccess): AccessRead {
  return { phase: "loaded", scope: SCOPE, access: value };
}

function chosen(): TaskMoveState {
  const open = transitionTaskMove(CLOSED_TASK_MOVE, { type: "open", target: TARGET });
  return transitionTaskMove(open, { type: "choose", destinationProjectId: "project-b" });
}

describe("transitionTaskMove", () => {
  it("copies once, then archives, then finishes", () => {
    const copying = transitionTaskMove(chosen(), { type: "confirm", token: 1 });
    expect(copying).toEqual({ phase: "copying", target: TARGET, destinationProjectId: "project-b", token: 1 });
    const archiving = transitionTaskMove(copying, { type: "copied", token: 1, copy: COPY });
    expect(archiving).toMatchObject({ phase: "archiving", copy: COPY, token: 1 });
    expect(transitionTaskMove(archiving, { type: "archived", token: 1 })).toMatchObject({ phase: "done", copy: COPY });
  });

  it("does not confirm before a destination is chosen", () => {
    const open = transitionTaskMove(CLOSED_TASK_MOVE, { type: "open", target: TARGET });
    expect(transitionTaskMove(open, { type: "confirm", token: 1 })).toBe(open);
  });

  it("returns to choosing with the error when the copy fails, and a new choice clears it", () => {
    const copying = transitionTaskMove(chosen(), { type: "confirm", token: 1 });
    const failed = transitionTaskMove(copying, { type: "copyFailed", token: 1, error: "Refused" });
    expect(failed).toEqual({ phase: "choosing", target: TARGET, destinationProjectId: "project-b", error: "Refused" });
    expect(transitionTaskMove(failed, { type: "choose", destinationProjectId: "project-c" })).toMatchObject({ error: null, destinationProjectId: "project-c" });
  });

  it("ignores answers for another token", () => {
    const copying = transitionTaskMove(chosen(), { type: "confirm", token: 2 });
    expect(transitionTaskMove(copying, { type: "copied", token: 1, copy: COPY })).toBe(copying);
    expect(transitionTaskMove(copying, { type: "copyFailed", token: 1, error: "Late" })).toBe(copying);
    const archiving = transitionTaskMove(copying, { type: "copied", token: 2, copy: COPY });
    expect(transitionTaskMove(archiving, { type: "archived", token: 1 })).toBe(archiving);
    expect(transitionTaskMove(archiving, { type: "archiveFailed", token: 1, error: "Late" })).toBe(archiving);
  });

  it("retries only the archive after a failed archive, keeping the copy", () => {
    const archiving = transitionTaskMove(transitionTaskMove(chosen(), { type: "confirm", token: 1 }), { type: "copied", token: 1, copy: COPY });
    const failed = transitionTaskMove(archiving, { type: "archiveFailed", token: 1, error: "Locked" });
    expect(failed).toMatchObject({ phase: "archiveFailed", copy: COPY, error: "Locked" });
    expect(transitionTaskMove(failed, { type: "confirm", token: 2 })).toBe(failed);
    const retry = transitionTaskMove(failed, { type: "retryArchive", token: 2 });
    expect(retry).toMatchObject({ phase: "archiving", copy: COPY, token: 2 });
    expect(transitionTaskMove(retry, { type: "archived", token: 2 })).toMatchObject({ phase: "done" });
  });

  it("does not close while a copy or archive is in flight", () => {
    const copying = transitionTaskMove(chosen(), { type: "confirm", token: 1 });
    expect(transitionTaskMove(copying, { type: "close" })).toBe(copying);
    const archiving = transitionTaskMove(copying, { type: "copied", token: 1, copy: COPY });
    expect(transitionTaskMove(archiving, { type: "close" })).toBe(archiving);
    const failed = transitionTaskMove(archiving, { type: "archiveFailed", token: 1, error: "Locked" });
    expect(transitionTaskMove(failed, { type: "close" })).toBe(CLOSED_TASK_MOVE);
  });

  it("opens a new move only from a closed or finished one", () => {
    const copying = transitionTaskMove(chosen(), { type: "confirm", token: 1 });
    expect(transitionTaskMove(copying, { type: "open", target: { taskId: "task-9", sourceProjectId: "project-a" } })).toBe(copying);
  });
});

describe("taskMoveDestinations", () => {
  it("offers other unarchived projects that take new tasks", () => {
    const projects = [project("project-a"), project("project-b"), project("project-c", "archived"), project("project-d")];
    const destinations = taskMoveDestinations(projects, "project-a", (projectId) => projectId !== "project-d");
    expect(destinations.map((candidate) => candidate.id)).toEqual(["project-b"]);
  });
});

describe("taskMovePeople", () => {
  const ready = loaded(access("private", []));

  it("reports a failure before waiting, so its retry shows", () => {
    expect(taskMovePeople({ phase: "failed", scope: SCOPE, code: "failed" }, { phase: "idle" })).toEqual({ phase: "failed" });
  });

  it("waits while either read has no answer yet", () => {
    expect(taskMovePeople(ready, { phase: "idle" })).toEqual({ phase: "loading" });
    expect(taskMovePeople({ phase: "loading", scope: SCOPE, token: 1, previous: null }, ready)).toEqual({ phase: "loading" });
  });

  it("keeps the previous access while a read reloads", () => {
    const previous = access("shared", [member("person-b")]);
    const reloading: AccessRead = { phase: "loading", scope: SCOPE, token: 2, previous: { kind: "access", access: previous } };
    expect(taskMovePeople(reloading, ready)).toEqual({ phase: "ready", source: previous, destination: access("private", []) });
  });

  it("names no audience for a project this device cannot read", () => {
    expect(taskMovePeople({ phase: "failed", scope: SCOPE, code: "desktop_only" }, ready)).toEqual({
      phase: "ready",
      source: null,
      destination: access("private", []),
    });
  });
});

describe("taskMoveAudience", () => {
  it("names who gains and who loses the task, leaving out the viewer and people in both", () => {
    const source = access("shared", [member("me"), member("both"), member("only-source")]);
    const destination = access("shared", [member("me"), member("both"), member("only-destination")]);
    const audience = taskMoveAudience(source, destination, "me");
    expect(audience.gains.map((person) => person.personId)).toEqual(["only-destination"]);
    expect(audience.loses.map((person) => person.personId)).toEqual(["only-source"]);
  });

  it("counts only active members", () => {
    const source = access("shared", [member("removed", "removed"), member("pending", "pending")]);
    const destination = access("shared", [member("expired", "expired")]);
    expect(taskMoveAudience(source, destination, null)).toEqual({ gains: [], loses: [] });
  });

  it("treats a private project as open to nobody else", () => {
    const source = access("shared", [member("person-b")]);
    expect(taskMoveAudience(source, access("private", [member("person-b")]), null).loses.map((person) => person.personId)).toEqual(["person-b"]);
  });
});

describe("predictedDroppedPeople", () => {
  it("lists assignees the destination cannot take, sorted and once each", () => {
    expect(predictedDroppedPeople(["person-c", "person-a", "person-c", "person-b"], ["person-b"])).toEqual(["person-a", "person-c"]);
  });

  it("drops nobody when every assignee is assignable", () => {
    expect(predictedDroppedPeople(["person-a"], ["person-a", "person-b"])).toEqual([]);
  });
});
