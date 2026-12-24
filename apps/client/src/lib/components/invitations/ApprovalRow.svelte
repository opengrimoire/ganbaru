<script lang="ts">
  import type { PendingApproval } from "$lib/api/collaboration";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Notice from "$lib/components/ui/Notice.svelte";
  import InvitationCopyText from "./InvitationCopyText.svelte";
  import RowButton from "./RowButton.svelte";
  import { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { InboxRowFailure } from "./inbox-row";

  /**
   * One person who used an invitation code this device issued, named with the item the code shares. While the
   * redemption waits, the person compares the verification code with the one the redeemer sees, then declines or
   * approves. An approval whose invitation was not issued yet offers to send it again; one issued and not delivered yet
   * says it goes out once the person is reachable and offers its text to copy.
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

  const { t } = getLocalization();
  const name = $derived(approval.redeemerName ?? t("collaboration.inbox.approvals.unknownPerson"));
  const sending = $derived(approval.state === "approved" && approval.invitation === undefined);
  const waitingDelivery = $derived(approval.state === "approved" ? (approval.invitation ?? null) : null);
  const busy = $derived(pending !== null || disabled);
  const detail = $derived.by(() => {
    if (waitingDelivery !== null) return t("collaboration.inbox.approvals.approved");
    if (sending) return t("collaboration.inbox.approvals.sending");
    return approval.verificationCode === null ? null : t("contacts.list.compareCode", approval.verificationCode);
  });
</script>

<MemberRow name={t("collaboration.inbox.approvals.redeemedBy", name, approval.title)} {detail} stacked>
  {#snippet avatar()}<SharePersonAvatar personKey={approval.redeemerKey} name={name} hue={keyHue(approval.redeemerKey)} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
  {#snippet trailing()}
    {#if unread}<span class="inbox-unread" role="img" aria-label={t("collaboration.inbox.row.unread")}></span>{/if}
    {#if approval.state === "redeemed"}
      <RowButton label={t("collaboration.inbox.approvals.decline")} running={pending === false} disabled={busy} onclick={() => onAnswer(false)} />
    {/if}
    {#if waitingDelivery === null}
      <RowButton label={sending ? t("collaboration.inbox.approvals.sendAgain") : t("collaboration.inbox.approvals.approve")} primary running={pending === true} disabled={busy} onclick={() => onAnswer(true)} />
    {/if}
  {/snippet}
  {#snippet below()}
    {#if waitingDelivery !== null || failure !== null}
      <div class="inbox-row-below">
        {#if waitingDelivery !== null}
          <InvitationCopyText text={waitingDelivery.text} message={t("collaboration.inbox.approvals.undelivered", name)} label={approval.title} />
        {/if}
        {#if failure !== null}
          <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={failure.onDismiss} copy={false} />
        {/if}
      </div>
    {/if}
  {/snippet}
</MemberRow>
