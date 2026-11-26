<script lang="ts">
  import type { PendingApproval } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * One person who used an invitation code this device issued. While the redemption waits, the person compares the
   * verification code with the one the redeemer sees, then approves or declines. An approval whose invitation was not
   * sent yet offers to send it again. A failure shows in the row with its retry.
   */
  let {
    approval,
    busy,
    failureText = null,
    onAnswer,
    onRetry,
    onDismissFailure,
  }: {
    approval: PendingApproval;
    /** A decision for this redemption is running, or another row's is, and answers wait. */
    busy: boolean;
    /** The failed decision's wording, shown with a retry of that decision. */
    failureText?: string | null;
    onAnswer: (approve: boolean) => void;
    /** Runs the failed decision again, whichever it was. */
    onRetry?: () => void;
    onDismissFailure?: () => void;
  } = $props();

  const { t } = getLocalization();
  const name = $derived(approval.redeemerName ?? t("collaboration.inbox.approvals.unknownPerson"));
  const sending = $derived(approval.state === "approved");
</script>

<li class="flex flex-col gap-2 py-2">
  <div class="min-w-0">
    <p class="truncate text-panel font-medium" dir="auto">{t("collaboration.inbox.approvals.redeemedBy", name)}</p>
    {#if sending}
      <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.approvals.sending")}</p>
    {:else if approval.verificationCode !== null}
      <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.approvals.verification", approval.verificationCode)}</p>
    {/if}
  </div>
  {#if failureText !== null}
    <Notice message={failureText} {onRetry} retryLabel={t("collaboration.inbox.retry")} onDismiss={onDismissFailure} copy={false} />
  {/if}
  <div class="flex flex-wrap gap-2">
    <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40" disabled={busy} onclick={() => onAnswer(true)}>
      {sending ? t("collaboration.inbox.approvals.sendAgain") : t("collaboration.inbox.approvals.approve")}
    </button>
    {#if !sending}
      <button type="button" class="inline-flex h-(--control-height) items-center rounded-floating-item border border-border px-3 text-panel-detail font-medium disabled:opacity-40" disabled={busy} onclick={() => onAnswer(false)}>
        {t("collaboration.inbox.approvals.decline")}
      </button>
    {/if}
  </div>
</li>
