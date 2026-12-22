<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ScopeSharing } from "./scope-sharing.svelte";
  import SharePlaceNotice from "./SharePlaceNotice.svelte";
  import ShareScopeCodes from "./ShareScopeCodes.svelte";

  /** The end of a scope's member list: its open invite codes as rows, then a quiet action that generates another. */
  let { share, onGenerate = share.generateCode }: {
    share: ScopeSharing;
    /** Replaces the direct request, for a surface that asks something before the first share. */
    onGenerate?: () => void;
  } = $props();

  const { t } = getLocalization();
  const generating = $derived(share.isPending({ kind: "code" }));
</script>

{#if share.showCodes && share.codesState !== null}
  <ShareScopeCodes
    state={share.codesState}
    disabled={share.sharing.blocked}
    grantableLevels={share.view?.grantableLevels ?? []}
    onRevoke={(code) => void share.revokeCode(code)}
    editor={share.editor}
    onEditorChange={(next) => { share.editor = next; }}
    onSetAccess={(code, capabilities) => void share.scopeCodes.setAccess(code.id, capabilities)}
    onSetExpiry={(code, expiresAt) => void share.scopeCodes.setExpiry(code.id, expiresAt)}
    onRetryChange={() => share.scopeCodes.retryChange()}
    onRetryList={() => share.scopeCodes.refresh()}
    onReview={share.reviewSent}
    onDismissChange={() => share.scopeCodes.dismissChange()}
  />
{/if}
{#if share.canStartInvite}
  <button type="button" class="row-text-action generate self-start" aria-busy={generating} disabled={share.sharing.blocked} data-share-generate-code onclick={onGenerate}>
    {#if generating}<Loading layout="inline" delay={0} />{:else}<Plus size={13} />{/if}
    <span>{t("collaboration.share.codes.generate")}</span>
  </button>
{/if}
<SharePlaceNotice {share} place={{ kind: "code" }} />

<style>
  /* The action follows the last row with a little room, so it reads as part of the list without looking like a member. */
  .generate { margin-block-start: 0.25rem; }
</style>
