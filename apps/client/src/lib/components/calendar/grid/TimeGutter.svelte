<script lang="ts">
  import { getHourInTimezone } from "$lib/calendar/utils";
  import { getPreferences } from "$lib/stores/preferences.svelte";

  let {
    timezones = [] as string[],
    anchorDate = new Date(),
    timezoneCount = 1,
  }: {
    timezones?: string[];
    anchorDate?: Date;
    timezoneCount?: number;
  } = $props();

  const preferences = getPreferences();
  const hours = Array.from({ length: 24 }, (_, i) => i);

  function formatTickLabel(hour: number, tz: string): string {
    const label = getHourInTimezone(
      anchorDate,
      hour,
      tz,
      preferences.calendarTimeFormat,
      "short",
    );
    if (preferences.calendarTimeFormat !== "12h") return label;
    return label.replace(/\b(am|pm)\b$/, (period) => period.toUpperCase());
  }
</script>

<!-- Stays above the day columns, which slide beneath it during a phone swipe. -->
<div
  class="relative z-1 grid select-none"
  style="grid-column: span {timezoneCount}; grid-template-columns: subgrid; background-color: var(--cal-bg);"
>
  <!-- Edge between the gutter and the day columns that stays put while they slide; hidden at rest, where the first column paints it. -->
  <div data-gutter-edge class="pointer-events-none absolute inset-y-0 -right-px hidden w-px" style="background-color: var(--cal-gridline);"></div>
  {#each timezones as tz, timezoneIndex}
    <div
      class="min-w-0"
      style={timezoneIndex > 0 ? "border-left: 1px solid var(--cal-gridline);" : ""}
    >
      {#each hours as hour}
        <div
          class="relative flex items-start justify-center"
          style="height: calc(var(--hour-h) * 1px);"
        >
          {#if hour > 0}
            <span
              class="absolute top-[-0.45em] -translate-x-1/2 whitespace-nowrap text-[0.733333rem] leading-none antialiased"
              style="left: {preferences.calendarTimeFormat === '12h' ? 'calc(50% - 0.2px)' : '50%'}; color: var(--cal-time-label);"
            >
              {formatTickLabel(hour, tz)}
            </span>
          {/if}
        </div>
      {/each}
    </div>
  {/each}
</div>
