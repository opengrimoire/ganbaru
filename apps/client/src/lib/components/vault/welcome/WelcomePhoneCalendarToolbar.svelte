<script lang="ts" module>
  /** The toolbar's height in pixels, as the phone Calendar's `mobile-chrome-button` row draws it. */
  export const WELCOME_PHONE_CALENDAR_TOOLBAR_H = 48;
</script>

<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Layers from "@lucide/svelte/icons/layers";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { formatMonthYear } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A phone welcome scene's Calendar toolbar, drawn as the phone Calendar draws it: the date navigation and month, then
   * the view selector, Today, and the calendar picker.
   */
  let {
    date,
    viewLabel,
  }: {
    /** The day the Calendar shows, which names the month. */
    date: Date;
    /** The view selector's label for the view on screen. */
    viewLabel: string;
  } = $props();

  const localization = getLocalization();

  const COLUMN_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center";
</script>

<div
  class="flex shrink-0 items-center px-(--mobile-chrome-inset) text-foreground"
  style:height={`${WELCOME_PHONE_CALENDAR_TOOLBAR_H}px`}
>
  <span class={COLUMN_CLASS}><ChevronLeft size={14} /></span>
  <span class="min-w-0 truncate px-1.5 text-identity leading-none font-medium whitespace-nowrap">
    {formatMonthYear(date, localization.locale, "short")}
  </span>
  <span class={COLUMN_CLASS}><ChevronRight size={14} /></span>
  <span class="flex-1"></span>
  <span class={cn(COLUMN_CLASS, "text-xs font-medium")}>
    <span>{viewLabel}</span>
    <ChevronDown size={11} aria-hidden="true" />
  </span>
  <span class={cn(COLUMN_CLASS, "text-muted-foreground/30")}><RotateCcw size={13} /></span>
  <span class={COLUMN_CLASS}><Layers size={13} /></span>
</div>
