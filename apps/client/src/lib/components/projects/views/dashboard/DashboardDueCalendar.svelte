<script lang="ts">
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { DashboardCalendarDay } from "$lib/projects/dashboard";
  import { dashboardTooltipText, getDashboardTooltip, type DashboardTooltipContent } from "./tooltip.svelte";

  let {
    weeks,
    selected,
    describe,
    onSelect,
  }: {
    weeks: DashboardCalendarDay[][];
    selected: string | null;
    /** The day's date and what falls due on it, for its tooltip and accessible name. */
    describe: (day: DashboardCalendarDay) => DashboardTooltipContent;
    onSelect: (date: string | null) => void;
  } = $props();

  /** Most dots a day shows before its count replaces them. */
  const MAX_DOTS = 3;

  const localization = getLocalization();
  const tooltip = getDashboardTooltip();

  const weekdays = $derived(
    (weeks[0] ?? []).map((day) =>
      formatDateTime(localization.locale, new Date(`${day.date}T00:00:00Z`), { weekday: "narrow", timeZone: "UTC" }),
    ),
  );

  function dayNumber(day: DashboardCalendarDay): string {
    return formatNumber(localization.locale, Number(day.date.slice(8)));
  }

  /** Text color of a day: past days recede like in the date picker, and today reads on the primary fill. */
  function dayTone(day: DashboardCalendarDay): string {
    if (day.today) return "bg-primary font-bold text-primary-foreground";
    if (selected === day.date) return "bg-accent font-semibold text-foreground";
    if (day.past) return "text-muted-foreground/70 hover:bg-accent";
    return "text-foreground hover:bg-accent";
  }
</script>

<div class="grid size-full min-h-0 grid-cols-7 content-start" style:grid-template-rows="auto repeat({weeks.length}, minmax(2rem, 2.5rem))">
  {#each weekdays as weekday, index (index)}
    <span class="pb-0.5 text-center text-panel-detail text-muted-foreground" aria-hidden="true">{weekday}</span>
  {/each}
  {#each weeks.flat() as day (day.date)}
    {@const content = describe(day)}
    <button
      type="button"
      class="group flex min-w-0 flex-col items-center justify-center gap-px rounded-md outline-none focus-visible:bg-accent"
      aria-pressed={selected === day.date}
      aria-label={dashboardTooltipText(content)}
      {@attach tooltip.trigger(() => (day.open > 0 || day.milestones > 0 ? describe(day) : null))}
      onclick={() => onSelect(selected === day.date ? null : day.date)}
    >
      <span class="flex size-6 items-center justify-center rounded-md text-panel-detail tabular-nums transition-colors {dayTone(day)}">
        {dayNumber(day)}
      </span>
      <span class="flex h-1.5 items-center gap-0.5 leading-none" aria-hidden="true">
        {#if day.milestones > 0}
          <span class="size-1.5 rotate-45 rounded-xs {day.past ? 'bg-destructive' : 'bg-foreground'}"></span>
        {/if}
        {#if day.open > MAX_DOTS}
          <span class="text-[0.625rem] leading-none font-semibold tabular-nums {day.past ? 'text-destructive' : 'text-foreground'}">
            {formatNumber(localization.locale, day.open)}
          </span>
        {:else}
          {#each { length: Math.max(day.open - day.milestones, 0) } as _, index (index)}
            <span class="size-1 rounded-full {day.past ? 'bg-destructive' : 'bg-muted-foreground'}"></span>
          {/each}
        {/if}
      </span>
    </button>
  {/each}
</div>
