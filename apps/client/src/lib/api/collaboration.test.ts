import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

const notifyMock = vi.fn();

vi.mock("$lib/api/collaboration-events", () => ({
  COLLABORATION_CHANGED_EVENT: "collaboration://changed",
  onCollaborationChanged: vi.fn(),
  notifyCollaborationChanged: () => notifyMock(),
}));

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
  notifyMock.mockReset();
});

const invitation = {
  id: "0123456789abcdef0123456789abcdef",
  title: "Trip plans",
  inviterKey: "a".repeat(43),
  inviterName: "Ada",
  scopeKind: "notes_page",
  capabilities: ["comment", "edit_notes"],
  accessEndsAt: null,
  expiresAt: "2026-12-01T10:00:00.000Z",
  state: "accepted",
  held: false,
  join: { status: "waiting", end: null, onThisDevice: true },
};

describe("collaboration client", () => {
  it("reads received invitations with their joins", async () => {
    invokeMock.mockResolvedValue([invitation, { ...invitation, inviterName: null, state: "pending", join: null }]);
    const { listInvitations } = await import("./collaboration");
    const invitations = await listInvitations();
    expect(invokeMock).toHaveBeenCalledWith("collaboration_invitations", undefined);
    expect(invitations).toHaveLength(2);
    expect(invitations[0].join).toEqual({ status: "waiting", end: null, onThisDevice: true });
    expect(invitations[1].inviterName).toBeNull();
    expect(invitations[0].verificationCode).toBeNull();
  });

  it("reads the verification code a received invitation carries", async () => {
    invokeMock.mockResolvedValue([{ ...invitation, verificationCode: "482913" }]);
    const { listInvitations } = await import("./collaboration");
    expect((await listInvitations())[0].verificationCode).toBe("482913");
  });

  it("sends the invitation id in the request of accept, decline, and leave", async () => {
    invokeMock.mockResolvedValue([]);
    const { acceptInvitation, declineInvitation, leaveSharedSpace } = await import("./collaboration");
    await acceptInvitation(invitation.id);
    await declineInvitation(invitation.id);
    await leaveSharedSpace(invitation.id, [{ channelId: "channel-1", personKey: "carol" }]);
    expect(invokeMock.mock.calls.map(([command]) => command)).toEqual([
      "collaboration_accept",
      "collaboration_decline",
      "collaboration_leave",
    ]);
    const [accept, decline, leave] = invokeMock.mock.calls.map(([, args]) => args);
    expect(accept).toEqual({ request: { id: invitation.id } });
    expect(decline).toEqual({ request: { id: invitation.id } });
    expect(leave).toEqual({
      request: { id: invitation.id, successors: [{ channelId: "channel-1", personKey: "carol" }] },
    });
  });

  it("sends the ids of the finished invitations to clear", async () => {
    invokeMock.mockResolvedValue(null);
    const { hideInvitations } = await import("./collaboration");
    await hideInvitations([invitation.id]);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_hide_invitations", { ids: [invitation.id] });
  });

  it.each([
    ["an id that is not 32 hex digits", { ...invitation, id: "0123" }],
    ["an unknown capability", { ...invitation, capabilities: ["own_everything"] }],
    ["an unknown scope kind", { ...invitation, scopeKind: "calendar" }],
    ["an ended join without its end", { ...invitation, join: { status: "ended", end: null, onThisDevice: true } }],
    ["an end on a waiting join", { ...invitation, join: { status: "waiting", end: "left", onThisDevice: true } }],
    ["a local expiry time", { ...invitation, expiresAt: "2026-12-01T10:00:00" }],
  ])("refuses %s", async (_label, value) => {
    const { parseReceivedInvitations } = await import("./collaboration");
    expect(() => parseReceivedInvitations([value])).toThrow();
  });

  it("reads the mailbox status, absent or present", async () => {
    const { parsePersonMailbox } = await import("./collaboration");
    expect(parsePersonMailbox(null)).toBeNull();
    expect(parsePersonMailbox({ relayAddress: "relay.example.org:7443" })).toEqual({
      relayAddress: "relay.example.org:7443",
    });
    expect(() => parsePersonMailbox({})).toThrow();
  });

  it("keeps known error codes and folds unknown ones into failed", async () => {
    invokeMock.mockRejectedValueOnce({ code: "mailbox_exists", message: "already" });
    const { createPersonMailbox, normalizeCollaborationError } = await import("./collaboration");
    await expect(createPersonMailbox("code")).rejects.toMatchObject({ code: "mailbox_exists" });
    expect(normalizeCollaborationError({ code: "surprise", message: "x" }).code).toBe("failed");
    expect(normalizeCollaborationError("plain").message).toBe("plain");
  });

  it("names an invitation to something this person owns", async () => {
    invokeMock.mockRejectedValueOnce({ code: "already_owned", message: "owned" });
    const { acceptInvitation } = await import("./collaboration");
    await expect(acceptInvitation(invitation.id)).rejects.toMatchObject({ code: "already_owned" });
    expect(notifyMock).not.toHaveBeenCalled();
  });

  it("tells this window's subscribers after an accepted change, not after a read or a refused change", async () => {
    const { acceptInvitation, createPersonMailbox, listInvitations, revokeInvitationCode } = await import("./collaboration");
    invokeMock.mockResolvedValueOnce([]);
    await listInvitations();
    expect(notifyMock).not.toHaveBeenCalled();

    invokeMock.mockRejectedValueOnce({ code: "mailbox_exists", message: "already" });
    await expect(createPersonMailbox("code")).rejects.toMatchObject({ code: "mailbox_exists" });
    expect(notifyMock).not.toHaveBeenCalled();

    invokeMock.mockResolvedValueOnce([]);
    await acceptInvitation(invitation.id);
    invokeMock.mockResolvedValueOnce(null);
    await revokeInvitationCode("code-1");
    expect(notifyMock).toHaveBeenCalledTimes(2);
  });

  it("tells subscribers about an accepted change even when its response is malformed", async () => {
    invokeMock.mockResolvedValueOnce({ unexpected: true });
    const { acceptInvitation } = await import("./collaboration");
    await expect(acceptInvitation(invitation.id)).rejects.toMatchObject({ code: "failed" });
    expect(notifyMock).toHaveBeenCalledTimes(1);
  });

  it("reads the vault relay a mailbox can live on and creates the mailbox there without a code", async () => {
    const { createPersonMailboxOnVaultRelay, loadVaultRelay } = await import("./collaboration");
    invokeMock.mockResolvedValueOnce({ relayAddress: "relay.example.org:7443" });
    expect(await loadVaultRelay()).toEqual({ relayAddress: "relay.example.org:7443" });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_vault_relay", undefined);
    invokeMock.mockResolvedValueOnce(null);
    expect(await loadVaultRelay()).toBeNull();
    invokeMock.mockResolvedValueOnce({ relayAddress: 7 });
    await expect(loadVaultRelay()).rejects.toMatchObject({ code: "failed" });
    expect(notifyMock).not.toHaveBeenCalled();

    invokeMock.mockRejectedValueOnce({ code: "no_vault_relay", message: "no relay" });
    await expect(createPersonMailboxOnVaultRelay()).rejects.toMatchObject({ code: "no_vault_relay" });
    expect(notifyMock).not.toHaveBeenCalled();
    invokeMock.mockResolvedValueOnce(null);
    await createPersonMailboxOnVaultRelay();
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_create_mailbox_on_vault_relay", undefined);
    expect(notifyMock).toHaveBeenCalledTimes(1);
  });

  it("reports a malformed response as a failed collaboration error", async () => {
    invokeMock.mockResolvedValueOnce({ relayAddress: 7 });
    const { CollaborationError, loadPersonMailbox } = await import("./collaboration");
    const failure = await loadPersonMailbox().catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(CollaborationError);
    expect(failure).toMatchObject({ code: "failed" });
  });
});

