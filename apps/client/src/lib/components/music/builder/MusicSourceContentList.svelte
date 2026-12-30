<script lang="ts">
  import { isOnlineMusicSourceKind } from "$lib/music/online-eligibility";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Folder from "@lucide/svelte/icons/folder";
  import Plus from "@lucide/svelte/icons/plus";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { LocalRootBinding, MusicItemListEntry } from "$lib/music/library/contracts";
  import type { MusicSourceBrowserNode } from "$lib/music/sources/browser";
  import type { MusicSnoozePreset } from "$lib/music/session/snooze";
  import { musicVirtualWindow, revealMusicVirtualIndex } from "$lib/music/builder/virtual-window";
  import MusicBuilderItemRow from "./MusicBuilderItemRow.svelte";
  import MusicOnlinePicture from "./MusicOnlinePicture.svelte";
  import MusicSourceRowMenu from "./MusicSourceRowMenu.svelte";

  type ContentEntry =
    | { kind: "folder"; node: MusicSourceBrowserNode }
    | { kind: "item"; item: MusicItemListEntry }
    | { kind: "add-folder" };

  let {
    folders,
    items,
    bindings,
    playingItemId = null,
    startingItemId = null,
    playbackActive = false,
    showLocationAction = true,
    onOpenFolder,
    onAddFolder = null,
    onRemoveSource = null,
    onRepairSource = null,
    onTogglePlayback,
    onShowLocation,
    onSnooze,
    onRemoveSnooze,
    onSkipParts,
  }: {
    folders: MusicSourceBrowserNode[];
    items: MusicItemListEntry[];
    bindings: readonly LocalRootBinding[];
    playingItemId?: string | null;
    startingItemId?: string | null;
    playbackActive?: boolean;
    showLocationAction?: boolean;
    onOpenFolder: (nodeId: string) => void;
    /** Picks a folder to add, shown as a last folder row; null leaves the row out. */
    onAddFolder?: (() => void) | null;
    /** Removes a source from the vault from its row menu; null leaves the menu out. */
    onRemoveSource?: ((collectionId: string) => void) | null;
    /** Chooses the folder of a local source again on this device. */
    onRepairSource?: ((collectionId: string) => void) | null;
    onTogglePlayback: (item: MusicItemListEntry) => void;
    onShowLocation: (item: MusicItemListEntry) => Promise<void>;
    onSnooze: (item: MusicItemListEntry, duration: MusicSnoozePreset, everywhere: boolean) => Promise<void>;
    onRemoveSnooze: (item: MusicItemListEntry) => Promise<void>;
    onSkipParts: (item: MusicItemListEntry) => void;
  } = $props();

  const { t } = getLocalization();
  const rowHeight = 64;
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let viewport = $state<HTMLElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(0);
  let revealedPlayingItemId = $state<string | null>(null);
  const entries = $derived<ContentEntry[]>([
    ...folders.map((node): ContentEntry => ({ kind: "folder", node })),
    ...(onAddFolder ? [{ kind: "add-folder" } satisfies ContentEntry] : []),
    ...items.map((item): ContentEntry => ({ kind: "item", item })),
  ]);
  const windowed = $derived(musicVirtualWindow({ count: entries.length, scrollTop, viewportHeight, rowHeight, overscan: 6 }));
  const visibleEntries = $derived(entries.slice(windowed.startIndex, windowed.endIndex));

  $effect(() => {
    if (!playingItemId || playingItemId === revealedPlayingItemId || !viewport) return;
    const index = entries.findIndex((entry) => entry.kind === "item" && entry.item.id === playingItemId);
    if (index < 0) return;
    revealedPlayingItemId = playingItemId;
    viewport.scrollTop = revealMusicVirtualIndex(index, viewport.scrollTop, viewport.clientHeight, rowHeight);
  });

  /** Whether the node is a device's local music group that has no folder linked. */
  function deviceWithoutFolder(node: MusicSourceBrowserNode): boolean {
    return node.kind === "group" && node.sourceType === "local" && node.children.length === 0;
  }

  /** Where this device keeps the folder of a local source, shown after its name on desktop. */
  function folderLocation(node: MusicSourceBrowserNode): string | null {
    if (mobileShell || node.kind !== "collection" || node.deviceId !== null || !node.rootId) return null;
    const binding = bindings.find((candidate) => candidate.rootId === node.rootId);
    return binding?.status === "unbound" ? null : binding?.folderPath ?? null;
  }

  /** Whether this device can choose the folder of a local source again, because it is missing or has issues. */
  function sourceNeedsRepair(node: MusicSourceBrowserNode): boolean {
    if (node.kind !== "collection" || node.sourceType !== "local" || node.deviceId !== null || !node.rootId) return false;
    const status = bindings.find((candidate) => candidate.rootId === node.rootId)?.status;
    return (status !== undefined && status !== "available") || node.issueCount > 0;
  }

  function viewportAction(node: HTMLElement): { destroy: () => void } {
    viewport = node;
    const update = () => {
      scrollTop = node.scrollTop;
      viewportHeight = node.clientHeight;
    };
    const observer = new ResizeObserver(update);
    observer.observe(node);
    node.addEventListener("scroll", update, { passive: true });
    update();
    return { destroy: () => { observer.disconnect(); node.removeEventListener("scroll", update); viewport = null; } };
  }
</script>

