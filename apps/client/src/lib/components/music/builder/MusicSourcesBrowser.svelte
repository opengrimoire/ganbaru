<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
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
  import MusicPlaylistReadProgress from "$lib/components/music/builder/MusicPlaylistReadProgress.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { middleTruncate } from "$lib/utils/middle-truncate";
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

  /** Longest folder name shown whole in the path; longer ones keep their start and end. Source groups always show whole. */
  const CRUMB_MAX_CODE_POINTS = 24;
  let pathList = $state<HTMLElement>();
  let pathOverflowStart = $state(false);
  let pathOverflowEnd = $state(false);

  /** Records which edges of the path hide folders, so those edges can fade. */
  function measurePathOverflow(): void {
    if (!pathList) return;
    const { scrollLeft, scrollWidth, clientWidth } = pathList;
    const start = Math.abs(scrollLeft);
    pathOverflowStart = start > 1;
    pathOverflowEnd = start + clientWidth < scrollWidth - 1;
  }

  /** Brings the current folder, the end of the path, into view. */
  function revealCurrentFolder(): void {
    if (!pathList) return;
    pathList.scrollLeft = pathList.scrollWidth;
    measurePathOverflow();
  }

  $effect(() => {
    void selectedPath.length;
    void selectedNode?.id;
    revealCurrentFolder();
  });

  $effect(() => {
    const list = pathList;
    if (!list || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(revealCurrentFolder);
    observer.observe(list);
    return () => observer.disconnect();
  });

</script>

<section class="source-browser flex min-h-0 flex-1 flex-col" data-music-scrollable="true">
  <header class="flex min-w-0 items-center gap-2 border-b border-border/45 py-2 pl-2 pr-4">
    <div class="flex shrink-0 items-center">
      <button type="button" onclick={() => step(-1)} disabled={!canGoBackInMusicSources(history)} class="source-history-button" aria-label={t("music.builder.sourcesBack")}><ChevronLeft size={16} /></button>
      <button type="button" onclick={() => step(1)} disabled={!canGoForwardInMusicSources(history)} class="source-history-button" aria-label={t("music.builder.sourcesForward")}><ChevronRight size={16} /></button>
      <button type="button" onclick={onRefresh} disabled={refreshDisabled} class="source-history-button" aria-label={selectedNode ? t("music.builder.refresh") : t("music.builder.refreshAll")} title={selectedNode ? t("music.builder.refresh") : t("music.builder.refreshAll")}><RefreshCw size={15} class={refreshing ? "animate-spin motion-reduce:animate-none" : undefined} /></button>
    </div>
    <nav bind:this={pathList} onscroll={measurePathOverflow} class:overflow-start={pathOverflowStart} class:overflow-end={pathOverflowEnd} class="source-path flex min-w-0 flex-1 items-center gap-1 overflow-x-auto text-sm" aria-label={t("music.builder.sourceLocation")}>
      <button type="button" onclick={() => onSelect(null)} class="source-crumb" class:source-crumb-current={selectedNode === null} aria-current={selectedNode === null ? "page" : undefined}>{t("music.builder.allSources")}</button>
      {#each selectedPath as node (node.id)}
        <ChevronRight size={13} class="shrink-0 text-muted-foreground" />
        <button type="button" onclick={() => onSelect(node.id)} class="source-crumb" class:source-crumb-current={selectedNode?.id === node.id} aria-current={selectedNode?.id === node.id ? "page" : undefined} title={node.kind === "group" ? undefined : node.pathName}>{node.kind === "group" ? node.pathName : middleTruncate(node.pathName, CRUMB_MAX_CODE_POINTS)}</button>
      {/each}
    </nav>
  </header>

  {#each playlistRefreshes as refresh (refresh.collectionId)}
    {#if refresh.state === "running"}
      <div class="flex shrink-0 items-end gap-4 border-b border-border/55 px-4 py-2 text-xs">
        <div class="min-w-0 flex-1">
          <p class="truncate font-medium">{refresh.name}</p>
          <MusicPlaylistReadProgress class="mt-0.5" progress={refresh.tabProgress} />
        </div>
        <button type="button" class="shrink-0 rounded-md px-1.5 py-0.5 font-medium transition-colors hover:bg-accent" onclick={() => onCancelRefresh(refresh.collectionId)}>{t("music.builder.cancel")}</button>
      </div>
    {:else if refresh.error !== null}
      <Notice
        class="shrink-0 border-b border-border/55 px-4 py-2 text-xs"
        role="status"
        title={refresh.name}
        message={refresh.error}
        copy={false}
        onRetry={refreshing ? undefined : () => onRetryRefresh(refresh.collectionId)}
      />
    {/if}
  {/each}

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

<style>
  .source-browser { min-height: 0; }
  .source-history-button { display: grid; height: 2rem; width: 2rem; place-items: center; border-radius: 999px; color: var(--foreground); }
  .source-history-button:hover:not(:disabled) { background: var(--secondary); }
  .source-history-button:disabled { cursor: default; opacity: 0.32; }
  .source-path { scrollbar-width: none; overscroll-behavior-x: contain; --fade-start: 0px; --fade-end: 0px; mask-image: linear-gradient(to right, transparent, #000 var(--fade-start), #000 calc(100% - var(--fade-end)), transparent); }
  .source-path::-webkit-scrollbar { display: none; }
  .source-path.overflow-start { --fade-start: 1.5rem; }
  .source-path.overflow-end { --fade-end: 1.5rem; }
  .source-crumb { flex: 0 0 auto; white-space: nowrap; border-radius: 0.375rem; color: var(--muted-foreground); }
  .source-crumb:hover { color: var(--foreground); }
  .source-crumb-current { font-weight: 600; color: var(--foreground); }
</style>
