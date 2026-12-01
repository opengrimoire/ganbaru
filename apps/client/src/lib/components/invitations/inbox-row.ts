import type { SyncState } from "$lib/api/sync";
import type { InboxAction } from "./inbox-flow";
import type { InvitationProgress } from "./inbox-model";

/** A failure one inbox row shows in place; `onRetry` is absent when trying again cannot succeed. */
export interface InboxRowFailure {
  message: string;
  onRetry: (() => void) | undefined;
  onDismiss: () => void;
}

/** Which answer runs for the invitation `id`, or null when none does. */
export function pendingInvitationAnswer(action: InboxAction | null, id: string): "accept" | "decline" | "leave" | null {
  if (action === null) return null;
  if ((action.kind === "accept" || action.kind === "decline" || action.kind === "leave") && action.id === id) return action.kind;
  return null;
}

/** The decision that runs for the code redemption `codeId`: true to approve, false to decline, null when none runs. */
export function pendingCodeAnswer(action: InboxAction | null, codeId: string): boolean | null {
  return action !== null && action.kind === "answerCode" && action.codeId === codeId ? action.approve : null;
}

/** The answer that runs for the ownership offer `offerId`: true to accept, false to decline, null when none runs. */
export function pendingTransferAnswer(action: InboxAction | null, offerId: string): boolean | null {
  return action !== null && action.kind === "answerTransfer" && action.offerId === offerId ? action.accept : null;
}

/** Whether the withdrawal of the sent ownership offer `offerId` runs. */
export function isTransferWithdrawing(action: InboxAction | null, offerId: string): boolean {
  return action !== null && action.kind === "withdrawTransfer" && action.offerId === offerId;
}

/**
 * Why a join that runs on this device cannot advance: sync is paused, or stopped on an error. Null while it can.
 *
 * Only what stops every space counts: the state of one's own devices and server says nothing about the item's.
 */
export function joinStall(progress: InvitationProgress, state: SyncState): "paused" | "failing" | null {
  if (progress.kind !== "joining" || !progress.here) return null;
  if (state === "paused") return "paused";
  return state === "error" ? "failing" : null;
}

const DAY_MS = 86_400_000;

/** Local calendar days from `nowMs` to `expiresMs`: 0 for later today, 1 for tomorrow, whatever the hour. */
export function calendarDaysUntil(expiresMs: number, nowMs: number): number {
  const startOfDay = (ms: number): number => {
    const date = new Date(ms);
    return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  };
  return Math.round((startOfDay(expiresMs) - startOfDay(nowMs)) / DAY_MS);
}

/**
 * How many Sent items wait on the person: codes redeemed and not yet answered, and approvals whose invitation was not
 * issued, which need Send again. An issued invitation that did not arrive yet waits on nobody, since it is resent on
 * its own.
 *
 * @param approvals The pending approvals.
 * @returns The number of approvals that need an answer.
 */
export function sentAttentionCount(approvals: readonly { state: string; invitation?: unknown }[]): number {
  return approvals.filter((approval) => approval.state === "redeemed" || approval.invitation === undefined).length;
}
