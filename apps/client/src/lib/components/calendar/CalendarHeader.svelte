<script lang="ts">
  import type { CalendarViewMode } from "$lib/calendar/types";
  import {
    formatDatePart,
    formatMonthYear,
    isToday,
  } from "$lib/calendar/utils";
  import { getCalendars } from "$lib/stores/calendars.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { onMount, tick } from "svelte";
  import { getWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Check from "@lucide/svelte/icons/check";
  import Settings from "@lucide/svelte/icons/settings";
  import Layers from "@lucide/svelte/icons/layers";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { useCalendarZoom } from "$lib/stores/calendar-zoom.svelte";
  import { calendarDisplayName } from "$lib/calendar/display";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import CalendarDaysIcon from "$lib/components/ui/CalendarDaysIcon.svelte";

  const calendarsStore = getCalendars();
  const settingsLauncher = getSettingsLauncher();
  const calendarZoom = useCalendarZoom();
  const mobileBackStack = getMobileBackStack();
  const localization = getLocalization();
  const { t } = localization;
  const locale = $derived(localization.locale);

  let showAccountPicker = $state(false);
  let showMiniCalendar = $state(false);
  let showViewPicker = $state(false);
  let toolbarElement: HTMLDivElement | undefined = $state();
  let miniCalendarButton: HTMLButtonElement | undefined = $state();
  let monthYearMeasure: HTMLSpanElement | undefined = $state();
  let useCompactMonthYear = $state(false);

  let {
    anchorDate,
    viewMode,
    onNavigate,
    onViewChange,
    onDaySelect,
    mobileLayout = false,
    embedded = false,
  }: {
    anchorDate: Date;
    viewMode: CalendarViewMode;
    onNavigate: (direction: "today" | "back" | "forward") => void;
    onViewChange: (mode: CalendarViewMode) => void;
    onDaySelect: (date: Date) => void;
    mobileLayout?: boolean;
    /** Renders the controls alone, without their own toolbar row, for a host toolbar that already provides one. */
    embedded?: boolean;
  } = $props();

  const viewOptions = $derived.by(() => {
    const options: {
      mode: CalendarViewMode;
      label: string;
      days: number;
      title: string;
      shortcuts: string[];
    }[] = [
      { mode: "day", label: "1d", days: 1, title: t("calendar.toolbar.dayView"), shortcuts: ["1"] },
      {
        mode: "workweek",
        label: "5d",
        days: 5,
        title: t("calendar.toolbar.workCycleView"),
        shortcuts: ["2"],
      },
      { mode: "week", label: "7d", days: 7, title: t("calendar.toolbar.weekView"), shortcuts: ["3"] },
      {
        mode: "month",
        label: "31d",
        days: 31,
        title: t("calendar.toolbar.monthView"),
        shortcuts: ["4"],
      },
    ];
    return options;
  });
  const activeViewOption = $derived(
    viewOptions.find((option) => option.mode === viewMode) ?? viewOptions[0],
  );
  const todayShortcuts = ["0"] as const;
  /** Phone toolbar icons match the Quick notes and Music header buttons. */
  const MOBILE_ICON_SIZE = 20;
  const MOBILE_ICON_STROKE = 1.5;

  function shortcutTitle(shortcuts: readonly string[]): string {
    const labels = shortcuts.map((shortcut) =>
      t("calendar.toolbar.shortcutKey", shortcut),
    );
    if (labels.length === 1) return labels[0];
    return formatList(locale, labels, { type: "disjunction" });
  }

  $effect(() => {
    if (!mobileLayout || !showAccountPicker) return;
    return mobileBackStack.activate({
      handle: () => {
        showAccountPicker = false;
      },
    });
  });

  $effect(() => {
    if (!mobileLayout || !showViewPicker) return;
    return mobileBackStack.activate({
      handle: () => {
        showViewPicker = false;
      },
    });
  });

  // Keyboard shortcuts for view switching and "today". CalendarView owns arrow-key
  // navigation so target readiness gating and stale-event drops apply uniformly.
  // A second listener here would let auto-repeat keydowns bypass the gate and
  // drain the queue for seconds after the user releases the key.
  const paneFocused = getWorkspacePaneFocus();
  onMount(() => {
    const monthYearObserver = typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver(updateMonthYearLabel);
    if (toolbarElement) monthYearObserver?.observe(toolbarElement);
    if (monthYearMeasure) monthYearObserver?.observe(monthYearMeasure);
    updateMonthYearLabel();

    function handleKeyDown(e: KeyboardEvent) {
      if (!paneFocused()) return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || (e.target as HTMLElement)?.isContentEditable) return;
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;

      switch (e.key) {
        case "0":
          e.preventDefault();
          onNavigate("today");
          break;
        case "1":
          e.preventDefault();
          onViewChange("day");
          break;
        case "2":
          if (mobileLayout) break;
          e.preventDefault();
          onViewChange("workweek");
          break;
        case "3":
          if (mobileLayout) break;
          e.preventDefault();
          onViewChange("week");
          break;
        case "4":
          if (mobileLayout) break;
          e.preventDefault();
          onViewChange("month");
          break;
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      monthYearObserver?.disconnect();
      window.removeEventListener("keydown", handleKeyDown);
    };
  });

  const isOnToday = $derived(isToday(anchorDate));
  const anchorDateStr = $derived(formatDatePart(anchorDate));
  const fullMonthYear = $derived(formatMonthYear(anchorDate, locale));
  const compactMonthYear = $derived(formatMonthYear(anchorDate, locale, "short"));
  const pickerHighlightMode = $derived(
    viewMode === "day" ? "day" : viewMode === "week" ? "week" : viewMode === "workweek" ? "workweek" : "none",
  );

  function toggleMiniCalendar() {
    showAccountPicker = false;
    showViewPicker = false;
    showMiniCalendar = !showMiniCalendar;
  }

  function updateMonthYearLabel(): void {
    if (!mobileLayout || !toolbarElement || !miniCalendarButton || !monthYearMeasure) {
      useCompactMonthYear = false;
      return;
    }
    const toolbarStyle = window.getComputedStyle(toolbarElement);
    const buttonStyle = window.getComputedStyle(miniCalendarButton);
    const parsedToolbarPaddingLeft = Number.parseFloat(toolbarStyle.paddingLeft);
    const parsedToolbarPaddingRight = Number.parseFloat(toolbarStyle.paddingRight);
    const toolbarPadding = (Number.isFinite(parsedToolbarPaddingLeft) ? parsedToolbarPaddingLeft : 0)
      + (Number.isFinite(parsedToolbarPaddingRight) ? parsedToolbarPaddingRight : 0);
    const buttonPadding = [
      buttonStyle.paddingLeft,
      buttonStyle.paddingRight,
      buttonStyle.borderLeftWidth,
      buttonStyle.borderRightWidth,
    ].reduce((total, value) => {
      const parsed = Number.parseFloat(value);
      return total + (Number.isFinite(parsed) ? parsed : 0);
    }, 0);
    const fixedControlsWidth = Array.from(
      toolbarElement.querySelectorAll<HTMLElement>("[data-calendar-mobile-fixed]"),
      (element) => element.offsetWidth,
    ).reduce((total, width) => total + width, 0);
    const availableWidth = Math.max(
      0,
      toolbarElement.clientWidth - toolbarPadding - fixedControlsWidth - buttonPadding,
    );
    useCompactMonthYear = monthYearMeasure.scrollWidth > availableWidth + 0.5;
  }

  $effect(() => {
    void fullMonthYear;
    void mobileLayout;
    void tick().then(updateMonthYearLabel);
  });

  function selectView(mode: CalendarViewMode): void {
    showViewPicker = false;
    onViewChange(mode);
  }

  async function focusMiniCalendarButton() {
    await tick();
    miniCalendarButton?.focus();
  }

  function closeMiniCalendar(source?: "keyboard" | "pointer") {
    showMiniCalendar = false;
    if (source === "keyboard") void focusMiniCalendarButton();
  }

  // Wheel navigation on the header row mirrors the arrow controls.
  let wheelCooldown = false;

  function handleToolbarWheel(e: WheelEvent) {
    e.preventDefault();
    if (wheelCooldown) return;
    if (Math.abs(e.deltaY) < 5) return;
    wheelCooldown = true;

    const delta = e.deltaY > 0 ? 1 : -1;
    onNavigate(delta > 0 ? "forward" : "back");

    setTimeout(() => { wheelCooldown = false; }, 300);
  }

  function selectPickerDay(dateStr: string, source?: "keyboard" | "pointer") {
    const [year, month, day] = dateStr.split("-").map(Number);
    onDaySelect(new Date(year, month - 1, day));
    closeMiniCalendar(source);
  }
</script>

<!-- Toolbar row -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={toolbarElement}
  data-calendar-edit-close-zone
  class="flex shrink-0 items-center {mobileLayout ? 'gap-0 px-(--mobile-chrome-inset)' : embedded ? 'gap-1' : 'gap-1 px-3'}"
  style={embedded ? undefined : "height: var(--toolbar-h); background-color: var(--cal-bg);"}
  onwheel={handleToolbarWheel}
>
  <div class="flex min-w-0 items-center">
    <!-- Back arrow -->
    <button
      data-calendar-mobile-fixed={mobileLayout || undefined}
      onclick={() => onNavigate("back")}
      class="flex shrink-0 items-center justify-center text-foreground transition-colors hover:bg-accent {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 w-6 rounded-md'}"
      title={t("calendar.toolbar.previousTitle", shortcutTitle(["←"]))}
      aria-label={t("calendar.toolbar.previous")}
    >
      <ChevronLeft size={mobileLayout ? MOBILE_ICON_SIZE : 14} strokeWidth={mobileLayout ? MOBILE_ICON_STROKE : 2} />
    </button>

    <!-- Month/year label with mini calendar popover -->
    <div class="relative min-w-0">
      <button
        bind:this={miniCalendarButton}
        onclick={toggleMiniCalendar}
        class="relative flex items-center px-1.5 {mobileLayout ? 'font-semibold' : embedded ? 'text-identity font-normal' : 'text-identity font-medium'} leading-none text-foreground transition-colors {mobileLayout ? 'mobile-chrome-button justify-start' : 'h-7 rounded-md'} {showMiniCalendar ? 'bg-accent' : 'hover:bg-accent'}"
      >
        <span bind:this={monthYearMeasure} aria-hidden="true" class="pointer-events-none absolute invisible whitespace-nowrap">
          {fullMonthYear}
        </span>
        <span class="whitespace-nowrap">{mobileLayout && useCompactMonthYear ? compactMonthYear : fullMonthYear}</span>
      </button>

      {#snippet miniCalendar()}
        <MiniDatePicker
          selectedDate={anchorDateStr}
          highlightMode={pickerHighlightMode}
          onSelect={selectPickerDay}
          onCancel={closeMiniCalendar}
        />
      {/snippet}
      {#if showMiniCalendar && mobileLayout}
        <PickerDialog label={t("common.datePicker.selectDate")} onClose={() => closeMiniCalendar()}>
          {@render miniCalendar()}
        </PickerDialog>
      {:else if showMiniCalendar}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" onclick={() => closeMiniCalendar("pointer")}></div>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          data-calendar-edit-close-ignore
          class="surface-floating absolute left-0 top-full z-50 mt-1 w-56 p-2.5"
          style="--foreground: var(--popover-foreground);"
        >
          {@render miniCalendar()}
        </div>
      {/if}
    </div>

    <!-- Forward arrow -->
    <button
      data-calendar-mobile-fixed={mobileLayout || undefined}
      onclick={() => onNavigate("forward")}
      class="flex shrink-0 items-center justify-center text-foreground transition-colors hover:bg-accent {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 w-6 rounded-md'}"
      title={t("calendar.toolbar.nextTitle", shortcutTitle(["→"]))}
      aria-label={t("calendar.toolbar.next")}
    >
      <ChevronRight size={mobileLayout ? MOBILE_ICON_SIZE : 14} strokeWidth={mobileLayout ? MOBILE_ICON_STROKE : 2} />
    </button>
  </div>

  {#if !embedded}
    <div class="flex-1"></div>
  {/if}

  <!-- Today button: before the view selector on phones, after the views on desktop -->
  {#snippet todayButton()}
  <button
    data-calendar-mobile-fixed={mobileLayout || undefined}
    onclick={() => onNavigate("today")}
    disabled={isOnToday}
    class="flex shrink-0 items-center justify-center transition-colors {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'ml-1 h-7 w-7 rounded-md'} {isOnToday
      ? 'text-muted-foreground/30 cursor-default'
      : 'text-foreground hover:bg-accent'}"
    title={t("calendar.toolbar.goToToday", shortcutTitle(todayShortcuts))}
  >
    <RotateCcw size={mobileLayout ? MOBILE_ICON_SIZE : 13} strokeWidth={mobileLayout ? MOBILE_ICON_STROKE : 2} />
  </button>
  {/snippet}
  {#if mobileLayout}
  {@render todayButton()}
  <div data-calendar-mobile-fixed class="relative shrink-0">
    <button
      type="button"
      class="mobile-chrome-button flex w-(--mobile-chrome-column) items-center justify-center text-foreground transition-colors hover:bg-accent {showViewPicker ? 'bg-accent' : ''}"
      aria-label={activeViewOption.title}
      title={activeViewOption.title}
      aria-haspopup="menu"
      aria-expanded={showViewPicker}
      onclick={() => {
        showMiniCalendar = false;
        showAccountPicker = false;
        showViewPicker = !showViewPicker;
      }}
    >
      <CalendarDaysIcon days={activeViewOption.days} strokeWidth={MOBILE_ICON_STROKE} />
    </button>
    {#if showViewPicker}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" onclick={() => (showViewPicker = false)}></div>
      <div
        data-calendar-edit-close-ignore
        class="surface-floating surface-floating-body absolute right-0 top-full z-50 mt-1 w-floating-sm"
        role="menu"
        aria-label={t("calendar.toolbar.views")}
      >
        {#each viewOptions as option}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={viewMode === option.mode}
            class="menu-item"
            onclick={() => selectView(option.mode)}
          >
            <span class="w-7 text-panel-detail font-semibold">{option.label}</span>
            <span class="min-w-0 flex-1 truncate">{option.title}</span>
            {#if viewMode === option.mode}<Check size={14} class="shrink-0" aria-hidden="true" />{/if}
          </button>
        {/each}
        <div role="separator" class="menu-separator"></div>
        <div class="flex items-center justify-end">
          <button
            type="button"
            disabled={!calendarZoom.canZoomOut}
            class="flex h-12 w-12 items-center justify-center rounded-floating-item transition-colors {!calendarZoom.canZoomOut ? 'text-muted-foreground/30' : 'text-foreground active:bg-accent'}"
            title={t("calendar.toolbar.zoomOut")}
            aria-label={t("calendar.toolbar.zoomOut")}
            onclick={() => calendarZoom.zoomStep(-1)}
          >
            <Minus size={15} />
          </button>
          <button
            type="button"
            disabled={!calendarZoom.canZoomIn}
            class="flex h-12 w-12 items-center justify-center rounded-floating-item transition-colors {!calendarZoom.canZoomIn ? 'text-muted-foreground/30' : 'text-foreground active:bg-accent'}"
            title={t("calendar.toolbar.zoomIn")}
            aria-label={t("calendar.toolbar.zoomIn")}
            onclick={() => calendarZoom.zoomStep(1)}
          >
            <Plus size={15} />
          </button>
        </div>
      </div>
    {/if}
  </div>
  {:else}
  <div class="flex items-center gap-0.5 {embedded ? 'ml-2' : ''}">
    <button
      onclick={() => calendarZoom.zoomStep(-1)}
      disabled={!calendarZoom.canZoomOut}
      class="flex h-7 w-7 items-center justify-center rounded-md transition-colors {!calendarZoom.canZoomOut
        ? 'cursor-default text-muted-foreground/30'
        : 'text-foreground hover:bg-accent'}"
      title={t("calendar.toolbar.zoomOutTitle")}
      aria-label={t("calendar.toolbar.zoomOut")}
    >
      <Minus size={13} />
    </button>
    <button
      onclick={() => calendarZoom.zoomStep(1)}
      disabled={!calendarZoom.canZoomIn}
      class="flex h-7 w-7 items-center justify-center rounded-md transition-colors {!calendarZoom.canZoomIn
        ? 'cursor-default text-muted-foreground/30'
        : 'text-foreground hover:bg-accent'}"
      title={t("calendar.toolbar.zoomInTitle")}
      aria-label={t("calendar.toolbar.zoomIn")}
    >
      <Plus size={13} />
    </button>
    {#each viewOptions as option}
      <button
        onclick={() => onViewChange(option.mode)}
        class="flex h-6 items-center rounded-md px-2 text-xs font-medium transition-colors hover:bg-accent {viewMode === option.mode
          ? 'text-foreground'
          : 'text-muted-foreground'}"
        title={`${option.title} (${shortcutTitle(option.shortcuts)})`}
      >
        {option.label}
      </button>
    {/each}
  </div>
  {/if}

  {#if !mobileLayout}{@render todayButton()}{/if}

  <!-- Calendar account picker -->
  <div data-calendar-mobile-fixed={mobileLayout || undefined} class="relative shrink-0 {mobileLayout ? '' : 'ml-1'}">
    <button
      onclick={() => {
        showMiniCalendar = false;
        showViewPicker = false;
        showAccountPicker = !showAccountPicker;
      }}
      class="flex items-center justify-center text-foreground transition-colors hover:bg-accent {mobileLayout ? 'mobile-chrome-button w-(--mobile-chrome-column)' : 'h-7 w-7 rounded-md'}"
      title={t("calendar.toolbar.calendars")}
      aria-label={t("calendar.toolbar.calendars")}
    >
      <Layers size={mobileLayout ? MOBILE_ICON_SIZE : 13} strokeWidth={mobileLayout ? MOBILE_ICON_STROKE : 2} />
    </button>

    {#if showAccountPicker}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" onclick={() => (showAccountPicker = false)}></div>
      <div data-calendar-edit-close-ignore class="surface-floating surface-floating-body absolute right-0 top-full z-50 mt-1 w-floating-sm" style="--foreground: var(--popover-foreground);">
        <p class="menu-label">{t("calendar.toolbar.calendars")}</p>
        {#each calendarsStore.list as calendar}
          {@const displayName = calendarDisplayName(calendar)}
          <label class="menu-item cursor-pointer">
            <Checkbox checked={calendar.visible} onChange={() => calendarsStore.toggleVisibility(calendar.id)} />
            <span class="min-w-0 truncate text-foreground">{displayName}</span>
            {#if calendar.readOnly}
              <span class="ml-auto shrink-0 text-panel-detail text-muted-foreground/60">
                {t("calendar.toolbar.readOnly")}
              </span>
            {/if}
          </label>
        {/each}
        <div role="separator" class="menu-separator"></div>
        <button
          onclick={() => {
            showAccountPicker = false;
            settingsLauncher.open("calendars");
          }}
          class="menu-item text-muted-foreground hover:text-foreground"
        >
          <Settings size={14} />
          <span>{t("calendar.toolbar.settings")}</span>
        </button>
      </div>
    {/if}
  </div>
</div>
