<script lang="ts" module>
  /** The toolbar's height in pixels, as the phone Calendar's `mobile-chrome-button` row draws it. */
  export const WELCOME_PHONE_CALENDAR_TOOLBAR_H = 48;
</script>

<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Settings from "@lucide/svelte/icons/settings";
  import CalendarDaysIcon from "$lib/components/ui/CalendarDaysIcon.svelte";
  import { formatMonthYear } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A phone welcome scene's Calendar toolbar, drawn as the phone Calendar draws it: the date navigation and month, then
   * Today, the view selector, and the Calendar options.
   */
  let {
    date,
    viewDays,
    optionsOpen = false,
    optionsCursor,
    spaceCursor,
  }: {
    /** The day the Calendar shows, which names the month. */
    date: Date;
    /** How many days the view on screen shows, printed in the view selector icon. */
    viewDays: number;
    /** Whether the Calendar options are open, which highlights their button. */
    optionsOpen?: boolean;
    /** The names the scene's touch finds the options button and the toolbar's empty space by. */
    optionsCursor?: string;
    spaceCursor?: string;
  } = $props();

  const localization = getLocalization();

  const ICON_SIZE = 20;
  const ICON_STROKE = 1.5;
  const COLUMN_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center";
</script>

<div
  class="flex shrink-0 items-center px-(--mobile-chrome-inset) text-foreground"
  style:height={`${WELCOME_PHONE_CALENDAR_TOOLBAR_H}px`}
>
  <span class={COLUMN_CLASS}><ChevronLeft size={ICON_SIZE} strokeWidth={ICON_STROKE} /></span>
  <span class="min-w-0 truncate px-1.5 leading-none font-semibold whitespace-nowrap">
    {formatMonthYear(date, localization.locale)}
  </span>
  <span class={COLUMN_CLASS}><ChevronRight size={ICON_SIZE} strokeWidth={ICON_STROKE} /></span>
  <span data-cursor={spaceCursor} class="h-full flex-1"></span>
  <span class={cn(COLUMN_CLASS, "text-muted-foreground/30")}><RotateCcw size={ICON_SIZE} strokeWidth={ICON_STROKE} /></span>
  <span class={COLUMN_CLASS}><CalendarDaysIcon days={viewDays} strokeWidth={ICON_STROKE} /></span>
  <span data-cursor={optionsCursor} class={cn(COLUMN_CLASS, "relative", optionsOpen && "bg-accent")}>
    <Settings size={ICON_SIZE} strokeWidth={ICON_STROKE} />
  </span>
</div>
