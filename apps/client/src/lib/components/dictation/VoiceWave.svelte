<!-- @component The voice as a wave of bars. The newest sound rises in the middle and travels to both sides. -->
<script lang="ts">
  import type { VoiceWave } from "$lib/dictation/voice-level";

  let { wave }: { wave: VoiceWave } = $props();

  /** The height of a bar in silence, about a dot. */
  const BAR_REST = 0.16;
  /** How much lower each bar is than its neighbor nearer to the middle. */
  const SIDE_FALL = 0.13;

  const side = $derived(wave.map((height, distance) => Math.max(BAR_REST, height * (1 - distance * SIDE_FALL))));
  const bars = $derived([...side.slice(1).reverse(), ...side]);
</script>

<span class="flex h-4 items-center gap-0.5 pointer-coarse:h-5" aria-hidden="true">
  {#each bars as height, index (index)}
    <span
      class="h-full w-0.5 rounded-full bg-current transition-transform duration-100 ease-linear motion-reduce:transition-none"
      style:transform={`scaleY(${height})`}
    ></span>
  {/each}
</span>
