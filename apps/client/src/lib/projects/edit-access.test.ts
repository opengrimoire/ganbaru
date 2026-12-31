import { describe, expect, it } from "vitest";
import type { CollaborationCapability, ScopeAccess, ScopeRef, ScopeSharingState } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";
import { FULL_PROJECT_EDIT_ACCESS, projectEditAccess } from "./edit-access";

const SCOPE: ScopeRef = { kind: "project", rootKey: "project-a" };

function access(sharing: ScopeSharingState, ownCapabilities: CollaborationCapability[]): ScopeAccess {
  return {
    sharing,
    ownCapabilities,
    isOwner: false,
    members: [],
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

function loaded(sharing: ScopeSharingState, capabilities: CollaborationCapability[]): AccessRead {
  return { phase: "loaded", scope: SCOPE, access: access(sharing, capabilities) };
}

describe("projectEditAccess", () => {
  it("keeps every control in a private project", () => {
    expect(projectEditAccess(loaded("private", []))).toEqual(FULL_PROJECT_EDIT_ACCESS);
  });

  it("keeps every control while the access is unknown or its read failed", () => {
    expect(projectEditAccess({ phase: "idle" })).toEqual(FULL_PROJECT_EDIT_ACCESS);
    expect(projectEditAccess({ phase: "loading", scope: SCOPE, token: 1, previous: null })).toEqual(FULL_PROJECT_EDIT_ACCESS);
    expect(projectEditAccess({ phase: "failed", scope: SCOPE, code: "failed" })).toEqual(FULL_PROJECT_EDIT_ACCESS);
    expect(projectEditAccess({
      phase: "loading",
      scope: SCOPE,
      token: 2,
      previous: { kind: "failure", code: "failed" },
    })).toEqual(FULL_PROJECT_EDIT_ACCESS);
  });

  it("locks everything for a member who can only view or comment", () => {
    const expected = { tasks: false, structure: false, reminders: false, notice: "view_only" };
    expect(projectEditAccess(loaded("shared", []))).toEqual(expected);
    expect(projectEditAccess(loaded("shared", ["comment"]))).toEqual(expected);
  });

  it("lets an editor change tasks but not the project's structure", () => {
    expect(projectEditAccess(loaded("shared", ["comment", "edit_tasks"]))).toEqual({
      tasks: true,
      structure: false,
      reminders: false,
      notice: "tasks_only",
    });
  });

  it("lets a manager change everything but reminders, which a shared project never holds", () => {
    expect(projectEditAccess(loaded("shared", ["comment", "edit_tasks", "manage_space"]))).toEqual({
      tasks: true,
      structure: true,
      reminders: false,
      notice: null,
    });
  });

  it("drops reminders as soon as a share is pending, for the owner too", () => {
    expect(projectEditAccess(loaded("pending", ["comment", "edit_tasks", "manage_space"])).reminders).toBe(false);
  });

  it("keeps the last known access while the same project reloads", () => {
    const read: AccessRead = {
      phase: "loading",
      scope: SCOPE,
      token: 3,
      previous: { kind: "access", access: access("shared", ["comment"]) },
    };
    expect(projectEditAccess(read).notice).toBe("view_only");
  });
});
