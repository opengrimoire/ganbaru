<script lang="ts">
  import { untrack } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { LocalRootBinding, MusicItemListEntry } from "$lib/music/library/contracts";
  import { LOCAL_MUSIC_SOURCE_ID, type MusicSourceBrowserNode } from "$lib/music/sources/browser";
  import {
    canGoBackInMusicSources,
    canGoForwardInMusicSources,
    createMusicSourceHistory,
    currentMusicSourceLocation,
    stepMusicSourceHistory,
    visitMusicSourceLocation,
  } from "$lib/music/sources/navigation-history";
  import type { MusicSnoozePreset } from "$lib/music/session/snooze";
  import type { UnlinkedMusicSource } from "$lib/music/sources/controller.svelte";
  import type { MusicSourceRefreshStatus } from "$lib/music/sources/refresh";
  import MusicLocationHeader, { type MusicLocationCrumb } from "$lib/components/music/builder/MusicLocationHeader.svelte";
  import MusicOnlineRefreshList from "$lib/components/music/builder/MusicOnlineRefreshList.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import MusicSourceContentList from "./MusicSourceContentList.svelte";

  let {
    nodes,
    selectedNode,
    selectedPath,
    bindings,
    unlinkedSources = [],
    onChooseFolder,
    onAddFolder,
    onRemoveSource,
    onRepairSource,
    playingItemId = null,
    startingItemId = null,
    playbackActive = false,
    showLocationAction = true,
    onSelect,
    onRefresh,
    refreshDisabled = false,
    refreshing = false,
    playlistRefreshes = [],
    onCancelRefresh,
    onRetryRefresh,
    onTogglePlayback,
    onShowLocation,
    onSnooze,
    onRemoveSnooze,
    onSkipParts,
  }: {
    nodes: MusicSourceBrowserNode[];
    selectedNode: MusicSourceBrowserNode | null;
    selectedPath: MusicSourceBrowserNode[];
    bindings: readonly LocalRootBinding[];
    /** Local sources in the current selection that have no usable folder on this device. */
    unlinkedSources?: readonly UnlinkedMusicSource[];
    onChooseFolder: (collectionId: string) => void;
    /** Picks a folder on this device to add as a local source. */
    onAddFolder: () => void;
    /** Removes a source from the vault. */
    onRemoveSource: (collectionId: string) => void;
    /** Chooses the folder of a local source again on this device. */
    onRepairSource: (collectionId: string) => void;
    playingItemId?: string | null;
    startingItemId?: string | null;
    playbackActive?: boolean;
    showLocationAction?: boolean;
    onSelect: (nodeId: string | null) => void;
    /** Refreshes the open source, or every source at the top level. */
    onRefresh: () => void;
    refreshDisabled?: boolean;
    refreshing?: boolean;
    /** The last refresh of each online playlist, whose read in the browser is followed here. */
    playlistRefreshes?: readonly MusicSourceRefreshStatus[];
    onCancelRefresh: (collectionId: string) => void;
    onRetryRefresh: (collectionId: string) => void;
    onTogglePlayback: (item: MusicItemListEntry) => void;
    onShowLocation: (item: MusicItemListEntry) => Promise<void>;
    onSnooze: (item: MusicItemListEntry, duration: MusicSnoozePreset, everywhere: boolean) => Promise<void>;
    onRemoveSnooze: (item: MusicItemListEntry) => Promise<void>;
    onSkipParts: (item: MusicItemListEntry) => void;
  } = $props();

  const { t } = getLocalization();
  const visibleNodes = $derived(selectedNode?.children ?? nodes);
  const visibleItems = $derived(selectedNode?.directItems ?? []);
  // Folders can only be added on this device, so only its own group offers the action.
  const canAddFolder = $derived(selectedNode?.id === LOCAL_MUSIC_SOURCE_ID);
  /** Folder names may be long and shorten; source groups always show whole. */
  const crumbs = $derived<MusicLocationCrumb[]>([
    { key: "all-sources", label: t("music.builder.allSources"), onSelect: () => onSelect(null) },
    ...selectedPath.map((node) => ({
      key: `node:${node.id}`,
      label: node.pathName,
      shorten: node.kind !== "group",
      onSelect: () => onSelect(node.id),
    })),
  ]);
  let history = $state(createMusicSourceHistory(untrack(() => selectedNode?.id ?? null)));

  // Every folder opened, from the path, a row, or elsewhere, becomes the next history entry.
  $effect(() => {
    const location = selectedNode?.id ?? null;
    untrack(() => { history = visitMusicSourceLocation(history, location); });
  });

  function step(direction: -1 | 1): void {
    history = stepMusicSourceHistory(history, direction);
    onSelect(currentMusicSourceLocation(history));
  }
</script>

<section class="flex min-h-0 flex-1 flex-col" data-music-scrollable="true">
  <MusicLocationHeader
    label={t("music.builder.sourceLocation")}
    {crumbs}
    canGoBack={canGoBackInMusicSources(history)}
    canGoForward={canGoForwardInMusicSources(history)}
    onStep={step}
    refreshLabel={selectedNode ? t("music.builder.refresh") : t("music.builder.refreshAll")}
    {refreshDisabled}
    {refreshing}
    {onRefresh}
  />

  <MusicOnlineRefreshList refreshes={playlistRefreshes} {refreshing} onCancel={onCancelRefresh} onRetry={onRetryRefresh} />

  {#each unlinkedSources as unlinked (unlinked.collection.id)}
    <Notice
      class="shrink-0 border-b border-border/55 px-4 py-2 text-xs"
      tone="warning"
      role="status"
      message={unlinked.status === "missing" ? t("music.builder.missingSourceFolder", unlinked.collection.name) : t("music.builder.unlinkedSourceFolder", unlinked.collection.name)}
      copy={false}
    >
      {#snippet actions()}
        <button type="button" class="notice-action-text" onclick={() => onChooseFolder(unlinked.collection.id)}>{t("music.builder.chooseFolder")}</button>
      {/snippet}
    </Notice>
  {/each}

  {#if visibleNodes.length === 0 && visibleItems.length === 0 && !canAddFolder}
    <div class="grid min-h-44 place-items-center px-5 text-center">
      <div>
        <h2 class="text-sm font-medium">{t("music.builder.noSourceItems")}</h2>
        {#if selectedNode?.sourceType === "youtube"}<p class="mt-1 text-xs text-muted-foreground">{t("music.builder.addYouTubeLinkHint")}</p>
        {:else if selectedNode?.sourceType === "spotify"}<p class="mt-1 text-xs text-muted-foreground">{t("music.builder.addSpotifyLinkHint")}</p>
        {:else if selectedNode?.kind === "group" && selectedNode.deviceId}<p class="mt-1 text-xs text-muted-foreground">{t("music.builder.otherDeviceFoldersHint")}</p>{/if}
      </div>
    </div>
  {:else}
    <div class="min-h-0 flex-1">
      <MusicSourceContentList
        folders={visibleNodes}
        items={visibleItems}
        {bindings}
        {playingItemId}
        {startingItemId}
        {playbackActive}
        {showLocationAction}
        onOpenFolder={onSelect}
        onAddFolder={canAddFolder ? onAddFolder : null}
        {onRemoveSource}
        {onRepairSource}
        {onTogglePlayback}
        {onShowLocation}
        {onSnooze}
        {onRemoveSnooze}
        {onSkipParts}
      />
    </div>
  {/if}
</section>
