<script lang="ts">
  import Repeat from "@lucide/svelte/icons/repeat";
  import Users from "@lucide/svelte/icons/users";
  import { CALENDAR_SCROLLBAR_TRACK_PX, calendarScrollbarThumb } from "$lib/calendar/timeline-scroll";
  import { GUTTER_WIDTH_PER_TIMEZONE } from "$lib/calendar/timezone-utils";
  import type { EventColor } from "$lib/calendar/types";
  import {
    CALENDAR_EVENT_RIGHT_GUTTER_PCT,
    dayNameFormatForWidth,
    formatTimeRange,
    getEventColor,
    getHourInTimezone,
    getLocalTimezone,
    getTimezoneInfo,
  } from "$lib/calendar/utils";
  import { calendarZoomHourHeightForPercent } from "$lib/calendar/zoom-levels";
  import WelcomeDayHeaderLabel from "$lib/components/vault/welcome/WelcomeDayHeaderLabel.svelte";
  import WelcomePhoneCalendarCorner from "$lib/components/vault/welcome/WelcomePhoneCalendarCorner.svelte";
  import WelcomePhoneCalendarToolbar, {
    WELCOME_PHONE_CALENDAR_TOOLBAR_H,
  } from "$lib/components/vault/welcome/WelcomePhoneCalendarToolbar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { filmWorkday } from "$lib/vault/welcome-film";

  /**
   * A still Calendar day for a welcome scene that opens a panel over the Calendar, drawn as the Calendar film draws its
   * day: the day's header, the hour gutter and grid, and a few events of an ordinary workday, with the toolbar and the
   * corner squares of a phone's Calendar on a phone. It fills its parent.
   */
  let { viewStart = 8 * 60 }: {
    /** The minute of the day at the top of the visible grid, as if the grid were scrolled there. */
    viewStart?: number;
  } = $props();

  const { t } = getLocalization();
  const preferences = getPreferences();
  const theme = getTheme();

  /** The zoom the day is drawn at: the Calendar's default. */
  const HOUR_PX = calendarZoomHourHeightForPercent(100);
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const TOOLBAR_H = mobileShell ? WELCOME_PHONE_CALENDAR_TOOLBAR_H : 0;
  const HEADER_H = 40;
  const GUTTER_W = GUTTER_WIDTH_PER_TIMEZONE;
  /** The room each event keeps for the Calendar's Focus rail, and the gap above an event that follows another. */
  const EVENT_LEFT = 10;
  const EVENT_GAP_PX = 2;
  const EVENT_TIME_MIN_PX = 32;

  type DayTitle = "readSources" | "reviewNotes" | "lunch" | "teamMeeting" | "gym";
  type DayIcon = "repeat" | "meeting";
  interface DayEvent {
    start: number;
    end: number;
    color: EventColor;
    title: DayTitle;
    icons: readonly DayIcon[];
  }

  /** The day's events, in the palette slots the Calendar film picks, so the drawing follows the theme's event colors. */
  const DAY_EVENTS: readonly DayEvent[] = [
    { start: 8 * 60 + 30, end: 9 * 60 + 30, color: 18, title: "readSources", icons: [] },
    { start: 11 * 60 + 30, end: 12 * 60 + 30, color: 22, title: "reviewNotes", icons: [] },
    { start: 13 * 60, end: 14 * 60, color: 13, title: "lunch", icons: ["repeat"] },
    { start: 14 * 60, end: 15 * 60, color: 20, title: "teamMeeting", icons: ["repeat", "meeting"] },
    { start: 16 * 60, end: 17 * 60, color: 0, title: "gym", icons: ["repeat"] },
  ];

  const now = new Date();
  const day = filmWorkday(now);
  const timezone = getLocalTimezone();
  const timezoneLabel = getTimezoneInfo(timezone).acronym;

  let width = $state(0);
  let height = $state(0);
  const gridHeight = $derived(Math.max(0, height - TOOLBAR_H - HEADER_H));
  const viewMinutes = $derived((gridHeight / HOUR_PX) * 60);
  const hours = $derived(
    Array.from({ length: Math.ceil(viewMinutes / 60) + 1 }, (_, index) => Math.ceil(viewStart / 60) + index)
      .filter((hour) => hour * 60 > viewStart && hour * 60 < viewStart + viewMinutes),
  );
  const scrollThumb = $derived(
    calendarScrollbarThumb({ scrollTop: (viewStart / 60) * HOUR_PX, scrollHeight: 24 * HOUR_PX, clientHeight: gridHeight }, gridHeight),
  );
  const dayFormat = $derived(dayNameFormatForWidth(width - GUTTER_W));

  function y(minuteOfDay: number): number {
    return ((minuteOfDay - viewStart) / 60) * HOUR_PX;
  }

  function px(minutes: number): number {
    return (minutes / 60) * HOUR_PX;
  }

  function clockLabel(minuteOfDay: number): string {
    return `${String(Math.floor(minuteOfDay / 60)).padStart(2, "0")}:${String(minuteOfDay % 60).padStart(2, "0")}`;
  }

  function hourLabel(hour: number): string {
    const label = getHourInTimezone(now, hour, timezone, preferences.calendarTimeFormat, "short");
    if (preferences.calendarTimeFormat !== "12h") return label;
    return label.replace(/\b(am|pm)\b$/, (period) => period.toUpperCase());
  }

  function title(key: DayTitle): string {
    switch (key) {
      case "readSources": return t("vaultSetup.film.readSources");
      case "reviewNotes": return t("vaultSetup.film.reviewNotes");
      case "lunch": return t("vaultSetup.film.lunch");
      case "teamMeeting": return t("vaultSetup.film.teamMeeting");
      case "gym": return t("vaultSetup.film.gym");
    }
  }
