<script lang="ts">
  import { tick } from "svelte";
  import BellPlus from "@lucide/svelte/icons/bell-plus";
  import Check from "@lucide/svelte/icons/check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { earliestPickableDate } from "$lib/components/sharing/end-date";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import DateTimeEditor from "$lib/components/ui/DateTimeEditor.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { activateModalFocus, captureFocusOrigin } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import {
    normalizeQuickNoteReminders,
    quickNoteReminderAt,
    quickNoteReminderDateLabel,
    quickNoteReminderLabel,
    quickNoteReminderPresets,
    quickNoteReminderTimeLabel,
    suggestedQuickNoteReminder,
    type QuickNoteReminderLabelContext,
    type QuickNoteReminderPreset,
    type QuickNoteReminderWallTime,
  } from "$lib/quick-notes/reminders";
  import { QUICK_NOTE_MAX_REMINDERS } from "$lib/quick-notes/types";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { menuFocusIndex } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { pickFixedPopoverTop, type PopoverSide } from "$lib/utils/select-popover-position";

  /**
   * The bell beside a Quick note's tag button: a panel of reminder times that stays open so several can be set, with
   * this evening, tomorrow morning, and next Monday morning as quick choices and a date and time picker for any other
   * time, which replaces the choices in the floating panel and opens as a dialog over the phone sheet. Each choice toggles at once; the owner saves the change.
   */
  let {
    reminders,
    onAdd,
    onRemove,
    shortcut,
    buttonClass = "",
    mobileLayout = false,
    side = "below",
  }: {
    /** The note's reminder times as Unix milliseconds. */
    reminders: readonly number[];
    onAdd: (remindAtMs: number) => void;
    onRemove: (remindAtMs: number) => void;
    /** The shortcut that opens the picker, which the tooltip shows. */
    shortcut?: string;
    buttonClass?: string;
    mobileLayout?: boolean;
    /** The side of the button the floating panel opens on while it fits there. */
    side?: PopoverSide;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  /** Whether Android delivers the reminders, which needs its notification permission. */
  const androidDelivery = BUILD_PLATFORM_PROFILE.platform === "android";
  let permissionAsked = false;

  /** Asks for Android's notification permission once, when the first reminder is added, so reminders can show. */
  async function askNotificationPermission(): Promise<void> {
    if (!androidDelivery || permissionAsked) return;
    permissionAsked = true;
    try {
      const access = await import("$lib/scheduling/mobile-notification-access");
      const status = await access.mobileNotificationAccessStatus();
      if (status.permission === "prompt") await access.requestMobileNotificationPermission();
    } catch (error: unknown) {
      console.warn("Android notification permission could not be requested", error);
    }
  }

  function add(remindAtMs: number): void {
    onAdd(remindAtMs);
    void askNotificationPermission();
  }

  let open = $state(false);
  let custom = $state(false);
  let button = $state<HTMLButtonElement | null>(null);
  /** The first choice the panel can take, which receives focus when it opens. */
  let firstOption: HTMLButtonElement | null = null;
  let customOption = $state<HTMLButtonElement | null>(null);
  let backButton = $state<HTMLButtonElement | null>(null);
  let picker = $state<HTMLDivElement | null>(null);
  let returnToOrigin: (() => void) | null = null;
  let anchor: DOMRect | null = null;
  let left = $state(8);
  let top = $state(8);
  /** The moment the open panel reads its choices from, refreshed when it opens and before each pick. */
  let nowMs = $state(Date.now());
  let draft = $state<QuickNoteReminderWallTime>({ date: "", time: "" });
  let problem = $state<string | null>(null);

  const sorted = $derived(normalizeQuickNoteReminders(reminders));
  const atLimit = $derived(sorted.length >= QUICK_NOTE_MAX_REMINDERS);
  const presets = $derived(quickNoteReminderPresets(nowMs, timeZone));
  /** Set reminders that no quick choice names, so they still show and can be removed. */
  const others = $derived(sorted.filter((time) => !presets.some((preset) => preset.atMs === time)));
  const labelContext = $derived<QuickNoteReminderLabelContext>({
    locale: localization.locale,
    timeZone,
    timeFormat: preferences.calendarTimeFormat,
    t,
    nowMs,
  });

  function presetLabel(preset: QuickNoteReminderPreset): string {
    if (preset.kind === "laterToday") return t("quickNotes.reminder.laterToday");
    if (preset.kind === "tomorrow") return t("quickNotes.reminder.tomorrow");
    return t("quickNotes.reminder.nextWeek");
  }

  function presetDetail(preset: QuickNoteReminderPreset): string {
    const time = quickNoteReminderTimeLabel(preset.atMs, labelContext);
    return preset.kind === "nextWeek" ? `${quickNoteReminderDateLabel(preset.atMs, labelContext)}, ${time}` : time;
  }

  /** Places the picker against its button, on the other side when the rendered height does not fit on the given one. */
  function place(): void {
    if (!anchor || !picker || mobileLayout) return;
    const height = picker.getBoundingClientRect().height;
    left = Math.min(Math.max(8, anchor.left), Math.max(8, window.innerWidth - FLOATING_WIDTH.lg - 8));
    top = pickFixedPopoverTop(anchor, height, window.innerHeight, side);
  }

  async function openPicker(): Promise<void> {
    if (!button) return;
    anchor = button.getBoundingClientRect();
    nowMs = Date.now();
    custom = false;
    open = true;
    await tick();
    place();
    firstOption = picker?.querySelector<HTMLButtonElement>("button:not(:disabled)") ?? null;
    firstOption?.focus();
  }

  function closePicker(): void {
    open = false;
    custom = false;
    problem = null;
    const returnFocus = returnToOrigin ?? (() => button?.focus());
    returnToOrigin = null;
    void tick().then(returnFocus);
  }

  /** Opens the picker for its shortcut; closing it gives the keyboard back to what had it. */
  export function openFromShortcut(): void {
    if (open) return;
    returnToOrigin = captureFocusOrigin();
    void openPicker();
  }

  /** Sets a quick choice, or removes it when it is already set. A choice the clock has passed is dropped. */
  function togglePreset(preset: QuickNoteReminderPreset): void {
    if (sorted.includes(preset.atMs)) {
      onRemove(preset.atMs);
      return;
    }
    nowMs = Date.now();
    if (preset.atMs <= nowMs || atLimit) return;
    add(preset.atMs);
  }

  async function showCustom(): Promise<void> {
    nowMs = Date.now();
    draft = suggestedQuickNoteReminder(nowMs, timeZone);
    problem = null;
    custom = true;
    await tick();
    backButton?.focus();
  }

  async function showList(): Promise<void> {
    custom = false;
    problem = null;
    await tick();
    customOption?.focus();
  }

  function pickDraft(next: QuickNoteReminderWallTime): void {
    draft = next;
    problem = null;
  }

  /** Adds the custom time and returns to the list, or shows why it can't be used. */
  function addCustom(): void {
    const at = quickNoteReminderAt(draft, timeZone);
    if (at === null) return;
    if (at <= Date.now()) {
      problem = t("quickNotes.reminder.passed");
      return;
    }
    if (!sorted.includes(at)) {
      if (atLimit) {
        problem = t("quickNotes.reminder.limit", QUICK_NOTE_MAX_REMINDERS);
        return;
      }
      add(at);
    }
    void showList();
  }

  /** Steps through the reminder times with the arrow keys. The date and time editor has its own keys. */
  function moveBetweenRows(event: KeyboardEvent): void {
    if (custom || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const rows = [...(picker?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const next = menuFocusIndex(event.key, rows.findIndex((row) => row === document.activeElement), rows.length);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    rows[next]?.focus();
  }

  function handlePickerKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") {
      moveBetweenRows(event);
      return;
    }
    // The time list inside the custom view closes itself first.
    const dialog = event.target instanceof Element ? event.target.closest("[role='dialog']") : null;
    if (dialog && dialog !== picker && picker?.contains(dialog)) return;
    event.preventDefault();
    event.stopPropagation();
    if (custom) void showList();
    else closePicker();
  }

  const pickerStyle = $derived(`left: ${left}px; top: ${top}px;`);

  // On phones the bottom sheet owns Back, Escape, and focus.
  $effect(() => {
    if (!open || mobileLayout) return;
    const deactivateFocus = picker ? activateModalFocus(picker, firstOption) : () => undefined;
    // The custom view changes the height, so a picker above its button stays against it.
    const observer = picker ? new ResizeObserver(place) : null;
    if (picker) observer?.observe(picker);
    window.addEventListener("keydown", handlePickerKeydown, true);
    return () => {
      deactivateFocus();
      observer?.disconnect();
      window.removeEventListener("keydown", handlePickerKeydown, true);
    };
  });
</script>

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  aria-label={t("quickNotes.reminder.add")}
  title={shortcut ? t("common.withShortcut", t("quickNotes.reminder.add"), formatShortcut(shortcut)) : t("quickNotes.reminder.add")}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => { if (open) closePicker(); else void openPicker(); }}
>
  <BellPlus class="size-4" strokeWidth={1.5} aria-hidden="true" />
</button>

{#snippet customEditor()}
  <DateTimeEditor
    selectedDate={draft.date}
    time={draft.time}
    timeLabel={t("quickNotes.reminder.time")}
    minDate={earliestPickableDate(nowMs, timeZone)}
    error={problem}
    timeZClass="z-110"
    onPickDay={(date) => pickDraft({ ...draft, date })}
    onPickTime={(time) => pickDraft({ ...draft, time })}
    onCancel={() => void showList()}
  />
{/snippet}

{#snippet content()}
  {#if custom && !mobileLayout}
    <div class="surface-floating-body flex shrink-0 items-center gap-1 border-b border-border">
      <button bind:this={backButton} type="button" class="menu-item min-w-0 flex-1" onclick={() => void showList()}>
        <ChevronLeft class="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("quickNotes.reminder.custom")}</span>
      </button>
    </div>
    <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto overscroll-contain">
      {@render customEditor()}
    </div>
    <div class="surface-floating-body flex shrink-0 justify-end border-t border-border">
      <button type="button" class="row-text-action row-text-action-primary" disabled={draft.date === "" || draft.time === ""} onclick={addCustom}>
        {t("quickNotes.reminder.save")}
      </button>
    </div>
  {:else}
    <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto overscroll-contain">
      {#each presets as preset (preset.kind)}
        {@const selected = sorted.includes(preset.atMs)}
        <button type="button" class="menu-item" aria-pressed={selected} disabled={!selected && atLimit} onclick={() => togglePreset(preset)}>
          <span class="flex size-3.5 shrink-0 items-center justify-center" aria-hidden="true">
            {#if selected}<Check class="size-3.5" strokeWidth={1.5} />{/if}
          </span>
          <span class="min-w-0 flex-1 truncate">{presetLabel(preset)}</span>
          <span class="shrink-0 text-panel-detail text-muted-foreground">{presetDetail(preset)}</span>
        </button>
      {/each}
      {#each others as time (time)}
        <button type="button" class="menu-item" aria-pressed="true" onclick={() => onRemove(time)}>
          <span class="flex size-3.5 shrink-0 items-center justify-center" aria-hidden="true"><Check class="size-3.5" strokeWidth={1.5} /></span>
          <span class={["min-w-0 flex-1 truncate", time <= nowMs && "text-muted-foreground line-through"]}>{quickNoteReminderLabel(time, labelContext)}</span>
        </button>
      {/each}
    </div>
    <div class="surface-floating-body shrink-0 border-t border-border">
      <button bind:this={customOption} type="button" class="menu-item" disabled={atLimit} onclick={() => void showCustom()}>
        <span class="size-3.5 shrink-0" aria-hidden="true"></span>
        <span class="min-w-0 flex-1 truncate">{t("quickNotes.reminder.custom")}</span>
        <ChevronRight class="size-3.5 shrink-0 text-muted-foreground" strokeWidth={1.5} aria-hidden="true" />
      </button>
    </div>
  {/if}
{/snippet}

{#if open && mobileLayout}
  <BottomSheet label={t("quickNotes.reminder.add")} onClose={closePicker} rootAttributes={{ "data-floating-root": true }}>
    <div class="flex min-h-0 flex-col">{@render content()}</div>
  </BottomSheet>
  {#if custom}
    <PickerDialog label={t("quickNotes.reminder.custom")} onClose={() => void showList()}>
      <div data-app-shortcuts="ignore">{@render customEditor()}</div>
      <div class="mt-3 flex items-center justify-end gap-1">
        <button type="button" class="min-h-12 rounded-full px-4 text-[0.933333rem] font-medium text-muted-foreground active:bg-accent" onclick={() => void showList()}>{t("common.cancel")}</button>
        <button type="button" class="min-h-12 rounded-full px-4 text-[0.933333rem] font-medium text-foreground active:bg-accent disabled:opacity-45" disabled={draft.date === "" || draft.time === ""} onclick={addCustom}>{t("quickNotes.reminder.save")}</button>
      </div>
    </PickerDialog>
  {/if}
{:else if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div use:portal class="fixed inset-0 z-90" aria-hidden="true" onclick={closePicker}></div>
  <div
    bind:this={picker}
    use:portal
    class="surface-floating fixed z-100 flex max-h-[min(30rem,calc(100vh-1rem))] w-floating-lg flex-col overflow-hidden"
    style={pickerStyle}
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={t("quickNotes.reminder.add")}
    data-floating-root
  >
    {@render content()}
  </div>
{/if}
