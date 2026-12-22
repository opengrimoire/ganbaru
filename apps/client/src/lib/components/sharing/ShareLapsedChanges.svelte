<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ScopeSharing } from "./scope-sharing.svelte";
  import SharePlaceNotice from "./SharePlaceNotice.svelte";
  import type { RequestPlace } from "./sharing-flow";

  /** The people changes of a scope that expired before its anchor took them, each offered again where it can be. */
  let { share }: { share: ScopeSharing } = $props();

  const { t } = getLocalization();
</script>

{#each share.access?.delivery?.lapsed ?? [] as lapsed (lapsed.personKey)}
  {@const name = lapsed.name ?? t("collaboration.share.unknownPerson")}
  {#if lapsed.resendable && share.desktopActions}
    {@const place: RequestPlace = { kind: "lapsed", personKey: lapsed.personKey }}
    <Notice tone="warning" role="status" copy={false} message={t(`collaboration.connectivity.lapsedResend.${lapsed.change}`, name)}>
      {#snippet actions()}
        <button type="button" class="notice-action-text" disabled={share.sharing.blocked} aria-busy={share.isPending(place) || undefined} onclick={() => share.submit({ kind: "sendAgain", personKey: lapsed.personKey })}>{t("collaboration.connectivity.sendAgain")}</button>
      {/snippet}
    </Notice>
    <SharePlaceNotice {share} {place} />
  {:else}
    <Notice tone="warning" role="status" copy={false} message={t(`collaboration.connectivity.lapsed.${lapsed.change}`, name)} />
  {/if}
{/each}
