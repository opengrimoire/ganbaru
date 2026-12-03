<script lang="ts" module>
  /** One value of the dimension the breakdown shows. */
  export interface DashboardBreakdownItem {
    key: string;
    label: string;
    open: number;
    completed: number;
    overdue: number;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dashboardTooltipText, getDashboardTooltip, type DashboardTooltipContent } from "./tooltip.svelte";

  let {
    items,
    selectedKey,
    leading,
    describe,
    onToggle,
  }: {
    items: DashboardBreakdownItem[];
    /** The value the dashboard is narrowed to, if any. */
    selectedKey: string | undefined;
    /** Identity mark before the label, such as an avatar. */
    leading?: Snippet<[DashboardBreakdownItem]>;
    /** The row's full figures, for its tooltip and accessible name. */
    describe: (item: DashboardBreakdownItem) => DashboardTooltipContent;
    onToggle: (key: string) => void;
  } = $props();

  const localization = getLocalization();
  const tooltip = getDashboardTooltip();

  /** Bars share one scale so rows compare by length. */
  const peak = $derived(Math.max(1, ...items.map((item) => item.open + item.completed)));

  function share(value: number): string {
    return `${(value / peak) * 100}%`;
  }
</script>

<!-- Rows share one grid so every bar starts after the longest label, which is cut short only past two fifths of the width. -->
<ul class="grid gap-x-3 {leading ? 'grid-cols-[auto_fit-content(40%)_minmax(0,1fr)_auto]' : 'grid-cols-[fit-content(40%)_minmax(0,1fr)_auto]'}">
  {#each items as item (item.key)}
    {@const selected = selectedKey === item.key}
    {@const content = describe(item)}
    <li class="col-span-full grid grid-cols-subgrid">
      <button
        type="button"
        class="menu-item col-span-full grid! grid-cols-subgrid items-center gap-x-3! transition-opacity {selectedKey !== undefined && !selected ? 'opacity-45 hover:opacity-100' : ''} {selected ? 'bg-accent' : ''}"
        aria-pressed={selected}
        aria-label={dashboardTooltipText(content)}
        {@attach tooltip.trigger(() => describe(item))}
        onclick={() => onToggle(item.key)}
      >
        {#if leading}{@render leading(item)}{/if}
        <span class="min-w-0 truncate text-left">{item.label}</span>
        <span class="flex h-2.5 min-w-0 items-stretch gap-0.5" aria-hidden="true">
          {#if item.completed > 0}<span class="shrink-0 rounded-sm bg-(--dashboard-done)" style:width={share(item.completed)}></span>{/if}
          {#if item.open - item.overdue > 0}<span class="shrink-0 rounded-sm bg-muted-foreground/40" style:width={share(item.open - item.overdue)}></span>{/if}
          {#if item.overdue > 0}<span class="shrink-0 rounded-sm bg-destructive" style:width={share(item.overdue)}></span>{/if}
        </span>
        <span class="min-w-6 text-right text-panel-detail tabular-nums text-muted-foreground">{formatNumber(localization.locale, item.open + item.completed)}</span>
      </button>
    </li>
  {/each}
</ul>
