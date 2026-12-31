<!--
  @component
  What syncing the local files of a playlist takes on each device, shown before the user turns it on.
-->
<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatByteSize } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicFileSyncSizeRead } from "$lib/music/playlists/controller.svelte";

  let { read, onRetry }: { read: MusicFileSyncSizeRead | null; onRetry: () => void } = $props();
  const localization = getLocalization();
  const { t } = localization;

  const lines = $derived.by((): { main: string; details: string[] } | null => {
    if (read?.phase !== "ready") return null;
    const { trackCount, totalBytes, sharedBytes, unknownSizeCount, excludedCount } = read.size;
    const bytes = (value: number) => formatByteSize(localization.locale, value);
    const main = trackCount === 0
      ? t("music.builder.syncFilesEmpty")
      : totalBytes === 0
        ? t("music.builder.syncFilesUnknownSize", trackCount)
        : t("music.builder.syncFilesSize", trackCount, bytes(totalBytes));
    const details: string[] = [];
    if (sharedBytes > 0) details.push(t("music.builder.syncFilesShared", bytes(sharedBytes)));
    if (unknownSizeCount > 0) details.push(t("music.builder.syncFilesUnmeasured", unknownSizeCount));
    if (excludedCount > 0) details.push(t("music.builder.syncFilesExcluded", excludedCount));
    details.push(t("music.builder.syncFilesNetwork"));
    return { main, details };
  });
</script>

{#if read?.phase === "failed"}
  <Notice class="text-xs" message={read.message} {onRetry} />
{:else if lines}
  <p class="text-sm leading-relaxed">{lines.main}</p>
  {#each lines.details as detail (detail)}
    <p class="mt-2 text-xs leading-relaxed text-muted-foreground">{detail}</p>
  {/each}
{:else}
  <div class="h-20 animate-pulse rounded-lg bg-secondary motion-reduce:animate-none" role="status" aria-label={t("music.builder.syncFilesMeasuring")}></div>
{/if}
