<script lang="ts">
  import type { PendingApproval } from "$lib/api/collaboration";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { InboxRowFailure } from "./inbox-row";

  /**
   * One person who used an invitation code this device issued, named with the item the code shares. While the
   * redemption waits, the person compares the verification code with the one the redeemer sees, then approves or
   * declines. An approval whose invitation was not sent yet offers to send it again.
   */
  let {
    approval,
    unread,
    pending,
    disabled,
    failure,
    onAnswer,
  }: {
    approval: PendingApproval;
    unread: boolean;
    /** The decision running for this row: true to approve, false to decline, null when none runs. */
    pending: boolean | null;
    /** Another row's answer is running, and this one waits. */
    disabled: boolean;
    failure: InboxRowFailure | null;
    onAnswer: (approve: boolean) => void;
  } = $props();

  const AVATAR_SIZE = 28;
  const { t } = getLocalization();
  const name = $derived(approval.redeemerName ?? t("collaboration.inbox.approvals.unknownPerson"));
  const sending = $derived(approval.state === "approved");
  const busy = $derived(pending !== null || disabled);
  const detail = $derived.by(() => {
    if (sending) return t("collaboration.inbox.approvals.sending");
    return approval.verificationCode === null ? null : t("collaboration.inbox.approvals.verification", approval.verificationCode);
  });
</script>

{#snippet spinner(approve: boolean)}
  {#if pending === approve}<Loading layout="inline" delay={0} label={t("collaboration.inbox.loading")} />{/if}
{/snippet}

<MemberRow name={t("collaboration.inbox.approvals.redeemedBy", name, approval.title)} {detail} stacked>
  {#snippet avatar()}<SharePersonAvatar personKey={approval.redeemerKey} name={name} hue={keyHue(approval.redeemerKey)} size={AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if unread}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
    <button type="button" class="contacts-row-action contacts-row-action-primary" disabled={busy} aria-busy={pending === true} onclick={() => onAnswer(true)}>
      {@render spinner(true)}{sending ? t("collaboration.inbox.approvals.sendAgain") : t("collaboration.inbox.approvals.approve")}
    </button>
    {#if !sending}
      <button type="button" class="contacts-row-action" disabled={busy} aria-busy={pending === false} onclick={() => onAnswer(false)}>
        {@render spinner(false)}{t("collaboration.inbox.approvals.decline")}
      </button>
    {/if}
  {/snippet}
  {#snippet below()}
    {#if failure !== null}
      <div class="inbox-row-below">
        <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
      </div>
    {/if}
  {/snippet}
</MemberRow>
