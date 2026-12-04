<script lang="ts">
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import DateTimeEditor from "$lib/components/ui/DateTimeEditor.svelte";
  import { dateTimeToTimestamp, timestampToDateTime, type LocalDateTime } from "./end-date";

  /**
   * The date editor for a sharing moment, such as when a person's access ends or when an invite code stops working,
   * read in the viewer's time zone. It is the Notes date editor's body: each day or time picked is saved at once, a day
   * picked before there is a moment takes the suggested time, and a moment `validate` refuses is not saved and shows
   * why in place. Days outside `minDate` and `maxDate` show disabled.
   */
  let {
    value,
    suggested,
    timeZone,
    timeLabel,
    minDate,
    maxDate,
    clearLabel,
    disabled = false,
    timePanel = $bindable(),
    validate,
    onPick,
    onClear,
    onCancel,
  }: {
    /** The moment now, or null when there is none. */
    value: UtcTimestamp | null;
    /** Where a new moment starts, for the part of it not picked yet. */
    suggested: LocalDateTime;
    timeZone: string;
    /** The time list's name. */
    timeLabel: string;
    minDate: string;
    maxDate?: string;
    clearLabel?: string;
    disabled?: boolean;
    timePanel?: HTMLDivElement | undefined;
    /** Why a moment can't be used, or null when it can. */
    validate: (timestamp: UtcTimestamp) => string | null;
    onPick: (timestamp: UtcTimestamp) => void;
    /** Removes the moment; without it there is no trash icon. */
    onClear?: () => void;
    onCancel: () => void;
  } = $props();

  /** The last moment picked here, shown until the editor closes even while its save is still on the way. */
  let picked = $state<LocalDateTime | null>(null);
  let problem = $state<string | null>(null);

  const shown = $derived(picked ?? (value === null ? null : timestampToDateTime(value, timeZone)));

  /** Saves the picked moment when `validate` takes it, or shows why not. */
  function commit(next: LocalDateTime): void {
    picked = next;
    const timestamp = dateTimeToTimestamp(next, timeZone);
    problem = timestamp === null ? null : validate(timestamp);
    if (timestamp !== null && problem === null) onPick(timestamp);
  }
</script>

<div class="w-floating-sm p-1">
  <DateTimeEditor
    selectedDate={shown?.date ?? ""}
    time={shown?.time ?? null}
    {timeLabel}
    {minDate}
    {maxDate}
    {clearLabel}
    error={problem}
    {disabled}
    timeZClass="z-110"
    bind:timePanel
    onPickDay={(date) => commit({ date, time: shown?.time ?? suggested.time })}
    onPickTime={(time) => commit({ date: shown?.date ?? suggested.date, time })}
    {onClear}
    {onCancel}
  />
</div>
