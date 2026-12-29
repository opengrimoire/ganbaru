<script lang="ts" module>
  import type { DashboardTooltipContent } from "$lib/components/projects/views/dashboard/tooltip.svelte";

  /** One weekday of the heatmap. */
  export interface StatisticsHeatmapRow {
    key: string;
    label: string;
    /** One cell for each hour of the day. */
    cells: { value: number; tooltip: DashboardTooltipContent }[];
  }
</script>

<script lang="ts">
  import { dashboardTooltipText, getDashboardTooltip } from "$lib/components/projects/views/dashboard/tooltip.svelte";

  /**
   * Counts by weekday and hour as one hue from light to dark, on one scale for the whole grid. Pointing at a cell, or
   * pressing it on a touch screen, reads its count.
   */
  let {
    rows,
    max,
    hourLabels,
    summary,
  }: {
    rows: readonly StatisticsHeatmapRow[];
    /** The largest count in the grid. */
    max: number;
    /** Labels under the hours that get one, by hour. */
    hourLabels: readonly { hour: number; text: string }[];
    /** Names the grid for assistive technology. */
    summary: string;
  } = $props();

  /** The weakest tint of a cell that holds a count, so one block still shows beside an empty hour. */
  const FLOOR = 0.18;

  const tooltip = getDashboardTooltip();
  const hours = $derived(rows[0]?.cells.length ?? 0);

  function tint(value: number): string {
    if (value <= 0 || max <= 0) return "var(--muted)";
    const strength = FLOOR + (1 - FLOOR) * (value / max);
    return `color-mix(in oklab, var(--primary) ${Math.round(strength * 100)}%, var(--muted))`;
  }
</script>

<div class="statistics-heatmap text-panel-detail text-muted-foreground" role="group" aria-label={summary} style:--hours={hours}>
  {#each rows as row (row.key)}
    <span class="pr-2 leading-none">{row.label}</span>
    <div class="statistics-heatmap-row">
      {#each row.cells as cell, hour (hour)}
        <button
          type="button"
          class="statistics-heatmap-cell"
          style:background-color={tint(cell.value)}
          aria-label={dashboardTooltipText(cell.tooltip)}
          data-app-tooltip-disabled="true"
          {@attach tooltip.trigger(() => cell.tooltip)}
        ></button>
      {/each}
    </div>
  {/each}
  <span></span>
  <div class="relative h-4" aria-hidden="true">
    {#each hourLabels as label (label.hour)}
      <span class="absolute top-0.5 leading-none whitespace-nowrap" style:left="{(label.hour / Math.max(hours, 1)) * 100}%">{label.text}</span>
    {/each}
  </div>
</div>

<style>
  .statistics-heatmap {
    display: grid;
    max-width: 34rem;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    row-gap: 2px;
  }

  .statistics-heatmap-row {
    display: grid;
    grid-template-columns: repeat(var(--hours), minmax(0, 1fr));
    gap: 2px;
  }

  .statistics-heatmap-cell {
    height: 0.875rem;
    min-width: 0;
    cursor: default;
    border-radius: 2px;
    outline: none;
  }

  .statistics-heatmap-cell:hover,
  .statistics-heatmap-cell:focus-visible {
    box-shadow: 0 0 0 1px var(--foreground);
  }

  @media (pointer: coarse) {
    .statistics-heatmap-cell {
      height: 1.125rem;
    }
  }
</style>
