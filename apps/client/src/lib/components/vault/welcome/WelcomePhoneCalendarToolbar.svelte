<script lang="ts" module>
  /** The toolbar's height in pixels, as the phone Calendar's `mobile-chrome-button` row draws it. */
  export const WELCOME_PHONE_CALENDAR_TOOLBAR_H = 48;
  /** The Pomodoro ring's size and classes, as the phone Calendar toolbar draws it, for a scene's running ring. */
  export const WELCOME_PHONE_RING_SIZE = 19;
  export const WELCOME_PHONE_RING_TRACK_CLASS = "stroke-muted-foreground/35";
  export const WELCOME_PHONE_RING_PROGRESS_CLASS = "text-foreground/76 stroke-foreground/76";
  /** A chrome column and the toolbar's inline inset in pixels, as `--mobile-chrome-column` and `--mobile-chrome-inset` size them. */
  const COLUMN_PX = 44;
  const INSET_PX = 4;
  /** The columns after the ring: the view selector, Today, and the calendar picker. */
  const COLUMNS_AFTER_RING = 3;

  /** Where the ring's column sits along a canvas of `canvasWidth`: its left edge and width. */
  export function welcomePhoneCalendarRingBox(canvasWidth: number): { left: number; width: number } {
    return { left: canvasWidth - INSET_PX - (COLUMNS_AFTER_RING + 1) * COLUMN_PX, width: COLUMN_PX };
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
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
   * the Pomodoro ring just before the view selector, Today, and the calendar picker.
   */
  let {
    date,
    viewLabel,
    ring,
    ringOpen = false,
    ringCursor,
  }: {
    /** The day the Calendar shows, which names the month. */
    date: Date;
    /** The view selector's label for the view on screen. */
    viewLabel: string;
    /** The Focus ring, drawn at the toolbar's ring size. */
    ring: Snippet;
    /** Whether the Pomodoro menu is open below the ring. */
    ringOpen?: boolean;
    /** The touch name of the ring, when the scene taps it. */
    ringCursor?: string;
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
  <span data-cursor={ringCursor} class={cn(COLUMN_CLASS, ringOpen && "bg-accent")}>{@render ring()}</span>
  <span class={cn(COLUMN_CLASS, "text-xs font-medium")}>
    <span>{viewLabel}</span>
    <ChevronDown size={11} aria-hidden="true" />
  </span>
  <span class={cn(COLUMN_CLASS, "text-muted-foreground/30")}><RotateCcw size={13} /></span>
  <span class={COLUMN_CLASS}><Layers size={13} /></span>
</div>
