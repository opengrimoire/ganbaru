<script lang="ts" module>
  import type { DashboardTooltipContent } from "$lib/components/projects/views/dashboard/tooltip.svelte";
  import type { DistractionsUsageSourceType } from "$lib/distractions";

  /** One row of a ranked list. */
  export interface StatisticsRankedRow {
    key: string;
    label: string;
    /** CSS color of the row. */
    color: string;
    value: number;
    valueLabel: string;
    /** The kinds of place that the row adds up, shown as icons after the color. */
    places: readonly DistractionsUsageSourceType[];
    tooltip: DashboardTooltipContent;
  }
</script>

<script lang="ts">
  import Globe from "@lucide/svelte/icons/globe";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import { dashboardTooltipText, getDashboardTooltip } from "$lib/components/projects/views/dashboard/tooltip.svelte";

  /**
   * Rows from the largest value down, each with a bar on one shared scale. Pointing at a row, or pressing it on a touch
   * screen, reads what it adds up.
   */
  let { rows }: { rows: readonly StatisticsRankedRow[] } = $props();

  const PLACE_ICONS = { website: Globe, "mobile-app": Smartphone, "desktop-app": Monitor } as const;

  const tooltip = getDashboardTooltip();
  const peak = $derived(Math.max(1, ...rows.map((row) => row.value)));
</script>

<ul class="statistics-ranked">
  {#each rows as row (row.key)}
    <li class="contents">
      <button
        type="button"
        class="statistics-ranked-row"
        aria-label={dashboardTooltipText(row.tooltip)}
        data-app-tooltip-disabled="true"
        {@attach tooltip.trigger(() => row.tooltip)}
      >
        <span class="flex min-w-0 items-center gap-1.5">
          <span class="size-2 shrink-0 rounded-full" style:background-color={row.color} aria-hidden="true"></span>
          {#each row.places as place (place)}
            {@const Icon = PLACE_ICONS[place]}
            <span class="flex shrink-0 text-muted-foreground" aria-hidden="true"><Icon size={12} strokeWidth={2} /></span>
          {/each}
          <span class="min-w-0 truncate text-foreground">{row.label}</span>
        </span>
        <span class="flex h-1.5 min-w-0 overflow-hidden rounded-full bg-muted" aria-hidden="true">
          <span class="h-full rounded-full" style:width="{(row.value / peak) * 100}%" style:background-color={row.color}></span>
        </span>
        <span class="text-right text-muted-foreground tabular-nums">{row.valueLabel}</span>
      </button>
    </li>
  {/each}
</ul>

<style>
  .statistics-ranked {
    display: grid;
    grid-template-columns: minmax(0, max-content) minmax(2.5rem, 1fr) auto;
    column-gap: 0.75rem;
    row-gap: 0.125rem;
    font-size: var(--text-panel-detail);
  }

  .statistics-ranked-row {
    display: grid;
    min-height: 1.625rem;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    cursor: default;
    align-items: center;
    border-radius: var(--radius-floating-item);
    padding-inline: 0.375rem;
    margin-inline: -0.375rem;
    text-align: left;
    outline: none;
  }

  .statistics-ranked-row:hover,
  .statistics-ranked-row:focus-visible {
    background: color-mix(in oklab, var(--foreground) 6%, transparent);
  }

  /* The name never takes more than about half of a row, so the bars keep one scale that the eye can compare. */
  .statistics-ranked-row > :first-child {
    max-width: min(14rem, 45cqi);
  }

  @media (pointer: coarse) {
    .statistics-ranked-row {
      min-height: 2.25rem;
    }
  }
</style>
