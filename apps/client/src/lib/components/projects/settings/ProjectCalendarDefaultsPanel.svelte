<!--
  @component
  The editor of what a project gives its new Calendar events: name, duration, Focus rhythm, idle pause, and playlists.
  It edits the same project draft as the project settings, limited to those fields, and saves it as one change.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { FALLBACK_COLOR_INDEX } from "$lib/calendar/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    completeMusicAssignmentDrafts,
    musicAssignmentDraftsEqual,
    persistedMusicAssignmentDrafts,
  } from "$lib/music/assignment-draft";
  import type { MusicContextAssignmentDraft } from "$lib/music/context-assignment";
  import type { MusicPlaylistSummary } from "$lib/music/library/contracts";
  import { getMusicContextAssignments, getMusicPlaylistSummaries } from "$lib/music/platform-library";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { pomodoroPresetChoices, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
  import { projectEditAccess } from "$lib/projects/edit-access";
  import { createProjectSettingsSession } from "$lib/projects/settings/session.svelte";
  import type { Project } from "$lib/projects/types";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import ProjectSettingsDefaultsSection from "./ProjectSettingsDefaultsSection.svelte";
  import ProjectSettingsPanelShell from "./ProjectSettingsPanelShell.svelte";

  let {
    projectId,
    onClose,
    onDirtyChange,
  }: {
    projectId: string;
    onClose: () => void;
    onDirtyChange: (dirty: boolean) => void;
  } = $props();

  /** The most playlists one read returns, which the pickers list whole. */
  const PLAYLIST_LIMIT = 500;
  /** The task structure of a project settings draft, which this panel never edits. */
  const NO_COLLECTIONS = { statuses: [], priorities: [], tags: [], customFields: [], optionsForField: () => [] };
  /** Colors for the rows a full settings draft can add, which this panel never shows. */
  const NO_CREATE_COLORS = { status: FALLBACK_COLOR_INDEX, priority: FALLBACK_COLOR_INDEX, tag: FALLBACK_COLOR_INDEX };

  /**
   * The project's playlists per Focus phase. A read carries its token, so a late answer never replaces a newer one, and
   * the saved assignments stay known while they are read again.
   */
  type MusicRead =
    | { phase: "loading"; token: number; saved: MusicContextAssignmentDraft[] | null }
    | { phase: "loaded"; saved: MusicContextAssignmentDraft[] }
    | { phase: "failed"; saved: MusicContextAssignmentDraft[] | null; error: string };

  const { t } = getLocalization();
  const projects = useProjects();
  const preferences = getPreferences();
  const projectPeople = getProjectPeople();
  const musicAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.context-assignments");
  const idleDetectionAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "pomodoro.native-idle-detection");
  const session = createProjectSettingsSession({ projects, onRevealInactive: () => undefined });
  const draft = session.state;

  let musicAssignments = $state<MusicContextAssignmentDraft[]>(completeMusicAssignmentDrafts([]));
  let musicPlaylists = $state.raw<MusicPlaylistSummary[]>([]);
  let musicRead = $state.raw<MusicRead | null>(null);
  let lastMusicToken = 0;

  const project = $derived(projects.projectById(projectId));
  const editable = $derived(projectEditAccess(projectPeople.read(projectId)).structure);
  const draftReady = $derived(project !== undefined && draft.projectDraftId === project.id);
  /** Experimental presets stay listed while the saved project uses one, so its choice remains selectable. */
  const pomodoroOptions = $derived(
    pomodoroPresetChoices(preferences.focusAdaptivePresetEnabled, project?.defaultPomodoroPresetKey),
  );
  const savedMusic = $derived(musicRead?.saved ?? null);
  const musicDirty = $derived(savedMusic !== null && !musicAssignmentDraftsEqual(musicAssignments, savedMusic));
  const dirty = $derived(project !== undefined && (session.dirty(project, NO_COLLECTIONS) || musicDirty));

  $effect(() => {
    projectPeople.ensure(projectId);
  });

  // The project itself loads the draft, and a change made elsewhere reloads it while nothing here is unsaved.
  $effect(() => {
    if (!project || draft.projectSettingsSaving) return;
    if (draft.projectDraftId === project.id && (dirty || draft.projectDraftUpdatedAt === project.updatedAt)) return;
    const next = project;
    untrack(() => loadDraft(next));
  });

  /** Reports the unsaved state without tracking what the parent reads while handling it. */
  $effect(() => {
    const unsaved = dirty;
    untrack(() => onDirtyChange(unsaved));
  });

  onDestroy(() => {
    lastMusicToken += 1;
    onDirtyChange(false);
  });

  function loadDraft(source: Project): void {
    session.load(source, NO_COLLECTIONS, NO_CREATE_COLORS);
    if (musicAvailable) void loadMusic();
  }

  /** Reads the saved assignments and the playlists to choose from; either can fail alone, and Retry reads both again. */
  async function loadMusic(): Promise<void> {
    const token = ++lastMusicToken;
    musicRead = { phase: "loading", token, saved: savedMusic };
    const [assignments, playlists] = await Promise.allSettled([
      getMusicContextAssignments("project-default", projectId),
      getMusicPlaylistSummaries(Date.now(), 0, PLAYLIST_LIMIT),
    ]);
    if (musicRead?.phase !== "loading" || musicRead.token !== token) return;
    const keptEdits = musicDirty;
    let saved = musicRead.saved;
    if (assignments.status === "fulfilled") {
      saved = completeMusicAssignmentDrafts(assignments.value);
      if (!keptEdits) musicAssignments = completeMusicAssignmentDrafts(assignments.value);
    }
    if (playlists.status === "fulfilled") musicPlaylists = playlists.value;
    const failures = [assignments, playlists]
      .filter((result): result is PromiseRejectedResult => result.status === "rejected")
      .map((result) => result.reason instanceof Error ? result.reason.message : String(result.reason));
    if (failures.length > 0) musicRead = { phase: "failed", saved, error: failures.join(" ") };
    else musicRead = { phase: "loaded", saved: saved ?? completeMusicAssignmentDrafts([]) };
  }

  function discard(): void {
    if (!project || draft.projectSettingsSaving) return;
    session.discard(project, NO_COLLECTIONS, NO_CREATE_COLORS);
    if (savedMusic) musicAssignments = completeMusicAssignmentDrafts(savedMusic);
  }

  async function save(): Promise<void> {
    if (!project || draft.projectSettingsSaving) return;
    const savedAssignments = musicDirty ? completeMusicAssignmentDrafts(musicAssignments) : null;
    const saved = await session.save(
      project,
      new Set(projects.groups.map((group) => group.id)),
      NO_COLLECTIONS,
      savedAssignments
        ? { assignments: persistedMusicAssignmentDrafts(savedAssignments), updatedAt: Date.now() }
        : undefined,
      undefined,
      () => {
        if (savedAssignments) musicRead = { phase: "loaded", saved: savedAssignments };
      },
    );
    const current = projects.projectById(projectId);
    if (saved && current) session.load(current, NO_COLLECTIONS, NO_CREATE_COLORS);
  }

  function pomodoroPresetLabel(preset: PomodoroPresetKey): string {
    if (preset === "creative") return t("projects.pomodoro.creative");
    if (preset === "balanced") return t("projects.pomodoro.balanced");
    if (preset === "deep") return t("projects.pomodoro.deep");
    if (preset === "extended") return t("projects.pomodoro.extended");
    return t("projects.pomodoro.adaptive");
  }
