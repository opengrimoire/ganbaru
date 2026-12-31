<!--
  @component
  The fields of an event defaults draft with their footer: name, color, duration, Focus rhythm, idle pause, and
  playlists. The panel that hosts it owns the draft and saves it.
-->
<script lang="ts">
  import type { EventPlace } from "$lib/calendar/event-place";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { MusicContextAssignmentDraft } from "$lib/music/context-assignment";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { pomodoroPresetChoices, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
  import { avatarEventColor } from "$lib/projects/event-default-color";
  import { eventPlaceName } from "$lib/projects/event-defaults";
  import type { EventDefaultColor } from "$lib/projects/settings/event-default-color.svelte";
  import type { EventDefaultMusic } from "$lib/projects/settings/event-default-music.svelte";
  import type { EventDefaultsDraft } from "$lib/projects/settings/project-draft";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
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
    color,
    place,
    groupMusic,
    onOpenIdleSettings,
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
    /** The event color of the viewer for this place, which is personal like the playlists. */
    color: EventDefaultColor;
    place: EventPlace;
    /** The music of the group of a project and whether its new events take it, with the read behind it. */
    groupMusic?: {
      followed: boolean;
      groupName: string;
      assignments: readonly MusicContextAssignmentDraft[];
      error: string | null;
      onChange: (followed: boolean) => void;
      onOpen?: () => void;
      onRetry: () => void;
    };
    /** Opens the global idle settings, where the host can show them. */
    onOpenIdleSettings?: () => void;
    /** Whether the viewer may change the defaults themselves; the playlists are always personal. */
    editable?: boolean;
    onDiscard: () => void;
    onClose: () => void;
    onSave: () => void;
  } = $props();

  const { t } = getLocalization();
  const preferences = getPreferences();
  const projects = useProjects();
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
    eventNamePlaceholder={eventPlaceName(projects, place)}
    eventColor={color.value}
    avatarEventColor={avatarEventColor(projects, place)}
    eventColorResetLabel={place.kind === "none" ? t("projects.settings.defaultEventColorResetNone") : t("projects.settings.defaultEventColorReset")}
    onEventColorChange={color.change}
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
    musicAssignmentsError={music.error ?? groupMusic?.error ?? null}
    musicAssignmentsDisabled={saving || !music.ready}
    musicAssignmentsAvailable={music.available}
    {idleDetectionAvailable}
    projectEditable={editable}
    onRetryMusicAssignments={() => {
      groupMusic?.onRetry();
      return music.load();
    }}
    {groupMusic}
    {onOpenIdleSettings}
  />
</ProjectSettingsPanelShell>
