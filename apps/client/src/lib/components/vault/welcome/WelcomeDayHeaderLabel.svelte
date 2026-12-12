<script lang="ts">
  import { formatDayName, type DayNameFormat } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * A day's name and number in the header of a welcome scene's Calendar, filling the column's width: at the column's
   * start when the Calendar shows that day alone, and centered among several days, as the day and week views draw it.
   */
  let {
    date,
    format,
    centered = 0,
    color,
  }: {
    date: Date;
    format: DayNameFormat;
    /** How far the label is from the day view's place to the week view's, from 0 to 1. */
    centered?: number;
    color?: string;
  } = $props();

  const localization = getLocalization();

  /** The day view's space before the label, as its `px-4` sets it. */
  const DAY_VIEW_INSET_PX = 16;
</script>

<div
  class="flex min-w-0 flex-1 items-center overflow-hidden whitespace-nowrap"
  style:padding-left={`${DAY_VIEW_INSET_PX * (1 - centered)}px`}
>
  <span style:flex={`${centered} 1 0`}></span>
  <span class="shrink-0 text-[0.866667rem]" style:color={color}>
    {#if format !== "none"}{formatDayName(date, format, localization.locale)}&nbsp;{/if}{date.getDate()}
  </span>
  <span class="flex-1"></span>
</div>
