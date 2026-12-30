<!--
  @component
  Marks the parts of a track that playback skips while the track plays: a person marks where a part begins and ends by
  ear, drags or nudges its edges on the timeline, and hears each cut. Changes save by themselves through `editor`.
  The host loads the track in the Review player and follows the parts with `followMusicSkipParts`.
-->
<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import Headphones from "@lucide/svelte/icons/headphones";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Minus from "@lucide/svelte/icons/minus";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import Scissors from "@lucide/svelte/icons/scissors";
  import Trash2 from "@lucide/svelte/icons/trash";
  import X from "@lucide/svelte/icons/x";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicSkipPartsEditor } from "$lib/music/builder/skip-parts-editor.svelte";
  import {
    formatMusicSkipTime,
    moveMusicSkipEdge,
    musicSkipEdgeMs,
    musicSkipLeadInMs,
    musicSkipReachesEnd,
    MUSIC_SKIP_NUDGE_MS,
    MUSIC_SKIP_PART_LIMIT,
    MUSIC_SKIP_PART_MIN_MS,
    MUSIC_SKIP_TO_END_MS,
    type MusicSkipEdge,
  } from "$lib/music/builder/skip-parts";
  import { formatPlaybackTime } from "$lib/music/playback";
  import type { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import MusicSkipMarks from "./MusicSkipMarks.svelte";

  /** How far the jump buttons and the arrow keys move. */
  const SEEK_STEP_MS = 5_000;
  /** How far an arrow key moves an edge while Shift is held. */
  const EDGE_LEAP_MS = 5_000;
  /** Waits for a run of nudges to end before it plays their cut. */
  const LISTEN_DELAY_MS = 350;

  let {
    editor,
    player,
    ready,
    starting,
    durationMs,
    onTogglePlay,
  }: {
    editor: MusicSkipPartsEditor;
    player: ReturnType<typeof getMusicPlayer>;
    /** Whether the player holds this track. */
    ready: boolean;
    /** Whether the track is being loaded. */
    starting: boolean;
    durationMs: number;
    onTogglePlay: () => void;
  } = $props();

  interface EdgeDrag { pointerId: number; index: number; edge: MusicSkipEdge; grabOffsetMs: number; targetMs: number }

  const { t } = getLocalization();
  const edges = ["start", "end"] as const;
  let timeline = $state<HTMLElement | null>(null);
  let playButton = $state<HTMLButtonElement | null>(null);
  let drag = $state.raw<EdgeDrag | null>(null);
  let listenTimer: ReturnType<typeof setTimeout> | null = null;

  const positionMs = $derived(ready ? Math.min(player.snapshot.positionMs, durationMs) : 0);
  const playing = $derived(ready && player.isPlaying);
  /** The parts as they are drawn, with the edge that is being dragged. */
  const parts = $derived(drag ? moveMusicSkipEdge(editor.parts, drag.index, drag.edge, drag.targetMs, durationMs) : editor.parts);
  const marked = $derived(editor.markedMs === null ? null : {
    startMs: Math.min(editor.markedMs, positionMs),
    endMs: Math.max(editor.markedMs, positionMs),
  });
  const markable = $derived(ready && durationMs > 0);
  const canFinishMark = $derived(marked !== null && marked.endMs - marked.startMs >= MUSIC_SKIP_PART_MIN_MS);

  onMount(focusPlay);

  /** Keeps the keyboard in the editor when the button that was pressed goes away. */
  function focusPlay(): void {
    playButton?.focus({ preventScroll: true });
  }

  function startMark(): void {
    editor.mark(positionMs);
    focusPlay();
  }

  function cancelMark(): void {
    editor.cancelMark();
    focusPlay();
  }

  function removePart(index: number): void {
    editor.remove(index);
    focusPlay();
  }

  onDestroy(() => {
    if (listenTimer !== null) clearTimeout(listenTimer);
  });

  function percent(ms: number): string {
    return `${durationMs > 0 ? Math.min(100, Math.max(0, ms / durationMs * 100)) : 0}%`;
  }

  function edgeLabel(part: number, edge: MusicSkipEdge): string {
    return edge === "start" ? t("music.skipParts.startOf", part + 1) : t("music.skipParts.endOf", part + 1);
  }

  function seekBy(deltaMs: number): void {
    if (ready) void player.seekToMs(Math.min(Math.max(0, positionMs + deltaMs), durationMs));
  }

  /** Plays the moments before a part and its jump, so the cut can be judged by ear. */
  async function listen(index: number): Promise<void> {
    if (listenTimer !== null) clearTimeout(listenTimer);
    listenTimer = null;
    if (!ready || !editor.parts[index]) return;
    await player.seekToMs(musicSkipLeadInMs(editor.parts, index));
    if (!player.isPlaying) await player.togglePlay();
  }

  function listenSoon(index: number): void {
    if (listenTimer !== null) clearTimeout(listenTimer);
    listenTimer = setTimeout(() => { void listen(index); }, LISTEN_DELAY_MS);
  }

  function moveEdge(index: number, edge: MusicSkipEdge, targetMs: number): void {
    if (editor.move(index, edge, targetMs, durationMs)) listenSoon(index);
  }

  function nudgeEdge(index: number, edge: MusicSkipEdge, deltaMs: number): void {
    const part = editor.parts[index];
    if (part) moveEdge(index, edge, musicSkipEdgeMs(part, edge, durationMs) + deltaMs);
  }

  function skipAllBefore(): void {
    editor.add(0, positionMs, durationMs);
    focusPlay();
  }

  function finishMark(endMs: number): void {
    if (editor.markedMs === null) return;
    const index = editor.add(editor.markedMs, endMs, durationMs);
    if (index === null) return;
    focusPlay();
    void listen(index);
  }

  function pointerMs(event: PointerEvent): number {
    const bounds = timeline?.getBoundingClientRect();
    return bounds && bounds.width > 0 ? (event.clientX - bounds.left) / bounds.width * durationMs : 0;
  }

  function startDrag(event: PointerEvent, index: number, edge: MusicSkipEdge): void {
    const part = editor.parts[index];
    if (event.button !== 0 || !part || !(event.currentTarget instanceof HTMLElement)) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const edgeMs = musicSkipEdgeMs(part, edge, durationMs);
    drag = { pointerId: event.pointerId, index, edge, grabOffsetMs: pointerMs(event) - edgeMs, targetMs: edgeMs };
  }

  function dragEdge(event: PointerEvent): void {
    if (drag?.pointerId !== event.pointerId) return;
    drag = { ...drag, targetMs: pointerMs(event) - drag.grabOffsetMs };
  }

  function endDrag(event: PointerEvent, commit: boolean): void {
    if (drag?.pointerId !== event.pointerId) return;
    const { index, edge, targetMs } = drag;
    drag = null;
    if (commit) moveEdge(index, edge, targetMs);
  }

  function handleEdgeKeydown(event: KeyboardEvent, index: number, edge: MusicSkipEdge): void {
    const direction = event.key === "ArrowLeft" || event.key === "ArrowDown" ? -1
      : event.key === "ArrowRight" || event.key === "ArrowUp" ? 1 : 0;
    if (direction === 0 || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    event.stopPropagation();
    nudgeEdge(index, edge, direction * (event.shiftKey ? EDGE_LEAP_MS : MUSIC_SKIP_NUDGE_MS));
  }

  /** Space plays from every control, as in Review, so a press never repeats the button that was used last. */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "Escape" && editor.markedMs !== null) cancelMark();
    else if (event.code === "Space") onTogglePlay();
    else if (event.key === "ArrowLeft") seekBy(-SEEK_STEP_MS);
    else if (event.key === "ArrowRight") seekBy(SEEK_STEP_MS);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  /** Keeps a sheet or a scroller from following a finger that drags an edge. */
  function ownTouches(node: HTMLElement): { destroy: () => void } {
    const keep = (event: TouchEvent): void => event.stopPropagation();
    node.addEventListener("touchstart", keep, { passive: true });
    return { destroy: () => node.removeEventListener("touchstart", keep) };
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="skip-editor" onkeydown={handleKeydown}>
  <div class="px-3 pointer-coarse:px-6">
    <div bind:this={timeline} class="relative h-9">
      <input
        type="range"
        min="0"
        max={durationMs}
        value={positionMs}
        disabled={!markable}
        oninput={(event) => { void player.seekToMs(Number(event.currentTarget.value)); }}
        class="sound-slider absolute inset-0 block w-full"
        style={`--sound-slider-end: ${percent(positionMs)}; --sound-slider-hit-height: 2.25rem; --sound-slider-track-height: 0.5rem;`}
        aria-label={t("music.seek")}
        aria-valuetext={formatPlaybackTime(positionMs)}
      />
      <MusicSkipMarks {parts} {durationMs} height="1rem" />
      {#if marked}
        <span class="pointer-events-none absolute top-1/2 h-4 -translate-y-1/2 rounded-sm bg-primary/35" style:left={percent(marked.startMs)} style:width={`max(2px, ${percent(marked.endMs - marked.startMs)})`}></span>
      {/if}
      <span class="pointer-events-none absolute top-1/2 h-6 w-0.5 -translate-1/2 rounded-full bg-foreground" style:left={percent(positionMs)}></span>
      {#each parts as part, index (index)}
        {#each edges as edge (edge)}
          {@const edgeMs = musicSkipEdgeMs(part, edge, durationMs)}
          <button
            type="button"
            role="slider"
            use:ownTouches
            class={`skip-edge ${edge === "start" ? "skip-edge-start" : "skip-edge-end"}`}
            style:left={percent(edgeMs)}
            aria-label={edgeLabel(index, edge)}
            aria-valuemin={0}
            aria-valuemax={durationMs}
            aria-valuenow={edgeMs}
            aria-valuetext={formatMusicSkipTime(edgeMs)}
            onpointerdown={(event) => startDrag(event, index, edge)}
            onpointermove={dragEdge}
            onpointerup={(event) => endDrag(event, true)}
            onpointercancel={(event) => endDrag(event, false)}
            onkeydown={(event) => handleEdgeKeydown(event, index, edge)}
          ></button>
        {/each}
      {/each}
    </div>
    <div class="flex justify-between text-xs tabular-nums text-muted-foreground">
      <span>{formatPlaybackTime(positionMs)}</span>
      <span>{formatPlaybackTime(durationMs)}</span>
    </div>
  </div>

  <div class="mt-2 flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
    <div class="flex items-center gap-1">
      <button type="button" class="skip-control w-10 tabular-nums" disabled={!markable} aria-label={t("music.skipParts.back")} onclick={() => seekBy(-SEEK_STEP_MS)}>{t("music.skipParts.backShort")}</button>
      <button bind:this={playButton} type="button" data-skip-play class="grid size-10 place-items-center rounded-full bg-primary text-primary-foreground aria-disabled:opacity-40" aria-disabled={starting} aria-label={starting ? t("music.builder.loading") : playing ? t("music.pause") : t("music.play")} onclick={onTogglePlay}>
        {#if starting}<LoaderCircle size={20} strokeWidth={3} class="animate-spin motion-reduce:animate-none" />{:else if playing}<Pause size={18} fill="currentColor" />{:else}<Play size={18} fill="currentColor" />{/if}
      </button>
      <button type="button" class="skip-control w-10 tabular-nums" disabled={!markable} aria-label={t("music.skipParts.forward")} onclick={() => seekBy(SEEK_STEP_MS)}>{t("music.skipParts.forwardShort")}</button>
    </div>
    <div class="flex flex-wrap items-center gap-1">
      {#if editor.markedMs === null}
        <button type="button" class="skip-control px-2.5" disabled={!markable || positionMs < MUSIC_SKIP_PART_MIN_MS} onclick={skipAllBefore}>{t("music.skipParts.allBefore")}</button>
        <button type="button" class="skip-control skip-control-main px-3" disabled={!markable || editor.parts.length >= MUSIC_SKIP_PART_LIMIT} onclick={startMark}><Scissors size={14} />{t("music.skipParts.fromHere")}</button>
      {:else}
        <button type="button" class="skip-control w-9" aria-label={t("music.builder.cancel")} title={t("music.builder.cancel")} onclick={cancelMark}><X size={14} /></button>
        <button type="button" class="skip-control px-2.5" disabled={!markable} onclick={() => finishMark(MUSIC_SKIP_TO_END_MS)}>{t("music.skipParts.toEnd")}</button>
        <button type="button" class="skip-control skip-control-main px-3" disabled={!markable || !canFinishMark} onclick={() => finishMark(positionMs)}><Scissors size={14} />{t("music.skipParts.toHere")}</button>
      {/if}
    </div>
  </div>

  {#if editor.leftNothing}<p class="mt-2 text-xs text-destructive" role="alert">{t("music.skipParts.wholeTrack")}</p>{/if}

  {#if parts.length > 0}
    <ul class="mt-3 grid gap-1">
      {#each parts as part, index (index)}
        <li class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs" data-skip-part={index}>
          {@render edgeControl(index, "start", formatMusicSkipTime(part.startMs))}
          <span class="text-muted-foreground">{t("music.skipParts.to")}</span>
          {@render edgeControl(index, "end", musicSkipReachesEnd(part, durationMs) ? t("music.skipParts.trackEnd") : formatMusicSkipTime(part.endMs))}
          <span class="ml-auto flex items-center">
            <button type="button" class="skip-control w-9" disabled={!ready} aria-label={t("music.skipParts.listen", index + 1)} title={t("music.skipParts.listen", index + 1)} onclick={() => { void listen(index); }}><Headphones size={14} /></button>
            <button type="button" class="skip-control w-9" aria-label={t("music.skipParts.remove", index + 1)} title={t("music.skipParts.remove", index + 1)} onclick={() => removePart(index)}><Trash2 size={14} /></button>
          </span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if editor.saveError}<Notice class="mt-2 text-xs" message={editor.saveError} onRetry={() => editor.flush()} />{/if}
</div>

{#snippet edgeControl(index: number, edge: MusicSkipEdge, value: string)}
  <span class="flex items-center">
    <button type="button" class="skip-control w-7" disabled={durationMs <= 0} aria-label={edge === "start" ? t("music.skipParts.startEarlier", index + 1) : t("music.skipParts.endEarlier", index + 1)} onclick={() => nudgeEdge(index, edge, -MUSIC_SKIP_NUDGE_MS)}><Minus size={12} /></button>
    <span class="min-w-12 text-center font-medium tabular-nums">{value}</span>
    <button type="button" class="skip-control w-7" disabled={durationMs <= 0} aria-label={edge === "start" ? t("music.skipParts.startLater", index + 1) : t("music.skipParts.endLater", index + 1)} onclick={() => nudgeEdge(index, edge, MUSIC_SKIP_NUDGE_MS)}><Plus size={12} /></button>
  </span>
{/snippet}

<style>
  .skip-control { display: inline-flex; height: 2rem; align-items: center; justify-content: center; gap: 0.375rem; border-radius: 0.375rem; font-size: var(--text-xs); font-weight: 500; color: var(--muted-foreground); }
  .skip-control:hover:not(:disabled) { background: var(--secondary); color: var(--foreground); }
  .skip-control:disabled { opacity: 0.4; }
  .skip-control-main { background: var(--secondary); color: var(--foreground); }
  /* The grip reaches away from its part, so both edges of a short part stay apart. */
  .skip-edge { position: absolute; top: 0; height: 100%; width: 0.75rem; cursor: ew-resize; touch-action: none; }
  .skip-edge-start { transform: translateX(-100%); }
  .skip-edge::after { content: ""; position: absolute; top: 50%; height: 1.375rem; width: 0.25rem; transform: translateY(-50%); border-radius: 9999px; background: var(--primary); }
  .skip-edge-start::after { right: 0; }
  .skip-edge-end::after { left: 0; }
  @media (pointer: coarse) {
    .skip-control { height: 2.5rem; min-width: 2.25rem; }
    .skip-edge { width: 1.5rem; }
  }
</style>
