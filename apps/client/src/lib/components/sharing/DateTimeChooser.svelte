<script lang="ts">
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import TimePicker from "$lib/components/ui/TimePicker.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dateTimeToTimestamp, type LocalDateTime } from "./end-date";

  /**
   * A date beside a half-hour time list, read in the viewer's time zone, with the chosen moment written out above them
   * and an Apply button below. A moment `validate` refuses shows its reason and can't be applied.
   */
  let {
    label,
    initial,
    minDate,
    timeZone,
    applyLabel,
    disabled = false,
    validate,
    onApply,
    onCancel,
  }: {
    /** What the moment is for, such as when access ends. */
    label: string;
    initial: LocalDateTime;
    /** The earliest date the calendar offers, as `YYYY-MM-DD`. */
    minDate: string;
    timeZone: string;
    applyLabel: string;
    disabled?: boolean;
    /** Why a moment can't be used, or null when it can. */
    validate: (timestamp: UtcTimestamp) => string | null;
    onApply: (timestamp: UtcTimestamp) => void;
    /** Escape inside the calendar or the time list. */
    onCancel: () => void;
  } = $props();

  const localization = getLocalization();
  const labelId = $props.id();

  let picked = $state<LocalDateTime | null>(null);
  const value = $derived(picked ?? initial);
  const timestamp = $derived(dateTimeToTimestamp(value, timeZone));
  const problem = $derived(timestamp === null ? null : validate(timestamp));
  const chosenText = $derived(
    timestamp === null ? null : formatDateTime(localization.locale, Date.parse(timestamp), { dateStyle: "medium", timeStyle: "short", timeZone }),
  );

  function apply(event: SubmitEvent): void {
    event.preventDefault();
    if (timestamp === null || problem !== null || disabled) return;
    onApply(timestamp);
  }
</script>

<form class="flex flex-col gap-2 p-1" aria-labelledby={labelId} onsubmit={apply}>
  <span id={labelId} class="text-panel-detail text-muted-foreground">
    {label}{#if chosenText !== null}: <span class="text-foreground">{chosenText}</span>{/if}
  </span>
  <div class="flex flex-wrap items-start gap-2">
    <div class="w-56">
      <MiniDatePicker
        selectedDate={value.date}
        {minDate}
        small
        highlightToday={false}
        activeHighlight="primary"
        onSelect={(date) => (picked = { date, time: value.time })}
        {onCancel}
      />
    </div>
    <div class="w-28 overflow-hidden rounded-md border border-border">
      <TimePicker
        currentTime={value.time}
        activeTime={value.time}
        scrollTime={value.time}
        onSelect={(time) => (picked = { date: value.date, time })}
        {onCancel}
      />
    </div>
  </div>
  {#if problem !== null}
    <span class="text-panel-detail text-destructive" role="status">{problem}</span>
  {/if}
  <button type="submit" class="menu-item w-auto self-end" disabled={disabled || timestamp === null || problem !== null}>{applyLabel}</button>
</form>
