<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import DateTimeEditor from "$lib/components/ui/DateTimeEditor.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    notesDatabaseDateBoundaryParts,
    notesDatabaseDateHasTime,
    notesDatabaseDateWithDay,
    notesDatabaseDateWithEnd,
    notesDatabaseDateWithoutTime,
    notesDatabaseDateWithTime,
    notesDatabaseDateWithTimeZone,
    notesDatabaseIsTimeZoneValid,
    type NotesDatabaseDateBoundaryKey,
    type NotesDatabaseDateValue,
  } from "$lib/notes/database/date";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import { anchoredPopover } from "$lib/utils/anchored-popover";

  /**
   * The floating date editor shared by database date values and date mentions: a calendar, a time, an optional end
   * date and time zone, and clearing. Every pick reports the whole next value at once; the owner saves it and passes
   * the value back.
   */
  let {
    anchor,
    id,
    label,
    value,
    formatBoundary,
    error = null,
    showTimeZone = true,
    clearLabel,
    extras,
    onCommit,
    onClose,
  }: {
    /** The control the editor opens from; the editor portals into its floating root. */
    anchor: HTMLElement | undefined;
    id: string;
    label: string;
    value: NotesDatabaseDateValue | null;
    /** The text of one boundary, spelled like the value it belongs to. */
    formatBoundary: (boundary: string) => string;
    error?: string | null;
    showTimeZone?: boolean;
    clearLabel?: string;
    /** Rows shown below the end date switch, such as a format or reminder choice. */
    extras?: Snippet;
    onCommit: (next: NotesDatabaseDateValue | null) => void;
    /** Close the editor; `refocus` is true when focus should return to the anchor's editing surface. */
    onClose: (refocus: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  let panel: HTMLDivElement | undefined = $state();
  let timePanel: HTMLDivElement | undefined = $state();
  let active = $state<NotesDatabaseDateBoundaryKey>("start");
  let zone = $state("");
  let zoneInvalid = $state(false);

  const range = $derived(value?.end != null);
  const activeKey = $derived<NotesDatabaseDateBoundaryKey>(range ? active : "start");
  const activeBoundary = $derived(value ? value[activeKey] ?? value.start : null);
  const activeParts = $derived(activeBoundary ? notesDatabaseDateBoundaryParts(activeBoundary) : null);
  const timed = $derived(notesDatabaseDateHasTime(value));
  const floatingRoot = $derived(anchor?.closest<HTMLElement>("[data-floating-root]") ?? "body");
  const boundaries = $derived<{ key: NotesDatabaseDateBoundaryKey; label: string }[]>([
    { key: "start", label: t("notes.databaseDateStart") },
    { key: "end", label: t("notes.databaseDateEnd") },
  ]);

  /** Show the saved zone whenever the value's zone changes, including a restore after a failed save. */
  $effect(() => {
    const saved = value?.time_zone ?? "";
    untrack(() => {
      zone = saved;
      zoneInvalid = false;
    });
  });

  /** Move focus into the calendar on the day being edited once the editor opens. */
  $effect(() => {
    if (!panel) return;
    const surface = panel;
    const day = untrack(() => activeParts?.date);
    void tick().then(() => {
      (surface.querySelector<HTMLButtonElement>(day ? `[data-date="${day}"]` : "[data-date][tabindex='0']")
        ?? surface.querySelector<HTMLButtonElement>("[data-date]"))?.focus({ preventScroll: true });
    });
  });

  function pickDay(day: string): void {
    onCommit(notesDatabaseDateWithDay(value, activeKey, day));
    if (range && activeKey === "start") active = "end";
  }

  function pickTime(time: string): void {
    if (!value) return;
    onCommit(notesDatabaseDateWithTime(value, activeKey, time));
  }

  function removeTime(): void {
    if (!value) return;
    onCommit(notesDatabaseDateWithoutTime(value));
  }

  function toggleEnd(enabled: boolean): void {
    if (!value) return;
    onCommit(notesDatabaseDateWithEnd(value, enabled));
    active = enabled ? "end" : "start";
  }

  /** Save a typed time zone once it names a real zone, or clear it when blank. */
  function saveZone(): void {
    if (!value) return;
    const typed = zone.trim();
    zoneInvalid = typed !== "" && !notesDatabaseIsTimeZoneValid(typed);
    if (zoneInvalid || typed === (value.time_zone ?? "")) return;
    onCommit(notesDatabaseDateWithTimeZone(value, typed));
  }

  function clear(): void {
    onCommit(null);
    onClose(true);
  }
</script>

{#snippet rangeBoundaries()}
  {#if value && range}
    <div class="mb-2 grid grid-cols-2 gap-1" role="group" aria-label={label}>
      {#each boundaries as { key, label: boundaryLabel } (key)}
        {@const boundary = value[key]}
        <button type="button" class={cn("field flex min-w-0 flex-col items-start text-left", activeKey === key && "border-primary")}
          aria-pressed={activeKey === key} onclick={() => { active = key; }}>
          <span class="text-panel-detail text-muted-foreground">{boundaryLabel}</span>
          <span class="w-full truncate">{boundary ? formatBoundary(boundary) : ""}</span>
        </button>
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet valueRows()}
  <label class="menu-item cursor-pointer justify-between">
    <span class="min-w-0 truncate">{t("notes.databaseDateEndDate")}</span>
    <Switch size="compact" checked={range} ariaLabel={t("notes.databaseDateEndDate")} onChange={toggleEnd} />
  </label>
  {@render extras?.()}
  {#if timed && showTimeZone}
    <label class="grid gap-1 px-2 pt-1">
      <span class="text-panel-detail text-muted-foreground">{t("notes.databaseDateTimeZone")}</span>
      <input class="field min-w-0" bind:value={zone} placeholder={t("notes.databaseDateZoneHint")} aria-invalid={zoneInvalid}
        maxlength={100} spellcheck="false" autocomplete="off" onchange={saveZone}
        onkeydown={(event) => { if (event.key === "Enter") { event.preventDefault(); saveZone(); } }} />
    </label>
    {#if zoneInvalid}<p class="px-2 text-panel-detail text-destructive" role="alert">{t("notes.databaseDateInvalidZone")}</p>{/if}
  {/if}
{/snippet}

{#snippet editorContent()}
  <DateTimeEditor
    selectedDate={activeParts?.date ?? ""}
    time={value ? activeParts?.time ?? null : null}
    timeLabel={t("notes.databaseDateAddTime")}
    rangeStartDate={range ? notesDatabaseDateBoundaryParts(value?.start ?? "")?.date : undefined}
    rangeEndDate={range ? notesDatabaseDateBoundaryParts(value?.end ?? "")?.date : undefined}
    timeSubject={range ? activeKey : undefined}
    clearLabel={clearLabel ?? t("notes.databaseDateClear")}
    removeTimeLabel={t("notes.databaseDateRemoveTime")}
    {error}
    bind:timePanel
    before={rangeBoundaries}
    extras={value ? valueRows : undefined}
    onPickDay={pickDay}
    onPickTime={pickTime}
    onRemoveTime={timed ? removeTime : undefined}
    onClear={value ? clear : undefined}
    onCancel={() => onClose(true)}
  />
{/snippet}

{#if TOUCH_PICKERS}
  <PickerDialog {label} onClose={() => onClose(true)}>
    <div {id} data-app-shortcuts="ignore">{@render editorContent()}</div>
  </PickerDialog>
{:else}
  <div bind:this={panel} use:portal={floatingRoot}
    use:anchoredPopover={{ anchor, inside: [timePanel], onOutside: () => onClose(false) }}
    {id} role="dialog" aria-label={label} tabindex="-1" data-app-floating-surface data-app-shortcuts="ignore"
    class="surface-floating fixed z-90 w-floating-sm overflow-auto p-2"
    onkeydowncapture={(event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      onClose(true);
    }}>
    {@render editorContent()}
  </div>
{/if}
