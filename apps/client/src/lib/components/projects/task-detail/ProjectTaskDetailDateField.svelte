<script lang="ts">
  import { tick } from "svelte";
  import { formatTimeLabel } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { pickSelectPopoverGeometry } from "$lib/utils/select-popover-position";
  import { safeViewportRect } from "$lib/utils/keep-in-viewport";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import Bell from "@lucide/svelte/icons/bell";
  import Clock from "@lucide/svelte/icons/clock";
  import Eraser from "@lucide/svelte/icons/eraser";
  import X from "@lucide/svelte/icons/x";
  import DateReminderOptions from "$lib/components/ui/DateReminderOptions.svelte";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import TimePicker from "$lib/components/ui/TimePicker.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import ClockTimePickerDialog from "$lib/components/ui/ClockTimePickerDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import type { ClockTimeSubject } from "$lib/utils/clock-dial";
  import { cn } from "$lib/utils";

  type MiniDatePickerHighlightMode = "day" | "week" | "workweek" | "none";

  let {
    label = null,
    inline = false,
    value,
    noDateLabel,
    clearLabel,
    pickerOpen,
    selectedDate,
    rangeStartDate = undefined,
    rangeEndDate = undefined,
    highlightToday = undefined,
    highlightMode = undefined,
    time = "",
    timeSubject = undefined,
    onTimeChange = undefined,
    reminderMinutes = null,
    onReminderChange = undefined,
    reminderUnavailableLabel = undefined,
    onToggle,
    onClear,
    onSelect,
    onCancel,
  }: {
    label?: string | null;
    inline?: boolean;
    value: string;
    noDateLabel: string;
    clearLabel: string;
    pickerOpen: boolean;
    selectedDate: string;
    rangeStartDate?: string | undefined;
    /** Minutes before the date its reminder fires, or null for no reminder. */
    reminderMinutes?: number | null;
    /** Offers a reminder below the calendar once a date is set; null removes the reminder. */
    onReminderChange?: ((minutes: number | null) => void) | undefined;
    /** Explains, in place of the reminder options, why this date cannot carry a reminder. */
    reminderUnavailableLabel?: string | undefined;
    rangeEndDate?: string | undefined;
    highlightToday?: boolean | undefined;
    highlightMode?: MiniDatePickerHighlightMode | undefined;
    /** The `HH:MM` time of the date, or empty for a whole day. */
    time?: string;
    /** What the time is for, named in the touch time picker's title. */
    timeSubject?: ClockTimeSubject | undefined;
    /** Offers a time below the calendar once a date is set; null removes the time. */
    onTimeChange?: ((time: string | null) => void) | undefined;
    onToggle: () => void;
    onClear: () => void;
    onSelect: (date: string) => void;
    onCancel: () => void;
  } = $props();

  /** The slot a time picker centers on before the date has a time. */
  const DEFAULT_TIME_ANCHOR = "12:00";

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const pickerId = $props.id();
  let trigger: HTMLButtonElement | undefined = $state();
  let popup: HTMLDivElement | undefined = $state();
  let timeTrigger: HTMLButtonElement | undefined = $state();
  let timePanel: HTMLDivElement | undefined = $state();
  let timeOpen = $state(false);
  let popupStyle = $state("visibility: hidden;");
  const timeLabel = $derived(time ? formatTimeLabel(time, preferences.calendarTimeFormat) : "");
  const displayValue = $derived.by(() => {
    if (!value) return noDateLabel;
    const date = new Date(`${value}T00:00:00Z`);
    const day = Number.isNaN(date.getTime()) ? value : formatDateTime(localization.locale, date, {
      day: "numeric", month: "short", year: "numeric", timeZone: "UTC",
    });
    return timeLabel ? `${day} ${timeLabel}` : day;
  });

  $effect(() => {
    if (!pickerOpen || !value) timeOpen = false;
  });

  function closeTime(): void {
    timeOpen = false;
    timeTrigger?.focus({ preventScroll: true });
  }

  function pickTime(next: string): void {
    onTimeChange?.(next);
    closeTime();
  }

  /** Place the calendar beside its field, bounded by the visible viewport. */
  function positionPicker(): void {
    if (!trigger || !popup) return;
    const rect = popup.getBoundingClientRect();
    const geometry = pickSelectPopoverGeometry({
      triggerRect: trigger.getBoundingClientRect(),
      boundaryRect: safeViewportRect(),
      contentHeight: popup.scrollHeight,
      contentWidth: rect.width,
      horizontalAlign: "end",
    });
    popupStyle = `left: ${geometry.left}px; top: ${geometry.top}px; width: ${geometry.width ?? rect.width}px; max-height: ${geometry.maxHeight}px; max-width: ${geometry.maxWidth}px;`;
  }

  /** Close the calendar without scrolling the editor back to the field. */
  function cancelPicker(): void {
    onCancel();
    trigger?.focus({ preventScroll: true });
  }

  $effect(() => {
    if (!pickerOpen || !popup) return;
    positionPicker();
    void tick().then(() => {
      if (!pickerOpen || !popup) return;
      positionPicker();
      popup.querySelector<HTMLButtonElement>(`[data-date="${selectedDate}"]`)?.focus({ preventScroll: true });
    });
    const observer = new ResizeObserver(positionPicker);
    observer.observe(popup);
    const outside = (event: PointerEvent): void => {
      if (!(event.target instanceof Node)) return;
      if (!trigger?.contains(event.target) && !popup?.contains(event.target) && !timePanel?.contains(event.target)) onCancel();
    };
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", positionPicker);
    window.addEventListener("scroll", positionPicker, true);
    window.visualViewport?.addEventListener("resize", positionPicker);
    return () => {
      observer.disconnect();
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", positionPicker);
      window.removeEventListener("scroll", positionPicker, true);
      window.visualViewport?.removeEventListener("resize", positionPicker);
    };
  });
