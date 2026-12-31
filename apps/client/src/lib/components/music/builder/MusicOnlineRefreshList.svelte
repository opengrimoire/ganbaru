<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicSourceRefreshStatus } from "$lib/music/sources/refresh";
  import MusicPlaylistReadProgress from "$lib/components/music/builder/MusicPlaylistReadProgress.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  /** Follows the reads of online playlists in the browser, and says why one failed or read only a part. */
  let { refreshes, refreshing, onCancel, onRetry }: {
    /** The last refresh of each online playlist. */
    refreshes: readonly MusicSourceRefreshStatus[];
    refreshing: boolean;
    onCancel: (collectionId: string) => void;
    onRetry: (collectionId: string) => void;
  } = $props();

  const { t } = getLocalization();
</script>

{#each refreshes as refresh (refresh.collectionId)}
  {#if refresh.state === "running"}
    <div class="flex shrink-0 items-end gap-4 border-b border-border/55 px-4 py-2 text-xs">
      <div class="min-w-0 flex-1">
        <p class="truncate font-medium">{refresh.name}</p>
        <MusicPlaylistReadProgress class="mt-0.5" progress={refresh.tabProgress} />
      </div>
      <button type="button" class="shrink-0 rounded-md px-1.5 py-0.5 font-medium transition-colors hover:bg-accent" onclick={() => onCancel(refresh.collectionId)}>{t("music.builder.cancel")}</button>
    </div>
  {:else if refresh.error !== null}
    <Notice
      class="shrink-0 border-b border-border/55 px-4 py-2 text-xs"
      role="status"
      title={refresh.name}
      message={refresh.error}
      copy={false}
      onRetry={refreshing ? undefined : () => onRetry(refresh.collectionId)}
    />
  {/if}
{/each}
