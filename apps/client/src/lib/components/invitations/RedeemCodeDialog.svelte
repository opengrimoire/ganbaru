<script lang="ts">
  import { isRetryableCollaborationError } from "$lib/api/collaboration";
  import ContactsDialog from "$lib/components/contacts/ContactsDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";

  /**
   * Redeems an invitation code a person handed over. The text and its failure stay in place for a fix, with a retry only
   * when trying again can succeed, and after redeeming the dialog shows the verification code both people compare
   * while the inviter approves.
   */
  const { t } = getLocalization();
  const codes = getInvitationCodes();
  const errorId = `redeem-error-${crypto.randomUUID()}`;
  let input = $state<HTMLInputElement | null>(null);
  const redeem = $derived(codes.redeem);
  const entering = $derived(redeem.phase === "entering" ? redeem : null);
  const error = $derived(entering?.error ?? null);
  const invalid = $derived(codes.tooLong || (error !== null && !isRetryableCollaborationError(error.code)));
  const errorText = $derived.by(() => {
    if (codes.tooLong) return t("collaboration.inbox.redeem.tooLong");
    return error === null ? null : t(`collaboration.share.error.${error.code}`);
  });
</script>

{#if redeem.phase !== "closed"}
  {#if redeem.phase === "redeemed"}
    <ContactsDialog
      title={t("collaboration.inbox.redeem.redeemedTitle")}
      description={t("collaboration.inbox.redeem.redeemedDescription", redeem.result.inviterName ?? t("collaboration.inbox.redeem.unknownInviter"))}
      confirmLabel={t("collaboration.inbox.redeem.done")}
      onConfirm={() => codes.closeRedeem()}
      onClose={() => codes.closeRedeem()}
    >
      <div class="flex flex-col gap-1">
        <span class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.redeem.verification")}</span>
        <output class="field py-0 font-mono text-lg tracking-widest select-all">{redeem.result.verificationCode}</output>
        <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.redeem.verificationHint")}</p>
      </div>
    </ContactsDialog>
  {:else}
    <ContactsDialog
      title={t("collaboration.inbox.redeem.title")}
      description={t("collaboration.inbox.redeem.description")}
      initialFocus={input}
      cancelLabel={t("collaboration.inbox.redeem.cancel")}
      confirmLabel={t("collaboration.inbox.redeem.submit")}
      confirmDisabled={!codes.canRedeem}
      onConfirm={() => codes.submitRedeem()}
      onClose={() => codes.closeRedeem()}
    >
      <div class="flex flex-col gap-2" aria-busy={redeem.phase === "redeeming"}>
        <label class="flex flex-col gap-1">
          <span class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.redeem.label")}</span>
          <input
            bind:this={input}
            class="field w-full font-mono"
            type="text"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            placeholder={t("collaboration.inbox.redeem.placeholder")}
            readonly={redeem.phase === "redeeming"}
            aria-invalid={invalid}
            aria-describedby={errorText === null ? undefined : errorId}
            value={redeem.text}
            oninput={(event) => codes.editRedeem(event.currentTarget.value)}
            onkeydown={(event) => { if (event.key === "Enter") codes.submitRedeem(); }}
          />
        </label>
        {#if redeem.phase === "redeeming"}
          <Loading layout="inline" label={t("collaboration.inbox.redeem.submit")} />
        {:else if errorText !== null}
          <div id={errorId}>
            <Notice
              message={errorText}
              onRetry={error !== null && !codes.tooLong && isRetryableCollaborationError(error.code) ? () => codes.submitRedeem() : undefined}
              retryLabel={t("collaboration.inbox.retry")}
              copy={false}
            />
          </div>
        {/if}
      </div>
    </ContactsDialog>
  {/if}
{/if}
