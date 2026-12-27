<script lang="ts">
  import type { CalendarEvent, PersistedSegment, PositionedEvent } from "$lib/calendar/types";
  import type { DayNameFormat, TimezoneAbbrMode } from "$lib/calendar/utils";
  import type { OtherDeviceRunLookup } from "$lib/pomodoro/segments";
  import {
    formatDatePart,
    formatDayName,
    GUTTER_WIDTH_PER_TIMEZONE,
    visibleMinuteRangeForScroll,
  } from "$lib/calendar/utils";
  import { createTimelineWheelScroll } from "$lib/calendar/timeline-scroll";
  import { drawnNowMinute, startNowLineClock } from "$lib/calendar/now-line-clock";
  import TimeGutter from "./TimeGutter.svelte";
  import { calendarZoomKeyAction } from "./zoom-keys";
  import DayColumn from "./DayColumn.svelte";
  import HourGridlines from "./HourGridlines.svelte";
  import TimezoneSelector from "./TimezoneSelector.svelte";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import AllDayEventChip from "./AllDayEventChip.svelte";
  import { createTimedEventDragController, type EventCreateOrigin } from "./timed-event-drag-controller.svelte";
  import { eventMatchesActiveOccurrence } from "$lib/components/calendar/occurrence-protection";
  import { hasCalendarEventStarted } from "$lib/components/calendar/event-edit-permissions";
  import type { PanelAnchor } from "$lib/components/calendar/edit-session.svelte";
  import { useCalendarZoom } from "$lib/stores/calendar-zoom.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { onMount, tick, untrack } from "svelte";
  import { getWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import type { Theme } from "$lib/themes";
  import type { Attachment } from "svelte/attachments";

  let {
    anchorDate,
    events,
    positionedTimedEventsByDay,
    allDayEventsByDay,
    theme,
    timezones = [] as string[],
    timezoneAbbreviationMode = "acronym" as TimezoneAbbrMode,
    onEventClick,
    onEventPrefetch,
    onEventUpdate,
    onEventCreate,
    editingId,
    gridMovesEdit = false,
    previewedIds,
    persistedSegmentsByEvent = new Map<string, PersistedSegment[]>(),
    otherDeviceRun,
    initialScrollMinute = -1,
    onScrollChange,
    onAddTimezone,
    onRemoveTimezone,
    onReorderTimezone,
    onTimezoneAbbreviationModeChange,
    onWheelNavigate,
    onDayHeaderClick,
    allowPointerEditing = true,
    mobileLayout = false,
    peek = false,
    swipeSlide,
    onMobileTouchEditStart,
    onMobileTouchEditEnd,
  }: {
    anchorDate: Date;
    events: CalendarEvent[];
    positionedTimedEventsByDay: Map<string, PositionedEvent[]>;
    allDayEventsByDay: Map<string, CalendarEvent[]>;
    theme: Theme;
    timezones?: string[];
    timezoneAbbreviationMode?: TimezoneAbbrMode;
    onEventClick: (event: CalendarEvent, rect?: DOMRect) => void;
    onEventPrefetch?: (event: CalendarEvent) => void;
    onEventUpdate: (event: CalendarEvent) => void;
    onEventCreate: (start: string, end: string, allDay?: boolean, anchor?: PanelAnchor, origin?: EventCreateOrigin) => void;
    editingId?: string;
    /** Whether a touch on the grid moves the open draft or event instead of being ignored while the panel is open. */
    gridMovesEdit?: boolean;
    previewedIds?: Set<string>;
    persistedSegmentsByEvent?: ReadonlyMap<string, PersistedSegment[]>;
    /** Finds the run open on another device, drawn while this device has none. */
    otherDeviceRun?: OtherDeviceRunLookup;
    initialScrollMinute?: number;
    onScrollChange?: (minute: number) => void;
    onAddTimezone?: (tz: string) => void;
    onRemoveTimezone?: (index: number) => void;
    onReorderTimezone?: (from: number, to: number) => void;
    onTimezoneAbbreviationModeChange?: (mode: TimezoneAbbrMode) => void;
    onWheelNavigate?: (direction: "back" | "forward") => void;
    onDayHeaderClick?: () => void;
    allowPointerEditing?: boolean;
    mobileLayout?: boolean;
    /** Renders a read-only neighbor period beside the live view during a mobile swipe. */
    peek?: boolean;
    /** Lets a mobile swipe move the day columns while the time gutter stays in place. */
    swipeSlide?: Attachment<HTMLElement>;
    onMobileTouchEditStart?: () => void;
    onMobileTouchEditEnd?: () => void;
  } = $props();

  /** Stable empty fallback so the day column keeps a consistent prop reference. */
  const EMPTY_DAY: CalendarEvent[] = [];
  const EMPTY_POSITIONED: PositionedEvent[] = [];

  let scrollContainer: HTMLDivElement | undefined = $state();
  let wheelCooldown = false;
  let ready = $state(false);
  let stickyHeaderHeight = $state(0);
  let visibleStartMinute = $state(0);
  let visibleEndMinute = $state(1440);
  const calendarZoom = useCalendarZoom();
  const timelineWheelScroll = createTimelineWheelScroll(() => scrollContainer);
  const localization = getLocalization();
  const { t } = localization;
  const locale = $derived(localization.locale);

  function renderedHourHeight(): number {
    const raw = scrollContainer?.style.getPropertyValue("--hour-h") ?? "";
    const parsed = raw ? Number.parseFloat(raw) : Number.NaN;
    return Number.isFinite(parsed) && parsed > 0 ? parsed : calendarZoom.hourHeight;
  }

  function updateVisibleMinuteRange() {
    if (!scrollContainer || !paneShown()) return;
    const range = visibleMinuteRangeForScroll({
      scrollTop: scrollContainer.scrollTop,
      viewportHeight: scrollContainer.clientHeight,
      stickyTop: allDayOverlayHeight,
      hourHeight: renderedHourHeight(),
    });
    visibleStartMinute = range.startMinute;
    visibleEndMinute = range.endMinute;
  }

  function scrollTopForMinute(minute: number, hourHeight: number): number {
    if (minute <= 0) return 0;
    return allDayOverlayHeight + (minute / 60) * hourHeight;
  }

  function scrollMinuteFromTop(scrollTop: number, hourHeight: number): number {
    return (Math.max(0, scrollTop - allDayOverlayHeight) / hourHeight) * 60;
  }

  function scrollTimelineByWheel(e: WheelEvent) {
    if (!scrollContainer) return;
    e.preventDefault();
    e.stopPropagation();
    timelineWheelScroll(e);
  }

  function handleHeaderWheel(e: WheelEvent) {
    if (e.ctrlKey || e.shiftKey) {
      scrollTimelineByWheel(e);
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (!onWheelNavigate || wheelCooldown) return;
    if (Math.abs(e.deltaY) < 5) return;
    wheelCooldown = true;
    onWheelNavigate(e.deltaY > 0 ? "forward" : "back");
    setTimeout(() => { wheelCooldown = false; }, 300);
  }

  let currentTimeMinute = $state(-1);
  let todayStr = $state(formatDatePart(new Date()));

  const ALL_DAY_ROW_H = 21;
  const ALL_DAY_GAP = 1;
  const ALL_DAY_PAD = 2;
  const ALL_DAY_MAX_VISIBLE = 2;

  const today = $derived(formatDatePart(anchorDate) === todayStr);
  const past = $derived(formatDatePart(anchorDate) < todayStr);
  const dateStr = $derived(formatDatePart(anchorDate));
  const allDayEvents = $derived(allDayEventsByDay.get(dateStr) ?? EMPTY_DAY);

  let allDayExpanded = $state(false);
  const allDayCollapsible = $derived(allDayEvents.length > ALL_DAY_MAX_VISIBLE);
  const allDayVisibleCount = $derived(allDayExpanded || !allDayCollapsible ? allDayEvents.length : ALL_DAY_MAX_VISIBLE);
  const allDayDisplayRows = $derived(allDayCollapsible && !allDayExpanded ? allDayVisibleCount + 1 : allDayVisibleCount);

  // Reset expanded state on day change
  $effect(() => { void anchorDate; allDayExpanded = false; });

  let allDayOverlayHeight = $state(0);
  $effect(() => { if (allDayEvents.length === 0) allDayOverlayHeight = 0; });
  const gutterTopHeight = $derived(stickyHeaderHeight);

  /**
   * Scroll position asked for at mount, as a minute. The scroll area takes the measured header and
   * all-day row sizes only after the first scroll, so until then the scroll area is too tall and a position near the bottom of the day is
   * clamped short; it is applied again once they are measured, so a period a swipe mounts there
   * matches the live one.
   */
  let pendingInitialScrollMinute: number | null = null;

  /** Whether the header and all-day rows have their measured sizes. */
  function headerRowsMeasured(): boolean {
    return gutterTopHeight > 0 && (allDayEvents.length === 0 || allDayOverlayHeight > 0);
  }

  // Waits for the DOM update, since the scroll area takes its measured top only in the next render.
  $effect(() => {
    if (headerRowsMeasured()) void tick().then(() => applyInitialScroll(true));
  });

  /** Moves to the mount scroll position, and stops tracking it once the header rows are measured. */
  function applyInitialScroll(measured: boolean): void {
    const minute = pendingInitialScrollMinute;
    if (minute === null || !scrollContainer) return;
    scrollContainer.scrollTop = scrollTopForMinute(minute, calendarZoom.hourHeight);
    if (measured) pendingInitialScrollMinute = null;
  }
  const timezoneCount = $derived(Math.max(1, timezones.length));
  const gridCols = $derived(
    `repeat(${timezoneCount}, ${GUTTER_WIDTH_PER_TIMEZONE}px) 1fr`,
  );

  let headerCell: HTMLElement | undefined = $state();
  let dayFormat: DayNameFormat = $state("long");

  $effect(() => {
    const el = headerCell;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      if (!paneShown()) return;
      const w = entries[0].contentBoxSize[0].inlineSize;
      if (w >= 200) dayFormat = "long";
      else if (w >= 100) dayFormat = "short";
      else if (w >= 60) dayFormat = "narrow";
      else dayFormat = "none";
    });
    observer.observe(el);
    return () => observer.disconnect();
  });


  /** The day name and number, as the week view's column headers show them; the toolbar already names the month. */
  const dayLabel = $derived.by(() => {
    const name = formatDayName(anchorDate, dayFormat, locale);
    return name ? `${name} ${anchorDate.getDate()}` : String(anchorDate.getDate());
  });

  const SCROLL_SETTLE_MS = 150;
  let lastScrollAt = 0;

  function updateCurrentTime() {
    if (calendarZoom.isAnimating) return;
    if (performance.now() - lastScrollAt < SCROLL_SETTLE_MS) return;
    const now = new Date();
    currentTimeMinute = drawnNowMinute(now, calendarZoom.hourHeight);
    const nowStr = formatDatePart(now);
    if (nowStr !== todayStr) todayStr = nowStr;
  }

  const paneFocused = getWorkspacePaneFocus();
  /** Whether the pane is on screen; a kept hidden pane reads zero sizes, so it keeps the sizes it last measured. */
  const paneShown = getWorkspacePaneShown();

  // A kept pane coming back on screen reads its scroll again, which the browser restored without a scroll event.
  $effect(() => {
    if (paneShown()) untrack(updateVisibleMinuteRange);
  });

  // The now-line ticks only while the timeline is on screen, its pane included, and samples once more when it returns.
  $effect(() => {
    const element = scrollContainer;
    if (!element || !paneShown()) return;
    return startNowLineClock({ element, sample: updateCurrentTime });
  });

  onMount(() => {
    if (!scrollContainer) updateCurrentTime();

    if (scrollContainer) {
      // Set --hour-h before any scroll/layout so the initial paint is correct
      scrollContainer.style.setProperty("--hour-h", String(calendarZoom.hourHeight));

      // Register scroll container so buttons/keyboard can animate
      if (!peek) calendarZoom.registerScrollContainer(scrollContainer, 0);

      pendingInitialScrollMinute = initialScrollMinute >= 0 ? initialScrollMinute : Math.max(0, new Date().getHours() - 2) * 60;
      applyInitialScroll(false);
      void tick().then(() => applyInitialScroll(untrack(headerRowsMeasured)));

      scrollContainer.addEventListener("scroll", handleScroll);
      // Scrolls during a zoom are not reported, so report the settled position once the zoom commits.
      scrollContainer.addEventListener("zoomcommit", handleScroll);
      updateVisibleMinuteRange();
      ready = true;
    }

    // Keyboard shortcuts for internal calendar zoom; layout handling lives in zoom-keys.ts.
    function handleKeyDown(e: KeyboardEvent) {
      if (!paneFocused()) return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || (e.target as HTMLElement)?.isContentEditable) return;

      const action = calendarZoomKeyAction(e);
      if (!action) return;
      e.preventDefault();
      if (action === "reset") calendarZoom.reset();
      else calendarZoom.zoomStep(action === "in" ? 1 : -1);
    }
    if (!peek) window.addEventListener("keydown", handleKeyDown);

    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      scrollContainer?.removeEventListener("scroll", handleScroll);
      scrollContainer?.removeEventListener("zoomcommit", handleScroll);
      timelineWheelScroll.cancel();
    };
  });

  // Sync --hour-h when hourHeight changes outside of a zoom animation
  // (e.g. button-driven zoom). Also adjusts scrollTop to keep the
  // center time stable. Skipped during animations because the store
  // manages --hour-h imperatively until commit.
  $effect(() => {
    const nextHourHeight = calendarZoom.hourHeight;
    if (!scrollContainer || calendarZoom.isAnimating) return;

    const previousHourHeightValue = scrollContainer.style.getPropertyValue("--hour-h");
    const previousHourHeight = previousHourHeightValue ? parseFloat(previousHourHeightValue) : nextHourHeight;

    if (previousHourHeight !== nextHourHeight && previousHourHeight > 0) {
      // Compute center time at old zoom level
      const viewportHeight = scrollContainer.clientHeight;
      const centerOffset = viewportHeight / 2;
      const centerMinute = scrollMinuteFromTop(scrollContainer.scrollTop + centerOffset, previousHourHeight);

      scrollContainer.style.setProperty("--hour-h", String(nextHourHeight));

      // Adjust scrollTop to keep the same center time visible
      const nextScrollTop = scrollTopForMinute(centerMinute, nextHourHeight) - centerOffset;
      scrollContainer.scrollTop = Math.max(0, nextScrollTop);
    } else {
      scrollContainer.style.setProperty("--hour-h", String(nextHourHeight));
    }
    updateVisibleMinuteRange();
  });

  let previousAllDayOverlayHeight = 0;
  $effect(() => {
    const nextAllDayOverlayHeight = allDayOverlayHeight;
    if (scrollContainer && previousAllDayOverlayHeight !== nextAllDayOverlayHeight) {
      const delta = nextAllDayOverlayHeight - previousAllDayOverlayHeight;
      if (scrollContainer.scrollTop > 0) {
        scrollContainer.scrollTop = Math.max(0, scrollContainer.scrollTop + delta);
      }
    }
    previousAllDayOverlayHeight = nextAllDayOverlayHeight;
    void gutterTopHeight;
    updateVisibleMinuteRange();
  });

  function handleScroll() {
    lastScrollAt = performance.now();
    updateVisibleMinuteRange();
    if (!scrollContainer || !onScrollChange || calendarZoom.isAnimating) return;
    const minute = scrollMinuteFromTop(scrollContainer.scrollTop, calendarZoom.hourHeight);
    onScrollChange(minute);
  }

  const pomodoroStore = getPomodoro();

  function isActiveCalendarEvent(event: CalendarEvent): boolean {
    return eventMatchesActiveOccurrence(event, {
      occurrenceId: pomodoroStore.activeOccurrenceId,
    });
  }

  function isLockedCalendarEvent(id: string): boolean {
    const ev = events.find((event) => event.id === id);
    if (!ev) return false;
    if (isActiveCalendarEvent(ev)) return false;
    return hasCalendarEventStarted(ev);
  }

  const drag = createTimedEventDragController({
    events: () => events,
    hourHeight: () => calendarZoom.hourHeight,
    getColumnDate: () => dateStr,
    getScrollContainer: () => scrollContainer ?? null,
    onEventUpdate: (e) => onEventUpdate(e),
    onEventCreate: (s, e, origin, anchor) => onEventCreate(s, e, false, anchor, origin),
    canDrag: (id) => editingId ? id === editingId : !previewedIds || !previewedIds.has(id),
    openEventId: () => editingId,
    isActiveEvent: isActiveCalendarEvent,
    isEventLocked: isLockedCalendarEvent,
    mobileLayout: () => mobileLayout,
    onTouchEditStart: () => onMobileTouchEditStart?.(),
    onTouchEditEnd: () => onMobileTouchEditEnd?.(),
  });

  function allDayCreateAnchorFromHeader(target: HTMLElement): PanelAnchor {
    const rect = target.getBoundingClientRect();
    return {
      x: rect.right,
      y: rect.bottom + ALL_DAY_PAD,
      width: rect.width,
      height: ALL_DAY_ROW_H,
    };
  }

  /** A neighbor period shows only its day column, so the live time gutter stays the only one. */
  const slideVisibility = $derived(peek && ready ? "visible" : undefined);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="flex h-full flex-col" style="visibility: {ready && !peek ? 'visible' : 'hidden'};">
