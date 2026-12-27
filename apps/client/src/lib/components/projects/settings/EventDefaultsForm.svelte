<!--
  @component
  The fields of an event defaults draft with their footer: name, duration, Focus rhythm, idle pause, and playlists. The
  panel that hosts it owns the draft and saves it.
-->
<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { pomodoroPresetChoices, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
  import type { EventDefaultMusic } from "$lib/projects/settings/event-default-music.svelte";
  import type { EventDefaultsDraft } from "$lib/projects/settings/project-draft";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import ProjectSettingsDefaultsSection from "./ProjectSettingsDefaultsSection.svelte";
  import ProjectSettingsPanelShell from "./ProjectSettingsPanelShell.svelte";

  let {
    draft = $bindable(),
    draftReady,
    dirty,
    saving,
    error,
    title,
    savedPreset,
    music,
    editable = true,
    onDiscard,
    onClose,
    onSave,
  }: {
    draft: EventDefaultsDraft;
    draftReady: boolean;
    dirty: boolean;
    saving: boolean;
    error: string | null;
    title: string;
    /** The saved rhythm preset. An experimental one stays listed while it is in use, so it remains selectable. */
    savedPreset: PomodoroPresetKey | undefined;
    music: EventDefaultMusic;
    /** Whether the viewer may change the defaults themselves; the playlists are always personal. */
    editable?: boolean;
    onDiscard: () => void;
    onClose: () => void;
    onSave: () => void;
  } = $props();

  const { t } = getLocalization();
  const preferences = getPreferences();
  const idleDetectionAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "pomodoro.native-idle-detection");
  const pomodoroOptions = $derived(pomodoroPresetChoices(preferences.focusAdaptivePresetEnabled, savedPreset));

  function pomodoroPresetLabel(preset: PomodoroPresetKey): string {
    if (preset === "creative") return t("projects.pomodoro.creative");
    if (preset === "balanced") return t("projects.pomodoro.balanced");
    if (preset === "deep") return t("projects.pomodoro.deep");
    if (preset === "extended") return t("projects.pomodoro.extended");
    return t("projects.pomodoro.adaptive");
  }
</script>

<ProjectSettingsPanelShell
  presentation="popover"
  {draftReady}
  {dirty}
  {saving}
  {error}
  {title}
  discardLabel={t("projects.settings.discard")}
  closeLabel={t("projects.settings.defaultsClose")}
  saveLabel={t("projects.settings.save")}
  footerPlacement={BUILD_PLATFORM_PROFILE.shell === "mobile" ? "inline" : "pinned"}
  {onDiscard}
  {onClose}
  {onSave}
>
  <ProjectSettingsDefaultsSection
    {pomodoroOptions}
    {pomodoroPresetLabel}
    bind:projectDefaultEventNameDraft={draft.defaultEventName}
    bind:projectEventTimeModeDraft={draft.defaultEventTimeMode}
    bind:projectDurationDraft={draft.defaultEventDurationMinutes}
    bind:projectPomodoroModeDraft={draft.defaultPomodoroMode}
    bind:projectPomodoroPresetDraft={draft.defaultPomodoroPresetKey}
    bind:projectPomodoroFocusDraft={draft.defaultPomodoroFocusMinutes}
    bind:projectPomodoroShortBreakDraft={draft.defaultPomodoroShortBreakMinutes}
    bind:projectPomodoroLongBreakDraft={draft.defaultPomodoroLongBreakMinutes}
    bind:projectPomodoroLongBreakAfterFocusDraft={draft.defaultPomodoroLongBreakAfterFocusCount}
    bind:projectIdleSettingsSourceDraft={draft.defaultIdleSettingsSource}
    bind:projectIdlePauseEnabledDraft={draft.defaultIdlePauseEnabled}
    bind:projectIdleThresholdMinutesDraft={draft.defaultIdleThresholdMinutes}
    musicAssignments={music.assignments}
    musicPlaylists={music.playlists}
    onMusicAssignmentsChange={music.change}
    loadingMusicPlaylists={music.loading}
    musicAssignmentsError={music.error}
    musicAssignmentsDisabled={saving || !music.ready}
    musicAssignmentsAvailable={music.available}
    {idleDetectionAvailable}
    projectEditable={editable}
    onRetryMusicAssignments={music.load}
  />
</ProjectSettingsPanelShell>
