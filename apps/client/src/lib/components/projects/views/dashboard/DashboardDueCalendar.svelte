<script lang="ts">
  import Diamond from "@lucide/svelte/icons/diamond";
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { DashboardCalendarDay } from "$lib/projects/dashboard";

  let {
    weeks,
    selected,
    describe,
    onSelect,
  }: {
    weeks: DashboardCalendarDay[][];
    selected: string | null;
    /** The day's date and due count, for its tooltip and accessible name. */
    describe: (day: DashboardCalendarDay) => string;
    onSelect: (date: string | null) => void;
  } = $props();

  const localization = getLocalization();

  const peak = $derived(Math.max(1, ...weeks.flat().map((day) => day.open)));
  const weekdays = $derived(
    (weeks[0] ?? []).map((day) =>
      formatDateTime(localization.locale, new Date(`${day.date}T00:00:00Z`), { weekday: "narrow", timeZone: "UTC" }),
    ),
  );

  /** Fill that deepens with the day's load; overdue days take the critical color. */
  function fill(day: DashboardCalendarDay): string {
    if (day.open === 0) return "";
    const share = Math.round(14 + (day.open / peak) * 36);
    const tone = day.past ? "var(--destructive)" : "var(--primary)";
    return `background-color: color-mix(in oklab, ${tone} ${share}%, transparent);`;
  }
</script>

<div class="grid size-full min-h-0 grid-cols-7 grid-rows-[auto] gap-0.5" style:grid-template-rows="auto repeat({weeks.length}, minmax(0, 1fr))">
  {#each weekdays as weekday, index (index)}
    <span class="pb-0.5 text-center text-panel-detail text-muted-foreground" aria-hidden="true">{weekday}</span>
  {/each}
  {#each weeks.flat() as day (day.date)}
    {@const label = describe(day)}
    <button
      type="button"
      class="relative flex min-h-6 min-w-0 flex-col rounded-sm px-1 py-0.5 text-left transition-colors hover:bg-accent
        {day.today ? 'ring-1 ring-foreground/50 ring-inset' : ''}
        {selected === day.date ? 'ring-2 ring-primary ring-inset' : ''}
        {day.past && day.open === 0 ? 'text-muted-foreground/60' : ''}"
      style={fill(day)}
      aria-pressed={selected === day.date}
      aria-label={label}
      data-app-tooltip={label}
      onclick={() => onSelect(selected === day.date ? null : day.date)}
    >
      <span class="text-panel-detail leading-none text-muted-foreground tabular-nums">{Number(day.date.slice(8))}</span>
      {#if day.open > 0}
        <span class="mt-auto self-center text-sm leading-none font-medium tabular-nums">{formatNumber(localization.locale, day.open)}</span>
      {/if}
      {#if day.milestones > 0}
        <Diamond class="absolute top-0.5 right-0.5 size-2.5 fill-current text-foreground/70" aria-hidden="true" />
      {/if}
    </button>
  {/each}
</div>
