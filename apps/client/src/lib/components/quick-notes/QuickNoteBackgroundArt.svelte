<script lang="ts">
  import type { ColorEntry } from "$lib/calendar/utils";
  import { QUICK_NOTE_BACKGROUND_ART, QUICK_NOTE_BACKGROUND_VIEW } from "$lib/quick-notes/background-art";
  import { quickNoteBackgroundInk } from "$lib/quick-notes/colors";
  import type { QuickNoteBackground } from "$lib/quick-notes/types";

  /**
   * Draws a background design behind note content as flat shapes in one shade of the note color. The scene sits at the
   * bottom right corner, no wider than the note and no taller than it, so the place where text starts stays flat color.
   * The host must be `relative isolate`, so the art paints above the note color and below the content.
   */
  let {
    design,
    colors,
    preview = false,
  }: {
    design: QuickNoteBackground;
    /** The note color and its text color, which the shade of the art follows. */
    colors: ColorEntry;
    /** Fills the host with the most telling part of the scene, for picker tiles. */
    preview?: boolean;
  } = $props();

  const scene = $derived(QUICK_NOTE_BACKGROUND_ART[design]);
  const ink = $derived(quickNoteBackgroundInk(colors));
  const viewBox = $derived(preview
    ? `${scene.focus.x} ${scene.focus.y} ${scene.focus.size} ${scene.focus.size}`
    : `0 0 ${QUICK_NOTE_BACKGROUND_VIEW.width} ${QUICK_NOTE_BACKGROUND_VIEW.height}`);
</script>

<div class="quick-note-art pointer-events-none absolute inset-0 -z-10 overflow-hidden" style:color={ink} aria-hidden="true">
  <svg
    class={preview ? "size-full" : "quick-note-art-scene absolute right-0 bottom-0 overflow-visible"}
    {viewBox}
    preserveAspectRatio={preview ? "xMidYMid slice" : "xMaxYMax meet"}
    focusable="false"
  >
    {#each scene.shapes as shape, index (index)}
      {#if shape.stroke !== undefined}
        <path d={shape.d} fill="none" stroke="currentColor" stroke-width={shape.stroke} stroke-linecap="round" stroke-linejoin="round" opacity={shape.opacity} />
      {:else}
        <path d={shape.d} fill="currentColor" opacity={shape.opacity} />
      {/if}
    {/each}
  </svg>
</div>

<style>
  .quick-note-art {
    container-type: size;
  }

  /* As wide as the note, but never taller than it, and no larger than the size the shapes are drawn for. */
  .quick-note-art-scene {
    width: min(100cqw, 133.33cqh, 28rem);
    aspect-ratio: 4 / 3;
  }
</style>
