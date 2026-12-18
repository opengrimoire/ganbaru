<script lang="ts">
  import { onMount } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { readChatQuietPeriods, readChatQuietState, saveChatQuietPeriods } from "$lib/api/chat";
  import {
    CHAT_MAX_QUIET_WINDOWS,
    type ChatQuietStateRead,
    type ChatQuietWindow,
  } from "$lib/chat/contracts";
  import { chatLocalMinuteTime } from "$lib/chat/composer/message-scheduling";
  import {
    addChatQuietWindow,
    chatQuietTimeMinutes,
    removeChatQuietWindow,
    updateChatQuietWindow,
  } from "$lib/chat/composer/quiet-periods";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { announceChatQuietPeriodsSaved } from "$lib/chat/notifications/quiet-status.svelte";
  import { formatTimeLabel } from "$lib/calendar/utils";
  import ChatWeekdayToggles from "$lib/components/chat/composer/ChatWeekdayToggles.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { SETTINGS_ICON_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";

  /**
   * This device's quiet windows, during which repeating Chat messages wait. They never sync. Edits show at once and
   * save in the background, so the controls never wait or dim while a save runs.
   */
  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  let windows = $state<ChatQuietWindow[] | null>(null);
  let quietState = $state<ChatQuietStateRead | null>(null);
  let error = $state<string | null>(null);
  /** The windows the backend last confirmed, shown again when a save fails. */
  let confirmed: ChatQuietWindow[] = [];
  /** The newest edit not yet written; quick edits collapse into one write of the last. */
  let queued: ChatQuietWindow[] | null = null;
  /** The write loop in flight, so only one runs at a time. */
  let writing: Promise<void> | null = null;

  const quietStateLabel = $derived.by(() => {
    if (!quietState?.quiet) return null;
    const ends = quietState.endsAt
      ? formatDateTime(localization.locale, Date.parse(quietState.endsAt), { dateStyle: "medium", timeStyle: "short" })
      : null;
    if (quietState.reason === "focus") {
      return ends ? t("settings.chat.quietPeriods.quietFocusUntil", ends) : t("settings.chat.quietPeriods.quietFocus");
    }
    return ends ? t("settings.chat.quietPeriods.quietWindowUntil", ends) : t("settings.chat.quietPeriods.quietWindow");
  });

  onMount(() => {
    void load();
  });

  async function load(): Promise<void> {
    error = null;
    try {
      const [preferencesRead, state] = await Promise.all([readChatQuietPeriods(), readChatQuietState()]);
      windows = preferencesRead.windows;
      confirmed = preferencesRead.windows;
      quietState = state;
    } catch (cause: unknown) {
      error = chatErrorMessage(cause);
    }
  }

  /** Shows `next` at once and writes it after any write in flight. */
  function save(next: ChatQuietWindow[] | null): void {
    if (next === null) return;
    windows = next;
    queued = next;
    writing ??= writeQueued().finally(() => {
      writing = null;
    });
  }

  async function writeQueued(): Promise<void> {
    while (queued !== null) {
      const target = queued;
      queued = null;
      try {
        confirmed = (await saveChatQuietPeriods({ windows: target })).windows;
        error = null;
      } catch (cause: unknown) {
        error = chatErrorMessage(cause);
      }
      if (queued === null) windows = confirmed;
    }
    announceChatQuietPeriodsSaved();
    try {
      quietState = await readChatQuietState();
    } catch (cause: unknown) {
      error = chatErrorMessage(cause);
    }
  }

  function timeOptions(current: number): { value: string; label: string }[] {
    return chatQuietTimeMinutes(current).map((minute) => ({
      value: String(minute),
      label: formatTimeLabel(chatLocalMinuteTime(minute), preferences.calendarTimeFormat),
    }));
  }
</script>

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.chat.quietPeriods.heading")}</h2>
  {#if error}<Notice class="text-sm" message={error} onRetry={windows ? undefined : () => void load()} />{/if}
  {#if quietStateLabel}<p role="status" class="px-1 text-[0.8rem] text-muted-foreground">{quietStateLabel}</p>{/if}
  {#if windows}
    {#if windows.length === 0}
      <p class="px-1 text-[0.8rem] text-muted-foreground">{t("settings.chat.quietPeriods.empty")}</p>
    {:else}
      <ul class="quiet-windows">
        {#each windows as window, index (index)}
          <li class="quiet-window">
            <div class="quiet-days">
              <ChatWeekdayToggles
                mask={window.weekdays}
                label={t("settings.chat.quietPeriods.days")}
                onChange={(weekdays) => save(updateChatQuietWindow(windows ?? [], index, { weekdays }))}
              />
            </div>
            <div class="flex items-center gap-1.5 text-[0.8rem] text-muted-foreground">
              <Select
                inline
                class="w-24"
                ariaLabel={t("settings.chat.quietPeriods.from")}
                value={String(window.startMinute)}
                options={timeOptions(window.startMinute)}
                onChange={(value) => save(updateChatQuietWindow(windows ?? [], index, { startMinute: Number(value) }))}
              />
              <span aria-hidden="true">–</span>
              <Select
                inline
                class="w-24"
                ariaLabel={t("settings.chat.quietPeriods.to")}
                value={String(window.endMinute)}
                options={timeOptions(window.endMinute).filter((option) => option.value !== String(window.startMinute))}
                onChange={(value) => save(updateChatQuietWindow(windows ?? [], index, { endMinute: Number(value) }))}
              />
              <button
                type="button"
                class={SETTINGS_ICON_BUTTON_CLASS}
                aria-label={t("settings.chat.quietPeriods.remove")}
                onclick={() => save(removeChatQuietWindow(windows ?? [], index))}
              ><Trash2 size={13} /></button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="px-1">
      <button
        type="button"
        class={SETTINGS_SECONDARY_BUTTON_CLASS}
        disabled={windows.length >= CHAT_MAX_QUIET_WINDOWS}
        onclick={() => save(addChatQuietWindow(windows ?? []))}
      ><Plus size={13} />{t("settings.chat.quietPeriods.add")}</button>
    </div>
  {/if}
</section>

<style>
  .quiet-windows { display:flex; flex-direction:column; gap:0.5rem; }
  .quiet-window { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:0.5rem 0.75rem; padding-inline:0.25rem; }
  .quiet-days { flex:1 1 15rem; max-width:20rem; min-width:0; }
</style>
