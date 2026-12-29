<!--
  @component
  The editor of what a project group gives the events assigned to it, or of what events without a project start with.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { completeMusicAssignmentDrafts, persistedMusicAssignmentDrafts } from "$lib/music/assignment-draft";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import {
    EMPTY_EVENT_DEFAULTS,
    eventDefaultMusicOwner,
    eventDefaultsForPlace,
    type EventDefaultsTarget,
  } from "$lib/projects/event-defaults";
  import { createEventDefaultColor } from "$lib/projects/settings/event-default-color.svelte";
  import { createEventDefaultMusic } from "$lib/projects/settings/event-default-music.svelte";
  import {
    eventDefaultFieldsFromDraft,
    eventDefaultsDraft,
    eventDefaultsDraftDirty,
  } from "$lib/projects/settings/project-draft";
  import type { EventDefaultFields, EventDefaultValues } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import EventDefaultsForm from "./EventDefaultsForm.svelte";

  let {
    place,
    title,
    onClose,
    onDirtyChange,
    onOpenIdleSettings,
  }: {
    place: Exclude<EventDefaultsTarget, { kind: "project" }>;
    title: string;
    onClose: () => void;
    onDirtyChange: (dirty: boolean) => void;
    /** Opens the global idle settings, where the host can show them. */
    onOpenIdleSettings?: () => void;
  } = $props();

  type SaveState = { phase: "idle" } | { phase: "saving" } | { phase: "failed"; error: string };

  const { t } = getLocalization();
  const projects = useProjects();
  const music = createEventDefaultMusic({
    available: platformHasCapability(BUILD_PLATFORM_PROFILE, "music.context-assignments"),
    owner: () => eventDefaultMusicOwner(place),
  });

  const color = createEventDefaultColor(() => place);

  const saved = $derived(eventDefaultsForPlace(projects, place) ?? EMPTY_EVENT_DEFAULTS);
  /** The saved defaults the draft was opened with. */
  let loaded = $state.raw<EventDefaultValues>(untrack(() => saved));
  let draft = $state(eventDefaultsDraft(untrack(() => saved)));
  let saveState = $state.raw<SaveState>({ phase: "idle" });

  const sharedDirty = $derived(eventDefaultsDraftDirty(loaded, draft) || music.dirty);
  const dirty = $derived(sharedDirty || color.dirty);

  void untrack(() => music.load());

  // A change made elsewhere reloads the draft while nothing here is unsaved.
  $effect(() => {
    if (saved === loaded || dirty || saveState.phase === "saving") return;
    const next = saved;
    untrack(() => {
      loadDraft(next);
      color.load();
      void music.load();
    });
  });

  /** Reports the unsaved state without tracking what the parent reads while handling it. */
  $effect(() => {
    const unsaved = dirty;
    untrack(() => onDirtyChange(unsaved));
  });

  onDestroy(() => {
    music.stop();
    onDirtyChange(false);
  });

  function loadDraft(source: EventDefaultValues): void {
    loaded = source;
    draft = eventDefaultsDraft(source);
  }

  function discard(): void {
    if (saveState.phase === "saving") return;
    loadDraft(saved);
    music.discard();
    color.discard();
    saveState = { phase: "idle" };
  }

  /** Saves the shared defaults and the playlists; the event color is saved apart, as a preference of the viewer. */
  async function saveSharedDefaults(fields: EventDefaultFields): Promise<void> {
    const savedAssignments = music.dirty ? completeMusicAssignmentDrafts(music.assignments) : null;
    await projects.saveEventDefaults({
      ...fields,
      groupId: place.kind === "group" ? place.id : null,
      ...(savedAssignments && {
        musicAssignments: persistedMusicAssignmentDrafts(savedAssignments),
        musicAssignmentsUpdatedAt: Date.now(),
      }),
    });
    if (savedAssignments) music.markSaved(savedAssignments);
  }

  async function save(): Promise<void> {
    if (saveState.phase === "saving") return;
    const fields = eventDefaultFieldsFromDraft(draft);
    if (!fields.ok) {
      saveState = { phase: "failed", error: t("projects.settings.invalidDuration") };
      return;
    }
    saveState = { phase: "saving" };
    try {
      if (sharedDirty) await saveSharedDefaults(fields.value);
    } catch (error) {
      console.error("save event defaults failed", error);
      saveState = { phase: "failed", error: userErrorMessage(error, t("projects.settings.defaultsSaveFailed")) };
      return;
    }
    color.save();
    loadDraft(saved);
    saveState = { phase: "idle" };
  }
</script>

<EventDefaultsForm
  bind:draft
  draftReady
  {dirty}
  saving={saveState.phase === "saving"}
  error={saveState.phase === "failed" ? saveState.error : null}
  {title}
  savedPreset={loaded.defaultPomodoroPresetKey}
  {music}
  {color}
  {place}
  {onOpenIdleSettings}
  onDiscard={discard}
  {onClose}
  onSave={() => { void save(); }}
/>