const member = {
  personKey: "b".repeat(43),
  personId: `person:${"d".repeat(32)}`,
  name: "Ana",
  hue: 210,
  nameSource: "member",
  status: "active",
  source: "direct",
  level: "can_comment",
  capabilities: ["comment"],
  accessEndsAt: null,
  isSelf: false,
  channelAdmin: false,
  foundedPrivateChannels: 0,
};

const issued = {
  id: "0123456789abcdef0123456789abcdef",
  inviteeKey: "c".repeat(43),
  name: null,
  hue: 12,
  capabilities: ["comment"],
  state: "pending",
  expiresAt: "2026-12-01T10:00:00.000Z",
};

const sharedAccess = {
  sharing: "shared",
  ownCapabilities: ["comment", "manage_members"],
  isOwner: false,
  members: [member],
  invitations: [issued],
  shareBlock: null,
  privateBlock: null,
  channelPrivacy: null,
  channelFrozen: false,
};

const scope = { kind: "project", rootKey: "p1" } as const;

describe("scoped collaboration client", () => {
  it("reads the access of a shared scope with resolved people", async () => {
    invokeMock.mockResolvedValue(sharedAccess);
    const { loadScopeAccess } = await import("./collaboration");
    const access = await loadScopeAccess(scope);
    expect(invokeMock).toHaveBeenCalledWith("collaboration_scope_access", { scope: { kind: "project", rootKey: "p1" } });
    expect(access.members[0]).toEqual({ ...member, parentTitle: null });
    expect(access.invitations[0].state).toBe("pending");
  });

  it("reads a private scope with no members", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    const access = parseScopeAccess({ ...sharedAccess, sharing: "private", ownCapabilities: [], members: [], invitations: [] });
    expect(access.sharing).toBe("private");
  });

  it.each([
    ["a hue of 360", { ...sharedAccess, members: [{ ...member, hue: 360 }] }],
    ["a negative hue", { ...sharedAccess, members: [{ ...member, hue: -1 }] }],
    ["an unknown level", { ...sharedAccess, members: [{ ...member, level: "admin" }] }],
    ["an unknown name source", { ...sharedAccess, members: [{ ...member, nameSource: "guess" }] }],
    ["a malformed invitation id", { ...sharedAccess, invitations: [{ ...issued, id: "XYZ" }] }],
    ["an unknown invitation state", { ...sharedAccess, invitations: [{ ...issued, state: "lapsed" }] }],
    ["members of a private scope", { ...sharedAccess, sharing: "private" }],
    ["an unknown sharing state", { ...sharedAccess, sharing: "public" }],
  ])("refuses %s", async (_label, value) => {
    const { parseScopeAccess } = await import("./collaboration");
    expect(() => parseScopeAccess(value)).toThrow();
  });

  it("sets a scope restricted and returns its access", async () => {
    invokeMock.mockResolvedValue({ ...sharedAccess, restricted: true });
    const { setScopeRestricted } = await import("./collaboration");
    const access = await setScopeRestricted(scope, true);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_restricted", { request: { scope, restricted: true } });
    expect(access.restricted).toBe(true);
  });

  it("reads a response without the restricted field as inheriting", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    expect(parseScopeAccess(sharedAccess).restricted).toBe(false);
    expect(() => parseScopeAccess({ ...sharedAccess, restricted: "yes" })).toThrow();
  });

  it("reads the anchoring flag, the child flag, and the parent title of inherited people", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    const access = parseScopeAccess({
      ...sharedAccess,
      anchoredHere: false,
      isChild: true,
      members: [{ ...member, source: "inherited", parentTitle: "Garden" }],
    });
    expect(access.anchoredHere).toBe(false);
    expect(access.isChild).toBe(true);
    expect(access.members[0].parentTitle).toBe("Garden");
  });

  it("reads why a private scope cannot be shared and refuses an unknown or missing reason", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    const unshared = { ...sharedAccess, sharing: "private", ownCapabilities: [], members: [], invitations: [] };
    expect(parseScopeAccess(unshared).shareBlock).toBeNull();
    for (const block of ["not_shareable", "desktop_only", "no_enrolled_desktop", "child_spaces_closed", "not_parent_owner", "parent_anchored_elsewhere", "holds_others_rows"]) {
      expect(parseScopeAccess({ ...unshared, shareBlock: block }).shareBlock).toBe(block);
    }
    expect(() => parseScopeAccess({ ...unshared, shareBlock: "maybe_later" })).toThrow();
    expect(() => parseScopeAccess({ ...unshared, shareBlock: undefined })).toThrow();
    expect(parseScopeAccess(unshared).privateBlock).toBeNull();
    expect(parseScopeAccess({ ...unshared, privateBlock: "not_parent_owner" }).privateBlock).toBe("not_parent_owner");
    expect(() => parseScopeAccess({ ...unshared, privateBlock: "maybe_later" })).toThrow();
    expect(() => parseScopeAccess({ ...unshared, privateBlock: undefined })).toThrow();
  });

  it("reads whether a private channel is open to its project and refuses an unknown reason", async () => {
    const { CHANNEL_PRIVACY_BLOCKS, parseScopeAccess } = await import("./collaboration");
    expect(parseScopeAccess(sharedAccess).channelPrivacy).toBeNull();
    for (const block of [null, ...CHANNEL_PRIVACY_BLOCKS]) {
      expect(parseScopeAccess({ ...sharedAccess, channelPrivacy: { opened: true, block } }).channelPrivacy).toEqual({ opened: true, block });
    }
    expect(() => parseScopeAccess({ ...sharedAccess, channelPrivacy: { opened: false, block: "maybe_later" } })).toThrow();
    expect(() => parseScopeAccess({ ...sharedAccess, channelPrivacy: { block: null } })).toThrow();
    expect(() => parseScopeAccess({ ...sharedAccess, channelPrivacy: undefined })).toThrow();
  });

  it.each([
    { kind: "none", ownServer: true },
    { kind: "unnamed", reason: "busy" },
    { kind: "unknown" },
    { kind: "carried", passAtMs: 7 },
    { kind: "failing", problem: "mailboxFull", passAtMs: 7 },
  ])("reads the delivery of a shared scope with relay %j", async (relay) => {
    const { parseScopeAccess } = await import("./collaboration");
    const delivery = { relay, lapsed: [{ change: "access", personKey: "key", name: null, resendable: true }] };
    expect(parseScopeAccess({ ...sharedAccess, delivery }).delivery).toEqual(delivery);
  });

  it("reads no delivery as absent and refuses a malformed one", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    expect(parseScopeAccess({ ...sharedAccess, delivery: null }).delivery).toBeUndefined();
    for (const delivery of [
      { relay: { kind: "maybe" }, lapsed: [] },
      { relay: { kind: "unnamed" }, lapsed: [] },
      { relay: { kind: "failing", problem: "tired", passAtMs: 7 }, lapsed: [] },
      { relay: { kind: "failing", problem: "busy" }, lapsed: [] },
      { relay: { kind: "carried" }, lapsed: [] },
      { relay: { kind: "none" }, lapsed: [] },
      { relay: { kind: "unknown" }, lapsed: [{ change: "found", personKey: "key", name: null }] },
      { relay: { kind: "unknown" }, lapsed: [{ change: "access", personKey: "key", name: null }] },
      { relay: { kind: "unknown" } },
    ]) expect(() => parseScopeAccess({ ...sharedAccess, delivery })).toThrow();
  });

  it("reads the earlier shares of a shared project with what its share did to each", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    expect(parseScopeAccess(sharedAccess).earlierShares).toEqual([]);
    const joined = { kind: "notes_folder", rootKey: "f1", title: "Plans", others: 2, effect: "joined" };
    const refused = { ...joined, rootKey: "f2", effect: "not_joined" };
    const access = parseScopeAccess({ ...sharedAccess, earlierShares: [joined, refused, { ...joined, rootKey: "f3", effect: "requested" }] });
    expect(access.earlierShares.map((share) => share.effect)).toEqual(["joined", "not_joined", "requested"]);
    expect(() => parseScopeAccess({ ...sharedAccess, earlierShares: [{ ...joined, effect: "merged" }] })).toThrow();
    expect(() => parseScopeAccess({ ...sharedAccess, earlierShares: Array.from({ length: 201 }, () => joined) })).toThrow();
  });

  it("reads a response without the newer fields with safe defaults", async () => {
    const { parseScopeAccess } = await import("./collaboration");
    const access = parseScopeAccess(sharedAccess);
    expect(access.anchoredHere).toBe(true);
    expect(access.isChild).toBe(false);
    expect(access.childSpacesOpen).toBe(false);
    expect(parseScopeAccess({ ...sharedAccess, childSpacesOpen: true }).childSpacesOpen).toBe(true);
    expect(() => parseScopeAccess({ ...sharedAccess, childSpacesOpen: "yes" })).toThrow();
    expect(() => parseScopeAccess({ ...sharedAccess, anchoredHere: 1 })).toThrow();
    expect(() => parseScopeAccess({ ...sharedAccess, members: [{ ...member, parentTitle: 4 }] })).toThrow();
  });

  it.each([
    ["an unknown effect", [{ kind: "notes_page", rootKey: "page-1", title: "Notes", others: 0, effect: "moved" }]],
    ["an unknown kind", [{ kind: "calendar", rootKey: "page-1", title: "Notes", others: 0, effect: "requested" }]],
    ["a negative count of people", [{ kind: "notes_page", rootKey: "page-1", title: "Notes", others: -1, effect: "requested" }]],
    ["a missing title", [{ kind: "notes_page", rootKey: "page-1", others: 0, effect: "requested" }]],
    ["a list that is not an array", { kind: "notes_page" }],
  ])("refuses earlier shares with %s", async (_label, earlierShares) => {
    const { parseEarlierShares } = await import("./collaboration");
    expect(() => parseEarlierShares(earlierShares)).toThrow();
  });

  it("refuses more earlier shares than a project lists", async () => {
    const { MAX_EARLIER_SHARES, parseEarlierShares } = await import("./collaboration");
    const share = { kind: "notes_page", rootKey: "page-1", title: "Notes", others: 0, effect: "requested" };
    expect(parseEarlierShares(Array.from({ length: MAX_EARLIER_SHARES }, () => share))).toHaveLength(MAX_EARLIER_SHARES);
    expect(() => parseEarlierShares(Array.from({ length: MAX_EARLIER_SHARES + 1 }, () => share))).toThrow();
  });

  it("shares a project and reads what it did to each item shared before", async () => {
    const outcome = {
      earlierShares: [
        { kind: "notes_page", rootKey: "page-1", title: "Guest notes", others: 1, effect: "requested" },
        { kind: "chat_channel", rootKey: "channel-1", title: "design", others: 2, effect: "not_joined" },
      ],
      removedAgents: 2,
    };
    invokeMock.mockResolvedValue(outcome);
    const { shareScope } = await import("./collaboration");
    const project = { kind: "project" as const, rootKey: "project-1" };
    await expect(shareScope(project)).resolves.toEqual(outcome);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_share", { scope: project });
    invokeMock.mockResolvedValue({ earlierShares: [], removedAgents: 0 });
    await expect(shareScope(scope)).resolves.toEqual({ earlierShares: [], removedAgents: 0 });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_share", { scope });
  });

  it.each([
    ["a bare list", []],
    ["a negative agent count", { earlierShares: [], removedAgents: -1 }],
    ["a fractional agent count", { earlierShares: [], removedAgents: 1.5 }],
    ["no agent count", { earlierShares: [] }],
  ])("refuses a share outcome with %s", async (_label, value) => {
    const { parseShareOutcome } = await import("./collaboration");
    expect(() => parseShareOutcome(value)).toThrow();
  });

  it("sends member changes with the scope and the person", async () => {
    invokeMock.mockResolvedValue(null);
    const { removeMember, setMemberAccess, withdrawInvitation } = await import("./collaboration");
    await setMemberAccess(scope, member.personKey, ["comment"], null);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_access", {
      request: { scope, personKey: member.personKey, capabilities: ["comment"], accessEndsAt: null },
    });
    await removeMember(scope, member.personKey);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_remove_person", {
      request: { scope, personKey: member.personKey },
    });
    await withdrawInvitation(scope, issued.id);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_withdraw_invitation", {
      request: { scope, id: issued.id },
    });
  });

  it("sends the offer of an invitation and reads back whether it was delivered", async () => {
    const answer = { id: issued.id, expiresAt: issued.expiresAt, delivered: false, text: "ganbaru-invite:abc" };
    invokeMock.mockResolvedValue(answer);
    const { issueInvitation } = await import("./collaboration");
    const offer = { title: "Plans", capabilities: ["comment" as const], accessEndsAt: null };
    await expect(issueInvitation(scope, member.personKey, offer)).resolves.toEqual(answer);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_issue_invitation", {
      request: { scope, personKey: member.personKey, title: "Plans", capabilities: ["comment"], accessEndsAt: null },
    });
  });

  it.each([
    ["a malformed id", { id: "XYZ", expiresAt: null, delivered: true, text: "t" }],
    ["a missing delivery flag", { id: issued.id, expiresAt: null, text: "t" }],
    ["a missing text", { id: issued.id, expiresAt: null, delivered: true }],
  ])("refuses an issued invitation with %s", async (_label, value) => {
    const { parseIssuedInvitation } = await import("./collaboration");
    expect(() => parseIssuedInvitation(value)).toThrow();
  });

  it.each([
    ["not_shareable", "shareScope"],
    ["child_spaces_closed", "shareScope"],
    ["no_mailbox", "issueInvitation"],
    ["has_child_spaces", "transferOwnership"],
    ["not_child_space", "setScopeRestricted"],
    ["membership_fixed", "setScopeRestricted"],
    ["child_spaces_closed", "setScopeRestricted"],
    ["child_spaces_closed", "shareScope"],
    ["holds_others_rows", "shareScope"],
    ["not_permitted", "stopSharingScope"],
  ] as const)("surfaces the %s refusal of %s", async (code, name) => {
    invokeMock.mockRejectedValueOnce({ code, message: "refused" });
    const client = await import("./collaboration");
    const call =
      name === "shareScope" || name === "stopSharingScope"
        ? client[name](scope)
        : name === "setScopeRestricted"
          ? client.setScopeRestricted(scope, true)
          : name === "issueInvitation"
          ? client.issueInvitation(scope, member.personKey, { title: "Plans", capabilities: [], accessEndsAt: null })
          : client[name](scope, member.personKey);
    await expect(call).rejects.toMatchObject({ code });
  });
});

