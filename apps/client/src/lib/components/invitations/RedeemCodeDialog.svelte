<script lang="ts">
  import ContactsDialog from "$lib/components/contacts/ContactsDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { MAX_CODE_TEXT_LENGTH } from "./code-flows";

  /**
   * Redeems an invitation code a person handed over. The text and its failure stay in place for a fix or a retry, and
   * after redeeming the dialog shows the verification code both people compare while the inviter approves.
   */
  const { t } = getLocalization();
  const codes = getInvitationCodes();
  const redeem = $derived(codes.redeem);
  const entering = $derived(redeem.phase === "entering" ? redeem : null);
  const error = $derived(entering?.error ?? null);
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
      cancelLabel={t("collaboration.inbox.redeem.cancel")}
      confirmLabel={t("collaboration.inbox.redeem.submit")}
      confirmDisabled={!codes.canRedeem}
      onConfirm={() => codes.submitRedeem()}
      onClose={() => codes.closeRedeem()}
    >
      <div class="flex flex-col gap-2">
        <label class="flex flex-col gap-1">
          <span class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.redeem.label")}</span>
          <input
            class="field w-full font-mono"
            type="text"
            autocomplete="off"
            spellcheck="false"
            maxlength={MAX_CODE_TEXT_LENGTH}
            placeholder={t("collaboration.inbox.redeem.placeholder")}
            disabled={redeem.phase === "redeeming"}
            value={redeem.text}
            oninput={(event) => codes.editRedeem(event.currentTarget.value)}
            onkeydown={(event) => { if (event.key === "Enter") codes.submitRedeem(); }}
          />
        </label>
        {#if redeem.phase === "redeeming"}
          <Loading label={t("collaboration.inbox.redeem.submit")} />
        {/if}
        {#if error !== null}
          <Notice message={t(`collaboration.share.error.${error.code}`)} onRetry={() => codes.submitRedeem()} retryLabel={t("collaboration.inbox.retry")} copy={false} />
        {/if}
      </div>
    </ContactsDialog>
  {/if}
{/if}