{#snippet folderIcon()}<Folder size={17} strokeWidth={1.5} />{/snippet}

<div class="source-content-list h-full min-h-0 overflow-y-auto px-2 py-1 outline-none" use:viewportAction role="list">
  <div style={`height: ${windowed.topSpacer}px`} aria-hidden="true"></div>
  {#each visibleEntries as entry, visibleIndex (entry.kind === "folder" ? `folder:${entry.node.id}` : entry.kind === "item" ? `item:${entry.item.id}` : "add-folder")}
    {#if entry.kind === "folder"}
      {@const withoutFolder = deviceWithoutFolder(entry.node)}
      {@const withoutFolderLabel = entry.node.deviceId ? t("music.builder.noFolderOnDevice") : t("music.builder.noFolderHere")}
      {@const location = folderLocation(entry.node)}
      <div class="source-folder-row" role="listitem" aria-posinset={windowed.startIndex + visibleIndex + 1} aria-setsize={entries.length}>
        <button type="button" class="absolute inset-0 rounded-xl focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring" onclick={() => onOpenFolder(entry.node.id)} aria-label={entry.node.name} data-app-tooltip-disabled="true"></button>
        {#if entry.node.sourceType !== "local" && entry.node.pictureIds.length > 0}
          <span class="pointer-events-none flex-none"><MusicOnlinePicture service={entry.node.sourceType} pictureIds={entry.node.pictureIds} fallback={folderIcon} /></span>
        {:else}
          <span class="folder-artwork pointer-events-none">
            {@render folderIcon()}
            {#if withoutFolder && mobileShell}<span class="folder-alert-badge" role="img" aria-label={withoutFolderLabel}><CircleAlert size={12} strokeWidth={2} aria-hidden="true" /></span>{/if}
          </span>
        {/if}
        <span class="pointer-events-none relative min-w-0 flex-1 text-left">
          <span class="flex min-w-0 items-center gap-1.5">
            <strong class="min-w-0 truncate text-sm font-semibold">{location ? t("music.builder.folderWithLocation", entry.node.name, location) : entry.node.name}</strong>
            {#if withoutFolder && !mobileShell}<span class="pointer-events-auto inline-flex shrink-0 text-muted-foreground" role="img" aria-label={withoutFolderLabel} data-app-tooltip={withoutFolderLabel}><CircleAlert size={14} strokeWidth={1.8} aria-hidden="true" /></span>{/if}
          </span>
          <span class="mt-0.5 block text-xs text-muted-foreground">{t("music.tracks", entry.node.itemIds.length)}</span>
        </span>
        {#if entry.node.issueCount > 0}<span class="pointer-events-none relative text-xs text-destructive">{t("music.builder.issueCount", entry.node.issueCount)}</span>{/if}
        {#if onRemoveSource && entry.node.kind === "collection" && entry.node.collectionId}
          {@const collectionId = entry.node.collectionId}
          <MusicSourceRowMenu
            name={entry.node.name}
            canRepair={onRepairSource !== null && sourceNeedsRepair(entry.node)}
            onRepair={() => onRepairSource?.(collectionId)}
            onRemove={() => onRemoveSource?.(collectionId)}
          />
        {/if}
      </div>
    {:else if entry.kind === "add-folder"}
      {@const addLabel = folders.length === 0 ? t("music.builder.addFirstFolder") : t("music.builder.addAnotherFolder")}
      <div class="source-folder-row" role="listitem" aria-posinset={windowed.startIndex + visibleIndex + 1} aria-setsize={entries.length}>
        <button type="button" class="absolute inset-0 rounded-xl focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring" onclick={() => onAddFolder?.()} aria-label={addLabel} data-app-tooltip-disabled="true"></button>
        <span class="folder-artwork pointer-events-none"><Plus size={17} strokeWidth={1.5} /></span>
        <span class="pointer-events-none relative min-w-0 flex-1 truncate text-left text-sm font-medium">{addLabel}</span>
      </div>
    {:else}
      <MusicBuilderItemRow
        item={entry.item}
        {bindings}
        context="source"
        {showLocationAction}
        position={windowed.startIndex + visibleIndex + 1}
        setSize={entries.length}
        playing={playbackActive && entry.item.id === playingItemId}
        starting={isOnlineMusicSourceKind(entry.item.sourceKind) && entry.item.id === startingItemId}
        {onTogglePlayback}
        {onShowLocation}
        {onSnooze}
        {onRemoveSnooze}
        {onSkipParts}
      />
    {/if}
  {/each}
  <div style={`height: ${windowed.bottomSpacer}px`} aria-hidden="true"></div>
</div>

<style>
  .source-content-list { scrollbar-width: thin; scrollbar-color: color-mix(in srgb, var(--foreground) 18%, transparent) transparent; }
  .source-folder-row { position: relative; display: flex; height: 4rem; min-width: 0; align-items: center; gap: 0.65rem; border-radius: 0.75rem; padding: 0.35rem 0.45rem; }
  .source-folder-row:hover { background: color-mix(in srgb, var(--accent) 55%, transparent); }
  .folder-artwork { position: relative; display: grid; height: 2.75rem; width: 2.75rem; flex: none; place-items: center; overflow: hidden; border-radius: 0.65rem; background: color-mix(in srgb, var(--secondary) 78%, transparent); color: var(--muted-foreground); }
  .folder-alert-badge { position: absolute; right: 0.2rem; bottom: 0.2rem; display: grid; place-items: center; border-radius: 999px; background: var(--background); color: var(--foreground); }
</style>