const waiting = {
  codeId: "fedcba9876543210fedcba9876543210",
  state: "redeemed",
  redeemerKey: "d".repeat(43),
  redeemerName: "Bo",
  verificationCode: "1234 5678",
  scopeKind: "project",
  rootKey: "p1",
  title: "Plans",
  capabilities: ["comment"],
  accessEndsAt: null,
};

describe("invitation codes", () => {
  it("sends the offer of a code and reads back its text", async () => {
    const answer = { id: waiting.codeId, text: "GANBC-abc", expiresAt: "2026-12-01T10:00:00.000Z" };
    invokeMock.mockResolvedValue(answer);
    const { createInvitationCode } = await import("./collaboration");
    const offer = { title: "Plans", capabilities: ["comment" as const], accessEndsAt: null };
    await expect(createInvitationCode(scope, offer)).resolves.toEqual(answer);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_create_code", {
      request: { scope, title: "Plans", capabilities: ["comment"], accessEndsAt: null, expiresAt: null },
    });
  });

  it("redeems pasted text and reads the inviter", async () => {
    const answer = { inviterKey: "a".repeat(43), inviterName: null, verificationCode: "1234 5678" };
    invokeMock.mockResolvedValue(answer);
    const { redeemInvitationCode } = await import("./collaboration");
    await expect(redeemInvitationCode("GANBC-abc")).resolves.toEqual(answer);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_redeem_code", { request: { text: "GANBC-abc" } });
  });

  it("reads waiting and approved redemptions", async () => {
    const approved = { ...waiting, state: "approved", verificationCode: null, redeemerName: null };
    invokeMock.mockResolvedValue([waiting, approved]);
    const { listPendingApprovals } = await import("./collaboration");
    const approvals = await listPendingApprovals();
    expect(invokeMock).toHaveBeenCalledWith("collaboration_pending_approvals", undefined);
    expect(approvals.map((approval) => approval.state)).toEqual(["redeemed", "approved"]);
  });

  it.each([
    ["a malformed code id", { ...waiting, codeId: "XYZ" }],
    ["an unknown state", { ...waiting, state: "declined" }],
    ["an unknown scope kind", { ...waiting, scopeKind: "diary" }],
    ["an unknown capability", { ...waiting, capabilities: ["own"] }],
    ["a waiting redemption without a verification code", { ...waiting, verificationCode: null }],
    ["an approved redemption with a verification code", { ...waiting, state: "approved" }],
  ])("refuses a pending approval with %s", async (_label, value) => {
    const { parsePendingApprovals } = await import("./collaboration");
    expect(() => parsePendingApprovals([value])).toThrow();
  });

  it.each([
    ["a malformed id", { id: "XYZ", text: "t", expiresAt: null }],
    ["a missing text", { id: waiting.codeId, expiresAt: null }],
  ])("refuses an issued code with %s", async (_label, value) => {
    const { parseIssuedCode } = await import("./collaboration");
    expect(() => parseIssuedCode(value)).toThrow();
  });

  it("refuses a redeemed code without a verification code", async () => {
    const { parseRedeemedCode } = await import("./collaboration");
    expect(() => parseRedeemedCode({ inviterKey: "a", inviterName: null })).toThrow();
  });

  it("returns the invitation an approval issued and nothing for a decline", async () => {
    const invitation = { id: issued.id, expiresAt: null, delivered: true, text: "ganbaru-invite:abc" };
    invokeMock.mockResolvedValueOnce(invitation).mockResolvedValueOnce(null);
    const { answerCodeRedemption } = await import("./collaboration");
    await expect(answerCodeRedemption(waiting.codeId, true)).resolves.toEqual(invitation);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_approve", {
      request: { codeId: waiting.codeId, approve: true },
    });
    await expect(answerCodeRedemption(waiting.codeId, false)).resolves.toBeNull();
  });

  it("surfaces an invalid code as its own refusal", async () => {
    invokeMock.mockRejectedValueOnce({ code: "invalid_code", message: "not a code" });
    const { redeemInvitationCode } = await import("./collaboration");
    await expect(redeemInvitationCode("nonsense")).rejects.toMatchObject({ code: "invalid_code" });
  });

  it.each(["code_expired", "code_already_used", "own_code"])("surfaces %s as its own refusal", async (code) => {
    invokeMock.mockRejectedValueOnce({ code, message: "refused" });
    const { redeemInvitationCode } = await import("./collaboration");
    await expect(redeemInvitationCode("GANBC-abc")).rejects.toMatchObject({ code });
  });
});

