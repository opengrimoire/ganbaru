import { formatRelativeDays } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { SyncStatusView } from "$lib/api/sync";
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
 * Whether a join that runs on this device waits because sync is paused.
 *
 * The pause is read on its own, since the computer that coordinates the devices stays idle while paused. The sync
 * state and its error cover every space together, so neither says anything about this join.
 */
export function isJoinPaused(progress: InvitationProgress, status: Pick<SyncStatusView, "paused">): boolean {
  return progress.kind === "joining" && progress.here && status.paused;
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

/** When an open offer ends, in calendar days, or null when it does not. */
export function expiryText(t: Translate, expiresAt: string | null, nowMs: number): string | null {
  if (expiresAt === null) return null;
  const days = calendarDaysUntil(Date.parse(expiresAt), nowMs);
  return days <= 0 ? t("collaboration.inbox.row.expiresToday") : t("collaboration.inbox.row.expiresIn", formatRelativeDays(t, days));
}
