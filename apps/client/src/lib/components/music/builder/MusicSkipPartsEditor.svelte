<!--
  @component
  Chooses the parts of a track that play, so playback skips the rest. The two pointers around the play button set where
  a part begins and ends to the exact moment of the player. A cut applies at once: the player cannot reach a skipped
  part, so a person brings one back by dragging an edge over it or by adding a part. Changes save by themselves through
  `editor`. The host loads the track in the Review player.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import Pointer from "@lucide/svelte/icons/pointer";
  import X from "@lucide/svelte/icons/x";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicSkipPartsEditor } from "$lib/music/builder/skip-parts-editor.svelte";
  import {
    addMusicPart,
    formatMusicSkipTime,
    keepsWholeMusicTrack,
    moveMusicPartEdge,
    musicPartEdgeMs,
    MUSIC_KEPT_PART_LIMIT,
    MUSIC_SKIP_NUDGE_MS,
    type MusicPartEdge,
  } from "$lib/music/builder/skip-parts";
  import { formatPlaybackTime } from "$lib/music/playback";
  import type { MusicSkipSeeker } from "$lib/music/review/skip-parts-playback.svelte";
  import type { getMusicPlayer } from "$lib/stores/music-player.svelte";

  /** How far the arrow keys move the player. */
  const SEEK_STEP_MS = 5_000;
  /** How far an arrow key moves an edge while Shift is held. */
  const EDGE_LEAP_MS = 5_000;

  let {
    editor,
    player,
    seeker,
    ready,
    starting,
    durationMs,
    onTogglePlay,
  }: {
    editor: MusicSkipPartsEditor;
    player: ReturnType<typeof getMusicPlayer>;
    /** Moves the player inside the kept parts of `editor`. */
    seeker: MusicSkipSeeker;
    /** Whether the player holds this track. */
    ready: boolean;
    /** Whether the track is being loaded. */
    starting: boolean;
    durationMs: number;
    onTogglePlay: () => void;
  } = $props();

  interface EdgeDrag { pointerId: number; index: number; edge: MusicPartEdge; grabOffsetMs: number; targetMs: number }

  const { t } = getLocalization();
  const edges = ["start", "end"] as const;
  let timeline = $state<HTMLElement | null>(null);
  let playButton = $state<HTMLButtonElement | null>(null);
  let drag = $state.raw<EdgeDrag | null>(null);

  const positionMs = $derived(ready ? Math.min(player.snapshot.positionMs, durationMs) : 0);
  const playing = $derived(ready && player.isPlaying);
  const savedParts = $derived(durationMs > 0 ? editor.kept(durationMs) : []);
  /** The parts as they are drawn, with the edge that is being dragged. */
  const parts = $derived(drag ? moveMusicPartEdge(savedParts, drag.index, drag.edge, drag.targetMs, durationMs) : savedParts);
  const markable = $derived(ready && durationMs > 0);

  onMount(focusPlay);

  /** Keeps the keyboard in the editor when the button that was pressed goes away. */
  function focusPlay(): void {
    playButton?.focus({ preventScroll: true });
  }

  /** Changes the parts and takes the player out of a part that this skips. */
  function change(edit: () => void): void {
    edit();
    if (ready) seeker.leaveSkippedPart();
  }

  function moveEdge(index: number, edge: MusicPartEdge, targetMs: number): void {
    const count = savedParts.length;
    change(() => editor.move(index, edge, targetMs, durationMs));
    if (savedParts.length < count) focusPlay();
  }

  function removePart(index: number): void {
    change(() => editor.remove(index, durationMs));
    focusPlay();
  }

  function addPart(): void {
    const added = editor.addAfter(positionMs, durationMs);
    if (added) seekTo(added.startMs);
  }

  function percent(ms: number): string {
    return `${durationMs > 0 ? Math.min(100, Math.max(0, ms / durationMs * 100)) : 0}%`;
  }

  function seekTo(targetMs: number): void {
    if (ready) seeker.seekTo(targetMs);
  }

  function seekBy(deltaMs: number): void {
    if (ready) seeker.seekBy(deltaMs);
  }

  function pointerMs(event: PointerEvent): number {
    const bounds = timeline?.getBoundingClientRect();
    return bounds && bounds.width > 0 ? (event.clientX - bounds.left) / bounds.width * durationMs : 0;
  }

  function startDrag(event: PointerEvent, index: number, edge: MusicPartEdge): void {
    const part = savedParts[index];
    if (event.button !== 0 || !part || !(event.currentTarget instanceof HTMLElement)) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const edgeMs = musicPartEdgeMs(part, edge, durationMs);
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

  function handleEdgeKeydown(event: KeyboardEvent, index: number, edge: MusicPartEdge): void {
    const direction = event.key === "ArrowLeft" || event.key === "ArrowDown" ? -1
      : event.key === "ArrowRight" || event.key === "ArrowUp" ? 1 : 0;
    const part = savedParts[index];
    if (direction === 0 || !part || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    event.stopPropagation();
    const step = event.shiftKey ? EDGE_LEAP_MS : MUSIC_SKIP_NUDGE_MS;
    moveEdge(index, edge, musicPartEdgeMs(part, edge, durationMs) + direction * step);
  }

  /** Space plays from every control, as in Review, so a press never repeats the button that was used last. */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.code === "Space") onTogglePlay();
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
<div onkeydown={handleKeydown}>
  <div class="px-3 pointer-coarse:px-6">
    <div bind:this={timeline} class="relative h-9">
      <input
        type="range"
        min="0"
        max={durationMs}
        value={positionMs}
        disabled={!markable}
        oninput={(event) => seekTo(Number(event.currentTarget.value))}
        class="sound-slider absolute inset-0 block w-full"
        style="--sound-slider-hit-height: 2.25rem; --sound-slider-track-height: 0.25rem;"
        aria-label={t("music.seek")}
        aria-valuetext={formatPlaybackTime(positionMs)}
      />
      {#each parts as part, index (index)}
        {@const startMs = musicPartEdgeMs(part, "start", durationMs)}
        <span class="kept-part" data-kept-part={index} style:left={percent(startMs)} style:width={percent(musicPartEdgeMs(part, "end", durationMs) - startMs)}></span>
      {/each}
      <span class="pointer-events-none absolute top-1/2 h-8 w-0.5 -translate-1/2 rounded-full bg-foreground" style:left={percent(positionMs)}></span>
      {#each parts as part, index (index)}
        {#each edges as edge (edge)}
          {@const edgeMs = musicPartEdgeMs(part, edge, durationMs)}
          <button
            type="button"
            role="slider"
            use:ownTouches
            class={`part-edge ${edge === "start" ? "part-edge-start" : "part-edge-end"}`}
            style:left={percent(edgeMs)}
            aria-label={edge === "start" ? t("music.skipParts.startOf", index + 1) : t("music.skipParts.endOf", index + 1)}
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
  </div>

  <div class="mt-1 grid grid-cols-[1fr_auto_1fr] items-center gap-2 px-3 text-xs tabular-nums text-muted-foreground pointer-coarse:px-6">
    <span>{formatMusicSkipTime(positionMs)}</span>
    <div class="flex items-center gap-2">
      <button type="button" class="part-pointer" disabled={!markable} aria-label={t("music.skipParts.startHere")} title={t("music.skipParts.startHere")} onclick={() => change(() => editor.beginAt(positionMs, durationMs))}><Pointer size={16} class="-scale-x-100" /></button>
      <button bind:this={playButton} type="button" data-skip-play class="grid size-8 place-items-center rounded-full bg-primary text-primary-foreground aria-disabled:opacity-40 pointer-coarse:size-10" aria-disabled={starting} aria-label={starting ? t("music.builder.loading") : playing ? t("music.pause") : t("music.play")} onclick={onTogglePlay}>
        {#if starting}<LoaderCircle size={16} strokeWidth={3} class="animate-spin motion-reduce:animate-none" />{:else if playing}<Pause size={14} fill="currentColor" />{:else}<Play size={14} fill="currentColor" />{/if}
      </button>
      <button type="button" class="part-pointer" disabled={!markable} aria-label={t("music.skipParts.endHere")} title={t("music.skipParts.endHere")} onclick={() => change(() => editor.endAt(positionMs, durationMs))}><Pointer size={16} /></button>
    </div>
    <span class="text-right">{formatPlaybackTime(durationMs)}</span>
  </div>

  {#if parts.length > 0 && !keepsWholeMusicTrack(parts)}
    <ul class="mt-2 flex flex-wrap justify-center gap-1.5">
      {#each parts as part, index (index)}
        {@const startMs = musicPartEdgeMs(part, "start", durationMs)}
        <li class="flex h-7 items-center overflow-hidden rounded-md bg-secondary text-xs tabular-nums text-secondary-foreground pointer-coarse:h-10">
          <button type="button" class="h-full pl-2 pr-1 hover:bg-accent disabled:cursor-default" disabled={!markable} title={t("music.skipParts.goTo", index + 1)} onclick={() => seekTo(startMs)}>{formatMusicSkipTime(startMs)} – {formatMusicSkipTime(musicPartEdgeMs(part, "end", durationMs))}</button>
          <button type="button" class="grid h-full w-7 place-items-center text-muted-foreground hover:bg-accent hover:text-foreground pointer-coarse:w-10" aria-label={t("music.skipParts.remove", index + 1)} title={t("music.skipParts.remove", index + 1)} onclick={() => removePart(index)}><X size={13} /></button>
        </li>
      {/each}
      {#if addMusicPart(savedParts, positionMs, durationMs)}
        <li><button type="button" class="grid size-7 place-items-center rounded-md bg-secondary text-secondary-foreground hover:bg-accent disabled:opacity-40 pointer-coarse:size-10" disabled={!markable} aria-label={t("music.skipParts.add")} title={t("music.skipParts.add")} onclick={addPart}><Plus size={14} /></button></li>
      {/if}
    </ul>
  {/if}

  {#if editor.full}<p class="mt-2 text-center text-xs text-muted-foreground" role="alert">{t("music.skipParts.limit", MUSIC_KEPT_PART_LIMIT)}</p>{/if}
  {#if editor.saveError}<Notice class="mt-2 text-xs" message={editor.saveError} onRetry={() => editor.flush()} />{/if}
</div>

<style>
  .kept-part { position: absolute; top: 50%; height: 1.5rem; min-width: 2px; transform: translateY(-50%); border-radius: 0.25rem; background: color-mix(in srgb, var(--primary) 40%, transparent); pointer-events: none; }
  .part-pointer { display: grid; height: 2rem; width: 2.25rem; place-items: center; border-radius: 0.375rem; background: var(--secondary); color: var(--secondary-foreground); }
  .part-pointer:hover:not(:disabled) { background: var(--accent); }
  .part-pointer:disabled { opacity: 0.4; }
  /* The grip reaches away from its part, so both edges of a short part stay apart. */
  .part-edge { position: absolute; top: 0; height: 100%; width: 0.75rem; cursor: ew-resize; touch-action: none; }
  .part-edge-start { transform: translateX(-100%); }
  .part-edge::after { content: ""; position: absolute; top: 50%; height: 1.5rem; width: 0.25rem; transform: translateY(-50%); border-radius: 9999px; background: var(--primary); }
  .part-edge-start::after { right: 0; }
  .part-edge-end::after { left: 0; }
  @media (pointer: coarse) {
    .part-pointer { height: 2.75rem; width: 3rem; }
    .part-edge { width: 1.5rem; }
  }
</style>
