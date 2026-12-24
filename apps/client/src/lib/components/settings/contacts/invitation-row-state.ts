import { isRetryableCollaborationError } from "$lib/api/collaboration";
import { sameActionTarget, type InboxAction } from "$lib/components/invitations/inbox-flow";
import type { InboxRowFailure } from "$lib/components/invitations/inbox-row";
import type { Translate } from "$lib/i18n/translator.svelte";
import { getInvitations } from "$lib/stores/invitations.svelte";

/** The failure for a row, shown only on the row the failed action targeted, with a retry only when one can succeed. */
export function rowFailure(t: Translate, target: InboxAction): InboxRowFailure | null {
  const invitations = getInvitations();
  const { failure } = invitations;
  if (failure === null || failure.action === null || !sameActionTarget(failure.action, target)) return null;
  return {
    message: t(`collaboration.share.error.${failure.error.code}`),
    onRetry: isRetryableCollaborationError(failure.error.code) ? () => invitations.retry() : undefined,
    onDismiss: () => invitations.dismissError(),
  };
}
