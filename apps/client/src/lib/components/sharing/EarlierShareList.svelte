<script lang="ts">
  import type { EarlierShare, ScopeRef } from "$lib/api/collaboration";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { earlierShareKey } from "./sharing-flow";

  /** A failure shown under one earlier share's row, with its retry. */
  interface RowFailure {
    message: string;
    onRetry: (() => void) | undefined;
    onDismiss: () => void;
  }

  /**
   * The items inside a shared project that were shared on their own and did not join it, each with a way to ask again.
   * Items that joined, or that the viewer cannot change, need nothing here and are left out.
   */
  let {
    shares,
    disabled = false,
    pendingKey = null,
    stillOut = [],
    failureFor,
    onAdopt,
  }: {
    shares: readonly EarlierShare[];
    disabled?: boolean;
    /** The `kind:rootKey` key of the earlier share whose request runs now. */
    pendingKey?: string | null;
    /** The `kind:rootKey` keys of the earlier shares asked again that still did not join. */
    stillOut?: readonly string[];
    failureFor: (key: string) => RowFailure | null;
    /** Asks an item the share left out to join again. */
    onAdopt: (share: ScopeRef) => void;
  } = $props();

  const { t } = getLocalization();

  const leftOut = $derived(shares.filter((share) => share.effect === "not_joined"));
  const stillOutKeys = $derived(new Set(stillOut));
</script>

{#if leftOut.length > 0}
  <div class="flex flex-col gap-1">
    <h3 class="menu-label -mx-2">{t("collaboration.share.earlier.heading")}</h3>
    <ul class="flex flex-col gap-1.5">
      {#each leftOut as earlier (earlierShareKey(earlier))}
        {@const key = earlierShareKey(earlier)}
        {@const failure = failureFor(key)}
        <li class="flex min-w-0 flex-col gap-1">
          <div class="flex min-w-0 items-center gap-2">
            <div class="flex min-w-0 flex-1 flex-col">
              <span class="truncate text-panel-detail">{earlier.title}</span>
              {#if stillOutKeys.has(key)}<span class="text-panel-detail text-muted-foreground">{t("collaboration.share.earlier.stillNotJoined")}</span>{/if}
            </div>
            {#if pendingKey === key}
              <Loading layout="inline" delay={0} label={t("collaboration.share.earlier.adopting")} />
            {:else}
              <button type="button" class="menu-item w-auto shrink-0" {disabled} onclick={() => onAdopt({ kind: earlier.kind, rootKey: earlier.rootKey })}>
                {t("collaboration.share.earlier.adopt")}
              </button>
            {/if}
          </div>
          {#if failure}
            <Notice message={failure.message} onRetry={failure.onRetry} onDismiss={failure.onDismiss} retryLabel={t("collaboration.share.retry")} copy={false} />
          {/if}
        </li>
      {/each}
    </ul>
  </div>
{/if}
