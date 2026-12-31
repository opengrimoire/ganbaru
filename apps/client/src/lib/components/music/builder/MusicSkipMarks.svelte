<!--
  @component
  Draws the skipped parts of a track over a seek bar that spans the closest positioned ancestor.
-->
<script lang="ts">
  import type { MusicSkipRange } from "$lib/music/library/contracts";
  import { musicPartEdgeMs } from "$lib/music/builder/skip-parts";

  let { parts, durationMs, height }: { parts: readonly MusicSkipRange[]; durationMs: number; height: string } = $props();
</script>

{#if durationMs > 0}
  {#each parts as part, index (index)}
    {@const startMs = musicPartEdgeMs(part, "start", durationMs)}
    <span
      class="skip-mark"
      data-skip-mark
      style:left={`${startMs / durationMs * 100}%`}
      style:width={`max(2px, ${(musicPartEdgeMs(part, "end", durationMs) - startMs) / durationMs * 100}%)`}
      style:height
    ></span>
  {/each}
{/if}

<style>
  .skip-mark {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    border-radius: 0.125rem;
    pointer-events: none;
    background:
      repeating-linear-gradient(135deg, color-mix(in srgb, var(--foreground) 45%, transparent) 0 2px, transparent 2px 5px),
      color-mix(in srgb, var(--background) 70%, transparent);
  }
</style>
