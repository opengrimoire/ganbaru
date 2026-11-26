import type { InboxAction } from "./inbox-flow";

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
