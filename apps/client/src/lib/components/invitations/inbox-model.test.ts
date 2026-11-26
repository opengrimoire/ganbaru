import { describe, expect, it } from "vitest";
import type { PendingApproval, ReceivedInvitation, TransferOffer } from "$lib/api/collaboration";
import {
  buildInvitationSections,
  canAnswer,
  canLeave,
  diffInbox,
  invitationProgress,
  attentionKeys,
  nextExpiryMs,
  openReceivedTransfers,
  sentTransfers,
  type InboxSnapshot,
} from "./inbox-model";

const NOW = Date.parse("2026-11-20T12:00:00.000Z");
const FUTURE = "2026-12-01T00:00:00.000Z";
const PAST = "2026-11-01T00:00:00.000Z";

function invitation(partial: Partial<ReceivedInvitation> & { id: string }): ReceivedInvitation {
  return {
    title: "Garden",
    inviterKey: "inviter",
    inviterName: "Ana",
    scopeKind: "project",
    capabilities: ["comment"],
    accessEndsAt: null,
    expiresAt: FUTURE,
    state: "pending",
    held: false,
    verificationCode: null,
    join: null,
    ...partial,
  };
}

function approval(partial: Partial<PendingApproval> & { codeId: string }): PendingApproval {
  return {
    state: "redeemed",
    redeemerKey: "redeemer",
    redeemerName: null,
    verificationCode: "123456",
    scopeKind: "project",
    rootKey: "p1",
    title: "Garden",
    capabilities: ["comment"],
    accessEndsAt: null,
    ...partial,
  };
}

function offer(partial: Partial<TransferOffer> & { offerId: string }): TransferOffer {
  return {
    direction: "received",
    state: "open",
    spaceId: "s1",
    scopeKind: "project",
    rootKey: "p1",
    ownerKey: "owner",
    candidateKey: "me",
    otherName: "Ana",
    offeredAt: null,
    expiresAt: FUTURE,
    ...partial,
  };
}

describe("invitationProgress", () => {
  it("reads a pending invitation as offered until its expiry", () => {
    expect(invitationProgress(invitation({ id: "a" }), NOW)).toEqual({ kind: "offered" });
    expect(invitationProgress(invitation({ id: "a", expiresAt: PAST }), NOW)).toEqual({ kind: "expired" });
  });

  it("treats the exact expiry instant as expired", () => {
    expect(invitationProgress(invitation({ id: "a", expiresAt: "2026-11-20T12:00:00.000Z" }), NOW)).toEqual({ kind: "expired" });
  });

  it("reads a declined invitation as declined whatever its expiry", () => {
    expect(invitationProgress(invitation({ id: "a", state: "declined", expiresAt: PAST }), NOW)).toEqual({ kind: "declined" });
  });

  it("reads an accepted invitation without a join record as joining on another device", () => {
    expect(invitationProgress(invitation({ id: "a", state: "accepted" }), NOW)).toEqual({ kind: "joining", here: false });
  });

  it("follows the join status and the device that drives it", () => {
    const joined = invitation({ id: "a", state: "accepted", join: { status: "joined", end: null, onThisDevice: true } });
    expect(invitationProgress(joined, NOW)).toEqual({ kind: "joined", here: true });
    const waiting = invitation({ id: "a", state: "accepted", join: { status: "waiting", end: null, onThisDevice: false } });
    expect(invitationProgress(waiting, NOW)).toEqual({ kind: "joining", here: false });
    const ended = invitation({ id: "a", state: "accepted", join: { status: "ended", end: "refused", onThisDevice: true } });
    expect(invitationProgress(ended, NOW)).toEqual({ kind: "ended", end: "refused" });
  });

  it("falls back to lapsed for an ended join without a reason", () => {
    const ended = invitation({ id: "a", state: "accepted", join: { status: "ended", end: null, onThisDevice: true } });
    expect(invitationProgress(ended, NOW)).toEqual({ kind: "ended", end: "lapsed" });
  });
});

describe("buildInvitationSections", () => {
  it("splits offers, active joins, and the past, with the soonest offer and the latest past row first", () => {
    const sections = buildInvitationSections(
      [
        invitation({ id: "late", expiresAt: "2026-12-20T00:00:00.000Z" }),
        invitation({ id: "soon", expiresAt: "2026-11-25T00:00:00.000Z" }),
        invitation({ id: "joined", state: "accepted", join: { status: "joined", end: null, onThisDevice: true } }),
        invitation({ id: "lapsed", expiresAt: PAST }),
        invitation({ id: "no", state: "declined" }),
      ],
      NOW,
    );
    expect(sections.offered.map((row) => row.id)).toEqual(["soon", "late"]);
    expect(sections.active.map((row) => row.id)).toEqual(["joined"]);
    expect(sections.past.map((row) => row.id)).toEqual(["no", "lapsed"]);
  });

  it("names the preset a capability set equals and leaves a custom set without one", () => {
    const [preset] = buildInvitationSections([invitation({ id: "a", capabilities: ["comment"] })], NOW).offered;
    expect(preset?.level).toBe("can_comment");
    const [custom] = buildInvitationSections([invitation({ id: "b", capabilities: ["edit_tasks"] })], NOW).offered;
    expect(custom?.level).toBeNull();
  });
});