describe("waiting redemptions", () => {
  const entry = {
    codeId: "0123456789abcdef0123456789abcdef",
    inviterKey: "a".repeat(43),
    inviterName: "Ada",
    verificationCode: "1234 5678",
    knownInvitationIds: ["fedcba9876543210fedcba9876543210"],
    state: "waiting",
  };

  it("reads the codes this device redeemed and forgets one by inviter", async () => {
    invokeMock.mockResolvedValueOnce([entry, { ...entry, codeId: "f".repeat(32), state: "revoked" }, { ...entry, codeId: "e".repeat(32), state: "expired" }]).mockResolvedValueOnce(null);
    const { forgetWaitingRedemption, listWaitingRedemptions } = await import("./collaboration");
    await expect(listWaitingRedemptions()).resolves.toEqual([
      {
        codeId: entry.codeId,
        result: { inviterKey: entry.inviterKey, inviterName: "Ada", verificationCode: "1234 5678" },
        knownInvitationIds: entry.knownInvitationIds,
        state: "waiting",
      },
      {
        codeId: "f".repeat(32),
        result: { inviterKey: entry.inviterKey, inviterName: "Ada", verificationCode: "1234 5678" },
        knownInvitationIds: entry.knownInvitationIds,
        state: "revoked",
      },
      {
        codeId: "e".repeat(32),
        result: { inviterKey: entry.inviterKey, inviterName: "Ada", verificationCode: "1234 5678" },
        knownInvitationIds: entry.knownInvitationIds,
        state: "expired",
      },
    ]);
    await forgetWaitingRedemption(entry.inviterKey);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_forget_waiting_code", { inviterKey: entry.inviterKey });
  });

  it.each([
    ["a malformed code id", { ...entry, codeId: "XYZ" }],
    ["a malformed known invitation", { ...entry, knownInvitationIds: ["nope"] }],
    ["too many known invitations", { ...entry, knownInvitationIds: Array.from({ length: 65 }, () => entry.codeId) }],
    ["no verification code", { ...entry, verificationCode: undefined }],
    ["no state", { ...entry, state: undefined }],
    ["an unknown state", { ...entry, state: "declined" }],
  ])("refuses a waiting code with %s", async (_label, value) => {
    const { parseWaitingRedemptions } = await import("./collaboration");
    expect(() => parseWaitingRedemptions([value])).toThrow();
  });

  it("refuses a list longer than the native side keeps", async () => {
    const { parseWaitingRedemptions } = await import("./collaboration");
    expect(() => parseWaitingRedemptions(Array.from({ length: 65 }, () => entry))).toThrow();
  });
});

