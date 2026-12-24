<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import X from "@lucide/svelte/icons/x";
  import { Temporal } from "@js-temporal/polyfill";
  import type { ChatRecurrenceSpec, ChatScheduledMessageId, ChatScheduledMessageRead } from "$lib/chat/contracts";
  import {
    chatRecurrenceFromRepeat,
    chatRepeatFromRecurrence,
    chatScheduleIsFuture,
    chatScheduleSuggestions,
    chatScheduleUtc,
    defaultChatScheduleSelection,
    type ChatScheduleSelection,
    type ChatScheduleSuggestion,
    type ChatRepeatSelection,
  } from "$lib/chat/composer/message-scheduling";
  import { chatRecurrenceSummary } from "$lib/chat/composer/recurrence-presentation";
  import MiniDatePicker from "$lib/components/ui/MiniDatePicker.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import TimePicker from "$lib/components/ui/TimePicker.svelte";
  import ClockTimePickerDialog from "$lib/components/ui/ClockTimePickerDialog.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import { formatTimeLabel } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { localTimezone } from "$lib/stores/calendar/event-payloads";
  import { useChat } from "$lib/stores/chat.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { keepInViewport } from "$lib/utils/keep-in-viewport";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import ChatScheduledMessagePreview from "./ChatScheduledMessagePreview.svelte";
  import ChatScheduleRepeatControl from "./ChatScheduleRepeatControl.svelte";

  type ScheduleMenuMode = "choose" | "manage";

  let {
    mode = "choose",
    align = "left",
    selectedScheduledFor = null,
    selectedRecurrence = null,
    startCustom = false,
    allowClear = true,
    persistent = false,
    scheduledMessages = [],
    disabled = false,
    onSelect = () => {},
    onClear = () => {},
    onClose = () => {},
    onMessagesChange = () => {},
    onEdit,
  }: {
    mode?: ScheduleMenuMode;
    align?: "left" | "right";
    selectedScheduledFor?: string | null;
    /** Repeat rule of the current selection; it is sent unchanged until the person changes the time or the repeat choice. */
    selectedRecurrence?: ChatRecurrenceSpec | null;
    /** Opens on the date and time view instead of the quick suggestions. */
    startCustom?: boolean;
    /** Offers clearing the selection to send immediately. */
    allowClear?: boolean;
    /** Stays open after a choice, and a repeat change applies to the selected time at once. */
    persistent?: boolean;
    scheduledMessages?: ChatScheduledMessageRead[];
    /** Turns off every choice, and in the manage mode the send and retry actions, which a person who may not post cannot use. */
    disabled?: boolean;
    onSelect?: (scheduledFor: string, recurrence: ChatRecurrenceSpec | null) => void;
    onClear?: () => void;
    onClose?: () => void;
    onMessagesChange?: (messages: ChatScheduledMessageRead[]) => void;
    /** Loads a scheduled message into the composer for editing; manage mode offers no edit action without it. */
    onEdit?: (message: ChatScheduledMessageRead) => void;
  } = $props();

  const chat = useChat();
  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const initialNow = Temporal.Now.plainDateTimeISO();
  const initialSelection = defaultChatScheduleSelection(initialNow);
  const TIME_PICKER_PANEL_WIDTH = 160;
  const TIME_PICKER_PANEL_HEIGHT = 200;
  const TIME_PICKER_PANEL_MIN_HEIGHT = 96;
  const FLOATING_PANEL_GAP = 6;
  const FLOATING_PANEL_MARGIN = 8;

  let customScheduleOpen = $state(untrack(() => startCustom));
  let scheduleTimePickerOpen = $state(false);
  let scheduleTimeTrigger = $state<HTMLButtonElement | undefined>();
  let scheduleDate = $state(initialSelection.date);
  let scheduleTime = $state(initialSelection.time);
  let scheduleToday = $state(initialNow.toPlainDate().toString());
  let scheduleSuggestions = $state<ChatScheduleSuggestion[]>(chatScheduleSuggestions(initialNow));
  let pendingMessageIds = $state<Set<ChatScheduledMessageId>>(new Set());
  let error = $state<string | null>(null);
  let repeat = $state(untrack(() => chatRepeatFromRecurrence(selectedRecurrence)));
  let repeatTouched = $state(false);

  const customScheduledFor = $derived(chatScheduleUtc(
    { date: scheduleDate, time: scheduleTime },
    localTimezone(),
  ));
  const customScheduleValid = $derived(chatScheduleIsFuture(customScheduledFor));
  const keepsSelectedRecurrence = $derived(
    !repeatTouched && selectedRecurrence !== null && sameMinute(customScheduledFor, selectedScheduledFor),
  );
  const repeatSummary = $derived.by(() => {
    const spec = keepsSelectedRecurrence
      ? selectedRecurrence
      : chatRecurrenceFromRepeat(repeat, { date: scheduleDate, time: scheduleTime }, localTimezone());
    if (!spec || (!customScheduleOpen && !keepsSelectedRecurrence && spec.rule.kind === "fixed_time")) return null;
    return chatRecurrenceSummary(spec, {
      t,
      locale: localization.locale,
      timeFormat: preferences.calendarTimeFormat,
      localTimeZone: localTimezone(),
    });
  });

  onMount(() => {
    const now = Temporal.Now.plainDateTimeISO();
    const defaults = selectionFromInstant(selectedScheduledFor) ?? defaultChatScheduleSelection(now);
    scheduleDate = defaults.date;
    scheduleTime = defaults.time;
    scheduleToday = now.toPlainDate().toString();
    scheduleSuggestions = chatScheduleSuggestions(now);
  });

  function selectionFromInstant(value: string | null): ChatScheduleSelection | null {
    if (!value) return null;
    try {
      const local = Temporal.Instant.from(value).toZonedDateTimeISO(localTimezone()).toPlainDateTime();
      return {
        date: local.toPlainDate().toString(),
        time: `${String(local.hour).padStart(2, "0")}:${String(local.minute).padStart(2, "0")}`,
      };
    } catch {
      return null;
    }
  }

  function scheduleSuggestionLabel(kind: ChatScheduleSuggestion["kind"]): string {
    if (kind === "later_today") return t("chat.organization.laterToday");
    if (kind === "tomorrow_morning") return t("chat.organization.tomorrowMorning");
    return t("chat.organization.mondayMorning");
  }

  function formatLocalSchedule(date: string, time: string): string {
    const value = new Date(`${date}T${time}:00`);
    if (!Number.isFinite(value.getTime())) return `${date} ${time}`;
    const dateLabel = new Intl.DateTimeFormat(localization.locale, {
      weekday: "short",
      month: "short",
      day: "numeric",
    }).format(value);
    return `${dateLabel}, ${formatTimeLabel(time, preferences.calendarTimeFormat)}`;
  }

  /** Whether two instants fall in the same minute, so a proposed time with seconds still matches its picker value. */
  function sameMinute(left: string | null, right: string | null): boolean {
    if (!left || !right) return false;
    try {
      const minute = (value: string) => Math.floor(Temporal.Instant.from(value).epochMilliseconds / 60_000);
      return minute(left) === minute(right);
    } catch {
      return false;
    }
  }

  /** The rule a selection sends: the selected rule while untouched, else the one the repeat control builds. */
  function recurrenceFor(selection: ChatScheduleSelection, scheduledFor: string): ChatRecurrenceSpec | null | undefined {
    if (!repeatTouched && selectedRecurrence !== null && sameMinute(scheduledFor, selectedScheduledFor)) {
      return selectedRecurrence;
    }
    if (repeat.choice === "none") return null;
    return chatRecurrenceFromRepeat(repeat, selection, localTimezone()) ?? undefined;
  }

  /** Updates the repeat choice; a persistent menu outside the custom view applies it to the selected time at once. */
  function changeRepeat(next: ChatRepeatSelection): void {
    repeat = next;
    repeatTouched = true;
    error = null;
    if (!persistent || customScheduleOpen || disabled || !selectedScheduledFor) return;
    const selection = selectionFromInstant(selectedScheduledFor);
    if (!selection) return;
    const recurrence = recurrenceFor(selection, selectedScheduledFor);
    if (recurrence === undefined) {
      error = t("chat.organization.repeat.invalid");
      return;
    }
    onSelect(selectedScheduledFor, recurrence);
  }

  function isSelected(selection: ChatScheduleSelection): boolean {
    const scheduledFor = chatScheduleUtc(selection, localTimezone());
    return scheduledFor !== null && scheduledFor === selectedScheduledFor;
  }

  function selectSchedule(selection: ChatScheduleSelection): void {
    if (disabled) return;
    const scheduledFor = chatScheduleUtc(selection, localTimezone());
    if (scheduledFor === null || !chatScheduleIsFuture(scheduledFor)) {
      error = t("chat.organization.invalidScheduleTime");
      return;
    }
    const recurrence = recurrenceFor(selection, scheduledFor);
    if (recurrence === undefined) {
      error = t("chat.organization.repeat.invalid");
      return;
    }
    error = null;
    scheduleDate = selection.date;
    scheduleTime = selection.time;
    customScheduleOpen = false;
    scheduleTimePickerOpen = false;
    onSelect(scheduledFor, recurrence);
    if (!persistent) onClose();
  }

  function clearSchedule(): void {
    repeat = chatRepeatFromRecurrence(null);
    repeatTouched = false;
    error = null;
    onClear();
    if (!persistent) onClose();
  }

  async function cancelScheduledMessage(id: ChatScheduledMessageId): Promise<void> {
    if (pendingMessageIds.has(id)) return;
    pendingMessageIds = new Set([...pendingMessageIds, id]);
    error = null;
    try {
      await chat.cancelScheduledOrganizationalMessage(id);
      const remaining = scheduledMessages.filter((message) => message.id !== id);
      onMessagesChange(remaining);
      if (remaining.length === 0) onClose();
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.scheduleAction"));
    } finally {
      pendingMessageIds = new Set([...pendingMessageIds].filter((messageId) => messageId !== id));
    }
  }

  async function retryScheduledMessage(id: ChatScheduledMessageId): Promise<void> {
    if (pendingMessageIds.has(id)) return;
    pendingMessageIds = new Set([...pendingMessageIds, id]);
    error = null;
    try {
      const retried = await chat.retryScheduledOrganizationalMessage(id);
      onMessagesChange(scheduledMessages.map((message) => message.id === id ? retried : message));
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.scheduleAction"));
      throw cause;
    } finally {
      pendingMessageIds = new Set([...pendingMessageIds].filter((messageId) => messageId !== id));
    }
  }

  async function sendScheduledMessageNow(id: ChatScheduledMessageId): Promise<void> {
    if (pendingMessageIds.has(id)) return;
    pendingMessageIds = new Set([...pendingMessageIds, id]);
    error = null;
    try {
      await chat.sendScheduledOrganizationalMessageNow(id);
      const remaining = scheduledMessages.filter((message) => message.id !== id);
      onMessagesChange(remaining);
      if (remaining.length === 0) onClose();
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.scheduleAction"));
    } finally {
      pendingMessageIds = new Set([...pendingMessageIds].filter((messageId) => messageId !== id));
    }
  }

  function positionTimePickerPanel(node: HTMLElement) {
    function updatePosition(): void {
      if (!scheduleTimeTrigger) return;
      const triggerRect = scheduleTimeTrigger.getBoundingClientRect();
      const viewportWidth = window.innerWidth;
      const viewportHeight = window.innerHeight;
      const usableHeight = Math.max(0, viewportHeight - FLOATING_PANEL_MARGIN * 2);
      const preferredHeight = Math.min(TIME_PICKER_PANEL_HEIGHT, usableHeight);
      const minimumHeight = Math.min(TIME_PICKER_PANEL_MIN_HEIGHT, usableHeight);
      const belowTop = triggerRect.bottom + FLOATING_PANEL_GAP;
      const aboveBottom = triggerRect.top - FLOATING_PANEL_GAP;
      const belowSpace = Math.max(0, viewportHeight - FLOATING_PANEL_MARGIN - belowTop);
      const aboveSpace = Math.max(0, aboveBottom - FLOATING_PANEL_MARGIN);
      const preferBelow = belowSpace >= preferredHeight || belowSpace >= aboveSpace;
      const availableHeight = preferBelow ? belowSpace : aboveSpace;
      const maxHeight = Math.max(minimumHeight, Math.min(preferredHeight, availableHeight || usableHeight));
      const panelWidth = node.offsetWidth || TIME_PICKER_PANEL_WIDTH;
      const left = Math.max(
        FLOATING_PANEL_MARGIN,
        Math.min(triggerRect.left, viewportWidth - panelWidth - FLOATING_PANEL_MARGIN),
      );
      const unclampedTop = preferBelow ? belowTop : aboveBottom - maxHeight;
      const top = Math.max(
        FLOATING_PANEL_MARGIN,
        Math.min(unclampedTop, viewportHeight - FLOATING_PANEL_MARGIN - maxHeight),
      );
      node.style.left = `${Math.round(left)}px`;
      node.style.top = `${Math.round(top)}px`;
      node.style.setProperty("--chat-schedule-time-picker-max-height", `${Math.round(maxHeight)}px`);
    }

    const frame = requestAnimationFrame(updatePosition);
    window.addEventListener("resize", updatePosition);
    window.addEventListener("scroll", updatePosition, true);
    return {
      destroy() {
        cancelAnimationFrame(frame);
        window.removeEventListener("resize", updatePosition);
        window.removeEventListener("scroll", updatePosition, true);
      },
    };
  }
