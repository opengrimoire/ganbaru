<script lang="ts">
  import ChatNotificationSettings from "$lib/components/settings/notifications/ChatNotificationSettings.svelte";
  import ChatQuietPeriodsSettings from "$lib/components/settings/notifications/ChatQuietPeriodsSettings.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import SwitchField from "$lib/components/ui/SwitchField.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES,
    FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES_OPTIONS,
  } from "$lib/stores/preference-options";
  import { getPreferences } from "$lib/stores/preferences.svelte";

  /**
   * Settings > Notifications: what each feature notifies about, and the quiet periods that hold them. A phone shows
   * the message and mention switches it posts notifications for, and the Focus warning.
   */
  let {
    platform = "desktop",
  }: {
    /** Desktop delivers every notification kind; a phone delivers Chat messages, Notes mentions, and Focus warnings. */
    platform?: "desktop" | "phone";
  } = $props();

  const desktop = $derived(platform === "desktop");

  const { t } = getLocalization();
  const preferences = getPreferences();
  const pausedFocusWarningOptions = $derived(
    FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES_OPTIONS.map((minutes) => ({
      value: String(minutes),
      label: minutes === 0 ? t("settings.focus.optionNone") : t("settings.focus.everyMinutes", minutes),
    })),
  );

  function handlePausedFocusWarningChange(value: string): void {
    const minutes = Number(value);
    if (!Number.isFinite(minutes)) return;
    preferences.setFocusPauseNotificationIntervalMinutes(minutes);
  }
</script>

{#snippet separator()}
  <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
{/snippet}

<div class="flex flex-col gap-6 pb-4">
  <ChatNotificationSettings phone={!desktop} />

  {@render separator()}

  <section class="flex flex-col gap-4">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.section.notes")}</h2>
    <div class="flex flex-col gap-3">
      <SwitchField
        label={t("settings.notesNotifications.enable")}
        description={t("settings.notesNotifications.enableDescription")}
        checked={preferences.notesMentionNotificationsEnabled}
        onChange={preferences.setNotesMentionNotificationsEnabled}
      />
      {#if desktop}
        <SwitchField
          label={t("settings.notesNotifications.reminders")}
          description={t("settings.notesNotifications.remindersDescription")}
          checked={preferences.notesReminderNotificationsEnabled}
          disabled={!preferences.notesMentionNotificationsEnabled}
          onChange={preferences.setNotesReminderNotificationsEnabled}
        />
      {/if}
      <SwitchField
        label={t("settings.notesNotifications.userMentions")}
        description={t("settings.notesNotifications.userMentionsDescription")}
        checked={preferences.notesUserMentionNotificationsEnabled}
        disabled={!preferences.notesMentionNotificationsEnabled}
        onChange={preferences.setNotesUserMentionNotificationsEnabled}
      />
      {#if desktop}
        <SwitchField
          label={t("settings.notesNotifications.taskMentions")}
          description={t("settings.notesNotifications.taskMentionsDescription")}
          checked={preferences.notesTaskMentionNotificationsEnabled}
          disabled={!preferences.notesMentionNotificationsEnabled}
          onChange={preferences.setNotesTaskMentionNotificationsEnabled}
        />
      {/if}
      <SwitchField
        label={t("settings.notesNotifications.includeContent")}
        description={t("settings.notesNotifications.includeContentDescription")}
        checked={preferences.notesNotificationIncludeContent}
        disabled={!preferences.notesMentionNotificationsEnabled}
        onChange={preferences.setNotesNotificationIncludeContent}
      />
    </div>
  </section>

  {@render separator()}

  {#if desktop}
    <section class="flex flex-col gap-4">
      <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("contacts.notifications.heading")}</h2>
      <div class="flex flex-col gap-3">
        <SwitchField
          label={t("contacts.notifications.enable")}
          description={t("contacts.notifications.enableDescription")}
          checked={preferences.collaborationInvitationNotificationsEnabled}
          onChange={preferences.setCollaborationInvitationNotificationsEnabled}
        />
        <SwitchField
          label={t("contacts.notifications.includeContent")}
          description={t("contacts.notifications.includeContentDescription")}
          checked={preferences.collaborationNotificationIncludeContent}
          disabled={!preferences.collaborationInvitationNotificationsEnabled}
          onChange={preferences.setCollaborationNotificationIncludeContent}
        />
      </div>
    </section>

    {@render separator()}

    <section class="flex flex-col gap-4">
      <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.section.data")}</h2>
      <div class="flex flex-col gap-3">
        <SwitchField
          label={t("settings.syncNotifications.enable")}
          description={t("settings.syncNotifications.enableDescription")}
          checked={preferences.syncNotificationsEnabled}
          onChange={preferences.setSyncNotificationsEnabled}
        />
      </div>
    </section>

    {@render separator()}
  {/if}

  <section class="flex flex-col gap-4">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.section.focus")}</h2>
    <div class="flex flex-col gap-3">
      <Select
        label={t("settings.focus.pausedFocusWarning")}
        description={t("settings.focus.pausedFocusWarningDescription")}
        value={String(preferences.focusPauseNotificationIntervalMinutes)}
        options={pausedFocusWarningOptions}
        onChange={handlePausedFocusWarningChange}
        canReset={preferences.focusPauseNotificationIntervalMinutes !== DEFAULT_FOCUS_PAUSE_NOTIFICATION_INTERVAL_MINUTES}
        onReset={() => preferences.resetFocusPauseNotificationIntervalMinutes()}
      />
    </div>
  </section>

  {@render separator()}
  <ChatQuietPeriodsSettings />
</div>
