<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import type { TransitionConfig } from "svelte/transition";
  import AlertCircle from "@lucide/svelte/icons/circle-alert";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import Library from "@lucide/svelte/icons/library";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MonitorPlay from "@lucide/svelte/icons/monitor-play";
  import Music from "@lucide/svelte/icons/music";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SheetGrabber from "$lib/components/ui/SheetGrabber.svelte";
  import MusicContextNotice from "../MusicContextNotice.svelte";
  import MusicCurrentItemMenu from "../MusicCurrentItemMenu.svelte";
  import MusicPlaybackModeControl from "../MusicPlaybackModeControl.svelte";
  import MusicPlaylistLauncher from "../MusicPlaylistLauncher.svelte";
  import MusicSnoozeButton from "../MusicSnoozeButton.svelte";
  import MusicTrackPreferences from "../MusicTrackPreferences.svelte";
  import MusicSoundscapeControl from "../soundscape/MusicSoundscapeControl.svelte";
  import type { MusicBuilderInitialAction } from "$lib/music/builder/loader";
  import { formatPlaybackTime } from "$lib/music/playback";
  import { musicPlaybackErrorMessage } from "$lib/music/playback-errors";
  import { musicPlaylistWindow } from "$lib/music/playlists/window";
  import { getMusicSourcesController } from "$lib/music/sources/controller.svelte";
  import { BOTTOM_SHEET_SETTLE_EASING, BOTTOM_SHEET_SETTLE_MS } from "$lib/mobile/bottom-sheet";
  import { DraggableSheetController } from "$lib/mobile/draggable-sheet.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { cn } from "$lib/utils";
  import { cubicBezierProgress } from "$lib/utils/cubic-bezier";
  import {
    MUSIC_MOBILE_ICON_BUTTON,
    MUSIC_MOBILE_ICON_SIZE,
    MUSIC_MOBILE_ICON_STROKE,
    MUSIC_MOBILE_QUEUE_ROW_HEIGHT_PX,
  } from "./controls";

  /**
   * Phone Music player: a draggable sheet over the app, like Quick notes, with large artwork or video, the seek bar,
   * transport, and a queue view in place. It leaves volume to the device's buttons.
   */
  let {
    onClose,
    builderOpen,
    onOpenBuilder,
    onRemoveQueueSnooze,
    firstUseNeedsFolder,
    firstUseFolderChoosing,
    firstUseFolderError,
    onChooseFirstUseFolder,
    savedQueueUnavailable,
    savedQueueOfflineSubset,
    panel = $bindable(null),
    soundscapeControl = $bindable(null),
  }: {
    onClose: () => void;
    /** Whether the playlist builder covers the player, which leaves the sheet inert. */
    builderOpen: boolean;
    onOpenBuilder: (action: MusicBuilderInitialAction | null) => void;
    onRemoveQueueSnooze: (index: number) => Promise<void>;
    firstUseNeedsFolder: boolean;
    firstUseFolderChoosing: boolean;
    firstUseFolderError: string | null;
    onChooseFirstUseFolder: () => void;
    savedQueueUnavailable: boolean;
    savedQueueOfflineSubset: boolean;
    /** The sheet element, which takes focus and keeps Tab inside it. */
    panel?: HTMLElement | null;
    soundscapeControl?: ReturnType<typeof MusicSoundscapeControl> | null;
  } = $props();

  const player = getMusicPlayer();
  const sources = getMusicSourcesController();
  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const supportsSoundscapes = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.soundscapes");
  /** The sheet sits in a still frame below the status bar, which clips the part resting under the screen edge. */
  const FRAME_STYLE = "left:var(--visual-viewport-offset-left);top:calc(var(--visual-viewport-offset-top) + var(--safe-area-top));width:var(--visual-viewport-width);height:calc(var(--visual-viewport-height) - var(--safe-area-top));";
  /** The phone sheet edge: a soft shadow instead of a border, the same as the Quick notes and Calendar event sheets'. */
  const SHEET_EDGE_SHADOW = "0 0 2px 0px var(--event-panel-edge), 0 1px 2px var(--event-panel-shadow)";
  const SHEET_SETTLE_CLASS = "transition-transform duration-280 ease-[cubic-bezier(0.2,0.8,0.2,1)] motion-reduce:transition-none";
  /** Extra time after a settle before the media host stops following the sheet every frame. */
  const SURFACE_SETTLE_MARGIN_MS = 80;

  let mediaSurface = $state<HTMLElement | null>(null);
  let queueOpen = $state(false);
  let queueScroller = $state<HTMLElement | null>(null);
  let queueScrollTop = $state(0);
  let queueViewportHeight = $state(0);
  let settling = $state(false);

  /** The sheet rests at full height and closes when swiped down far or fast enough. */
  const sheet = new DraggableSheetController({
    sheet: () => panel ?? undefined,
    startFull: () => true,
    peekRatio: 1,
    fillArea: () => true,
    onClose: () => onClose(),
  });

  const source = $derived(player.currentSource);
  const showsVideo = $derived(Boolean(source && !player.snapshot.error && !player.playsInOtherWindow
    && (source.kind !== "local-file" || player.localHasVideo)));
  const title = $derived(source ? mediaTitleWithoutExtension(player.loadedTitle, source.kind === "local-file") : "");
  const sourceLabel = $derived(source ? t(source.kind === "local-file" ? "music.builder.local" : "music.builder.youtube") : "");
  const queuePosition = $derived(player.highlightedQueueIndex >= 0 && player.queue.length > 0
    ? t("music.mobile.queuePosition", player.highlightedQueueIndex + 1, player.queue.length)
    : "");
  const subtitle = $derived([sourceLabel, queuePosition].filter(Boolean).join(" · "));
  const seekProgress = $derived(player.progressMax > 0
    ? `${Math.min(100, Math.max(0, (player.progressValue / player.progressMax) * 100))}%`
    : "0%");
  const playerError = $derived(player.parseError ?? player.playerError);
  const queueWindow = $derived(musicPlaylistWindow(
    player.queue.length,
    queueScrollTop,
    queueViewportHeight,
    MUSIC_MOBILE_QUEUE_ROW_HEIGHT_PX,
  ));
  const queueRows = $derived(player.queue.slice(queueWindow.startIndex, queueWindow.endIndex));

  $effect(() => {
    const surface = mediaSurface;
    if (!surface) return;
    return player.claimSurface("music-panel", surface);
  });

  // The media host follows the surface every frame while the sheet slides in, follows a finger, or settles.
  $effect(() => {
    void sheet.offset;
    if (!sheet.animated) return;
    settling = true;
    const timeout = window.setTimeout(() => { settling = false; }, BOTTOM_SHEET_SETTLE_MS + SURFACE_SETTLE_MARGIN_MS);
    return () => window.clearTimeout(timeout);
  });

  $effect(() => {
    player.surfaceMoving = !sheet.animated || settling;
  });

  onDestroy(() => {
    player.surfaceMoving = false;
  });

  // Back leaves the queue for the player before it closes the sheet.
  $effect(() => {
    if (!queueOpen) return;
    return mobileBackStack.activate({ handle: closeQueue });
  });

  $effect(() => {
    if (builderOpen) queueOpen = false;
  });

  function mediaTitleWithoutExtension(value: string, localFile: boolean): string {
    const trimmed = value.trim();
    return localFile ? trimmed.replace(/\.[A-Za-z0-9]{1,8}$/, "") : trimmed;
  }

  /** Whether the sheet animates: not under reduced motion, and not where the element cannot animate, such as tests. */
  function sheetMotionAllowed(node: Element): boolean {
    if (typeof node.animate !== "function") return false;
    return typeof window.matchMedia !== "function" || !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  /**
   * Slides a sheet layer from where it rests, or from where the finger let go, down past the screen edge as it closes,
   * on the curve the sheet settles along, while the media host follows it.
   */
  function slideSheetOut(node: Element): TransitionConfig {
    if (!(node instanceof HTMLElement) || !sheetMotionAllowed(node)) return { duration: 0 };
    player.surfaceMoving = true;
    const start = new DOMMatrixReadOnly(getComputedStyle(node).transform).m42;
    const end = node.offsetHeight;
    return {
      duration: BOTTOM_SHEET_SETTLE_MS,
      easing: (time) => cubicBezierProgress(BOTTOM_SHEET_SETTLE_EASING, time),
      css: (_t, u) => `transform: translate3d(0, ${start + (end - start) * u}px, 0);`,
    };
  }

  async function openQueue(): Promise<void> {
    queueOpen = true;
    await tick();
    const scroller = queueScroller;
    const index = player.highlightedQueueIndex;
    if (!scroller || index < 0) return;
    scroller.scrollTop = Math.max(0, index * MUSIC_MOBILE_QUEUE_ROW_HEIGHT_PX - (scroller.clientHeight - MUSIC_MOBILE_QUEUE_ROW_HEIGHT_PX) / 2);
    queueScrollTop = scroller.scrollTop;
  }

  function closeQueue(): void {
    queueOpen = false;
  }

  function queueViewport(node: HTMLElement): { destroy: () => void } {
    const update = () => {
      queueScrollTop = node.scrollTop;
      queueViewportHeight = node.clientHeight;
    };
    const observer = new ResizeObserver(update);
    observer.observe(node);
    node.addEventListener("scroll", update, { passive: true });
    update();
    return {
      destroy: () => {
        observer.disconnect();
        node.removeEventListener("scroll", update);
      },
    };
  }

  function queueEntrySnoozed(index: number): boolean {
    const entry = player.savedQueueEntries[index];
    return entry
      ? entry.snoozedIndefinitely || (entry.snoozedUntil !== null && entry.snoozedUntil > Date.now())
      : player.sourceQueueSnoozedItemIds.includes(player.activeQueueItemIds[index] ?? "");
  }

  function releaseRangeFocus(event: Event): void {
    if (event.currentTarget instanceof HTMLElement) event.currentTarget.blur();
  }
</script>

{#snippet playPauseIcon(size: number)}
  {#if player.youtubePlaybackStarting}<LoaderCircle {size} strokeWidth={2.5} class="animate-spin motion-reduce:animate-none" />
  {:else if player.isPlaying}<Pause {size} strokeWidth={0} fill="currentColor" />
  {:else}<Play {size} strokeWidth={0} fill="currentColor" class="translate-x-[6%]" />{/if}
{/snippet}

{#snippet surfaceContent(iconSize: number)}
  {#if player.playsInOtherWindow && !player.snapshot.error}
    <div class="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-secondary px-4 text-center text-muted-foreground">
      <MonitorPlay size={iconSize} strokeWidth={1.4} />
      {#if iconSize > 24}<span class="text-sm">{t("music.nativeSession.otherWindow")}</span>{/if}
    </div>
  {:else if !showsVideo}
    <div class="absolute inset-0 flex items-center justify-center bg-secondary text-muted-foreground">
      {#if player.currentArtworkUrl && !player.snapshot.error}
        <img src={player.currentArtworkUrl} alt="" class="absolute inset-0 size-full object-cover" draggable="false" onload={() => player.handleArtworkLoaded()} onerror={() => player.handleArtworkError()} />
      {:else if player.snapshot.error}
        <div class="flex max-w-[85%] flex-col items-center gap-2 text-center text-sm">
          <AlertCircle size={Math.min(iconSize, 24)} strokeWidth={1.4} />
          {#if iconSize > 24}<span class="line-clamp-3">{musicPlaybackErrorMessage(player.snapshot.error)}</span>{/if}
        </div>
      {:else}
        <Music size={iconSize} strokeWidth={1.2} />
      {/if}
    </div>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="fixed inset-0 z-40" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}></div>
<!-- The opaque sheet paints below the media host, and the controls above it on a clear layer that moves with it, so video shows through. -->
<div class="pointer-events-none fixed z-50 overflow-clip" style={FRAME_STYLE} aria-hidden="true">
  <div
    class={cn("size-full rounded-t-sheet", sheet.animated && SHEET_SETTLE_CLASS)}
    style={`transform:translate3d(0, ${sheet.offset}, 0);background-color:var(--cal-bg);box-shadow:${SHEET_EDGE_SHADOW};`}
    out:slideSheetOut|global
  ></div>
</div>
<div class="pointer-events-none fixed z-70 overflow-clip" style={FRAME_STYLE}>
  <div
    bind:this={panel}
    class={cn("pointer-events-auto relative flex size-full select-none flex-col overflow-hidden rounded-t-sheet text-foreground outline-none", sheet.animated && SHEET_SETTLE_CLASS)}
    style={`transform:translate3d(0, ${sheet.offset}, 0);`}
    out:slideSheetOut|global
    role="dialog"
    aria-modal="true"
    aria-label={t("music.title")}
    tabindex="-1"
    inert={builderOpen}
    data-music-mobile-sheet
    data-music-player-page
  >
    <SheetGrabber surface="var(--cal-bg)" />
    {#if queueOpen}
      <div class="grid shrink-0 grid-cols-[3rem_minmax(0,1fr)_3rem] items-center px-2" data-music-player-header>
        <button type="button" class={MUSIC_MOBILE_ICON_BUTTON} onclick={closeQueue} aria-label={t("music.backToPlayer")}><ChevronLeft size={24} strokeWidth={MUSIC_MOBILE_ICON_STROKE} /></button>
        <div class="flex min-w-0 flex-col items-center text-center">
          <h2 class="truncate font-semibold">{t("music.mobile.queue")}</h2>
          {#if player.activePlaylistName}<span class="max-w-full truncate text-panel-detail text-muted-foreground">{player.activePlaylistName}</span>{/if}
        </div>
        <MusicPlaybackModeControl mobile align="end" />
      </div>

      <div class="flex shrink-0 items-center gap-3 px-4 py-3" data-music-queue-now-playing>
        <div
          bind:this={mediaSurface}
          class={cn("music-media-surface relative shrink-0 overflow-hidden rounded-md", showsVideo ? "aspect-video w-24" : "size-14")}
          aria-hidden="true"
        >{@render surfaceContent(22)}</div>
        <div class="flex min-w-0 flex-1 flex-col">
          <span class="truncate font-semibold">{title || t("music.mobile.nothingPlaying")}</span>
          {#if subtitle}<span class="truncate text-panel-detail text-muted-foreground">{subtitle}</span>{/if}
        </div>
        <button
          type="button"
          class={MUSIC_MOBILE_ICON_BUTTON}
          onclick={() => { void player.togglePlay(); }}
          disabled={!source || player.youtubePlaybackStarting}
          aria-label={player.youtubePlaybackStarting ? t("music.builder.loading") : player.isPlaying ? t("music.pause") : t("music.play")}
        >{@render playPauseIcon(22)}</button>
      </div>

      {#if player.folderScanTruncated}
        <p class="mx-4 mb-2 shrink-0 rounded-lg bg-warning/10 px-3 py-2 text-panel-detail text-warning">{t("music.scanTruncated")}</p>
      {/if}

      <div
        bind:this={queueScroller}
        use:queueViewport
        data-sheet-scroll
        data-music-scrollable="true"
        class="min-h-0 flex-1 overflow-y-auto overflow-x-hidden overscroll-contain px-2 pb-[calc(1rem+var(--safe-area-bottom))]"
        id="music-playlist"
      >
        {#if player.queue.length === 0}
          <div class="grid h-full min-h-40 place-items-center px-6 text-center text-muted-foreground">
            <div class="flex flex-col items-center gap-2"><ListMusic size={24} strokeWidth={1.4} /><p>{t("music.mobile.queueEmpty")}</p></div>
          </div>
        {:else}
          <div class="shrink-0" aria-hidden="true" style={`height:${queueWindow.topSpacerHeight}px;`}></div>
          {#each queueRows as item, offset (queueWindow.startIndex + offset)}
            {@const index = queueWindow.startIndex + offset}
            {@const current = player.highlightedQueueIndex === index}
            <div class="relative flex w-full min-w-0 items-center gap-3 rounded-xl px-3" style={`height:${MUSIC_MOBILE_QUEUE_ROW_HEIGHT_PX}px;`} data-music-queue-row={index}>
              <button
                type="button"
                data-playlist-index={index}
                onclick={() => { void player.playQueueItem(index); }}
                class={cn("absolute inset-0 rounded-xl active:bg-accent", current && "bg-accent/60")}
                aria-label={item.title}
                aria-current={current ? "true" : undefined}
              ></button>
              <span class={cn("pointer-events-none relative w-6 shrink-0 text-center text-panel-detail tabular-nums", current ? "text-primary" : "text-muted-foreground")}>
                {#if current && player.isPlaying}<AudioLines size={16} strokeWidth={2} class="mx-auto" />{:else}{index + 1}{/if}
              </span>
              <span class={cn("pointer-events-none relative min-w-0 flex-1 truncate", current && "font-semibold text-primary")}>{item.title}</span>
              {#if queueEntrySnoozed(index)}<span class="relative"><MusicSnoozeButton onRemove={() => onRemoveQueueSnooze(index)} /></span>{/if}
            </div>
          {/each}
          <div class="shrink-0" aria-hidden="true" style={`height:${queueWindow.bottomSpacerHeight}px;`}></div>
        {/if}
      </div>
    {:else}
      <div data-sheet-scroll class="flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden overscroll-contain">
        <div class="flex min-h-full flex-col px-4 pb-[calc(1rem+var(--safe-area-bottom))]">
          <div class="-mx-2 grid shrink-0 grid-cols-[3rem_minmax(0,1fr)_3rem] items-center" data-music-player-header>
            <button type="button" class={MUSIC_MOBILE_ICON_BUTTON} onclick={onClose} aria-label={t("music.mobile.closePlayer")}><ChevronDown size={26} strokeWidth={MUSIC_MOBILE_ICON_STROKE} /></button>
            <div class="flex min-w-0 justify-center">
              <MusicPlaylistLauncher
                active={!builderOpen}
                mobile
                onOpenBuilder={() => onOpenBuilder(null)}
                onOpenIssues={() => onOpenBuilder({ kind: "open-issues" })}
              />
            </div>
            <button type="button" class={MUSIC_MOBILE_ICON_BUTTON} onclick={() => onOpenBuilder(null)} aria-label={t("music.playlistBuilder")} data-music-open-builder><Library size={MUSIC_MOBILE_ICON_SIZE} strokeWidth={MUSIC_MOBILE_ICON_STROKE} /></button>
          </div>

          {#if savedQueueOfflineSubset}
            <div class="flex shrink-0 items-center gap-2 py-1 text-panel-detail text-muted-foreground" role="status">
              <AlertCircle size={14} class="shrink-0" />
              <span class="min-w-0">{t("music.queueState.offlineSubset", player.savedQueueSkipBreakdown.offline)}</span>
            </div>
          {/if}
          <MusicContextNotice class="shrink-0 py-2 text-panel-detail" onOpenIssues={() => onOpenBuilder({ kind: "open-issues" })} />

          <div class="music-mobile-media-cell relative flex min-h-48 flex-1 items-center justify-center py-4">
            {#if savedQueueUnavailable}
              <div class="flex flex-col items-center justify-center gap-3 px-6 text-center" role="status" data-music-playlist-unavailable>
                <AlertCircle size={28} strokeWidth={1.4} class="text-muted-foreground" />
                <p class="font-medium">{t("music.queueState.unavailable")}</p>
                <button type="button" onclick={() => onOpenBuilder({ kind: "open-issues" })} class="min-h-11 rounded-full bg-secondary px-4 font-medium active:bg-accent">{t("music.queueState.review")}</button>
              </div>
            {:else if firstUseNeedsFolder}
              <div class="flex flex-col items-center justify-center gap-3 px-6 text-center" data-music-first-use-folder>
                <button type="button" onclick={onChooseFirstUseFolder} disabled={firstUseFolderChoosing} aria-label={t("music.builder.chooseMusicFolder")} class="grid size-20 place-items-center rounded-3xl bg-primary/10 text-primary transition-transform active:scale-95 disabled:opacity-50 motion-reduce:transform-none">
                  {#if firstUseFolderChoosing}<LoaderCircle class="animate-spin motion-reduce:animate-none" size={28} />{:else}<FolderSearch size={32} strokeWidth={1.35} />{/if}
                </button>
                <p class="font-medium">{t("music.builder.chooseMusicFolder")}</p>
                {#if firstUseFolderError || sources.defaultFolderPreparationError}<Notice class="justify-center text-panel-detail" message={firstUseFolderError || sources.defaultFolderPreparationError || ""} />{/if}
              </div>
            {:else}
              <div
                bind:this={mediaSurface}
                class={cn("music-media-surface relative overflow-hidden", showsVideo ? "music-mobile-video rounded-md" : "music-mobile-artwork rounded-2xl")}
                role="button"
                tabindex={source ? 0 : -1}
                aria-disabled={!source}
                aria-label={player.isPlaying ? t("music.pause") : t("music.play")}
                onclick={() => { if (source) void player.togglePlay(); }}
                onkeydown={(event) => { if (source && (event.key === "Enter" || event.code === "Space")) { event.preventDefault(); event.stopPropagation(); void player.togglePlay(); } }}
              >{@render surfaceContent(56)}</div>
            {/if}
          </div>

          <div class="flex shrink-0 items-center gap-2">
            <div class="flex min-w-0 flex-1 flex-col">
              <h2 class="truncate text-xl font-semibold" title={title || undefined} data-music-mobile-title>{title || t("music.mobile.nothingPlaying")}</h2>
              <span class="truncate text-muted-foreground">{subtitle || t("music.mobile.choosePlaylistHint")}</span>
            </div>
            <MusicCurrentItemMenu mobile active={!builderOpen} onOpenBuilder={(itemId) => onOpenBuilder(itemId ? { kind: "open-review-item", itemId } : "open-review")} />
          </div>

          {#if playerError}
            <div class="mt-2 flex shrink-0 items-start gap-2 text-panel-detail text-muted-foreground" role="alert">
              <AlertCircle size={14} class="mt-0.5 shrink-0" />
              <span class="min-w-0 break-words">{playerError}</span>
            </div>
          {/if}

          {#key source?.identity ?? "empty"}
            <div class="mt-3 shrink-0">
              <input
                type="range"
                min="0"
                max={player.progressMax}
                value={player.progressValue}
                disabled={!source}
                class="music-seek-slider music-mobile-seek block w-full disabled:opacity-50"
                style={`--music-seek-progress: ${seekProgress};`}
                aria-label={t("music.seek")}
                oninput={(event) => { void player.seekToMs(Number(event.currentTarget.value)); }}
                onpointerup={releaseRangeFocus}
                onpointercancel={releaseRangeFocus}
              />
              <div class="mt-1 flex justify-between text-panel-detail tabular-nums text-muted-foreground">
                <span>{formatPlaybackTime(player.snapshot.positionMs)}</span>
                <span>{formatPlaybackTime(player.snapshot.durationMs)}</span>
              </div>
            </div>
          {/key}

          <div class="mt-2 flex shrink-0 items-center justify-between" data-music-transport>
            <MusicPlaybackModeControl mobile />
            <button type="button" class={cn(MUSIC_MOBILE_ICON_BUTTON, "size-14")} onclick={() => { void player.playPreviousTrack(); }} disabled={!player.canPlayPreviousTrack} aria-label={t("music.lastTrack")}><SkipBack size={28} strokeWidth={0} fill="currentColor" /></button>
            <button
              type="button"
              class="inline-flex size-16 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground transition-transform active:scale-95 disabled:opacity-50 motion-reduce:transform-none"
              onclick={() => { void player.togglePlay(); }}
              disabled={!source || player.youtubePlaybackStarting}
              aria-label={player.youtubePlaybackStarting ? t("music.builder.loading") : player.isPlaying ? t("music.pause") : t("music.play")}
              data-music-play-toggle
            >{@render playPauseIcon(28)}</button>
            <button type="button" class={cn(MUSIC_MOBILE_ICON_BUTTON, "size-14")} onclick={() => { void player.playNextTrack(); }} disabled={!player.canPlayNextTrack} aria-label={t("music.nextTrack")}><SkipForward size={28} strokeWidth={0} fill="currentColor" /></button>
            <MusicTrackPreferences mobile active={!builderOpen} onOpen={() => {}} />
          </div>

          <div class="mt-3 grid shrink-0 grid-cols-[3rem_minmax(0,1fr)_3rem] items-center">
            {#if supportsSoundscapes}
              <MusicSoundscapeControl bind:this={soundscapeControl} mobile onOpenSoundscapes={() => onOpenBuilder({ kind: "open-soundscapes" })} />
            {:else}
              <span></span>
            {/if}
            <div class="flex min-w-0 justify-center">
              {#if player.muted}
                <button type="button" class="inline-flex min-h-11 min-w-0 items-center gap-2 rounded-full bg-secondary px-4 text-panel-detail font-medium active:bg-accent" onclick={() => { void player.toggleMute(); }} data-music-muted>
                  <VolumeX size={16} strokeWidth={MUSIC_MOBILE_ICON_STROKE} class="shrink-0" />
                  <span class="truncate">{t("music.mobile.mutedTapToUnmute")}</span>
                </button>
              {/if}
            </div>
            <button type="button" class={MUSIC_MOBILE_ICON_BUTTON} onclick={() => { void openQueue(); }} aria-label={t("music.mobile.queue")} aria-controls="music-playlist" data-music-open-queue><ListMusic size={MUSIC_MOBILE_ICON_SIZE} strokeWidth={MUSIC_MOBILE_ICON_STROKE} /></button>
          </div>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .music-mobile-media-cell {
    container-type: size;
  }

  /* Artwork is a square and video keeps 16:9, each as large as the cell allows. */
  .music-mobile-artwork {
    aspect-ratio: 1;
    width: min(100cqw, 100cqh);
  }

  .music-mobile-video {
    aspect-ratio: 16 / 9;
    width: min(100cqw, calc(100cqh * 16 / 9));
  }

  .music-mobile-seek {
    --music-seek-thumb-size: 1rem;
  }
</style>
