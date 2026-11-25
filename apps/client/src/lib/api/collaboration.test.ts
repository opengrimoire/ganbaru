import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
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
  });

  it("sends the invitation id in the request of accept, decline, and leave", async () => {
    invokeMock.mockResolvedValue([]);
    const { acceptInvitation, declineInvitation, leaveSharedSpace } = await import("./collaboration");
    await acceptInvitation(invitation.id);
    await declineInvitation(invitation.id);
    await leaveSharedSpace(invitation.id);
    expect(invokeMock.mock.calls.map(([command]) => command)).toEqual([
      "collaboration_accept",
      "collaboration_decline",
      "collaboration_leave",
    ]);
    for (const [, args] of invokeMock.mock.calls) {
      expect(args).toEqual({ request: { id: invitation.id } });
    }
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

  it("reports a malformed response as a failed collaboration error", async () => {
    invokeMock.mockResolvedValueOnce({ relayAddress: 7 });
    const { CollaborationError, loadPersonMailbox } = await import("./collaboration");
    const failure = await loadPersonMailbox().catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(CollaborationError);
    expect(failure).toMatchObject({ code: "failed" });
  });
});
