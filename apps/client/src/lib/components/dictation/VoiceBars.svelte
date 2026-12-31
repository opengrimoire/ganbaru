<!-- @component Bars that rise with the loudness of the voice. -->
<script lang="ts">
  let { level }: {
    /** Eased loudness, between 0 and 1. */
    level: number;
  } = $props();

  /** How much each bar answers to the voice. */
  const BAR_WEIGHTS = [0.6, 1, 0.8, 0.5] as const;
  const BAR_REST = 0.18;
</script>

<span class="flex h-4 items-center gap-0.5" aria-hidden="true">
  {#each BAR_WEIGHTS as weight, index (index)}
    <span
      class="h-full w-0.5 rounded-full bg-current transition-transform duration-100 ease-linear motion-reduce:transition-none"
      style:transform={`scaleY(${Math.max(BAR_REST, Math.min(1, level * weight))})`}
    ></span>
  {/each}
</span>
