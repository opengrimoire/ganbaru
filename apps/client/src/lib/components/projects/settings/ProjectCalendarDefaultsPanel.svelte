<!--
  @component
  The editor of what a project gives its new Calendar events. It edits the same project draft as the project settings,
  limited to those fields, and saves it as one change.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { EventPlace } from "$lib/calendar/event-place";
  import { FALLBACK_COLOR_INDEX } from "$lib/calendar/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { completeMusicAssignmentDrafts, persistedMusicAssignmentDrafts } from "$lib/music/assignment-draft";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { projectEditAccess } from "$lib/projects/edit-access";
  import { eventDefaultMusicOwner } from "$lib/projects/event-defaults";
  import { createEventDefaultColor } from "$lib/projects/settings/event-default-color.svelte";
  import { createEventDefaultGroupMusic } from "$lib/projects/settings/event-default-group-music.svelte";
  import { createEventDefaultMusic } from "$lib/projects/settings/event-default-music.svelte";
  import { createProjectSettingsSession } from "$lib/projects/settings/session.svelte";
  import type { Project } from "$lib/projects/types";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import EventDefaultsForm from "./EventDefaultsForm.svelte";

  let {
    projectId,
    onClose,
    onDirtyChange,
    onOpenIdleSettings,
    onOpenGroupDefaults,
  }: {
    projectId: string;
    onClose: () => void;
    onDirtyChange: (dirty: boolean) => void;
    /** Opens the global idle settings, where the host can show them. */
    onOpenIdleSettings?: () => void;
    /** Opens the event defaults of a group over this editor, and runs `onReturn` once the person is back. */
    onOpenGroupDefaults?: (groupId: string, onReturn: () => void) => void;
  } = $props();

  /** The task structure of a project settings draft, which this panel never edits. */
  const NO_COLLECTIONS = { statuses: [], priorities: [], tags: [], customFields: [], optionsForField: () => [] };
  /** Colors for the rows a full settings draft can add, which this panel never shows. */
  const NO_CREATE_COLORS = { status: FALLBACK_COLOR_INDEX, priority: FALLBACK_COLOR_INDEX, tag: FALLBACK_COLOR_INDEX };

  const { t } = getLocalization();
  const projects = useProjects();
  const projectPeople = getProjectPeople();
  const session = createProjectSettingsSession({ projects, onRevealInactive: () => undefined });
  const draft = session.state;
  const music = createEventDefaultMusic({
    available: platformHasCapability(BUILD_PLATFORM_PROFILE, "music.context-assignments"),
    owner: () => eventDefaultMusicOwner({ kind: "project", id: projectId }),
  });

  const place = $derived<EventPlace>({ kind: "project", id: projectId });
  const color = createEventDefaultColor(() => place);

  const project = $derived(projects.projectById(projectId));
  const groupId = $derived(project?.groupId ?? null);
  const group = $derived(groupId === null ? undefined : projects.groupById(groupId));
  /** The default music of the group, which the editor shows while the events of the project take it. */
  const groupSource = createEventDefaultMusic({
    available: music.available,
    owner: () => eventDefaultMusicOwner(groupId === null ? place : { kind: "group", id: groupId }),
  });
  const groupMusic = createEventDefaultGroupMusic({
    projectId: () => projectId,
    groupId: () => groupId,
    hasOwnMusic: () => music.hasSaved,
  });

  const editable = $derived(projectEditAccess(projectPeople.read(projectId)).structure);
  const draftReady = $derived(project !== undefined && draft.projectDraftId === project.id);
  const dirty = $derived(
    project !== undefined
      && (session.dirty(project, NO_COLLECTIONS) || music.dirty || color.dirty || groupMusic.dirty),
  );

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

  // The music of the group is read with the group, so a project moved to another group shows the right one.
  $effect(() => {
    if (groupId === null) return;
    untrack(() => { void groupSource.load(); });
  });

  /** Reports the unsaved state without tracking what the parent reads while handling it. */
  $effect(() => {
    const unsaved = dirty;
    untrack(() => onDirtyChange(unsaved));
  });

  onDestroy(() => {
    music.stop();
    groupSource.stop();
    onDirtyChange(false);
  });

  function loadDraft(source: Project): void {
    session.load(source, NO_COLLECTIONS, NO_CREATE_COLORS);
    color.load();
    groupMusic.load();
    void music.load();
  }

  function discard(): void {
    if (!project || draft.projectSettingsSaving) return;
    session.discard(project, NO_COLLECTIONS, NO_CREATE_COLORS);
    music.discard();
    color.discard();
    groupMusic.discard();
  }

  async function save(): Promise<void> {
    if (!project || draft.projectSettingsSaving) return;
    const savedAssignments = music.dirty ? completeMusicAssignmentDrafts(music.assignments) : null;
    const saved = await session.save(
      project,
      new Set(projects.groups.map((group) => group.id)),
      NO_COLLECTIONS,
      savedAssignments
        ? { assignments: persistedMusicAssignmentDrafts(savedAssignments), updatedAt: Date.now() }
        : undefined,
      undefined,
      () => {
        if (savedAssignments) music.markSaved(savedAssignments);
      },
    );
    const current = projects.projectById(projectId);
    if (saved) {
      color.save();
      groupMusic.save();
    }
    if (saved && current) session.load(current, NO_COLLECTIONS, NO_CREATE_COLORS);
  }
</script>

{#if project}
  <EventDefaultsForm
    bind:draft={draft.projectDraft}
    {draftReady}
    {dirty}
    saving={draft.projectSettingsSaving}
    error={draft.projectSettingsError}
    title={t("projects.settings.defaultsTitle", project.name)}
    savedPreset={project.defaultPomodoroPresetKey}
    {music}
    {color}
    {place}
    {editable}
    groupMusic={group && groupId !== null && music.available ? {
      followed: groupMusic.followed,
      groupName: group.name,
      assignments: groupSource.assignments,
      error: groupSource.error,
      onChange: groupMusic.change,
      onOpen: onOpenGroupDefaults && (() => onOpenGroupDefaults(groupId, () => { void groupSource.load(); })),
      onRetry: () => { void groupSource.load(); },
    } : undefined}
    {onOpenIdleSettings}
    onDiscard={discard}
    {onClose}
    onSave={() => { void save(); }}
  />
{/if}
