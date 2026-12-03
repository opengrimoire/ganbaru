<script lang="ts" module>
  /** One bar of a compact trend, with the text its tooltip reads. */
  export interface DashboardMiniBar {
    key: string;
    value: number;
    label: string;
  }
</script>

<script lang="ts">
  let {
    bars,
    color,
    emphasizeLast = true,
  }: {
    bars: DashboardMiniBar[];
    /** CSS color of the bars. */
    color: string;
    /** Whether the last bar is the current period, drawn in full color while earlier ones recede. */
    emphasizeLast?: boolean;
  } = $props();

  const peak = $derived(Math.max(1, ...bars.map((bar) => bar.value)));

  function barColor(index: number): string {
    if (!emphasizeLast || index === bars.length - 1) return color;
    return `color-mix(in oklab, ${color} 40%, transparent)`;
  }
</script>

<div class="flex h-8 w-20 shrink-0 items-end gap-0.5" role="list">
  {#each bars as bar, index (bar.key)}
    <div class="flex h-full min-w-0 flex-1 items-end" role="listitem" data-app-tooltip={bar.label} aria-label={bar.label}>
      {#if bar.value > 0}
        <span class="block w-full rounded-t-sm" style:background-color={barColor(index)} style:height="max(2px, {(bar.value / peak) * 100}%)"></span>
      {:else}
        <span class="block h-px w-full bg-border"></span>
      {/if}
    </div>
  {/each}
</div>
