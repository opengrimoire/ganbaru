<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { tick, untrack } from "svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatList, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    groupMusicAttentionTracks,
    musicAttentionPlaylistNames,
    type MusicAttentionController,
    type MusicAttentionGroup,
  } from "$lib/music/library/attention.svelte";
  import type { MusicAttentionTrack, MusicIssue, MusicSourceSummary } from "$lib/music/library/contracts";
  import { musicIssueMessageKey, musicSourceNotices, type MusicSourceNotice } from "$lib/music/library/issue-presentation";
  import { musicErrorMessage } from "$lib/music/user-errors";
  import { cn } from "$lib/utils";
  import MusicBuilderDialog from "./MusicBuilderDialog.svelte";

  /** Rows added each time the end of the list comes near, so a lost folder with thousands of tracks opens at once. */
  const ROW_STEP = 100;
  /** Playlists that the removal question names before it counts the rest. */
  const NAMED_PLAYLISTS = 3;

  let {
    controller,
    issues,
    sources,
    sourceError = null,
    revealItemId = null,
    refreshing = false,
    canRefresh = true,
    canRelink = () => false,
    onRefresh,
    onRefreshSource,
    onRelink,
    onFindFile,
    onChanged,
    onClose,
  }: {
    controller: MusicAttentionController;
    issues: MusicIssue[];
    sources: MusicSourceSummary[];
    /** Why a source could not be relinked, already in the language of the user. */
    sourceError?: string | null;
    /** Track to scroll to when the dialog opens. */
    revealItemId?: string | null;
    refreshing?: boolean;
    canRefresh?: boolean;
    /** Whether this device can choose another folder for a source. */
    canRelink?: (collectionId: string) => boolean;
    onRefresh: () => void;
    onRefreshSource: (collectionId: string) => void;
    onRelink: (collectionId: string) => void;
    /** Chooses the file of one track, or undefined where this device cannot. */
    onFindFile?: (itemId: string) => void;
    /** Runs after tracks left the library or continued with another file. */
    onChanged: () => void;
    onClose: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  let rowLimit = $state(ROW_STEP);
  let list = $state<HTMLElement | null>(null);
  let revealed = false;

  const tracks = $derived(controller.tracks ?? []);
  const groups = $derived(groupMusicAttentionTracks(tracks));
  const notices = $derived(musicSourceNotices(issues));
  const sourceNames = $derived(new Map(sources.map((source) => [source.id, source.name])));
  const selectedCount = $derived(controller.selectedIds.size);
  const selectedFoundCount = $derived(
    tracks.filter((track) => track.foundPath !== null && controller.selectedIds.has(track.itemId)).length,
  );
  /** The groups cut after `rowLimit` tracks. */
  const shownGroups = $derived.by(() => {
    let room = rowLimit;
    return groups.flatMap((group) => {
      if (room <= 0) return [];
      const shown = group.tracks.slice(0, room);
      room -= shown.length;
      return [{ group, shown }];
    });
  });
  const removalQuestion = $derived.by(() => {
    if (controller.action.phase !== "confirming") return null;
    const ids = controller.action.itemIds;
    const names = musicAttentionPlaylistNames(tracks, ids);
    const named = names.length > NAMED_PLAYLISTS
      ? [...names.slice(0, NAMED_PLAYLISTS), t("music.builder.attentionMorePlaylists", names.length - NAMED_PLAYLISTS)]
      : names;
    return t(
      "music.builder.attentionConfirmRemoval",
      ids.length,
      formatNumber(localization.locale, ids.length),
      named.length > 0 ? formatList(localization.locale, named) : null,
    );
  });

  // The library replaces its issues after each refresh and change, which is when the tracks can differ.
  $effect(() => {
    void issues;
    untrack(() => { void controller.refresh(); });
  });

  $effect(() => {
    if (revealed || !revealItemId || controller.tracks === null) return;
    revealed = true;
    const itemId = revealItemId;
    const index = groups.flatMap((group) => group.tracks).findIndex((track) => track.itemId === itemId);
    if (index < 0) return;
    rowLimit = Math.max(untrack(() => rowLimit), index + ROW_STEP);
    void tick().then(() => {
      list?.querySelector(`[data-attention-item-id="${CSS.escape(itemId)}"]`)?.scrollIntoView({ block: "center" });
    });
  });

  function groupName(group: MusicAttentionGroup): string {
    if (group.kind === "found") return t("music.builder.attentionFound");
    return group.name ?? t(group.kind === "local" ? "music.builder.unlinkedFiles" : "music.builder.online");
  }

  function noticeName(notice: MusicSourceNotice): string {
    return (notice.collectionId && sourceNames.get(notice.collectionId)) || t("music.builder.unlinkedFiles");
  }

  function selectedIn(group: MusicAttentionGroup): number {
    return group.tracks.filter((track) => controller.selectedIds.has(track.itemId)).length;
  }

  function trackDetail(track: MusicAttentionTrack): string {
    const playlists = track.playlistNames.length > 0
      ? t("music.builder.attentionInPlaylists", formatList(localization.locale, track.playlistNames))
      : "";
    return [track.artist, playlists].filter(Boolean).join(" · ");
  }

  /** Why the track is here, when its place alone does not say it. */
  function trackReason(track: MusicAttentionTrack): string | null {
    if (track.sourceKind === "youtube-video") return t("music.issueMessages.youtubeUnavailable");
    if (track.sourceKind === "spotify-track") return t("music.issueMessages.spotifyUnavailable");
    return track.availability === "missing" ? null : t(musicIssueMessageKey(`item-${track.availability}`));
  }

  function foundPlace(track: MusicAttentionTrack): string {
    return track.foundSourceName ? `${track.foundSourceName}/${track.foundPath}` : track.foundPath ?? "";
  }

  async function finishChange(change: Promise<boolean>): Promise<void> {
    if (!await change) return;
    onChanged();
    if (controller.tracks?.length === 0 && notices.length === 0) onClose();
  }

  function dismiss(): void {
    if (controller.action.phase === "confirming") controller.cancelRemoval();
    else onClose();
  }

  /** Shows more rows when the end of the list comes near. */
  function growList(node: HTMLElement): { destroy: () => void } {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) rowLimit += ROW_STEP;
    }, { rootMargin: "400px" });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }

  function takeFocus(node: HTMLElement): void {
    node.focus();
  }