</script>

<div class="absolute inset-0 isolate flex flex-col bg-(--cal-bg)" bind:clientWidth={width} bind:clientHeight={height}>
  {#if mobileShell}
    <WelcomePhoneCalendarToolbar date={day} viewLabel="1d" />
  {/if}
  <div class="flex shrink-0 border-b border-sidebar" style:height={`${HEADER_H}px`}>
    <span class="flex shrink-0 items-center justify-center text-[0.866667rem]" style:width={`${GUTTER_W}px`}>{timezoneLabel}</span>
    <WelcomeDayHeaderLabel date={day} format={dayFormat} />
  </div>

  <div class="relative flex min-h-0 flex-1 overflow-hidden">
    {#if scrollThumb.height > 0}
      <div class="absolute inset-y-0 right-0 z-48" style:width={`${CALENDAR_SCROLLBAR_TRACK_PX}px`}>
        <div
          class="absolute inset-x-0.5 rounded-full"
          style:top={`${scrollThumb.top}px`}
          style:height={`${scrollThumb.height}px`}
          style:background-color="var(--cal-scrollbar-thumb, var(--muted))"
        ></div>
      </div>
    {/if}
    <div class="relative shrink-0" style:width={`${GUTTER_W}px`}>
      {#each hours as hour (hour)}
        <span
          class="absolute -translate-x-1/2 whitespace-nowrap text-[0.733333rem] leading-none antialiased"
          style:top={`calc(${y(hour * 60)}px - 0.45em)`}
          style:left={preferences.calendarTimeFormat === "12h" ? "calc(50% - 0.2px)" : "50%"}
          style:color="var(--cal-time-label)"
        >{hourLabel(hour)}</span>
      {/each}
    </div>

    <div class="relative min-w-0 flex-1" style:border-left="1px solid var(--cal-gridline)">
      <div class="pointer-events-none absolute inset-0 z-1">
        {#each hours as hour (hour)}
          <div class="absolute inset-x-0 h-0 border-b border-(--cal-gridline)" style:top={`${y(hour * 60)}px`}></div>
        {/each}
      </div>

      <div class="absolute inset-y-0 right-0" style:left={`${EVENT_LEFT}px`}>
        {#each DAY_EVENTS as event (event.start)}
          {@const colors = getEventColor(event.color, theme.current)}
          {@const below = DAY_EVENTS.some((other) => other.start === event.end)}
          <div
            class="absolute left-0 z-3 flex overflow-hidden rounded text-[0.8rem] leading-tight"
            style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
            style:top={`${y(event.start)}px`}
            style:height={`${px(event.end - event.start) - (below ? EVENT_GAP_PX : 0)}px`}
            style:background-color={colors.bg}
            style:color={colors.text}
          >
            <div class="relative min-w-0 flex-1 overflow-hidden px-1 py-0.5">
              {#if event.icons.length > 0}
                <div class="absolute right-1 flex items-center gap-0.5" style:top="5px" style:color={`color-mix(in srgb, ${colors.text} 70%, ${colors.bg})`}>
                  {#each event.icons as icon (icon)}
                    {#if icon === "repeat"}<Repeat size={9} class="shrink-0" />{:else}<Users size={9} class="shrink-0" />{/if}
                  {/each}
                </div>
              {/if}
              <div class="truncate font-medium" class:pr-5={event.icons.length > 0}>{title(event.title)}</div>
              {#if px(event.end - event.start) >= EVENT_TIME_MIN_PX}
                <div class="truncate" style:color={`color-mix(in srgb, ${colors.text} 80%, ${colors.bg})`}>
                  {formatTimeRange(clockLabel(event.start), clockLabel(event.end), preferences.calendarTimeFormat, "compact")}
                </div>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    </div>
  </div>

  {#if mobileShell}
    <WelcomePhoneCalendarCorner />
  {/if}
</div>