describe("row actions", () => {
  it("lets only an open offer be answered", () => {
    const [open] = buildInvitationSections([invitation({ id: "a" })], NOW).offered;
    const [past] = buildInvitationSections([invitation({ id: "b", expiresAt: PAST })], NOW).past;
    expect(canAnswer(open!)).toBe(true);
    expect(canAnswer(past!)).toBe(false);
  });

  it("lets a person leave only from the device that drives a join that has not ended", () => {
    const rowFor = (join: ReceivedInvitation["join"]) =>
      buildInvitationSections([invitation({ id: "a", state: "accepted", join })], NOW);
    const here = rowFor({ status: "joined", end: null, onThisDevice: true }).active[0]!;
    const elsewhere = rowFor({ status: "joined", end: null, onThisDevice: false }).active[0]!;
    const ended = rowFor({ status: "ended", end: "removed", onThisDevice: true }).past[0]!;
    expect(canLeave(here)).toBe(true);
    expect(canLeave(elsewhere)).toBe(false);
    expect(canLeave(ended)).toBe(false);
  });
});

describe("waiting items", () => {
  it("keeps only open ownership offers the person received", () => {
    const list = [
      offer({ offerId: "a" }),
      offer({ offerId: "b", direction: "sent" }),
      offer({ offerId: "c", state: "accepted" }),
      offer({ offerId: "d", expiresAt: PAST }),
      offer({ offerId: "e", expiresAt: null }),
    ];
    expect(openReceivedTransfers(list, NOW).map((entry) => entry.offerId)).toEqual(["a", "e"]);
    expect(sentTransfers(list).map((entry) => entry.offerId)).toEqual(["b"]);
  });

  it("keys open invitations, held ones included, redemptions waiting for a decision, and open offers", () => {
    const keys = attentionKeys(
      [invitation({ id: "a" }), invitation({ id: "h", held: true }), invitation({ id: "old", expiresAt: PAST }), invitation({ id: "no", state: "declined" })],
      [approval({ codeId: "x" }), approval({ codeId: "y", state: "approved" })],
      [offer({ offerId: "o" }), offer({ offerId: "s", direction: "sent" })],
      NOW,
    );
    expect(keys).toEqual(["invitation:a", "invitation:h", "approval:x", "transfer:o"]);
  });

  it("finds the next open expiry and ignores what already expired or is closed", () => {
    const soon = "2026-11-21T00:00:00.000Z";
    expect(nextExpiryMs([invitation({ id: "a" }), invitation({ id: "b", expiresAt: PAST })], [offer({ offerId: "o", expiresAt: soon })], NOW)).toBe(Date.parse(soon));
    expect(nextExpiryMs([invitation({ id: "a", state: "declined" })], [offer({ offerId: "o", expiresAt: null })], NOW)).toBeNull();
    expect(nextExpiryMs([], [], NOW)).toBeNull();
  });
});

describe("diffInbox", () => {
  const joiningHere = invitation({ id: "j", state: "accepted", join: { status: "waiting", end: null, onThisDevice: true } });

  it("reports nothing on the first read", () => {
    const { notifications, snapshot } = diffInbox(null, [invitation({ id: "a" })], NOW);
    expect(notifications).toEqual([]);
    expect(snapshot.get("a")).toBe("offered");
  });

  it("reports a new open invitation once", () => {
    const first = diffInbox(null, [], NOW).snapshot;
    const second = diffInbox(first, [invitation({ id: "a" })], NOW);
    expect(second.notifications).toEqual([{ kind: "received", id: "a", title: "Garden", inviterName: "Ana" }]);
    expect(diffInbox(second.snapshot, [invitation({ id: "a" })], NOW).notifications).toEqual([]);
  });

  it("stays quiet for held and already expired arrivals", () => {
    const previous: InboxSnapshot = new Map();
    const { notifications } = diffInbox(previous, [invitation({ id: "a", held: true }), invitation({ id: "b", expiresAt: PAST })], NOW);
    expect(notifications).toEqual([]);
  });

  it("reports a join that turns joined on this device", () => {
    const previous = diffInbox(null, [joiningHere], NOW).snapshot;
    const joined = invitation({ id: "j", state: "accepted", join: { status: "joined", end: null, onThisDevice: true } });
    expect(diffInbox(previous, [joined], NOW).notifications).toEqual([{ kind: "joined", id: "j", title: "Garden" }]);
  });

  it("stays quiet when another device completes the join", () => {
    const waitingElsewhere = invitation({ id: "j", state: "accepted", join: { status: "waiting", end: null, onThisDevice: false } });
    const previous = diffInbox(null, [waitingElsewhere], NOW).snapshot;
    const joined = invitation({ id: "j", state: "accepted", join: { status: "joined", end: null, onThisDevice: false } });
    expect(diffInbox(previous, [joined], NOW).notifications).toEqual([]);
  });

  it("does not report a join already complete when first seen", () => {
    const previous: InboxSnapshot = new Map();
    const joined = invitation({ id: "j", state: "accepted", join: { status: "joined", end: null, onThisDevice: true } });
    expect(diffInbox(previous, [joined], NOW).notifications).toEqual([]);
  });
});