</script>

<MusicBuilderDialog
  title={t("music.builder.sourceIssues")}
  titleId="music-attention-title"
  size="large"
  steady
  fillNarrow
  dismissDisabled={controller.working}
  onDismiss={dismiss}
  {onClose}
  toolbar={tracks.length > 0 || notices.length > 0 ? toolbar : undefined}
  footer={selectedCount > 0 || controller.action.phase !== "idle" ? footer : undefined}
>
  <div bind:this={list} class="flex min-h-full flex-col gap-5">
    {#if controller.load.phase === "failed"}
      <Notice class="text-sm" message={musicErrorMessage(controller.load.error, t("music.errors.attentionLoadFailed"))} onRetry={() => controller.refresh()} />
    {/if}
    {#if sourceError}<Notice class="text-sm" message={sourceError} />{/if}
    {#if controller.tracks === null}
      {#if controller.load.phase !== "failed"}
        <div class="grid flex-1 place-items-center py-12" role="status" aria-label={t("music.builder.loading")}><LoaderCircle class="animate-spin text-muted-foreground motion-reduce:animate-none" size={22} /></div>
      {/if}
    {:else if tracks.length === 0 && notices.length === 0}
      <div class="grid flex-1 place-items-center py-12 text-center text-sm text-muted-foreground"><span class="flex flex-col items-center gap-3"><CircleCheck size={24} />{t("music.builder.attentionEmpty")}</span></div>
    {/if}

    {#each shownGroups as { group, shown } (group.id)}
      {@const name = groupName(group)}
      {@const selected = selectedIn(group)}
      {@const relinkId = group.kind === "local" && group.collectionId && canRelink(group.collectionId) ? group.collectionId : null}
      <section aria-label={name}>
        <div class="flex min-h-10 items-center gap-3">
          <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-3 py-1.5">
            <Checkbox
              checked={selected === group.tracks.length}
              indeterminate={selected > 0 && selected < group.tracks.length}
              disabled={controller.working}
              onChange={(checked) => controller.setSelected(group.tracks.map((track) => track.itemId), checked)}
            />
            <span class="min-w-0 truncate text-sm font-semibold">{name}</span>
            <span class="shrink-0 text-xs tabular-nums text-muted-foreground">{formatNumber(localization.locale, group.tracks.length)}</span>
          </label>
          {#if group.kind === "found" && group.tracks.length > 1}
            <button type="button" class="row-action" disabled={controller.working} onclick={() => { void finishChange(controller.useFoundFiles(group.tracks.map((track) => track.itemId))); }}>{t("music.builder.attentionUseAllFound")}</button>
          {:else if relinkId}
            <button type="button" class="row-action" disabled={controller.working} onclick={() => onRelink(relinkId)}>{t("music.builder.relinkRoot")}</button>
          {/if}
        </div>
        <ul class="-mx-2">
          {#each shown as track (track.itemId)}
            {@render trackRow(track)}
          {/each}
        </ul>
      </section>
    {/each}

    {#if tracks.length > rowLimit}
      {#key rowLimit}<div use:growList class="h-px" aria-hidden="true"></div>{/key}
    {:else if controller.tracks !== null && notices.length > 0}
      <section aria-label={t("music.builder.attentionSources")}>
        <h3 class="flex min-h-10 items-center text-sm font-semibold">{t("music.builder.attentionSources")}</h3>
        <ul class="-mx-2">
          {#each notices as notice (notice.id)}
            {@render noticeRow(notice)}
          {/each}
        </ul>
      </section>
    {/if}
  </div>
</MusicBuilderDialog>

{#snippet trackRow(track: MusicAttentionTrack)}
  {@const selected = controller.selectedIds.has(track.itemId)}
  {@const detail = trackDetail(track)}
  {@const reason = trackReason(track)}
  <li data-attention-item-id={track.itemId} class={cn("@container rounded-lg px-2", selected ? "bg-primary/10" : "hover:bg-accent/50")}>
    <div class="flex flex-wrap items-center gap-x-3">
      <label class="flex min-w-0 flex-1 basis-60 cursor-pointer items-start gap-3 py-2.5">
        <Checkbox class="mt-0.5" checked={selected} disabled={controller.working} label={t("music.builder.selectTrack", track.title)} onChange={(checked) => controller.setSelected([track.itemId], checked)} />
        <span class="min-w-0 flex-1">
          <span class="block truncate text-sm font-medium">{track.title}</span>
          {#if detail}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{detail}</span>{/if}
          {#if track.foundPath !== null}
            {#if track.relativePath}<span class="mt-0.5 block text-xs text-muted-foreground wrap-anywhere">{t("music.builder.attentionWasIn", track.relativePath)}</span>{/if}
            <span class="mt-0.5 block text-xs text-foreground wrap-anywhere">{t("music.builder.attentionNowIn", foundPlace(track))}</span>
          {:else}
            {#if track.relativePath}<span class="mt-0.5 block text-xs text-muted-foreground wrap-anywhere">{track.relativePath}</span>{/if}
            {#if reason}<span class="mt-0.5 block text-xs text-muted-foreground">{reason}</span>{/if}
          {/if}
        </span>
      </label>
      <!-- On a narrow row the actions go below the text. -->
      <div class="ml-auto flex shrink-0 items-center gap-1 @max-sm:mb-2">
        {#if track.foundPath !== null}
          <button type="button" class="row-action" disabled={controller.working} onclick={() => { void finishChange(controller.useFoundFiles([track.itemId])); }}>{t("music.builder.attentionUseFound")}</button>
        {:else if onFindFile && track.sourceKind === "local-file"}
          <button type="button" class="row-action" disabled={controller.working} onclick={() => onFindFile(track.itemId)}>{t("music.builder.attentionFindFile")}</button>
        {/if}
        <button type="button" class="grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50 pointer-coarse:size-10" disabled={controller.working} aria-label={t("music.builder.attentionRemoveTrack", track.title)} title={t("music.builder.attentionRemove")} onclick={() => { controller.select([track.itemId]); controller.askRemoval([track.itemId]); }}><Trash2 size={15} /></button>
      </div>
    </div>
  </li>
{/snippet}

{#snippet noticeRow(notice: MusicSourceNotice)}
  {@const collectionId = notice.collectionId}
  {@const relinks = notice.issueKind.startsWith("relink-")}
  <li class="flex flex-wrap items-center gap-x-3 rounded-lg px-2 hover:bg-accent/50">
    <div class="min-w-0 flex-1 basis-60 py-2.5">
      <span class="block truncate text-sm font-medium">{noticeName(notice)}</span>
      <span class="mt-0.5 block text-xs text-muted-foreground">{t(musicIssueMessageKey(notice.issueKind))}</span>
      {#if notice.paths.length > 0}<span class="mt-0.5 block text-xs text-muted-foreground wrap-anywhere">{notice.paths.length === 1 ? notice.paths[0] : t("music.builder.attentionFiles", formatNumber(localization.locale, notice.paths.length))}</span>{/if}
    </div>
    {#if collectionId && relinks && canRelink(collectionId)}
      <button type="button" class="row-action ml-auto" disabled={controller.working} onclick={() => onRelink(collectionId)}>{t("music.builder.relinkRoot")}</button>
    {:else if collectionId && !relinks && canRefresh}
      <button type="button" class="row-action ml-auto" disabled={controller.working || refreshing} onclick={() => onRefreshSource(collectionId)}>{t("music.builder.refresh")}</button>
    {/if}
  </li>
{/snippet}

{#snippet toolbar()}
  <div class="flex min-h-10 items-center gap-3">
    {#if tracks.length > 0}
      <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-3 py-1.5 text-sm">
        <Checkbox
          checked={selectedCount === tracks.length}
          indeterminate={selectedCount > 0 && selectedCount < tracks.length}
          disabled={controller.working}
          onChange={(checked) => controller.select(checked ? tracks.map((track) => track.itemId) : [])}
        />
        <span class="truncate">{selectedCount > 0 ? t("music.builder.selectedCount", selectedCount) : t("music.builder.selectAll")}</span>
      </label>
    {/if}
    <button type="button" class="ml-auto grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50 pointer-coarse:size-10" disabled={!canRefresh || refreshing || controller.working} aria-label={refreshing ? t("music.builder.refreshing") : t("music.builder.refresh")} title={refreshing ? t("music.builder.refreshing") : t("music.builder.refresh")} onclick={onRefresh}><RefreshCw size={15} class={cn(refreshing && "animate-spin motion-reduce:animate-none")} /></button>
  </div>
{/snippet}

{#snippet footer()}
  {#if removalQuestion}
    <p class="w-full text-sm leading-relaxed" role="alert">{removalQuestion}</p>
    <button type="button" use:takeFocus class="footer-action border border-border bg-card hover:bg-accent" onclick={() => controller.cancelRemoval()}>{t("common.cancel")}</button>
    <button type="button" class="footer-action destructive-action" onclick={() => { void finishChange(controller.confirmRemoval()); }}>{t("music.builder.attentionRemove")}</button>
  {:else}
    {#if controller.action.phase === "failed"}
      <Notice class="w-full text-sm" message={musicErrorMessage(controller.action.error, t("music.errors.attentionRemoveFailed"))} />
    {/if}
    {#if selectedFoundCount > 0}
      <button type="button" class="footer-action bg-primary text-primary-foreground hover:bg-primary/90" disabled={controller.working} onclick={() => { void finishChange(controller.useFoundFiles(controller.selectedIds)); }}>{selectedFoundCount === selectedCount ? t("music.builder.attentionUseFound") : t("music.builder.attentionUseFoundCount", formatNumber(localization.locale, selectedFoundCount))}</button>
    {/if}
    {#if selectedCount > 0}
      <button type="button" class="footer-action border border-border bg-card hover:bg-accent" disabled={controller.working} onclick={() => controller.askRemoval(controller.selectedIds)}>{t("music.builder.attentionRemove")}</button>
    {/if}
    {#if controller.working}<LoaderCircle class="animate-spin text-muted-foreground motion-reduce:animate-none" size={18} />{/if}
  {/if}
{/snippet}

<style>
  .row-action { min-height: 2rem; flex-shrink: 0; border: 1px solid var(--border); border-radius: calc(var(--radius) - 2px); padding: 0.25rem 0.625rem; font-size: var(--text-sm); font-weight: 500; }
  .row-action:hover:not(:disabled) { background: var(--accent); }
  .row-action:disabled { opacity: 0.5; }
  .footer-action { min-height: 2.5rem; border-radius: calc(var(--radius) - 2px); padding: 0.5rem 0.875rem; font-size: var(--text-sm); font-weight: 500; }
  .footer-action:disabled { opacity: 0.5; }
  .destructive-action { background: var(--destructive); color: var(--destructive-foreground); }
  .destructive-action:hover { background: color-mix(in srgb, var(--destructive) 90%, black); }
  @media (pointer: coarse) { .row-action { min-height: 2.5rem; } }
</style>