describe("ownership transfer offers", () => {
  const received = {
    offerId: "fedcba9876543210fedcba9876543210",
    direction: "received",
    state: "open",
    spaceId: "0123456789abcdef0123456789abcdef",
    scopeKind: "project",
    rootKey: "p1",
    ownerKey: "a".repeat(43),
    candidateKey: "b".repeat(43),
    title: "Trip plans",
    otherName: "Ada",
    offeredAt: "2026-11-25T10:00:00.000Z",
    expiresAt: "2026-12-02T10:00:00.000Z",
  };

  it("lists sent and received offers", async () => {
    const sent = { ...received, direction: "sent", state: "accepted", scopeKind: null, rootKey: null };
    invokeMock.mockResolvedValue([received, sent]);
    const { listTransferOffers } = await import("./collaboration");
    const offers = await listTransferOffers();
    expect(invokeMock).toHaveBeenCalledWith("collaboration_transfer_offers", undefined);
    expect(offers.map((offer) => [offer.direction, offer.state])).toEqual([
      ["received", "open"],
      ["sent", "accepted"],
    ]);
  });

  it.each([
    ["a malformed offer id", { ...received, offerId: "XYZ" }],
    ["an unknown direction", { ...received, direction: "forwarded" }],
    ["an unknown state", { ...received, state: "taken" }],
    ["a root key without its scope kind", { ...received, scopeKind: null }],
    ["a scope kind without its root key", { ...received, rootKey: null }],
    ["a missing owner key", { ...received, ownerKey: undefined }],
    ["a missing title", { ...received, title: undefined }],
    ["a title past its bound", { ...received, title: "é".repeat(81) }],
  ])("refuses an offer with %s", async (_label, value) => {
    const { parseTransferOffers } = await import("./collaboration");
    expect(() => parseTransferOffers([value])).toThrow();
  });

  it("sends the offer and the answer with their requests", async () => {
    invokeMock.mockResolvedValue(null);
    const { answerTransferOffer, transferOwnership } = await import("./collaboration");
    await transferOwnership({ kind: "project", rootKey: "p1" }, "b".repeat(43));
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_transfer_ownership", {
      request: { scope: { kind: "project", rootKey: "p1" }, personKey: "b".repeat(43) },
    });
    await answerTransferOffer(received.offerId, false);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_answer_transfer", {
      request: { offerId: received.offerId, accept: false },
    });
    const { withdrawTransferOffer } = await import("./collaboration");
    await withdrawTransferOffer(received.offerId);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_withdraw_transfer", { request: { offerId: received.offerId } });
  });
});

describe("invitation notices", () => {
  const notice = { id: "0123456789abcdef0123456789abcdef", title: "Trip plans", inviterName: "Ada", scopeKind: "project" };

  it("claims notices and keeps hidden content as null", async () => {
    invokeMock.mockResolvedValue([notice, { ...notice, id: "fedcba9876543210fedcba9876543210", title: null, inviterName: null, scopeKind: null }]);
    const { claimInvitationNotices } = await import("./collaboration");
    const notices = await claimInvitationNotices();
    expect(invokeMock).toHaveBeenCalledWith("collaboration_claim_invitation_notices", undefined);
    expect(notices[1]).toEqual({ id: "fedcba9876543210fedcba9876543210", title: null, inviterName: null, scopeKind: null });
  });

  it.each([
    ["a malformed id", { ...notice, id: "0123" }],
    ["an unknown scope kind", { ...notice, scopeKind: "diary" }],
    ["a numeric title", { ...notice, title: 4 }],
  ])("refuses a notice with %s", async (_label, value) => {
    const { parseInvitationNotices } = await import("./collaboration");
    expect(() => parseInvitationNotices([value])).toThrow();
  });

  it("keeps the Android refusal as its own code", async () => {
    invokeMock.mockRejectedValueOnce({ code: "desktop_only", message: "desktop only" });
    const { claimInvitationNotices, isRetryableCollaborationError } = await import("./collaboration");
    await expect(claimInvitationNotices()).rejects.toMatchObject({ code: "desktop_only" });
    expect(isRetryableCollaborationError("desktop_only")).toBe(false);
  });

  it("shows a notification with its invitation id", async () => {
    invokeMock.mockResolvedValue(null);
    const { showCollaborationNotification } = await import("./collaboration");
    await showCollaborationNotification({ title: "T", body: "B", openLabel: "Open", invitationId: notice.id, playSound: true });
    expect(invokeMock).toHaveBeenCalledWith("show_collaboration_notification", {
      title: "T",
      body: "B",
      openLabel: "Open",
      invitationId: notice.id,
      playSound: true,
    });
  });

  it("reads only a well formed open payload", async () => {
    const { parseCollaborationNotificationOpen } = await import("./collaboration");
    expect(parseCollaborationNotificationOpen({ invitationId: notice.id })).toBe(notice.id);
    expect(parseCollaborationNotificationOpen({ invitationId: notice.id.toUpperCase() })).toBeNull();
    expect(parseCollaborationNotificationOpen({})).toBeNull();
    expect(parseCollaborationNotificationOpen(null)).toBeNull();
  });
});

