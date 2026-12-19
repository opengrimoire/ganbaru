<script lang="ts" module>
  import type { DashboardTooltipContent } from "./tooltip.svelte";

  /** One bar of a compact trend, with what its tooltip reads. */
  export interface DashboardMiniBar {
    key: string;
    value: number;
    tooltip: DashboardTooltipContent;
  }
</script>

<script lang="ts">
  import { dashboardTooltipText, getDashboardTooltip } from "./tooltip.svelte";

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

  const tooltip = getDashboardTooltip();
  const peak = $derived(Math.max(1, ...bars.map((bar) => bar.value)));

  function barColor(index: number): string {
    if (!emphasizeLast || index === bars.length - 1) return color;
    return `color-mix(in oklab, ${color} 40%, transparent)`;
  }
</script>

<div class="flex h-12 min-w-16 flex-1 items-end justify-end gap-1" role="list">
  {#each bars as bar, index (bar.key)}
    <div
      class="flex h-full max-w-6 min-w-0 flex-1 items-end"
      role="listitem"
      aria-label={dashboardTooltipText(bar.tooltip)}
      {@attach tooltip.trigger(() => bar.tooltip)}
    >
      {#if bar.value > 0}
        <span class="block w-full rounded-t-sm" style:background-color={barColor(index)} style:height="max(2px, {(bar.value / peak) * 100}%)"></span>
      {:else}
        <span class="block h-px w-full bg-border"></span>
      {/if}
    </div>
  {/each}
</div>
