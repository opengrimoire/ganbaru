<script lang="ts" module>
  import type { DashboardTooltipContent } from "$lib/components/projects/views/dashboard/tooltip.svelte";

  /** One stacked part of a column. */
  export interface StatisticsColumnSegment {
    key: string;
    /** CSS color of the part. */
    color: string;
    value: number;
  }

  /** One column of a chart: a day, a week, or a weekday. */
  export interface StatisticsColumn {
    key: string;
    /** The parts from the baseline up. */
    segments: StatisticsColumnSegment[];
    /** Whether nothing was recorded for the column, which differs from a recorded zero. */
    missing: boolean;
    tooltip: DashboardTooltipContent;
  }

  /** A label under a column. */
  export interface StatisticsColumnLabel {
    index: number;
    text: string;
  }
</script>

<script lang="ts">
  import { dashboardTooltipText, getDashboardTooltip } from "$lib/components/projects/views/dashboard/tooltip.svelte";

  /**
   * A column chart with one axis. Each column stacks its parts from the baseline, and pointing at a column, or pressing
   * it on a touch screen, reads its figures. The compact form drops the axis and suits a row of small charts, and the
   * filling form grows its plot into the height that its card has left.
   */
  let {
    columns,
    ticks,
    formatTick,
    labels = [],
    reference = null,
    compact = false,
    fill = false,
    summary,
  }: {
    columns: readonly StatisticsColumn[];
    /** Axis values from zero up; the last one is the top of the plot. */
    ticks: readonly number[];
    formatTick: (value: number) => string;
    labels?: readonly StatisticsColumnLabel[];
    /** A value drawn as a dashed line across the plot. */
    reference?: number | null;
    compact?: boolean;
    /** Whether the plot grows past its usual height to fill a taller card. */
    fill?: boolean;
    /** Names the chart for assistive technology. */
    summary: string;
  } = $props();

  const tooltip = getDashboardTooltip();

  const top = $derived(Math.max(ticks[ticks.length - 1] ?? 0, reference ?? 0, 1));
  /** The widest tick label sizes the axis, so the plot does not move when the values change. */
  const widestTick = $derived(ticks.map(formatTick).reduce((widest, label) => (label.length > widest.length ? label : widest), ""));

  function percent(value: number): string {
    return `${Math.min(Math.max(value / top, 0), 1) * 100}%`;
  }

  function columnTotal(column: StatisticsColumn): number {
    return column.segments.reduce((total, segment) => total + segment.value, 0);
  }

  /** Labels at the ends of a dense chart lean inward, so they stay inside the plot. */
  function labelPlacement(index: number): string {
    const center = `${((index + 0.5) / columns.length) * 100}%`;
    if (columns.length > 7 && index === columns.length - 1) return "right: 0;";
    if (columns.length > 7 && index === 0) return "left: 0;";
    return `left: ${center}; translate: -50% 0;`;
  }
</script>