describe("scope codes", () => {
  const issued = {
    id: "0123456789abcdef0123456789abcdef",
    state: "issued",
    issuedAt: "2026-11-25T10:00:00.000Z",
    expiresAt: "2026-12-02T10:00:00.000Z",
    redeemerName: null,
    capabilities: ["comment"],
    text: "GANBC-abc",
  };
  const redeemed = { ...issued, id: "fedcba9876543210fedcba9876543210", state: "redeemed", redeemerName: "Ada", text: null };

  it("lists a scope's codes and revokes one", async () => {
    invokeMock.mockResolvedValueOnce([issued, redeemed]);
    const { listScopeCodes, revokeInvitationCode } = await import("./collaboration");
    const codes = await listScopeCodes({ kind: "project", rootKey: "p1" });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_scope_codes", { request: { scope: { kind: "project", rootKey: "p1" } } });
    expect(codes.map((code) => code.state)).toEqual(["issued", "redeemed"]);
    invokeMock.mockResolvedValueOnce(null);
    await revokeInvitationCode(issued.id);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_revoke_code", { request: { codeId: issued.id } });
  });

  it("changes a code's access and expiry in place", async () => {
    const { setInvitationCodeAccess, setInvitationCodeExpiry } = await import("./collaboration");
    invokeMock.mockResolvedValueOnce(null);
    await setInvitationCodeAccess(issued.id, ["comment", "edit_notes"]);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_code_access", { request: { codeId: issued.id, capabilities: ["comment", "edit_notes"] } });
    invokeMock.mockResolvedValueOnce(null);
    await setInvitationCodeAccess(issued.id, ["comment"], "2026-11-26T10:00:00.000Z");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_code_access", { request: { codeId: issued.id, capabilities: ["comment"], expiresAt: "2026-11-26T10:00:00.000Z" } });
    invokeMock.mockResolvedValueOnce(null);
    await expect(setInvitationCodeExpiry(issued.id, "2026-11-26T10:00:00.000Z")).resolves.toBeUndefined();
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_code_expiry", { request: { codeId: issued.id, expiresAt: "2026-11-26T10:00:00.000Z" } });
  });

  it.each([
    ["an unknown state", { ...issued, state: "approved" }],
    ["a redeemer on an unredeemed code", { ...issued, redeemerName: "Ada" }],
    ["a malformed id", { ...issued, id: "nope" }],
    ["a missing expiry", { ...issued, expiresAt: undefined }],
    ["no text on an unused code", { ...issued, text: null }],
    ["text on a redeemed code", { ...redeemed, text: "GANBC-abc" }],
    ["an unknown capability", { ...issued, capabilities: ["fly"] }],
  ])("refuses a code with %s", async (_label, value) => {
    const { parseScopeCodes } = await import("./collaboration");
    expect(() => parseScopeCodes([value])).toThrow();
  });
});

describe("emptyOffDesktop", () => {
  it("passes a list through", async () => {
    const { emptyOffDesktop } = await import("./collaboration");
    await expect(emptyOffDesktop(Promise.resolve([1, 2]))).resolves.toEqual([1, 2]);
  });

  it("reads a list the phone refuses as empty", async () => {
    const { emptyOffDesktop } = await import("./collaboration");
    await expect(emptyOffDesktop(Promise.reject({ code: "desktop_only", message: "computer only" }))).resolves.toEqual([]);
  });

  it("keeps every other failure", async () => {
    const { emptyOffDesktop } = await import("./collaboration");
    const failure = { code: "failed", message: "busy" };
    await expect(emptyOffDesktop(Promise.reject(failure))).rejects.toBe(failure);
  });
});

describe("shared scopes", () => {
  const owned = {
    kind: "project",
    rootKey: "p1",
    sharing: "shared",
    isOwner: true,
    ownStatus: "active",
    ownCapabilities: ["comment", "edit_tasks", "manage_space"],
    otherPeople: 2,
    title: "Garden",
    heldWithoutParent: false,
    contextTitle: null,
  };

  it("lists the shared roots through the read command", async () => {
    invokeMock.mockResolvedValue([
      owned,
      { ...owned, kind: "chat_channel", rootKey: "c1", isOwner: false, title: null, heldWithoutParent: true, contextTitle: "Garden" },
    ]);
    const { listSharedScopes } = await import("./collaboration");
    const roots = await listSharedScopes();
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_shared_scopes", undefined);
    expect(roots.map((root) => [root.kind, root.rootKey, root.isOwner])).toEqual([
      ["project", "p1", true],
      ["chat_channel", "c1", false],
    ]);
    expect(roots[1].contextTitle).toBe("Garden");
  });

  it("lists the roots the vault's server delivers, and refuses an unknown kind", async () => {
    const rows = [
      { kind: "project", rootKey: "p1", title: "Garden" },
      { kind: "chat_conversation", rootKey: "s1", title: null },
    ];
    invokeMock.mockResolvedValue(rows);
    const { listDeliveredScopes } = await import("./collaboration");
    await expect(listDeliveredScopes()).resolves.toEqual(rows);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_delivered_scopes", undefined);
    invokeMock.mockResolvedValue([{ ...rows[0], kind: "calendar" }]);
    await expect(listDeliveredScopes()).rejects.toThrow();
  });

  it("reads a pending root without standing", async () => {
    const { parseSharedScopes } = await import("./collaboration");
    const [root] = parseSharedScopes([{ ...owned, sharing: "pending", isOwner: false, ownStatus: null, ownCapabilities: [], otherPeople: 0 }]);
    expect(root.sharing).toBe("pending");
    expect(root.ownStatus).toBeNull();
  });

  it.each([
    ["a private root", { ...owned, sharing: "private" }],
    ["an unknown kind", { ...owned, kind: "calendar" }],
    ["an unknown status", { ...owned, ownStatus: "banned" }],
    ["an unknown capability", { ...owned, ownCapabilities: ["delete"] }],
    ["a negative count", { ...owned, otherPeople: -1 }],
    ["a missing shell flag", { ...owned, heldWithoutParent: undefined }],
  ])("refuses %s", async (_label, value) => {
    const { parseSharedScopes } = await import("./collaboration");
    expect(() => parseSharedScopes([value])).toThrow();
  });

  it("reports an unexpected response as a failed read", async () => {
    invokeMock.mockResolvedValue({ roots: [] });
    const { listSharedScopes } = await import("./collaboration");
    await expect(listSharedScopes()).rejects.toMatchObject({ code: "failed" });
  });
});

