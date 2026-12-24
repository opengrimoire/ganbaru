<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
  import type { ScopeSharing } from "./scope-sharing.svelte";
  import type { RequestPlace } from "./sharing-flow";

  /** The failure of a sharing change, shown where the change was asked for, with its retry. */
  let { share, place }: { share: ScopeSharing; place: RequestPlace } = $props();

  const { t } = getLocalization();
  const failure = $derived(share.failureAt(place));
</script>

{#if failure !== null}
  <Notice message={failure.message} onRetry={failure.onRetry} retryLabel={t("collaboration.share.retry")} onDismiss={failure.onDismiss} copy={false}>
    {#snippet actions()}
      {#if share.needsMailbox}
        <button type="button" class="notice-action-text" onclick={() => getInvitationServer().openDialog()}>{t("contacts.server.setUp")}</button>
      {/if}
    {/snippet}
  </Notice>
{/if}