<div class={["statistics-columns", compact && "compact", fill && "fill"]} role="group" aria-label={summary}>
  {#if !compact}
    <div class="statistics-columns-axis text-panel-detail text-muted-foreground tabular-nums" aria-hidden="true">
      <span class="invisible">{widestTick}</span>
      {#each ticks as tick (tick)}
        <span class="absolute right-0 translate-y-1/2 leading-none" style:bottom={percent(tick)}>{formatTick(tick)}</span>
      {/each}
    </div>
  {/if}
  <div class="statistics-columns-plot">
    {#if !compact}
      {#each ticks as tick (tick)}
        <span class="absolute inset-x-0 border-t border-border/70" style:bottom={percent(tick)} aria-hidden="true"></span>
      {/each}
    {:else}
      <span class="absolute inset-x-0 bottom-0 border-t border-border/70" aria-hidden="true"></span>
    {/if}
    <div class="statistics-columns-bars">
      {#each columns as column (column.key)}
        {@const total = columnTotal(column)}
        <button
          type="button"
          class="statistics-column"
          aria-label={dashboardTooltipText(column.tooltip)}
          data-app-tooltip-disabled="true"
          {@attach tooltip.trigger(() => column.tooltip)}
        >
          {#if column.missing}
            <span class="statistics-column-missing" aria-hidden="true"></span>
          {:else if total > 0}
            <span class="statistics-column-stack" style:height="max(2px, {percent(total)})" aria-hidden="true">
              {#each column.segments as segment (segment.key)}
                {#if segment.value > 0}
                  <span style:flex-grow={segment.value} style:background-color={segment.color}></span>
                {/if}
              {/each}
            </span>
          {/if}
        </button>
      {/each}
    </div>
    {#if reference !== null && reference > 0}
      <span class="statistics-columns-reference" style:bottom={percent(reference)} aria-hidden="true"></span>
    {/if}
  </div>
  {#if labels.length > 0}
    <div class="statistics-columns-labels text-panel-detail text-muted-foreground" aria-hidden="true">
      {#each labels as label (label.index)}
        <span class="absolute top-0 whitespace-nowrap" style={labelPlacement(label.index)}>{label.text}</span>
      {/each}
    </div>
  {/if}
</div>

<style>
  .statistics-columns {
    --plot-height: 11rem;
    display: grid;
    min-width: 0;
    grid-template-columns: auto minmax(0, 1fr);
    column-gap: 0.5rem;
    /* Half a line above the top tick keeps its label inside the chart. */
    padding-top: 0.5rem;
  }

  .statistics-columns.compact {
    --plot-height: 2.5rem;
    grid-template-columns: minmax(0, 1fr);
    padding-top: 0;
  }

  .statistics-columns.fill {
    flex: 1 1 auto;
    grid-template-rows: minmax(var(--plot-height), 1fr) auto;
  }

  .statistics-columns.fill > .statistics-columns-axis,
  .statistics-columns.fill > .statistics-columns-plot {
    height: auto;
  }

  .statistics-columns-axis {
    position: relative;
    height: var(--plot-height);
  }

  .statistics-columns-plot {
    position: relative;
    height: var(--plot-height);
    min-width: 0;
  }

  .statistics-columns-bars {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: stretch;
  }

  .statistics-column {
    position: relative;
    display: flex;
    min-width: 0;
    flex: 1 1 0;
    cursor: default;
    align-items: flex-end;
    justify-content: center;
    /* The padding is the gap between columns and still belongs to the column that the pointer reads. */
    padding-inline: min(12%, 0.25rem);
    outline: none;
  }

  .statistics-column:hover,
  .statistics-column:focus-visible {
    background: color-mix(in oklab, var(--foreground) 6%, transparent);
  }

  .statistics-column-stack {
    display: flex;
    width: 100%;
    max-width: 1.75rem;
    min-height: 2px;
    flex-direction: column-reverse;
    /* The gap shows the surface between the parts of a column. */
    gap: 2px;
    overflow: hidden;
    border-radius: 3px 3px 0 0;
  }

  .statistics-column-stack > span {
    min-height: 0;
    flex-basis: 0;
  }

  .compact .statistics-column-stack {
    max-width: 1rem;
    border-radius: 2px 2px 0 0;
  }

  /* Days without a record are hatched, so they do not read as days without usage. */
  .statistics-column-missing {
    position: absolute;
    inset: 0;
    background: repeating-linear-gradient(
      135deg,
      color-mix(in oklab, var(--muted-foreground) 16%, transparent) 0 1px,
      transparent 1px 5px
    );
  }

  .statistics-columns-reference {
    position: absolute;
    inset-inline: 0;
    border-top: 1px dashed color-mix(in oklab, var(--foreground) 55%, transparent);
    pointer-events: none;
  }

  .statistics-columns-labels {
    position: relative;
    height: 1.25rem;
    margin-top: 0.25rem;
    grid-column: -2 / -1;
  }
</style>