</script>

<div class={cn("min-w-0 text-[0.8rem]", inline ? "task-property-row" : "grid gap-1")}>
  {#if label}<span class="text-muted-foreground">{label}</span>{/if}
  <div class="flex min-w-0 items-center gap-1">
    <button bind:this={trigger} type="button"
      class={cn("flex min-h-8 min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 text-left hover:bg-accent/60", !value && "text-muted-foreground")}
      aria-label={label ? `${label}: ${displayValue}` : displayValue}
      aria-haspopup="dialog" aria-expanded={pickerOpen} aria-controls={pickerOpen && !TOUCH_PICKERS ? pickerId : undefined}
      onclick={onToggle}>
      <CalendarDays size={14} strokeWidth={1.75} class="shrink-0 text-muted-foreground" />
      <span class="truncate">{displayValue}</span>
      {#if value && reminderMinutes !== null}
        <Bell size={12} strokeWidth={1.75} class="shrink-0 text-muted-foreground" aria-hidden="true" />
      {/if}
    </button>
    {#if value}
      <button type="button" class="flex size-7 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
        aria-label={clearLabel} onclick={onClear}>
        <X size={12} />
      </button>
    {/if}
  </div>
</div>
{#snippet pickerContent()}
    <MiniDatePicker {selectedDate} {rangeStartDate} {rangeEndDate} small {highlightToday} {highlightMode}
      activeHighlight="primary"
      onSelect={(date) => { onSelect(date); trigger?.focus({ preventScroll: true }); }}
      onCancel={cancelPicker} />
    {#if value && onTimeChange}
      <div class="mt-2 flex items-center gap-1 border-t border-border/70 pt-2">
        <button bind:this={timeTrigger} type="button" class="menu-item min-w-0 flex-1 text-muted-foreground hover:text-foreground"
          aria-haspopup="dialog" aria-expanded={timeOpen} onclick={() => { timeOpen = !timeOpen; }}>
          <Clock size={13} strokeWidth={1.75} class="shrink-0" />
          <span class="truncate">{timeLabel || t("projects.columns.selectHour")}</span>
        </button>
        {#if time}
          <button type="button" class="flex size-(--panel-row-height) shrink-0 items-center justify-center rounded-floating-item text-muted-foreground hover:bg-accent hover:text-foreground"
            aria-label={t("projects.columns.clearHour")} data-app-tooltip-disabled="true"
            onclick={() => { onTimeChange(null); timeOpen = false; }}>
            <Eraser size={13} strokeWidth={1.75} />
          </button>
        {/if}
      </div>
    {/if}
    {#if value && onReminderChange}
      <div class="mt-2 grid gap-0.5 border-t border-border/70 pt-2">
        <DateReminderOptions minutes={reminderMinutes} timed={Boolean(time)} onChange={onReminderChange} labels={{
          remind: t("projects.detail.remind"),
          remindWhen: t("projects.detail.remindWhen"),
          remindOnDay: t("projects.detail.remindOnDay"),
          remindAtTime: t("projects.detail.remindAtTime"),
        }} />
      </div>
    {:else if value && reminderUnavailableLabel}
      <p class="mt-2 border-t border-border/70 pt-2 text-[0.733333rem] text-muted-foreground" data-reminder-unavailable>{reminderUnavailableLabel}</p>
    {/if}
{/snippet}
{#if pickerOpen && TOUCH_PICKERS}
  <PickerDialog label={label ?? clearLabel} onClose={cancelPicker}>
    {@render pickerContent()}
  </PickerDialog>
{:else if pickerOpen}
  <div bind:this={popup} use:portal={trigger?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    id={pickerId} role="dialog" aria-label={label ?? clearLabel} tabindex="-1" data-app-floating-surface
    class="task-date-popover surface-floating fixed z-90 w-floating overflow-auto p-3"
    style={popupStyle}
    onkeydowncapture={(event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        cancelPicker();
      }
    }}>
    {@render pickerContent()}
  </div>
{/if}
{#if timeOpen && pickerOpen && value && TOUCH_PICKERS}
  <ClockTimePickerDialog value={time} fallback={DEFAULT_TIME_ANCHOR} subject={timeSubject}
    label={timeSubject ? undefined : `${label ?? clearLabel} ${t("projects.columns.selectHour")}`}
    onSelect={pickTime} onCancel={closeTime} />
{:else if timeOpen && pickerOpen && value}
  <div bind:this={timePanel} use:portal={trigger?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    role="dialog" aria-label={`${label ?? clearLabel} ${t("projects.columns.selectHour")}`} data-app-floating-surface
    use:anchoredPopover={{ anchor: timeTrigger, onOutside: () => { timeOpen = false; } }}
    class="surface-floating fixed z-90 w-40 overflow-hidden"
    onkeydowncapture={(event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closeTime();
    }}>
    <TimePicker currentTime={time} activeTime={time || DEFAULT_TIME_ANCHOR} scrollTime={time || DEFAULT_TIME_ANCHOR}
      emphasizedTime={time ? undefined : null} focusOnOpen onSelect={pickTime} onCancel={closeTime} />
  </div>
{/if}