describe("private conversations", () => {
  const bob = "b".repeat(43);
  const privateChannel = {
    kind: "channel",
    conversationId: "conversation:one",
    channelId: "channel:one",
    name: "design",
    state: "active",
    createdBySelf: true,
    people: [{ personKey: bob, name: "Bob", admitted: true }],
    unreadCount: 0,
    partnerLeft: false,
  };
  const direct = {
    ...privateChannel,
    kind: "direct",
    channelId: null,
    name: null,
    state: "held",
    people: [{ personKey: bob, name: null, admitted: false }],
  };
  const timestamp = "2026-07-20T12:00:00Z";
  const channelRead = {
    id: "channel:one",
    conversationId: "conversation:one",
    projectId: "project-1",
    name: "design",
    topic: "",
    isDefault: false,
    memberships: [],
    messageCount: 0,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: timestamp,
    attentionState: null,
    revision: 1,
    archivedAt: null,
    createdAt: timestamp,
    updatedAt: timestamp,
  };

  it("lists a project's private channels and direct conversations as a read", async () => {
    invokeMock.mockResolvedValue({ projectShared: true, block: null, route: "here", starts: [], conversations: [privateChannel, direct] });
    const { listPrivateConversations } = await import("./collaboration");
    const listed = await listPrivateConversations("project-1");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_private_conversations", { request: { projectId: "project-1" } });
    expect(notifyMock).not.toHaveBeenCalled();
    expect(listed.conversations.map((item) => [item.kind, item.state])).toEqual([
      ["channel", "active"],
      ["direct", "held"],
    ]);
    expect(listed.conversations[1]?.people).toEqual([{ personKey: bob, name: null, admitted: false }]);
  });

  it("reads why this device cannot start one", async () => {
    const { parsePrivateConversations } = await import("./collaboration");
    const view = parsePrivateConversations({ projectShared: true, block: "parent_anchored_elsewhere", route: null, starts: [], conversations: [] });
    expect(view.block).toBe("parent_anchored_elsewhere");
    expect(() => parsePrivateConversations({ projectShared: true, block: "elsewhere", route: null, starts: [], conversations: [] })).toThrow();
  });

  it.each([
    ["a channel without its channel id", { ...privateChannel, channelId: null }],
    ["a direct conversation with a channel id", { ...direct, channelId: "channel:one" }],
    ["an unknown state", { ...privateChannel, state: "founded" }],
    ["an unknown kind", { ...privateChannel, kind: "group" }],
    ["an empty conversation id", { ...privateChannel, conversationId: "" }],
    ["a missing creator flag", { ...privateChannel, createdBySelf: undefined }],
    ["a missing partner left flag", { ...privateChannel, partnerLeft: undefined }],
    ["a negative unread count", { ...privateChannel, unreadCount: -1 }],
    ["a person given as bare key text", { ...privateChannel, people: [bob] }],
    ["a person without an admission flag", { ...privateChannel, people: [{ personKey: bob, name: null }] }],
  ])("refuses %s", async (_label, value) => {
    const { parsePrivateConversations } = await import("./collaboration");
    expect(() => parsePrivateConversations({ projectShared: true, block: null, route: "here", starts: [], conversations: [value] })).toThrow();
  });

  it("refuses lists longer than the Rust bounds", async () => {
    const { MAX_LISTED_PRIVATE_CONVERSATIONS, parsePrivateConversations } = await import("./collaboration");
    const conversations = Array.from({ length: MAX_LISTED_PRIVATE_CONVERSATIONS + 1 }, () => privateChannel);
    expect(() => parsePrivateConversations({ projectShared: true, block: null, route: "here", starts: [], conversations })).toThrow();
  });

  it("reads a private channel with any number of people", async () => {
    const { parsePrivateConversations } = await import("./collaboration");
    const people = Array.from({ length: 300 }, () => privateChannel.people[0]);
    const view = parsePrivateConversations({ projectShared: true, block: null, route: "here", starts: [], conversations: [{ ...privateChannel, people }] });
    expect(view.conversations[0]?.people).toHaveLength(300);
  });

  it("creates a private channel as a change and returns the people not added with their reasons", async () => {
    invokeMock.mockResolvedValue({
      channel: channelRead,
      conversationId: "conversation:one",
      state: "active",
      notAdded: [{ personKey: bob, reason: "refused" }],
      stopped: null,
    });
    const { createPrivateChannel } = await import("./private-channels");
    const created = await createPrivateChannel("project-1", "design", "", [bob]);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_create_private_channel", {
      request: { projectId: "project-1", name: "design", topic: "", memberKeys: [bob] },
    });
    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(created.channel.id).toBe("channel:one");
    expect(created.notAdded).toEqual([{ personKey: bob, reason: "refused" }]);
  });

  it("makes a channel private as a change with the people who stay", async () => {
    invokeMock.mockResolvedValue({
      conversationId: "conversation:one",
      state: "pending",
      notAdded: [{ personKey: bob, reason: "founding" }],
      stopped: null,
    });
    const { makeChannelPrivate } = await import("./collaboration");
    const settled = await makeChannelPrivate("project-1", "channel:one", [bob]);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_make_channel_private", {
      request: { projectId: "project-1", channelId: "channel:one", memberKeys: [bob] },
    });
    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(settled.notAdded).toEqual([{ personKey: bob, reason: "founding" }]);
  });

  it("opens a private channel as a change, and tells whether the channel is open already", async () => {
    const { makeChannelOpen } = await import("./collaboration");
    invokeMock.mockResolvedValueOnce({ opened: true }).mockResolvedValueOnce({ opened: false }).mockResolvedValueOnce({ opened: "soon" });
    expect(await makeChannelOpen("project-1", "channel:one")).toBe(true);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_make_channel_open", {
      request: { projectId: "project-1", channelId: "channel:one" },
    });
    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(await makeChannelOpen("project-1", "channel:one")).toBe(false);
    await expect(makeChannelOpen("project-1", "channel:one")).rejects.toThrow();
  });

  it("refuses a created channel whose setup names another conversation", async () => {
    const { parsePrivateChannelCreated } = await import("./private-channels");
    expect(() =>
      parsePrivateChannelCreated({ channel: channelRead, conversationId: "conversation:two", state: "active", notAdded: [], stopped: null }),
    ).toThrow();
    expect(() =>
      parsePrivateChannelCreated({
        channel: channelRead,
        conversationId: "conversation:one",
        state: "active",
        notAdded: [{ personKey: bob, reason: "later" }],
        stopped: null,
      }),
    ).toThrow();
  });

  it("opens a direct conversation and reads where its setup stands", async () => {
    invokeMock.mockResolvedValue({
      conversationId: "conversation:direct",
      state: "pending",
      notAdded: [{ personKey: bob, reason: "founding" }],
      stopped: null,
    });
    const { openDirectConversation } = await import("./collaboration");
    const opened = await openDirectConversation("project-1", bob);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_open_direct_conversation", {
      request: { projectId: "project-1", personKey: bob },
    });
    expect(opened).toEqual({
      conversationId: "conversation:direct",
      state: "pending",
      notAdded: [{ personKey: bob, reason: "founding" }],
      stopped: null,
    });
    invokeMock.mockResolvedValue({ conversationId: "conversation:direct", admitted: false });
    await expect(openDirectConversation("project-1", bob)).rejects.toMatchObject({ code: "failed" });
  });

  it("finishes and discards a setup by its conversation id", async () => {
    invokeMock.mockResolvedValue({ conversationId: "conversation:one", state: "held", notAdded: [], stopped: { code: "relay_unavailable", message: "offline" } });
    const { discardPrivateConversation, finishPrivateConversation } = await import("./collaboration");
    const finished = await finishPrivateConversation("project-1", "conversation:one");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_finish_private_conversation", {
      request: { projectId: "project-1", conversationId: "conversation:one" },
    });
    expect(finished.notAdded).toEqual([]);
    expect(finished.stopped).toBe("relay_unavailable");
    const { parsePrivateSettled } = await import("./collaboration");
    expect(() => parsePrivateSettled({ conversationId: "conversation:one", state: "held", notAdded: [], stopped: { code: "unknown" } })).toThrow();
    expect(() => parsePrivateSettled({ conversationId: "conversation:one", state: "held", notAdded: [] })).toThrow();
    invokeMock.mockResolvedValue(null);
    await discardPrivateConversation("project-1", "conversation:one");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_discard_private_conversation", {
      request: { projectId: "project-1", conversationId: "conversation:one" },
    });
    expect(notifyMock).toHaveBeenCalledTimes(2);
  });

  it("reads a phone's starts and the computer that founds them", async () => {
    const { MAX_PRIVATE_START_MEMBERS, parsePrivateConversations } = await import("./collaboration");
    const startId = "ab".repeat(16);
    const waiting = { startId, kind: "direct", name: null, people: [{ personKey: bob, name: "Bob", admitted: false }], founded: false, failure: null };
    const failed = { ...waiting, kind: "channel", name: "design", failure: "key_unavailable" };
    const founded = { ...waiting, founded: true };
    const view = parsePrivateConversations({ projectShared: true, block: null, route: "enrolled_desktop", starts: [waiting, failed, founded], conversations: [] });
    expect(view.route).toBe("enrolled_desktop");
    expect(view.starts.map((start) => [start.kind, start.founded, start.failure])).toEqual([["direct", false, null], ["channel", false, "key_unavailable"], ["direct", true, null]]);
    const refused = (start: unknown) => () => parsePrivateConversations({ projectShared: true, block: null, route: "here", starts: [start], conversations: [] });
    expect(refused({ ...waiting, startId: "AB".repeat(16) })).toThrow();
    expect(refused({ ...waiting, startId: "ab" })).toThrow();
    expect(refused({ ...waiting, failure: "later" })).toThrow();
    expect(refused({ ...waiting, name: "design" })).toThrow();
    expect(refused({ ...waiting, people: [] })).toThrow();
    expect(refused({ ...failed, name: null })).toThrow();
    expect(refused({ ...failed, founded: true })).toThrow();
    expect(refused({ ...waiting, founded: undefined })).toThrow();
    const person = waiting.people[0];
    const full = { ...failed, people: Array.from({ length: MAX_PRIVATE_START_MEMBERS }, () => person) };
    expect(refused(full)).not.toThrow();
    expect(refused({ ...full, people: [...full.people, person] })).toThrow();
    expect(() => parsePrivateConversations({ projectShared: true, block: null, route: "elsewhere", starts: [], conversations: [] })).toThrow();
    expect(() => parsePrivateConversations({ projectShared: true, block: null, conversations: [] })).toThrow();
  });

  it("starts, retries, and discards a start as changes and reads what each answered", async () => {
    const startId = "cd".repeat(16);
    const { discardPrivateStart, retryPrivateStart, startDirectConversation, startPrivateChannel } = await import("./collaboration");
    invokeMock.mockResolvedValue({ kind: "starting", startId });
    await expect(startDirectConversation("project-1", bob)).resolves.toEqual({ kind: "starting", startId });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_start_direct_conversation", { request: { projectId: "project-1", personKey: bob } });
    await expect(startPrivateChannel("project-1", "design", "", [bob])).resolves.toEqual({ kind: "starting", startId });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_start_private_channel", {
      request: { projectId: "project-1", name: "design", topic: "", memberKeys: [bob] },
    });
    invokeMock.mockResolvedValue({ kind: "opened", conversationId: "conversation:direct" });
    await expect(retryPrivateStart("project-1", startId)).resolves.toEqual({ kind: "opened", conversationId: "conversation:direct" });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_retry_private_start", { request: { projectId: "project-1", startId } });
    invokeMock.mockResolvedValue(null);
    await discardPrivateStart("project-1", startId);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_discard_private_start", { request: { projectId: "project-1", startId } });
    expect(notifyMock).toHaveBeenCalledTimes(4);
    invokeMock.mockResolvedValue({ kind: "starting", conversationId: "conversation:direct" });
    await expect(startDirectConversation("project-1", bob)).rejects.toMatchObject({ code: "failed" });
  });

  it("passes a desktop-only refusal through with its code", async () => {
    invokeMock.mockRejectedValue({ code: "desktop_only", message: "runs on a desktop" });
    const { createPrivateChannel } = await import("./private-channels");
    await expect(createPrivateChannel("project-1", "design", "", [])).rejects.toMatchObject({ code: "desktop_only" });
  });
});
