<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Check from "@lucide/svelte/icons/check";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Plus from "@lucide/svelte/icons/plus";
  import MusicBuilderSearchField from "./MusicBuilderSearchField.svelte";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { tick, untrack } from "svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicItemListEntry } from "$lib/music/library/contracts";
  import { createMusicReviewTreeViewState, type MusicReviewTreeViewState } from "$lib/music/builder/view-state";
  import {
    collapseMusicReviewTreeRows,
    flattenMusicReviewTree,
    MUSIC_REVIEW_ONLINE_ID,
    musicReviewTreeAncestorFolderIds,
    musicReviewTreeFolderIds,
    musicReviewTreeFullySelectedFolderIds,
    musicReviewTreeQuery,
    musicReviewTreeRevealScrollTop,
    searchMusicReviewTree,
    type MusicReviewTreeNode,
  } from "$lib/music/review/tree";
  import { musicVirtualWindow } from "$lib/music/builder/virtual-window";
  import { cn } from "$lib/utils";

  let {
    items,
    tree,
    totalCount,
    activeItemId,
    onActivate,
    issueCount = 0,
    issueItemIds = new Set<string>(),
    onOpenIssues = () => undefined,
    selectionClearRequest = 0,
    selectionDisabled = false,
    canRefresh = true,
    refreshing = false,
    onRefresh = () => undefined,
    onAddOnline,
    showIgnored = false,
    onShowIgnoredChange = () => undefined,
    viewState = createMusicReviewTreeViewState(),
    onViewStateChange = () => undefined,
  }: {
    items: MusicItemListEntry[];
    /** Review tree of `items`, built once by the parent for the tree and the workspace. */
    tree: MusicReviewTreeNode[];
    totalCount: number;
    activeItemId: string | null;
    onActivate: (itemId: string) => void;
    issueCount?: number;
    issueItemIds?: ReadonlySet<string>;
    onOpenIssues?: () => void;
    selectionClearRequest?: number;
    selectionDisabled?: boolean;
    canRefresh?: boolean;
    refreshing?: boolean;
    onRefresh?: () => void;
    /** Adds music by its link, or undefined where online music cannot be added. */
    onAddOnline?: () => void;
    showIgnored?: boolean;
    onShowIgnoredChange?: (showIgnored: boolean) => void;
    viewState?: MusicReviewTreeViewState;
    onViewStateChange?: (state: MusicReviewTreeViewState) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  let explicitlyCollapsedIds = $state<Set<string>>(new Set(untrack(() => viewState.collapsedFolderIds)));
  let openGroupId = $state(untrack(() => viewState.openGroupId));
  let revealedItemId = $state(untrack(() => viewState.revealedItemId));
  let openedFolderId = $state(untrack(() => viewState.openedFolderId));
  let selectedIds = $state<Set<string>>(new Set(untrack(() => viewState.selectedItemIds)));
  let selectedFolderIds = $state<Set<string>>(new Set(untrack(() => viewState.selectedFolderIds)));
  let handledSelectionClearRequest = $state(untrack(() => selectionClearRequest));
  let search = $state(untrack(() => viewState.search));
  let scrollNode = $state<HTMLElement | null>(null);
  let revealGeneration = 0;
  const expandedIds = $derived(new Set([...musicReviewTreeFolderIds(tree)]
    .filter((folderId) => !explicitlyCollapsedIds.has(folderId))));
  const searching = $derived(search.trim().length > 0);
  /** The open group at the top level, whose rows scroll between the headers of all groups, which always show. */
  const openGroup = $derived(openGroupId === null ? null
    : tree.find((node) => node.id === openGroupId)
      ?? tree.find((node) => activeItemId !== null && node.itemIds.includes(activeItemId))
      ?? tree[0] ?? null);
  /** The list that scrolls: the results of a search over every group, or the rows of the open group. */
  const listId = $derived(searching ? "search" : openGroup?.id);
  /** The offset belongs to one list, so another list starts at its top. */
  let scroll = $state.raw(untrack(() => ({ listId, top: viewState.scrollTop })));
  const scrollTop = $derived(scroll.listId === listId ? scroll.top : 0);
  const searchResult = $derived(searchMusicReviewTree(tree, search));
  const searchQuery = $derived(musicReviewTreeQuery(search));
  /** Folders collapsed inside search results, kept only for the query they were collapsed under. */
  let searchCollapse = $state<{ query: string; folderIds: ReadonlySet<string> }>({ query: "", folderIds: new Set() });
  const searchCollapsedIds = $derived<ReadonlySet<string>>(searchCollapse.query === searchQuery ? searchCollapse.folderIds : new Set());
  const rows = $derived(searching
    ? collapseMusicReviewTreeRows(searchResult.rows, searchCollapsedIds)
    : openGroup ? flattenMusicReviewTree([openGroup], new Set([...expandedIds, openGroup.id])).slice(1) : []);
  const folderSelectionReady = $derived(items.length >= totalCount);
  let viewportHeight = $state(0);
  /** Row height in pixels, measured from the root font size because rows are a fixed 2rem tall. */
  let rowHeight = $state(32);
  const windowed = $derived(musicVirtualWindow({ count: rows.length, scrollTop, viewportHeight, rowHeight, overscan: 8 }));
  const visibleRows = $derived(rows.slice(windowed.startIndex, windowed.endIndex));

  $effect(() => {
    const validIds = new Set(items.map((item) => item.id));
    const retained = [...selectedIds].filter((itemId) => validIds.has(itemId));
    if (retained.length !== selectedIds.size) selectedIds = new Set(retained);
  });

  $effect(() => {
    const retained = musicReviewTreeFullySelectedFolderIds(tree, selectedFolderIds, selectedIds);
    if (retained.size !== selectedFolderIds.size) selectedFolderIds = retained;
  });

  $effect(() => {
    const validFolderIds = musicReviewTreeFolderIds(tree);
    const retainedCollapsed = new Set([...explicitlyCollapsedIds]
      .filter((folderId) => validFolderIds.has(folderId)));
    if (retainedCollapsed.size !== explicitlyCollapsedIds.size) {
      explicitlyCollapsedIds = retainedCollapsed;
    }
  });

  $effect(() => {
    if (selectionClearRequest === handledSelectionClearRequest) return;
    handledSelectionClearRequest = selectionClearRequest;
    selectedIds = new Set();
    selectedFolderIds = new Set();
  });

  $effect(() => {
    const itemId = activeItemId;
    if (!itemId || itemId === revealedItemId) return;
    const [groupId, ...folderIds] = musicReviewTreeAncestorFolderIds(tree, itemId, openedFolderId);
    if (!groupId) return;
    revealedItemId = itemId;
    openGroupId = groupId;
    const nextCollapsed = new Set(explicitlyCollapsedIds);
    for (const folderId of folderIds) nextCollapsed.delete(folderId);
    explicitlyCollapsedIds = nextCollapsed;
    void revealActiveItem(itemId, folderIds.at(-1) ?? groupId);
  });

  function openItem(itemId: string, folderId: string): void {
    openedFolderId = folderId;
    onActivate(itemId);
  }

  async function revealActiveItem(itemId: string, folderId: string): Promise<void> {
    const generation = ++revealGeneration;
    await tick();
    if (generation !== revealGeneration || !scrollNode || activeItemId !== itemId || scrollNode.clientHeight <= 0) return;
    const index = rows.findIndex((row) => row.kind === "item" && row.item.id === itemId && row.folderId === folderId);
    if (index < 0) return;
    const target = musicReviewTreeRevealScrollTop(
      scrollNode.scrollTop,
      scrollNode.clientHeight,
      index * rowHeight - scrollNode.scrollTop,
      rowHeight,
    );
    if (target === null) return;
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    scrollNode.scrollTo({ top: target, behavior: reducedMotion ? "auto" : "smooth" });
  }

  function isExpanded(nodeId: string): boolean {
    return searching ? !searchCollapsedIds.has(nodeId) : nodeId === openGroup?.id || expandedIds.has(nodeId) && !isGroup(nodeId);
  }

  function isGroup(nodeId: string): boolean {
    return tree.some((node) => node.id === nodeId);
  }

  /** Folds or unfolds a folder. Outside a search, opening a group closes the one that was open. */
  function toggleExpanded(nodeId: string): void {
    if (searching) {
      const nextCollapsed = new Set(searchCollapsedIds);
      if (nextCollapsed.has(nodeId)) nextCollapsed.delete(nodeId);
      else nextCollapsed.add(nodeId);
      searchCollapse = { query: searchQuery, folderIds: nextCollapsed };
      return;
    }
    if (isGroup(nodeId)) {
      openGroupId = nodeId === openGroup?.id ? null : nodeId;
      return;
    }
    const nextCollapsed = new Set(explicitlyCollapsedIds);
    if (expandedIds.has(nodeId)) nextCollapsed.add(nodeId);
    else nextCollapsed.delete(nodeId);
    explicitlyCollapsedIds = nextCollapsed;
  }

  /** Returns the folder's tracks that the current search matches, or all of them when not searching. */
  function visibleFolderItemIds(node: MusicReviewTreeNode): readonly string[] {
    return searching ? searchResult.matchingItemIds.get(node.id) ?? node.itemIds : node.itemIds;
  }

  function isFolderChecked(node: MusicReviewTreeNode): boolean {
    const itemIds = visibleFolderItemIds(node);
    if (itemIds.length === node.itemIds.length) return selectedFolderIds.has(node.id);
    return itemIds.length > 0 && itemIds.every((itemId) => selectedIds.has(itemId));
  }

  function foldersWithout(itemIds: ReadonlySet<string>): Set<string> {
    const nextFolders = new Set(selectedFolderIds);
    const visit = (nodes: readonly MusicReviewTreeNode[]): void => {
      for (const node of nodes) {
        if (node.itemIds.some((itemId) => itemIds.has(itemId))) nextFolders.delete(node.id);
        visit(node.children);
      }
    };
    visit(tree);
    return nextFolders;
  }

  /** Toggles only the folder's search matches; whole-folder selection marks stay for full folders. */
  function toggleFolderMatches(node: MusicReviewTreeNode, itemIds: readonly string[]): void {
    const nextItems = new Set(selectedIds);
    if (isFolderChecked(node)) {
      for (const itemId of itemIds) nextItems.delete(itemId);
      selectedFolderIds = foldersWithout(new Set(itemIds));
    } else {
      for (const itemId of itemIds) nextItems.add(itemId);
      selectedFolderIds = foldersFullySelected(node, nextItems);
    }
    selectedIds = nextItems;
  }

  /** Marks every folder under `node` whose tracks are now all selected, so fully matched subfolders read as checked. */
  function foldersFullySelected(node: MusicReviewTreeNode, itemIds: ReadonlySet<string>): Set<string> {
    const nextFolders = new Set(selectedFolderIds);
    const visit = (folder: MusicReviewTreeNode): void => {
      if (folder.itemIds.length > 0 && folder.itemIds.every((itemId) => itemIds.has(itemId))) {
        for (const folderId of musicReviewTreeFolderIds([folder])) nextFolders.add(folderId);
        return;
      }
      for (const child of folder.children) visit(child);
    };
    visit(node);
    return nextFolders;
  }

  function toggleFolder(node: MusicReviewTreeNode): void {
    const visibleItemIds = visibleFolderItemIds(node);
    if (visibleItemIds.length !== node.itemIds.length) {
      toggleFolderMatches(node, visibleItemIds);
      return;
    }
    const folderIds = musicReviewTreeFolderIds([node]);
    const nextItems = new Set(selectedIds);
    const nextFolders = new Set(selectedFolderIds);
    const selecting = !nextFolders.has(node.id);
    for (const itemId of node.itemIds) {
      if (selecting) nextItems.add(itemId);
      else nextItems.delete(itemId);
    }
    for (const folderId of folderIds) {
      if (selecting) nextFolders.add(folderId);
      else nextFolders.delete(folderId);
    }
    selectedIds = nextItems;
    selectedFolderIds = nextFolders;
  }

  function toggleItem(itemId: string): void {
    const next = new Set(selectedIds);
    if (next.has(itemId)) {
      next.delete(itemId);
      selectedFolderIds = foldersWithout(new Set([itemId]));
    } else next.add(itemId);
    selectedIds = next;
  }

  /** Tracks the viewport height and row size so only the rows in view are rendered. */
  function measureViewport(node: HTMLElement): { destroy: () => void } {
    const update = (): void => {
      viewportHeight = node.clientHeight;
      const rootFontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
      if (Number.isFinite(rootFontSize) && rootFontSize > 0) rowHeight = rootFontSize * 2;
    };
    const observer = new ResizeObserver(update);
    observer.observe(node);
    update();
    return { destroy: () => observer.disconnect() };
  }

  $effect(() => {
    if (scrollNode && Math.abs(scrollNode.scrollTop - scrollTop) > 1) scrollNode.scrollTop = scrollTop;
  });

  $effect(() => {
    onViewStateChange({
      search,
      openGroupId,
      collapsedFolderIds: [...explicitlyCollapsedIds],
      selectedItemIds: [...selectedIds],
      selectedFolderIds: [...selectedFolderIds],
      scrollTop,
      revealedItemId,
      openedFolderId,
    });
  });
</script>

<section class="review-tree flex min-h-0 flex-1 flex-col" aria-label={t("music.builder.reviewFolders")}>
  <MusicBuilderSearchField value={search} label={t("music.builder.searchReviewTree")} onInput={(value) => search = value}>
    {#snippet actions()}
      {#if searching}
        <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground" aria-live="polite" aria-label={t("music.builder.reviewSearchMatchCount", searchResult.matchCount)} title={t("music.builder.reviewSearchMatchCount", searchResult.matchCount)}>{searchResult.matchCount}</span>
      {/if}
      <button type="button" onclick={() => onShowIgnoredChange(!showIgnored)} class={cn("grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground hover:bg-background/60 hover:text-foreground", showIgnored && "bg-background/60 text-foreground")} aria-label={showIgnored ? t("music.builder.ignoredTracksShown") : t("music.builder.ignoredTracksHidden")} title={showIgnored ? t("music.builder.ignoredTracksShown") : t("music.builder.ignoredTracksHidden")} aria-pressed={showIgnored}>{#if showIgnored}<Eye size={12} />{:else}<EyeOff size={12} />{/if}</button>
      <button type="button" onclick={onRefresh} disabled={!canRefresh || refreshing} class="grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground hover:bg-background/60 hover:text-foreground disabled:opacity-40" aria-label={refreshing ? t("music.builder.refreshing") : t("music.builder.refreshLocalFolders")} title={refreshing ? t("music.builder.refreshing") : t("music.builder.refreshLocalFolders")}><RefreshCw class={cn(refreshing && "animate-spin motion-reduce:animate-none")} size={12} /></button>
    {/snippet}
  </MusicBuilderSearchField>

  {#if issueCount > 0}
    <!-- Laid out like the group headers below, so its icon, name, and count line up with theirs. -->
    <div class="shrink-0 pr-[calc(0.375rem+var(--app-scrollbar-size))] pl-1.5">
      <div class="relative flex h-8 min-w-0 items-center rounded-lg hover:bg-accent/60">
        <button type="button" onclick={onOpenIssues} class="absolute inset-0 rounded-lg focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring" aria-label={t("music.builder.reviewIssuesCount", issueCount)} aria-haspopup="dialog"></button>
        <span class="pointer-events-none grid h-8 w-7 shrink-0 place-items-center text-muted-foreground"><TriangleAlert size={13} /></span>
        <span class="pointer-events-none flex min-w-0 flex-1 items-center pr-2 text-left">
          <span class="min-w-0 flex-1 truncate text-(length:--review-list-font-size) leading-normal font-medium">{t("music.builder.sourceIssues")}</span>
          <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">{formatNumber(localization.locale, issueCount)}</span>
        </span>
      </div>
    </div>
  {/if}

  <!-- The headers hold their place and the open list takes the room left, unless that is too little to read it. Padding lines the headers up with the list beside its scrollbar: the list always keeps its room, since WebKitGTK reserves no stable gutter before the rows overflow, and clipping the headers instead makes WebKitGTK leave a line of the hover color behind at fractional scales. -->
  <div class="flex min-h-0 flex-1 flex-col overflow-y-auto pb-2" data-music-scrollable="true">
    {#if searching}
      {@render list()}
    {:else}
      {#each tree as group (group.id)}
        <div class="shrink-0 pr-[calc(0.375rem+var(--app-scrollbar-size))] pl-1.5">{@render folderRow(group, 0)}</div>
        {#if group.id === openGroup?.id}{@render list()}{/if}
      {/each}
    {/if}
  </div>
</section>

{#snippet list()}
  <div bind:this={scrollNode} use:measureViewport onscroll={(event) => { scroll = { listId, top: event.currentTarget.scrollTop }; }} class="overflow-y-scroll px-1.5" style:min-height={`min(${rows.length * rowHeight}px, 6rem)`} data-music-scrollable="true">
    {#if searching && rows.length === 0}
      <p class="px-3 py-6 text-center text-panel-detail text-muted-foreground">{t("music.builder.noReviewSearchMatches")}</p>
    {/if}
    <div style={`height: ${windowed.topSpacer}px`} aria-hidden="true"></div>
    {#each visibleRows as row (row.kind === "folder" ? row.node.id : `${row.folderId}\n${row.item.id}`)}
      {#if row.kind === "folder"}
        {@render folderRow(row.node, row.depth)}
      {:else}
        <div data-review-item-id={row.item.id} class={cn("relative flex h-8 min-w-0 items-center rounded-lg", selectedIds.has(row.item.id) || activeItemId === row.item.id ? "bg-primary/10 text-foreground" : "hover:bg-accent/50")} style={`padding-left: ${row.depth * 0.75 + 1.75}rem`}>
          <button type="button" onclick={() => openItem(row.item.id, row.folderId)} class="absolute inset-0 rounded-lg focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring" aria-label={row.item.reviewState === "reviewed" ? `${row.item.title}, ${t("music.builder.markReviewed")}` : row.item.reviewState === "ignored" ? `${row.item.title}, ${t("music.builder.ignored")}` : row.item.title} aria-current={activeItemId === row.item.id ? "true" : undefined}></button>
          <label class="relative z-10 grid h-full w-7 shrink-0 cursor-pointer place-items-center">
            <Checkbox checked={selectedIds.has(row.item.id)} disabled={selectionDisabled} onChange={() => toggleItem(row.item.id)} label={t("music.builder.selectTrack", row.item.title)} />
          </label>
          <span class="pointer-events-none flex min-w-0 flex-1 items-center pr-2 text-left">
            <span class="min-w-0 flex-1 truncate text-(length:--review-list-font-size) leading-normal">{row.item.title}</span>
            {#if row.item.reviewState === "ignored"}
              <span class="ml-2 grid h-5 w-5 shrink-0 place-items-center text-muted-foreground" data-review-state="ignored" aria-hidden="true"><EyeOff size={12} /></span>
            {:else if issueItemIds.has(row.item.id)}
              <span class="ml-2 grid h-5 w-5 shrink-0 place-items-center text-muted-foreground" aria-label={t("music.builder.trackNeedsAttention", row.item.title)}><TriangleAlert size={12} /></span>
            {:else if row.item.reviewState === "reviewed"}
              <span class="ml-2 grid h-5 w-5 shrink-0 place-items-center text-primary" aria-hidden="true"><Check size={12} strokeWidth={2.5} /></span>
            {/if}
          </span>
        </div>
      {/if}
    {/each}
    <div style={`height: ${windowed.bottomSpacer}px`} aria-hidden="true"></div>
  </div>
{/snippet}

{#snippet folderRow(node: MusicReviewTreeNode, depth: number)}
  {@const heading = node.kind === "heading"}
  {@const empty = node.directItems.length + node.children.length === 0}
  {@const checked = !heading && isFolderChecked(node)}
  {@const visibleItemIds = visibleFolderItemIds(node)}
  {@const partialMatch = visibleItemIds.length !== node.itemIds.length}
  <div class={cn("group relative flex h-8 min-w-0 items-center rounded-lg", checked ? "bg-primary/10" : "hover:bg-accent/60")} style={`padding-left: ${depth * 0.75}rem`}>
    {#if !empty}<button type="button" onclick={() => toggleExpanded(node.id)} class="absolute inset-0 rounded-lg focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring" aria-label={isExpanded(node.id) ? t("music.builder.collapseFolder", node.name) : t("music.builder.expandFolder", node.name)} aria-expanded={isExpanded(node.id)}></button>{/if}
    <span class="pointer-events-none grid h-8 w-7 shrink-0 place-items-center text-muted-foreground">
      <!-- The arrow turns at once, like the rows: WebKitGTK hides the list scrollbar while an icon inside the list animates. -->
      {#if !empty}<ChevronRight size={13} class={cn(isExpanded(node.id) && "rotate-90")} />{/if}
    </span>
    {#if !heading}<label class="relative z-10 grid h-full w-7 shrink-0 cursor-pointer place-items-center">
      <Checkbox {checked} disabled={empty || !folderSelectionReady || selectionDisabled} onChange={() => toggleFolder(node)} label={partialMatch ? t("music.builder.selectFolderMatches", node.name, visibleItemIds.length) : t("music.builder.selectFolder", node.name, node.itemIds.length)} />
    </label>{/if}
    <span class="pointer-events-none flex min-w-0 flex-1 items-center pr-2 text-left">
      <span class="min-w-0 flex-1 truncate text-(length:--review-list-font-size) leading-normal font-medium">{node.name}</span>
      <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">{partialMatch ? t("music.builder.folderMatchCount", formatNumber(localization.locale, visibleItemIds.length), formatNumber(localization.locale, node.itemIds.length)) : formatNumber(localization.locale, node.itemIds.length)}</span>
    </span>
    {#if node.id === MUSIC_REVIEW_ONLINE_ID && onAddOnline}
      <button type="button" onclick={() => onAddOnline()} class="relative z-10 mr-1 grid h-6 w-6 shrink-0 place-items-center rounded-full text-muted-foreground hover:bg-background/60 hover:text-foreground" aria-label={t("music.builder.addLink")} title={t("music.builder.addLink")}><Plus size={13} /></button>
    {/if}
  </div>
{/snippet}
