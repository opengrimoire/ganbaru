<script lang="ts">
  import { cn } from "$lib/utils";
  import {
    QUICK_NOTES_DRAWING_HEIGHT,
    QUICK_NOTES_DRAWING_WIDTH,
    QUICK_NOTES_PEN_TARGET,
    quickNotesDrawingInk,
  } from "$lib/vault/welcome-quick-notes-scene";

  /**
   * The welcome scene's sketch on its white page, as a drawing is saved into a note: as much of it as `progress` has
   * drawn, and with `pen`, the pen's tip, named for the pointer or finger to follow, on the stroke under way or between
   * strokes while lifted.
   */
  let { progress = 1, pen = false, class: className }: { progress?: number; pen?: boolean; class?: string } = $props();

  /** The drawing editor's default pen color, and a size in the page's units among its thicker pens, so the sketch reads on a small card. */
  const INK = "#202124";
  const INK_WIDTH = 1.6;

  const ink = $derived(quickNotesDrawingInk(progress));
  const lines = $derived(ink.strokes.filter((stroke) => stroke.length > 1).map((stroke) => stroke.map(([x, y]) => `${x},${y}`).join(" ")));
</script>

<div class={cn("relative overflow-hidden bg-white", className)} style:aspect-ratio={`${QUICK_NOTES_DRAWING_WIDTH} / ${QUICK_NOTES_DRAWING_HEIGHT}`}>
  <svg class="absolute inset-0 size-full" viewBox={`0 0 ${QUICK_NOTES_DRAWING_WIDTH} ${QUICK_NOTES_DRAWING_HEIGHT}`} aria-hidden="true">
    {#each lines as points, index (index)}
      <polyline {points} fill="none" stroke={INK} stroke-width={INK_WIDTH} stroke-linecap="round" stroke-linejoin="round" />
    {/each}
  </svg>
  {#if pen}
    <span
      data-cursor={QUICK_NOTES_PEN_TARGET}
      class="absolute size-px"
      style:left={`${(ink.tip[0] / QUICK_NOTES_DRAWING_WIDTH) * 100}%`}
      style:top={`${(ink.tip[1] / QUICK_NOTES_DRAWING_HEIGHT) * 100}%`}
    ></span>
  {/if}
</div>
