<script lang="ts">
  import Ticket from "@lucide/svelte/icons/ticket";
  import X from "@lucide/svelte/icons/x";
  import { isRetryableCollaborationError, type ScopeCode } from "$lib/api/collaboration";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ScopeCodesState } from "./scope-codes";

  /**
   * The invite codes this computer made for the item and nobody has finished joining with, as rows beside the people
   * with access: each says whether it is still unused or waits for approval, a code that waits offers Review, and the
   * row's X revokes it. The parent confirms a revoke before calling it. A refused revoke offers no retry, since the
   * fresh list already shows what became of that code. `heading`, when given, titles the rows.
   */
  let {
    state,
    disabled,
    heading = null,
    onRevoke,
    onRetryRevoke,
    onRetryList,
    onDismissRevoke,
    onReview,
  }: {
    state: Extract<ScopeCodesState, { phase: "open" }>;
    disabled: boolean;
    heading?: string | null;
    onRevoke: (code: ScopeCode) => void;
    /** Runs a failed revoke again without asking twice. */
    onRetryRevoke: (codeId: string) => void;
    onRetryList: () => void;
    onDismissRevoke: () => void;
    /** Opens the Sent invitations, where a code that waits for approval is answered. */
    onReview: () => void;
  } = $props();

  const AVATAR_SIZE = 26;
  const localization = getLocalization();
  const { t } = localization;
  const headingId = $props.id();

  /**
   * Says what became of one code: who used it, or until when it still works.
   *
   * @param code The code the row stands for.
   * @returns The row's muted detail.
   */
  function caption(code: ScopeCode): string {
    if (code.state === "redeemed") {
      return code.redeemerName === null ? t("collaboration.share.codes.redeemedUnknown") : t("collaboration.share.codes.redeemed", code.redeemerName);
    }
    const date = formatDateTime(localization.locale, Date.parse(code.expiresAt), { dateStyle: "medium", timeStyle: "short" });
    return t("collaboration.share.codes.unused", date);
  }
</script>

<section class="flex flex-col gap-1" aria-labelledby={heading === null ? undefined : `${headingId}-heading`} aria-label={heading === null ? t("collaboration.share.codes.heading") : undefined} data-share-codes>
  {#if heading !== null}
    <h3 id={`${headingId}-heading`} class="menu-label -mx-2">{heading}</h3>
  {/if}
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
    <ul class="codes-list grid">
      {#each state.list.codes as code (code.id)}
        {@const revoking = state.revoke.kind === "revoking" && state.revoke.codeId === code.id}
        {@const failure = state.revoke.kind === "failed" && state.revoke.codeId === code.id ? state.revoke.error : null}
        <MemberRow name={t("collaboration.share.codes.name")} detail={caption(code)} stacked>
          {#snippet avatar()}
            <span class="code-tile" style:width={`${AVATAR_SIZE}px`} style:height={`${AVATAR_SIZE}px`} aria-hidden="true"><Ticket size={14} /></span>
          {/snippet}
          {#snippet trailing()}
            {#if code.state === "redeemed"}
              <button type="button" class="row-text-action row-text-action-primary" {disabled} onclick={onReview}>{t("collaboration.share.codes.review")}</button>
            {/if}
            {#if revoking}
              <Loading layout="inline" delay={0} label={t("collaboration.share.loading")} />
            {:else}
              <button
                type="button"
                class="code-icon"
                aria-label={t("collaboration.share.codes.revoke")}
                data-app-tooltip={t("collaboration.share.codes.revoke")}
                disabled={disabled || state.revoke.kind === "revoking"}
                data-share-code-revoke
                onclick={() => onRevoke(code)}
              ><X size={14} /></button>
            {/if}
          {/snippet}
          {#snippet below()}
            {#if failure !== null}
              <div class="code-below">
                <Notice
                  message={t(`collaboration.share.error.${failure}`)}
                  onRetry={isRetryableCollaborationError(failure) ? () => onRetryRevoke(code.id) : undefined}
                  retryLabel={t("collaboration.share.retry")}
                  onDismiss={onDismissRevoke}
                  copy={false}
                />
              </div>
            {/if}
          {/snippet}
        </MemberRow>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .codes-list:empty { display: none; }
  .code-tile { display: inline-grid; flex: 0 0 auto; place-items: center; border: 1px solid color-mix(in srgb, var(--border) 72%, transparent); border-radius: 9999px; background: var(--muted); color: var(--muted-foreground); }
  .code-icon { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .code-icon:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .code-icon:disabled { opacity: 0.4; }
  .code-below { padding: 0 0.375rem 0.375rem calc(0.375rem + 26px + 0.6rem); }
  @media (pointer: coarse) { .code-icon { width: 2.5rem; height: 2.5rem; } }
</style>