<div class="relative min-h-0 flex-1" style="background-color: var(--cal-bg);">
  <div
    class="absolute left-0 right-0 top-0 z-40 grid"
    style="grid-template-columns: {gridCols}; background-color: var(--cal-bg);"
  >
    <!-- Header row -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      bind:offsetHeight={() => stickyHeaderHeight, (height) => { if (paneShown()) stickyHeaderHeight = height; }}
      class="grid {allDayEvents.length === 0 ? 'border-b border-sidebar' : ''}"
      onwheel={handleHeaderWheel}
      style="
        grid-column: 1 / -1;
        grid-template-columns: subgrid;
        height: var(--toolbar-h);
        background-color: var(--cal-bg);
      "
    >
      <TimezoneSelector
        {timezones}
        {timezoneCount}
        abbrMode={timezoneAbbreviationMode}
        onAdd={(tz) => onAddTimezone?.(tz)}
        onRemove={(i) => onRemoveTimezone?.(i)}
        onReorder={(from, to) => onReorderTimezone?.(from, to)}
        onAbbrModeChange={(m) => onTimezoneAbbreviationModeChange?.(m)}
      />
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        bind:this={headerCell}
        class="relative flex flex-col"
        style:visibility={slideVisibility}
        {@attach swipeSlide}
      >
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="flex flex-1 cursor-pointer items-center px-4 hover:bg-accent/50"
          onclick={() => onDayHeaderClick?.()}
          role="button"
          tabindex="-1"
        >
          <span class="text-[0.866667rem]" style="color: {past ? 'var(--muted-foreground)' : 'var(--foreground)'};">
            {dayLabel}
          </span>
        </div>
        {#if allowPointerEditing}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="absolute inset-x-0 bottom-0 cursor-pointer transition-colors hover:bg-foreground/10"
            style="height: 6px;"
            onclick={(e) => {
              e.stopPropagation();
              onEventCreate(
                `${dateStr} 00:00`,
                `${dateStr} 00:00`,
                true,
                allDayCreateAnchorFromHeader(e.currentTarget as HTMLElement),
              );
            }}
          ></div>
        {/if}
      </div>
    </div>

    {#if allDayEvents.length > 0}
    <!-- All-day banner -->
    <div
      bind:offsetHeight={() => allDayOverlayHeight, (height) => { if (paneShown()) allDayOverlayHeight = height; }}
      class="grid border-b border-sidebar"
      onwheel={scrollTimelineByWheel}
      style="
        grid-column: 1 / -1;
        grid-template-columns: subgrid;
        background-color: var(--cal-bg);
      "
    >
      <div class="relative z-1" style="grid-column: span {timezoneCount}; background-color: var(--cal-bg);"></div>
      <div
        data-calendar-edit-close-zone
        class="flex min-w-0 flex-col px-1"
        style:visibility={slideVisibility}
        {@attach swipeSlide}
        style="padding-top: {ALL_DAY_PAD}px; padding-bottom: {ALL_DAY_PAD}px; gap: {ALL_DAY_GAP}px;"
      >
        {#each allDayEvents.slice(0, allDayVisibleCount) as evt (evt.id)}
          <AllDayEventChip
            event={evt}
            {theme}
            editing={editingId === evt.id}
            preview={previewedIds?.has(evt.id) ?? false}
            isPast={past}
            onClick={(rect) => onEventClick(evt, rect)}
            onPrefetch={() => onEventPrefetch?.(evt)}
          />
        {/each}
        {#if allDayCollapsible && !allDayExpanded}
          <button
            class="flex items-center px-0.5 text-[0.666667rem] text-muted-foreground hover:text-foreground"
            style="height: {ALL_DAY_ROW_H}px;"
            onclick={(e) => { e.stopPropagation(); allDayExpanded = true; }}
          >
            {t("calendar.moreEvents", formatNumber(locale, allDayEvents.length - ALL_DAY_MAX_VISIBLE))}
          </button>
        {/if}
      </div>
    </div>
    {/if}
  </div>

  <div
    bind:this={scrollContainer}
    data-calendar-scroll-container
    onwheel={scrollTimelineByWheel}
    data-calendar-scroll
    class="hide-scrollbar absolute inset-x-0 bottom-0 overflow-y-auto overflow-x-hidden"
    style="top: {gutterTopHeight}px; --hour-h: {calendarZoom.hourHeight}; background-color: var(--cal-bg);"
  >
    <div class="relative" style="height: calc({allDayOverlayHeight}px + 24 * var(--hour-h) * 1px);">
    <div
      class="absolute inset-x-0 top-0 grid"
      style="grid-template-columns: {gridCols}; transform: translateY({allDayOverlayHeight}px);"
    >
      <!-- Body row -->
      <div
        data-zoom-body
        class="grid"
        style="grid-column: 1 / -1; grid-template-columns: subgrid; {calendarZoom.isAnimating ? 'pointer-events: none;' : ''}"
      >
      <TimeGutter {timezones} {anchorDate} {timezoneCount} />
      <div
        data-day-column-shell
        data-calendar-edit-close-zone
        class="relative min-w-0"
        style:visibility={slideVisibility}
        {@attach swipeSlide}
        style="border-left: 1px solid var(--cal-gridline);"
      >
        <HourGridlines />
      <DayColumn
          date={anchorDate}
        positionedEvents={positionedTimedEventsByDay.get(dateStr) ?? EMPTY_POSITIONED}
          {theme}
          isToday={today}
          isPast={past}
          {currentTimeMinute}
          {editingId}
          {gridMovesEdit}
          {previewedIds}
          {persistedSegmentsByEvent}
          {otherDeviceRun}
          draggingEventId={drag.draggingEventId}
          grabbingId={drag.grabbingId ?? undefined}
          didDrag={drag.didDrag}
          dragPreview={drag.getDragPreviewForDate(dateStr)}
          createPreview={drag.getCreatePreviewForDate(dateStr)}
          {visibleStartMinute}
          {visibleEndMinute}
          onEventClick={onEventClick}
          onEventPrefetch={onEventPrefetch}
          onDragStart={drag.handleDragStart}
          onCreateStart={drag.handleCreateStart}
          isActiveEvent={isActiveCalendarEvent}
          isEventLocked={isLockedCalendarEvent}
          {allowPointerEditing}
          {mobileLayout}
        />
      </div>
      </div>
    </div>
    </div>
  </div>
  <CalendarScrollbar {scrollContainer} stickyTop={gutterTopHeight + allDayOverlayHeight} onTimelineWheel={scrollTimelineByWheel} />
</div>
</div>
