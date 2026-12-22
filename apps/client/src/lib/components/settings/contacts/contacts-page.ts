import type { PendingApproval, ReceivedInvitation, TransferOffer } from "$lib/api/collaboration";
import { stillWaiting, type WaitingCode } from "$lib/components/invitations/code-flows";
import { buildInvitationSections, openReceivedTransfers, sentTransfers, type InvitationRow } from "$lib/components/invitations/inbox-model";

/** The invitation rows of the Contacts page, split by whether they wait for this person. */
export interface ContactsPageRows {
  /** Open invitations, soonest expiry first. */
  invitations: InvitationRow[];
  /** People who used this person's codes and wait for an answer or their invitation. */
  approvals: readonly PendingApproval[];
  /** Ownership offers this person may take. */
  offers: TransferOffer[];
  /** Items this person joined or joins, then the ones that ended without this person ending them. */
  shared: InvitationRow[];
  /** Codes entered here whose invitation has not arrived. */
  codes: WaitingCode[];
  /** Ownership offers this person made. */
  sentOffers: TransferOffer[];
}

/** Whether a finished row still tells the person something they do not know, unlike an answer they gave themselves. */
function isNews(row: InvitationRow): boolean {
  const { progress } = row;
  return progress.kind !== "declined" && !(progress.kind === "ended" && progress.end === "left");
}

/** Whether the row is over, so it can only be dismissed. */
export function isFinished(row: InvitationRow): boolean {
  return row.progress.kind !== "offered" && row.progress.kind !== "joining" && row.progress.kind !== "joined";
}

/** Splits what the inbox and the entered codes hold into the rows of the page. */
export function contactsPageRows(
  data: { invitations: readonly ReceivedInvitation[]; approvals: readonly PendingApproval[]; transfers: readonly TransferOffer[] } | null,
  waiting: readonly WaitingCode[],
  nowMs: number,
): ContactsPageRows {
  const sections = buildInvitationSections(data?.invitations ?? [], nowMs);
  return {
    invitations: sections.offered,
    approvals: data?.approvals ?? [],
    offers: openReceivedTransfers(data?.transfers ?? [], nowMs),
    shared: [...sections.active, ...sections.past.filter(isNews)],
    codes: stillWaiting(waiting, data?.invitations ?? []),
    sentOffers: sentTransfers(data?.transfers ?? []),
  };
}
