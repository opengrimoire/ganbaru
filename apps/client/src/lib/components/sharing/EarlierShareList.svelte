<script lang="ts">
  import type { EarlierShare, ScopeRef } from "$lib/api/collaboration";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { earlierShareLine } from "./share-summary";
  import { earlierShareKey } from "./sharing-flow";

  /** A failure shown under one earlier share's row, with its retry. */
  interface RowFailure {
    message: string;
    onRetry: (() => void) | undefined;
    onDismiss: () => void;
  }

  /**
   * The items inside a project that were shared on their own, each with what sharing the project does or did to it. The
   * first share shows the prediction, with a switch on each item it would ask to join so the viewer can keep it with
   * its own people. A shared project shows what its space logs now say, so a join still waiting for the anchor or one
   * that did not happen stays visible, and one that did not happen can be asked again. A request the anchor has not
   * confirmed yet shows as waiting with nothing to press, and one asked again that still did not join says so.
   */
  let {
    shares,
    kept = [],
    disabled = false,
    pendingKey = null,
    stillOut = [],
    failureFor = () => null,
    onKeepSeparate,
    onAdopt,
  }: {
    shares: readonly EarlierShare[];
    /** The earlier shares kept out of the first share; only read while `onKeepSeparate` is set. */
    kept?: readonly ScopeRef[];
    disabled?: boolean;
    /** The `kind:rootKey` key of the earlier share whose request runs now. */
    pendingKey?: string | null;
    /** The `kind:rootKey` keys of the earlier shares asked again that still did not join. */
    stillOut?: readonly string[];
    failureFor?: (key: string) => RowFailure | null;
    /** Set on a first share: keeps an item out of it, or lets it be asked to join. */
    onKeepSeparate?: (share: ScopeRef, separate: boolean) => void;
    /** Set on a shared project this device can change: asks an item the share left out to join again. */
    onAdopt?: (share: ScopeRef) => void;
  } = $props();

  const { t } = getLocalization();

  const keptKeys = $derived(new Set(kept.map(earlierShareKey)));
  const stillOutKeys = $derived(new Set(stillOut));

  function scopeOf(share: EarlierShare): ScopeRef {
    return { kind: share.kind, rootKey: share.rootKey };
  }

  function lineFor(share: EarlierShare): string {
    if (onKeepSeparate && share.effect === "joins" && keptKeys.has(earlierShareKey(share))) {
      return t("collaboration.share.summary.earlier.kept_separate");
    }
    if (share.effect === "not_joined" && stillOutKeys.has(earlierShareKey(share))) {
      return t("collaboration.share.summary.earlier.stillNotJoined");
    }
    return t(`collaboration.share.summary.earlier.${earlierShareLine(share)}`);
  }
</script>

{#if shares.length > 0}
  <div class="flex flex-col gap-1">
    <h3 class="menu-label -mx-2">{t("collaboration.share.summary.earlierHeading")}</h3>
    <ul class="flex flex-col gap-1.5">
      {#each shares as earlier (earlierShareKey(earlier))}
        {@const key = earlierShareKey(earlier)}
        {@const failure = failureFor(key)}
        <li class="flex min-w-0 flex-col gap-1">
          <div class="flex min-w-0 items-center gap-2">
            <div class="flex min-w-0 flex-1 flex-col">
              <span class="truncate text-panel-detail">{earlier.title}</span>
              <span class="text-panel-detail text-muted-foreground">{lineFor(earlier)}</span>
            </div>
            {#if onKeepSeparate && earlier.effect === "joins"}
              <Switch
                checked={!keptKeys.has(key)}
                ariaLabel={t("collaboration.share.summary.joinLabel", earlier.title)}
                {disabled}
                onChange={(joins) => onKeepSeparate(scopeOf(earlier), !joins)}
              />
            {:else if onAdopt && earlier.effect === "not_joined"}
              {#if pendingKey === key}
                <Loading layout="inline" delay={0} label={t("collaboration.share.summary.adopting")} />
              {:else}
                <button type="button" class="menu-item w-auto shrink-0" {disabled} onclick={() => onAdopt(scopeOf(earlier))}>
                  {t("collaboration.share.summary.adopt")}
                </button>
              {/if}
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
