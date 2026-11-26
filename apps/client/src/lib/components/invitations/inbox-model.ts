import type {
  CollaborationCapability,
  JoinEnd,
  PendingApproval,
  ReceivedInvitation,
  SharedScopeKind,
  TransferOffer,
} from "$lib/api/collaboration";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { levelForCapabilities, type GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * Presentation models of the invitations inbox: what each received invitation, code redemption, and ownership offer
 * offers the person right now. Everything here is pure and takes the current time as an argument, so late and
 * expired entries are decided in one place.
 */

/** Where a received invitation stands, from the person's side. */
export type InvitationProgress =
  /** Waiting for an answer, and still open. */
  | { kind: "offered" }
  /** Never answered, and past its expiry. */
  | { kind: "expired" }
  | { kind: "declined" }
  /** Accepted; the join runs on this device (`here`) or on another device of the person. */
  | { kind: "joining"; here: boolean }
  | { kind: "joined"; here: boolean }
  | { kind: "ended"; end: JoinEnd };

export interface InvitationRow {
  id: string;
  title: string;
  inviterKey: string;
  /** The inviter's contact name, null for a sender who is not a contact. */
  inviterName: string | null;
  /** Whether the sender is an active contact; a missing signal reads as unknown, and a name alone is no evidence. */
  sender: InvitationSender;
  /** The code to check with a sender who is not a contact: their verification code, or the one the invitation carries. */
  senderCode: string | null;
  scopeKind: SharedScopeKind | null;
  /** The preset the capabilities equal, or null for a custom set. */
  level: GrantableAccessLevel | null;
  capabilities: readonly CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  expiresAt: UtcTimestamp;
  /** Kept for review without a prompt because the sender was not trusted to invite. */
  held: boolean;
  progress: InvitationProgress;
}

/** The rows of the inbox in the order they are shown: open offers, then joins in progress or done, then the past. */
export interface InvitationSections {
  offered: InvitationRow[];
  active: InvitationRow[];
  past: InvitationRow[];
}

function expiryMs(expiresAt: UtcTimestamp): number {
  return Date.parse(expiresAt);
}

/** Where `invitation` stands at `nowMs`. An accepted invitation without a join record reads as joining elsewhere. */
export function invitationProgress(invitation: ReceivedInvitation, nowMs: number): InvitationProgress {
  if (invitation.state === "declined") return { kind: "declined" };
  if (invitation.state === "pending") {
    return expiryMs(invitation.expiresAt) <= nowMs ? { kind: "expired" } : { kind: "offered" };
  }
  const join = invitation.join;
  if (join === null) return { kind: "joining", here: false };
  if (join.status === "ended") return { kind: "ended", end: join.end ?? "lapsed" };
  return { kind: join.status === "joined" ? "joined" : "joining", here: join.onThisDevice };
}

/**
 * How much the inbox trusts who sent an invitation: a contact allowed to invite, a contact who is not, or someone
 * unknown. Only an unknown sender is asked to check a code, and only a contact gets Accept as the main action.
 */
export type InvitationSender = "trusted" | "contact" | "unknown";

/** Reads the sender signals; an invitation without them is treated as from someone unknown. */
export function invitationSender(invitation: ReceivedInvitation): InvitationSender {
  if (invitation.inviterKnown !== true) return "unknown";
  return invitation.inviterTrustActive === true ? "trusted" : "contact";
}

function toRow(invitation: ReceivedInvitation, nowMs: number): InvitationRow {
  return {
    id: invitation.id,
    title: invitation.title,
    inviterKey: invitation.inviterKey,
    inviterName: invitation.inviterName,
    scopeKind: invitation.scopeKind,
    level: levelForCapabilities(invitation.capabilities),
    capabilities: invitation.capabilities,
    accessEndsAt: invitation.accessEndsAt,
    expiresAt: invitation.expiresAt,
    held: invitation.held,
    sender: invitationSender(invitation),
    senderCode: invitation.inviterVerificationCode ?? invitation.verificationCode,
    progress: invitationProgress(invitation, nowMs),
  };
}

/** Splits the invitations into the inbox sections; open offers list the soonest expiry first, past rows the latest first. */
export function buildInvitationSections(invitations: readonly ReceivedInvitation[], nowMs: number): InvitationSections {
  const sections: InvitationSections = { offered: [], active: [], past: [] };
  for (const invitation of invitations) {
    const row = toRow(invitation, nowMs);
    switch (row.progress.kind) {
      case "offered":
        sections.offered.push(row);
        break;
      case "joining":
      case "joined":
        sections.active.push(row);
        break;
      default:
        sections.past.push(row);
    }
  }
  sections.offered.sort((a, b) => expiryMs(a.expiresAt) - expiryMs(b.expiresAt));
  // Past rows carry no change time; the latest expiry is the closest stand-in for the newest change.
  sections.past.sort((a, b) => expiryMs(b.expiresAt) - expiryMs(a.expiresAt));
  return sections;
}

/** Whether the row can be accepted or declined now. */
export function canAnswer(row: InvitationRow): boolean {
  return row.progress.kind === "offered";
}

/** Whether the person can leave the space from this device: only the device that drives the join can. */
export function canLeave(row: InvitationRow): boolean {
  return (row.progress.kind === "joining" || row.progress.kind === "joined") && row.progress.here;
}

/** Ownership offers this person holds as the candidate and can still answer. */
export function openReceivedTransfers(transfers: readonly TransferOffer[], nowMs: number): TransferOffer[] {
  return transfers.filter(
    (offer) => offer.direction === "received" && offer.state === "open" && (offer.expiresAt === null || Date.parse(offer.expiresAt) > nowMs),
  );
}

/** Ownership offers this person sent. */
export function sentTransfers(transfers: readonly TransferOffer[]): TransferOffer[] {
  return transfers.filter((offer) => offer.direction === "sent");
}

/**
 * Stable keys of everything that waits for this person: open invitations (held ones included, since nothing else
 * announces them), code redemptions waiting for a decision, and open ownership offers. The badge counts the keys the
 * person has not seen yet.
 */
export function attentionKeys(
  invitations: readonly ReceivedInvitation[],
  approvals: readonly PendingApproval[],
  transfers: readonly TransferOffer[],
  nowMs: number,
): string[] {
  return [
    ...invitations.filter((invitation) => invitationProgress(invitation, nowMs).kind === "offered").map((invitation) => `invitation:${invitation.id}`),
    ...approvals.filter((approval) => approval.state === "redeemed").map((approval) => `approval:${approval.codeId}`),
    ...openReceivedTransfers(transfers, nowMs).map((offer) => `transfer:${offer.offerId}`),
  ];
}

/** The next moment an open invitation or ownership offer expires after `nowMs`, or null when nothing open expires. */
export function nextExpiryMs(invitations: readonly ReceivedInvitation[], transfers: readonly TransferOffer[], nowMs: number): number | null {
  const moments = [
    ...invitations.filter((invitation) => invitation.state === "pending").map((invitation) => expiryMs(invitation.expiresAt)),
    ...openReceivedTransfers(transfers, nowMs).flatMap((offer) => (offer.expiresAt === null ? [] : [Date.parse(offer.expiresAt)])),
  ].filter((moment) => Number.isFinite(moment) && moment > nowMs);
  return moments.length === 0 ? null : Math.min(...moments);
}

/** A join that finished on this device, which the inbox announces itself; received invitations are claimed from the native notice ledger instead. */
export interface InboxNotification {
  kind: "joined";
  id: string;
  title: string;
}

/** What the previous read of the inbox looked like, kept so the next one reports only what changed. */
export type InboxSnapshot = ReadonlyMap<string, InvitationProgress["kind"]>;

/**
 * Compares a read of the inbox with the one before it. The first read after the store starts or the vault changes
 * (no previous snapshot) reports nothing. A join notifies only when it turns from joining to joined on this device, not
 * when another device completes it.
 */
export function diffInbox(
  previous: InboxSnapshot | null,
  invitations: readonly ReceivedInvitation[],
  nowMs: number,
): { snapshot: InboxSnapshot; notifications: InboxNotification[] } {
  const snapshot = new Map<string, InvitationProgress["kind"]>();
  const notifications: InboxNotification[] = [];
  for (const invitation of invitations) {
    const progress = invitationProgress(invitation, nowMs);
    snapshot.set(invitation.id, progress.kind);
    if (previous === null) continue;
    const before = previous.get(invitation.id);
    if (before === "joining" && progress.kind === "joined" && progress.here) {
      notifications.push({ kind: "joined", id: invitation.id, title: invitation.title });
    }
  }
  return { snapshot, notifications };
}
