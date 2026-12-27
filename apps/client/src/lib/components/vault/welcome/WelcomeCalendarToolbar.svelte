<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Settings from "@lucide/svelte/icons/settings";
  import { formatMonthYear } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * A desktop welcome scene's Calendar toolbar on the day view, drawn as the Calendar draws it: the date navigation and
   * month, then the zoom, the views, Today, and the Calendar options.
   */
  let {
    date,
    height,
    optionsOpen = false,
    optionsHovered = false,
    optionsCursor,
    spaceCursor,
  }: {
    /** The day the Calendar shows, which names the month. */
    date: Date;
    height: number;
    /** Whether the Calendar options are open, which highlights their button. */
    optionsOpen?: boolean;
    /** Whether the scene's pointer rests on the options button. */
    optionsHovered?: boolean;
    /** The names the scene's pointer finds the options button and the toolbar's empty space by. */
    optionsCursor?: string;
    spaceCursor?: string;
  } = $props();

  const localization = getLocalization();
  const VIEW_DAYS = [1, 5, 7, 31] as const;
  const SHOWN_DAYS = 1;
  const CHEVRON_SIZE = 14;
  const ICON_SIZE = 14;
  const ICON_STROKE_WIDTH = 1.75;
  const BUTTON_CLASS = "flex h-7 w-7 shrink-0 items-center justify-center rounded-md";
</script>

<div class="flex shrink-0 items-center gap-1 bg-(--cal-bg) px-3 text-foreground" style:height={`${height}px`}>
  <div class="flex shrink-0 items-center">
    <span class="flex h-7 w-6 shrink-0 items-center justify-center rounded-md"><ChevronLeft size={CHEVRON_SIZE} /></span>
    <span class="flex h-7 items-center px-1.5 text-identity leading-none font-medium whitespace-nowrap">
      {formatMonthYear(date, localization.locale)}
    </span>
    <span class="flex h-7 w-6 shrink-0 items-center justify-center rounded-md"><ChevronRight size={CHEVRON_SIZE} /></span>
  </div>
  <span data-cursor={spaceCursor} class="h-full min-w-0 flex-1"></span>
  <!-- A window too narrow for every control gives up these first, so the options stay in reach. -->
  <div class="flex min-w-0 items-center justify-end gap-0.5 overflow-hidden">
    <span class={BUTTON_CLASS}><Minus size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    <span class={BUTTON_CLASS}><Plus size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
    {#each VIEW_DAYS as days (days)}
      <span class={cn("flex h-6 shrink-0 items-center rounded-md px-2 text-xs font-medium", days === SHOWN_DAYS ? "text-foreground" : "text-muted-foreground")}>{days}d</span>
    {/each}
  </div>
  <span class={cn(BUTTON_CLASS, "ml-1 text-muted-foreground/30")}><RotateCcw size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} /></span>
  <span data-cursor={optionsCursor} class={cn(BUTTON_CLASS, "relative ml-1", (optionsOpen || optionsHovered) && "bg-accent")}>
    <Settings size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
  </span>
</div>