</script>

{#if project}
  <ProjectSettingsPanelShell
    presentation="popover"
    {draftReady}
    {dirty}
    saving={draft.projectSettingsSaving}
    error={draft.projectSettingsError}
    title={t("projects.settings.defaultsTitle", project.name)}
    discardLabel={t("projects.settings.discard")}
    closeLabel={t("projects.settings.defaultsClose")}
    saveLabel={t("projects.settings.save")}
    footerPlacement={BUILD_PLATFORM_PROFILE.shell === "mobile" ? "inline" : "pinned"}
    onDiscard={discard}
    {onClose}
    onSave={() => { void save(); }}
  >
    <ProjectSettingsDefaultsSection
      {pomodoroOptions}
      {pomodoroPresetLabel}
      bind:projectDefaultEventNameDraft={draft.projectDraft.defaultEventName}
      bind:projectEventTimeModeDraft={draft.projectDraft.defaultEventTimeMode}
      bind:projectDurationDraft={draft.projectDraft.defaultEventDurationMinutes}
      bind:projectPomodoroModeDraft={draft.projectDraft.defaultPomodoroMode}
      bind:projectPomodoroPresetDraft={draft.projectDraft.defaultPomodoroPresetKey}
      bind:projectPomodoroFocusDraft={draft.projectDraft.defaultPomodoroFocusMinutes}
      bind:projectPomodoroShortBreakDraft={draft.projectDraft.defaultPomodoroShortBreakMinutes}
      bind:projectPomodoroLongBreakDraft={draft.projectDraft.defaultPomodoroLongBreakMinutes}
      bind:projectPomodoroLongBreakAfterFocusDraft={draft.projectDraft.defaultPomodoroLongBreakAfterFocusCount}
      bind:projectIdleSettingsSourceDraft={draft.projectDraft.defaultIdleSettingsSource}
      bind:projectIdlePauseEnabledDraft={draft.projectDraft.defaultIdlePauseEnabled}
      bind:projectIdleThresholdMinutesDraft={draft.projectDraft.defaultIdleThresholdMinutes}
      {musicAssignments}
      {musicPlaylists}
      onMusicAssignmentsChange={(assignments) => { musicAssignments = assignments; }}
      loadingMusicPlaylists={musicRead?.phase === "loading"}
      musicAssignmentsError={musicRead?.phase === "failed" ? musicRead.error : null}
      musicAssignmentsDisabled={draft.projectSettingsSaving || savedMusic === null}
      musicAssignmentsAvailable={musicAvailable}
      {idleDetectionAvailable}
      projectEditable={editable}
      onRetryMusicAssignments={loadMusic}
    />
  </ProjectSettingsPanelShell>
{/if}
