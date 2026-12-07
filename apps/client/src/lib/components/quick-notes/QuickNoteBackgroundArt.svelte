<script lang="ts">
  import type { ColorEntry } from "$lib/calendar/utils";
  import { blendHex } from "$lib/color/math";
  import { QUICK_NOTE_BACKGROUND_ART, QUICK_NOTE_BACKGROUND_VIEW } from "$lib/quick-notes/background-art";
  import { quickNoteBackgroundInk } from "$lib/quick-notes/colors";
  import type { QuickNoteBackground } from "$lib/quick-notes/types";

  /**
   * Draws a background design behind note content as flat shapes in tones between the note color and one shade of it.
   * The scene sits at the bottom right corner, no wider than the note and at most half its height unless the note is
   * short, so the place where text starts stays flat color.
   * The host must be `relative isolate` and painted in the solid note color, so the art paints above the note color
   * and below the content, and its lightest tones meet the color around them.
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
  /** Opaque paint of every shape: the note color with the share of ink the shape asks for. */
  const paints = $derived(scene.shapes.map((shape) => blendHex(ink, colors.bg, shape.tone)));
  const viewBox = $derived(preview
    ? `${scene.focus.x} ${scene.focus.y} ${scene.focus.size} ${scene.focus.size}`
    : `0 0 ${QUICK_NOTE_BACKGROUND_VIEW.width} ${QUICK_NOTE_BACKGROUND_VIEW.height}`);
</script>

<div class="quick-note-art pointer-events-none absolute inset-0 -z-10 overflow-hidden" aria-hidden="true">
  <svg
    class={preview ? "size-full" : "quick-note-art-scene absolute right-0 bottom-0 overflow-visible"}
    {viewBox}
    preserveAspectRatio={preview ? "xMidYMid slice" : "xMaxYMax meet"}
    focusable="false"
  >
    {#each scene.shapes as shape, index (index)}
      {#if shape.stroke !== undefined}
        <path d={shape.d} fill="none" stroke={paints[index]} stroke-width={shape.stroke} stroke-linecap="round" stroke-linejoin="round" />
      {:else}
        <path d={shape.d} fill={paints[index]} />
      {/if}
    {/each}
  </svg>
</div>

<style>
  .quick-note-art {
    container-type: size;
  }

  /*
   * As wide as the note and no larger than the size the shapes are drawn for. The scene takes at most half the height
   * of the note, which keeps a phone editor above an open keyboard mostly flat, and up to the whole height of a note
   * too short for half of it to show a scene. The scene is 4:3, so its width is 4/3 of each height limit.
   */
  .quick-note-art-scene {
    width: min(100cqw, 28rem, max(66.67cqh, min(133.33cqh, 12rem)));
    aspect-ratio: 4 / 3;
  }
</style>