</script>

<div use:keepInViewport class:align-right={align === "right"} class:manage={mode === "manage"} class="schedule-menu surface-floating surface-floating-body w-floating" role="dialog" aria-label={mode === "manage" ? t("chat.organization.scheduledMessages") : t("chat.organization.scheduleMessage")}>
  {#if mode === "manage"}
    <div class="schedule-header">
      <strong>{t("chat.organization.scheduledMessagesCount", scheduledMessages.length)}</strong>
      <button class="header-icon" type="button" aria-label={t("chat.organization.closeScheduledMessages")} onclick={onClose}><X size={14} /></button>
    </div>
    <div class="scheduled-list" use:scrollEdgeFadeAction>
      {#each scheduledMessages as scheduled (scheduled.id)}
        <ChatScheduledMessagePreview
          message={scheduled}
          pending={pendingMessageIds.has(scheduled.id)}
          onSendNow={disabled ? undefined : () => { void sendScheduledMessageNow(scheduled.id); }}
          onRetry={disabled ? undefined : () => retryScheduledMessage(scheduled.id)}
          onCancel={() => { void cancelScheduledMessage(scheduled.id); }}
          onEdit={onEdit ? () => { onEdit(scheduled); onClose(); } : undefined}
          onActionError={(cause) => { error = chatErrorMessage(cause, t("chatErrors.actions.scheduleAction")); }}
        />
      {/each}
    </div>
  {:else}
    <div class="schedule-header">
      {#if customScheduleOpen}
        <button class="header-icon" type="button" aria-label={t("chat.organization.backToScheduleOptions")} onclick={() => { customScheduleOpen = false; scheduleTimePickerOpen = false; }}><ChevronLeft size={14} /></button>
      {/if}
      <strong>{t("chat.organization.scheduleMessage")}</strong>
      {#if allowClear && selectedScheduledFor && !customScheduleOpen}
        <button class="clear-schedule" type="button" onclick={clearSchedule}>{t("chat.organization.sendNowInstead")}</button>
      {/if}
    </div>
    {#if customScheduleOpen}
      <div class="custom-schedule">
        <MiniDatePicker
          selectedDate={scheduleDate}
          minDate={scheduleToday}
          small
          highlightMode="day"
          activeHighlight="primary"
          onSelect={(date) => { scheduleDate = date; }}
          onCancel={() => { customScheduleOpen = false; scheduleTimePickerOpen = false; }}
        />
        <button
          bind:this={scheduleTimeTrigger}
          type="button"
          class="schedule-time-button"
          aria-haspopup="dialog"
          aria-expanded={scheduleTimePickerOpen}
          onclick={() => { scheduleTimePickerOpen = !scheduleTimePickerOpen; }}
        >
          <Clock3 size={13} />
          <span>{formatTimeLabel(scheduleTime, preferences.calendarTimeFormat)}</span>
        </button>
        {#if scheduleTimePickerOpen && TOUCH_PICKERS}
          <ClockTimePickerDialog
            value={scheduleTime}
            label={t("chat.organization.chooseTime")}
            onSelect={(time) => { scheduleTime = time; scheduleTimePickerOpen = false; }}
            onCancel={() => { scheduleTimePickerOpen = false; }}
          />
        {:else if scheduleTimePickerOpen}
          <div
            use:portal
            use:positionTimePickerPanel
            data-app-floating-surface
            class="schedule-time-picker surface-floating fixed z-100 w-40 overflow-hidden"
            role="dialog"
            aria-label={t("chat.organization.chooseTime")}
          >
            <TimePicker
              currentTime={scheduleTime}
              activeTime={scheduleTime}
              scrollTime={scheduleTime}
              focusOnOpen
              onSelect={(time) => { scheduleTime = time; scheduleTimePickerOpen = false; }}
              onCancel={() => { scheduleTimePickerOpen = false; }}
            />
          </div>
        {/if}
        <ChatScheduleRepeatControl {repeat} summary={repeatSummary} {disabled} onChange={changeRepeat} />
        <button
          type="button"
          class="schedule-submit"
          disabled={disabled || !customScheduleValid}
          onclick={() => selectSchedule({ date: scheduleDate, time: scheduleTime })}
        >{t("chat.organization.useScheduleTime")}</button>
      </div>
    {:else}
      <div class="schedule-choices">
        {#each scheduleSuggestions as suggestion (suggestion.kind)}
          {@const selected = isSelected(suggestion)}
          <button type="button" class="menu-item" disabled={disabled} aria-pressed={selected} onclick={() => selectSchedule(suggestion)}>
            <span class="choice-copy"><span>{scheduleSuggestionLabel(suggestion.kind)}</span><span class="text-panel-detail text-muted-foreground">{formatLocalSchedule(suggestion.date, suggestion.time)}</span></span>
            {#if selected}<Check size={14} />{/if}
          </button>
        {/each}
        <button type="button" class="menu-item" onclick={() => { customScheduleOpen = true; }}>
          <span class="choice-copy">{t("chat.organization.customDateTime")}</span>
          {#if selectedScheduledFor && !scheduleSuggestions.some(isSelected)}<Check size={14} />{/if}
        </button>
      </div>
      <div class="menu-separator" role="separator"></div>
      <ChatScheduleRepeatControl
        {repeat}
        summary={repeatSummary}
        {disabled}
        unavailableReason={selectedScheduledFor || !persistent ? null : t("chat.organization.repeat.needsSchedule")}
        onChange={changeRepeat}
      />
    {/if}
  {/if}
  {#if error}<Notice class="schedule-error" message={error} />{/if}
</div>

<style>
  .schedule-menu { position:absolute; z-index:70; bottom:calc(100% + 0.35rem); left:0; max-width:calc(100vw - 1rem); max-height:min(30rem,calc(100vh - 1rem)); }
  .schedule-menu.align-right { right:0; left:auto; }
  .schedule-menu.manage { width:min(36rem,calc(100vw - 1rem)); }
  .schedule-header { display:flex; min-height:2rem; align-items:center; gap:0.35rem; padding:0.2rem 0.35rem 0.35rem; }
  .schedule-header strong { min-width:0; flex:1; font-weight:600; }
  .header-icon { display:grid; width:1.65rem; height:1.65rem; place-items:center; border-radius:var(--floating-item-radius); color:var(--muted-foreground); }
  .header-icon:hover { background:var(--accent); color:var(--foreground); }
  .clear-schedule { flex:0 0 auto; border-radius:var(--floating-item-radius); padding:0.25rem 0.35rem; color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
  .clear-schedule:hover { background:var(--accent); color:var(--foreground); }
  .schedule-choices { display:grid; gap:0.1rem; }
  .choice-copy { display:grid; min-width:0; flex:1 1 0%; gap:0.05rem; }
  .custom-schedule { display:grid; gap:0.4rem; padding:0.15rem 0.25rem 0.3rem; }
  .schedule-time-button { display:flex; min-height:var(--panel-row-height); align-items:center; gap:0.5rem; border-radius:var(--floating-item-radius); padding:0.25rem 0.5rem; color:var(--muted-foreground); text-align:left; }
  .schedule-time-button:hover,.schedule-time-button[aria-expanded="true"] { background:var(--accent); color:var(--foreground); }
  .schedule-submit { min-height:var(--panel-row-height); border-radius:var(--floating-item-radius); background:var(--primary); color:var(--primary-foreground); font-weight:600; }
  .schedule-submit:disabled { opacity:0.45; }
  /* The hover toolbar rises above its row's header, so the list keeps that rise inside its own scroll viewport for the first row; the header gives up its bottom padding to keep the spacing even. */
  .manage .schedule-header { padding-bottom:0; }
  .scheduled-list { max-height:min(28rem,calc(100vh - 7rem)); overflow-y:auto; overscroll-behavior:contain; padding-top:0.6rem; }
  .schedule-menu :global(.schedule-error) { padding:0.4rem 0.35rem 0.2rem; font-size:var(--panel-detail-font-size); }
  :global(.schedule-time-picker .time-picker-scroll) { max-height:var(--chat-schedule-time-picker-max-height,12.5rem); }
</style>
