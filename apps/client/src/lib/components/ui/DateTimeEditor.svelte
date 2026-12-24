<script lang="ts">
  import Clock from "@lucide/svelte/icons/clock";
  import Eraser from "@lucide/svelte/icons/eraser";
  import Trash2 from "@lucide/svelte/icons/trash";
  import type { Snippet } from "svelte";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import TimePicker from "$lib/components/ui/TimePicker.svelte";
  import ClockTimePickerDialog from "$lib/components/ui/ClockTimePickerDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import { formatTimeLabel } from "$lib/calendar/utils";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { portal } from "$lib/utils/portal";
  import { anchoredPopover } from "$lib/utils/anchored-popover";

  /**
   * The body of a compact date editor: a calendar, a time row that opens a time list (a clock dialog on touch), an
   * optional remove time, and clearing behind a trash icon. Every pick is reported at once and the owner saves it, so
   * there is no Apply step. Notes date values and sharing end dates both build on it; the owner places it in a floating
   * panel or a submenu.
   */
  let {
    selectedDate,
    time,
    timeLabel,
    minDate,
    maxDate,
    rangeStartDate,
    rangeEndDate,
    timeSubject,
    clearLabel,
    removeTimeLabel,
    error = null,
    disabled = false,
    timeZClass = "z-90",
    timePanel = $bindable(),
    before,
    extras,
    onPickDay,
    onPickTime,
    onRemoveTime,
    onClear,
    onCancel,
  }: {
    /** The day being edited as `YYYY-MM-DD`, or empty when there is none yet. */
    selectedDate: string;
    /** The time of the day being edited as `HH:MM`, or null when it has none. */
    time: string | null;
    /** The time row's text before a time is set, and the time list's name. */
    timeLabel: string;
    /** The earliest day the calendar offers. */
    minDate?: string;
    /** The latest day the calendar offers. */
    maxDate?: string;
    rangeStartDate?: string;
    rangeEndDate?: string;
    /** Which end of a range the touch clock dialog edits. */
    timeSubject?: "start" | "end";
    /** The trash icon's name; without `onClear` there is no trash icon. */
    clearLabel?: string;
    removeTimeLabel?: string;
    /** Why the last pick couldn't be used or saved. */
    error?: string | null;
    disabled?: boolean;
    /** Stacks the time list above the surface the editor sits in. */
    timeZClass?: string;
    /** The open time list, so the owner can count it as inside its own surface. */
    timePanel?: HTMLDivElement | undefined;
    /** Rows above the calendar, such as the ends of a range. */
    before?: Snippet;
    /** Rows below the time row, such as an end date switch. */
    extras?: Snippet;
    onPickDay: (day: string) => void;
    onPickTime: (time: string) => void;
    /** Offers removing the time; the owner passes it only while a time is set. */
    onRemoveTime?: () => void;
    onClear?: () => void;
    /** Escape inside the calendar. */
    onCancel: () => void;
  } = $props();

  /** The slot a time picker centers on before a day has a time. */
  const DEFAULT_TIME_ANCHOR = "12:00";

  const preferences = getPreferences();
  let root: HTMLDivElement | undefined = $state();
  let timeTrigger: HTMLButtonElement | undefined = $state();
  let timeOpen = $state(false);

  const floatingRoot = $derived(root?.closest<HTMLElement>("[data-floating-root]") ?? "body");
  const iconButton = "flex size-(--panel-row-height) shrink-0 items-center justify-center rounded-floating-item text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-40";

  function closeTime(): void {
    timeOpen = false;
    timeTrigger?.focus({ preventScroll: true });
  }

  function pickDay(day: string): void {
    if (!disabled) onPickDay(day);
  }

  function pickTime(next: string): void {
    if (!disabled) onPickTime(next);
    closeTime();
  }

  function removeTime(): void {
    timeOpen = false;
    onRemoveTime?.();
  }
</script>

<div bind:this={root} class="contents">
  {@render before?.()}
  <MiniDatePicker {selectedDate} {minDate} {maxDate} {rangeStartDate} {rangeEndDate}
    small highlightToday={false} activeHighlight="primary" onSelect={pickDay} {onCancel} />
  {#if selectedDate !== "" || extras}
    <div class="mt-2 grid gap-0.5 border-t border-border/70 pt-2">
      {#if selectedDate !== ""}
        <div class="flex items-center gap-1">
          <button bind:this={timeTrigger} type="button" class="menu-item min-w-0 flex-1 text-muted-foreground hover:text-foreground"
            aria-haspopup="dialog" aria-expanded={timeOpen} {disabled} onclick={() => { timeOpen = !timeOpen; }}>
            <Clock size={13} strokeWidth={1.75} class="shrink-0" />
            <span class="truncate">{time ? formatTimeLabel(time, preferences.calendarTimeFormat) : timeLabel}</span>
          </button>
          {#if onRemoveTime && removeTimeLabel}
            <button type="button" class={iconButton} aria-label={removeTimeLabel} data-app-tooltip-disabled="true" {disabled} onclick={removeTime}>
              <Eraser size={13} strokeWidth={1.75} />
            </button>
          {/if}
          {#if onClear && clearLabel}
            <button type="button" class={iconButton} aria-label={clearLabel} data-app-tooltip-disabled="true" {disabled} onclick={onClear}>
              <Trash2 size={13} strokeWidth={1.75} />
            </button>
          {/if}
        </div>
      {/if}
      {@render extras?.()}
    </div>
  {/if}
  {#if error}<Notice class="px-2 pt-2 text-panel-detail" message={error} />{/if}
</div>

{#if timeOpen && TOUCH_PICKERS}
  <ClockTimePickerDialog value={time ?? ""} fallback={DEFAULT_TIME_ANCHOR} subject={timeSubject}
    onSelect={pickTime} onCancel={closeTime} />
{:else if timeOpen}
  <div bind:this={timePanel} use:portal={floatingRoot}
    role="dialog" aria-label={timeLabel} data-app-floating-surface data-app-shortcuts="ignore"
    use:anchoredPopover={{ anchor: timeTrigger, onOutside: () => { timeOpen = false; } }}
    class="surface-floating fixed {timeZClass} w-40 overflow-hidden"
    onkeydowncapture={(event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closeTime();
    }}>
    <TimePicker currentTime={time ?? ""} activeTime={time ?? DEFAULT_TIME_ANCHOR}
      scrollTime={time ?? DEFAULT_TIME_ANCHOR} emphasizedTime={time ? undefined : null} focusOnOpen
      onSelect={pickTime} onCancel={closeTime} />
  </div>
{/if}
