<script lang="ts">
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { DashboardFlowWeek } from "$lib/projects/dashboard";

  let { weeks }: { weeks: DashboardFlowWeek[] } = $props();

  const localization = getLocalization();
  const { t } = localization;

  const DAY_FORMAT: Intl.DateTimeFormatOptions = { month: "short", day: "numeric", timeZone: "UTC" };

  const peak = $derived(Math.max(1, ...weeks.flatMap((week) => [week.created, week.completed])));
  const firstWeekLabel = $derived(weeks[0] ? formatDateTime(localization.locale, utcDate(weeks[0].start), DAY_FORMAT) : "");

  function utcDate(date: string): Date {
    return new Date(`${date}T00:00:00Z`);
  }

  function weekLabel(week: DashboardFlowWeek): string {
    const range = new Intl.DateTimeFormat(localization.locale, DAY_FORMAT).formatRange(utcDate(week.start), utcDate(week.end));
    return t(
      "projects.dashboard.flowWeek",
      range,
      formatNumber(localization.locale, week.created),
      formatNumber(localization.locale, week.completed),
    );
  }

  /** Bar height as a share of the busiest week, kept visible for any nonzero count. */
  function barHeight(value: number): string {
    return value === 0 ? "0" : `max(2px, ${(value / peak) * 100}%)`;
  }
</script>

<div class="flex h-full min-h-0 flex-col gap-1">
  <ul class="flex min-h-0 flex-1 items-end gap-1.5">
    {#each weeks as week (week.end)}
      {@const label = weekLabel(week)}
      <li class="flex h-full min-w-0 flex-1 items-end justify-center gap-px" title={label} aria-label={label}>
        <span class="w-full max-w-3 rounded-t-sm bg-muted-foreground/30" style:height={barHeight(week.created)}></span>
        <span class="w-full max-w-3 rounded-t-sm bg-primary" style:height={barHeight(week.completed)}></span>
      </li>
    {/each}
  </ul>
  <div class="flex justify-between gap-2 border-t border-border pt-1 text-panel-detail text-muted-foreground">
    <span class="truncate">{firstWeekLabel}</span>
    <span class="truncate">{t("projects.dashboard.thisWeek")}</span>
  </div>
</div>
