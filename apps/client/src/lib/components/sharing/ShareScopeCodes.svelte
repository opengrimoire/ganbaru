<script lang="ts">
  import { isRetryableCollaborationError, type ScopeCode } from "$lib/api/collaboration";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ScopeCodesState } from "./scope-codes";

  /**
   * The invite codes this computer made for the item and nobody has finished joining with: each says whether it is
   * still unused or waits for approval, with Revoke, and a code that waits offers Review. The parent confirms a revoke
   * before calling it. A refused revoke
   * offers no retry, since the fresh list already shows what became of that code.
   */
  let {
    state,
    disabled,
    onRevoke,
    onRetryRevoke,
    onRetryList,
    onDismissRevoke,
    onReview,
  }: {
    state: Extract<ScopeCodesState, { phase: "open" }>;
    disabled: boolean;
    onRevoke: (code: ScopeCode) => void;
    /** Runs a failed revoke again without asking twice. */
    onRetryRevoke: (codeId: string) => void;
    onRetryList: () => void;
    onDismissRevoke: () => void;
    /** Opens the Sent invitations, where a code that waits for approval is answered. */
    onReview: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  function caption(code: ScopeCode): string {
    if (code.state === "redeemed") {
      return code.redeemerName === null ? t("collaboration.share.codes.redeemedUnknown") : t("collaboration.share.codes.redeemed", code.redeemerName);
    }
    const date = formatDateTime(localization.locale, Date.parse(code.expiresAt), { dateStyle: "medium", timeStyle: "short" });
    return t("collaboration.share.codes.unused", date);
  }
</script>

<section class="flex flex-col gap-1" aria-labelledby="share-codes-heading">
  <h3 id="share-codes-heading" class="menu-label -mx-2">{t("collaboration.share.codes.heading")}</h3>
  {#if state.list.kind === "loading"}
    <Loading layout="rows" rows={1} label={t("collaboration.share.loading")} />
  {:else if state.list.kind === "failed"}
    <Notice
      message={t(`collaboration.share.error.${state.list.error}`)}
      onRetry={isRetryableCollaborationError(state.list.error) ? onRetryList : undefined}
      retryLabel={t("collaboration.share.retry")}
      copy={false}
    />
  {:else}
    <ul class="grid gap-1">
      {#each state.list.codes as code (code.id)}
        {@const revoking = state.revoke.kind === "revoking" && state.revoke.codeId === code.id}
        {@const failure = state.revoke.kind === "failed" && state.revoke.codeId === code.id ? state.revoke.error : null}
        <li class="flex flex-col gap-1">
          <div class="flex min-w-0 items-center gap-2">
            <p class="min-w-0 flex-1 text-panel-detail text-muted-foreground" dir="auto">{caption(code)}</p>
            {#if code.state === "redeemed"}
              <button type="button" class="menu-item -me-2 w-auto shrink-0" onclick={onReview}>{t("collaboration.share.codes.review")}</button>
            {/if}
            <button type="button" class="menu-item menu-item-destructive -me-2 w-auto shrink-0" disabled={disabled || state.revoke.kind === "revoking"} aria-busy={revoking} onclick={() => onRevoke(code)}>
              {#if revoking}<Loading layout="inline" delay={0} />{/if}
              <span>{t("collaboration.share.codes.revoke")}</span>
            </button>
          </div>
          {#if failure !== null}
            <Notice
              message={t(`collaboration.share.error.${failure}`)}
              onRetry={isRetryableCollaborationError(failure) ? () => onRetryRevoke(code.id) : undefined}
              retryLabel={t("collaboration.share.retry")}
              onDismiss={onDismissRevoke}
              copy={false}
            />
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>
