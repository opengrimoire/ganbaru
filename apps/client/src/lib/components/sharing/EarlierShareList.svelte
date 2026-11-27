<script lang="ts">
  import type { EarlierShare } from "$lib/api/collaboration";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { earlierShareLine } from "./share-summary";

  /**
   * The items inside a project that were shared on their own, each with what sharing the project does or did to it. The
   * first share shows the prediction; a shared project shows what its space logs now say, so a join still waiting for
   * the anchor or one it refused stays visible.
   */
  let { shares }: { shares: EarlierShare[] } = $props();

  const { t } = getLocalization();
</script>

{#if shares.length > 0}
  <div class="flex flex-col gap-1">
    <h3 class="menu-label -mx-2">{t("collaboration.share.summary.earlierHeading")}</h3>
    <ul class="flex flex-col gap-1">
      {#each shares as earlier (`${earlier.kind}:${earlier.rootKey}`)}
        <li class="flex min-w-0 flex-col">
          <span class="truncate text-panel-detail">{earlier.title}</span>
          <span class="text-panel-detail text-muted-foreground">{t(`collaboration.share.summary.earlier.${earlierShareLine(earlier)}`)}</span>
        </li>
      {/each}
    </ul>
  </div>
{/if}
