import { describe, expect, it } from "vitest";
import type { CollaborationCapability, ScopeAccess, ScopeRef, ScopeSharingState } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";
import { channelPosting } from "./channel-posting";

const CHANNEL: ScopeRef = { kind: "chat_channel", rootKey: "channel-a" };
const PROJECT: ScopeRef = { kind: "project", rootKey: "project-a" };

function access(sharing: ScopeSharingState, ownCapabilities: CollaborationCapability[], isOwner = false): ScopeAccess {
  return {
    sharing,
    ownCapabilities,
    isOwner,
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

function loaded(scope: ScopeRef, sharing: ScopeSharingState, capabilities: CollaborationCapability[], isOwner = false): AccessRead {
  return { phase: "loaded", scope, access: access(sharing, capabilities, isOwner) };
}

describe("channelPosting", () => {
  it("allows posting in a private channel of a private project", () => {
    expect(channelPosting(loaded(CHANNEL, "private", []), loaded(PROJECT, "private", []))).toBe("allowed");
    expect(channelPosting(loaded(CHANNEL, "private", []), null)).toBe("allowed");
  });

  it("blocks a viewer of a channel shared on its own", () => {
    expect(channelPosting(loaded(CHANNEL, "shared", []), null)).toBe("view_only");
    expect(channelPosting(loaded(CHANNEL, "shared", ["edit_notes"]), loaded(PROJECT, "shared", ["comment"]))).toBe("view_only");
  });

  it("allows a commenter or the owner of a channel shared on its own", () => {
    expect(channelPosting(loaded(CHANNEL, "shared", ["comment"]), null)).toBe("allowed");
    expect(channelPosting(loaded(CHANNEL, "shared", [], true), null)).toBe("allowed");
  });

  it("judges a project channel that is not shared on its own by the project's access", () => {
    expect(channelPosting(loaded(CHANNEL, "private", []), loaded(PROJECT, "shared", []))).toBe("view_only");
    expect(channelPosting(loaded(CHANNEL, "private", []), loaded(PROJECT, "shared", ["comment", "edit_tasks"]))).toBe("allowed");
    expect(channelPosting(loaded(CHANNEL, "private", []), loaded(PROJECT, "pending", []))).toBe("allowed");
  });

  it("keeps posting enabled while an access is unknown or its read failed", () => {
    const shared = loaded(PROJECT, "shared", []);
    expect(channelPosting({ phase: "idle" }, shared)).toBe("allowed");
    expect(channelPosting({ phase: "failed", scope: CHANNEL, code: "desktop_only" }, shared)).toBe("allowed");
    expect(channelPosting(loaded(CHANNEL, "private", []), { phase: "failed", scope: PROJECT, code: "failed" })).toBe("allowed");
    expect(channelPosting(loaded(CHANNEL, "private", []), { phase: "loading", scope: PROJECT, token: 1, previous: null })).toBe("allowed");
  });

  it("keeps the last answer while the same scope reloads", () => {
    const reloading: AccessRead = {
      phase: "loading",
      scope: CHANNEL,
      token: 2,
      previous: { kind: "access", access: access("shared", []) },
    };
    expect(channelPosting(reloading, null)).toBe("view_only");
  });

  it("keeps posting enabled in a pending channel", () => {
    expect(channelPosting(loaded(CHANNEL, "pending", []), loaded(PROJECT, "shared", []))).toBe("allowed");
  });
});
