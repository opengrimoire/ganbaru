<!--
  @component
  What the gear of the Calendar header opens: a panel of what the Calendar shows, a centered dialog on phones, and the
  editor of the defaults new events copy, which opens over it. The panel stays open behind the editor.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import CollectionSettings from "$lib/components/collections/CollectionSettings.svelte";
  import type { CalendarImport } from "$lib/components/settings/sections/calendar-import.svelte";
  import ProjectSettingsDialog from "$lib/components/projects/settings/ProjectSettingsDialog.svelte";
  import { loadProjectSettingsDialogPanel } from "$lib/components/projects/settings/settings-panel-loader";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { eventPlaceId } from "$lib/calendar/event-place";
  import type { EventDefaultsTarget } from "$lib/projects/event-defaults";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { CALENDAR_OPTIONS_DIALOG } from "./calendar-options-dialog";
  import CalendarOptionsRows from "./CalendarOptionsRows.svelte";

  let {
    projectId,
    mobileLayout,
    anchor,
    calendarImport,
    onClose,
  }: {
    /** The project this Calendar is scoped to, or null for the main Calendar. */
    projectId: string | null;
    mobileLayout: boolean;
    /** The gear the panel sits beside. */
    anchor: HTMLElement | null;
    calendarImport: CalendarImport;
    onClose: () => void;
  } = $props();

  type DefaultsState =
    | { phase: "closed" }
    | { phase: "editing"; target: EventDefaultsTarget; dirty: boolean; confirmingDiscard: boolean };

  const { t } = getLocalization();
  const projects = useProjects();
  const mobileBackStack = getMobileBackStack();

  let defaults = $state.raw<DefaultsState>({ phase: "closed" });
  const editingDefaults = $derived(defaults.phase === "editing");

  // The editor is as tall as its content, so its code loads ahead and it opens at its final height.
  onMount(() => {
    loadProjectSettingsDialogPanel("defaults").catch((error: unknown) => {
      console.error("preload the event defaults editor failed", error);
    });
  });

  // A project or group deleted elsewhere takes its editor with it.
  $effect(() => {
    if (defaults.phase === "editing" && !targetExists(defaults.target)) defaults = { phase: "closed" };
  });

  $effect(() => {
    if (!mobileLayout || !editingDefaults) return;
    return mobileBackStack.activate({ handle: requestCloseDefaults });
  });

  function targetExists(target: EventDefaultsTarget): boolean {
    switch (target.kind) {
      case "project":
        return projects.projectById(target.id) !== undefined;
      case "group":
        return projects.groupById(target.id) !== undefined;
      case "none":
        return true;
    }
  }

  /** Closes the defaults editor, asking first when its draft holds unsaved changes. */
  function requestCloseDefaults(): void {
    if (defaults.phase !== "editing") return;
    defaults = defaults.dirty ? { ...defaults, confirmingDiscard: true } : { phase: "closed" };
  }

  /** Records whether the draft holds unsaved changes, replacing the state only when that changes. */
  function setDirty(dirty: boolean): void {
    untrack(() => {
      if (defaults.phase === "editing" && defaults.dirty !== dirty) defaults = { ...defaults, dirty };
    });
  }
</script>

{#snippet rows()}
  <CalendarOptionsRows
    {projectId}
    {calendarImport}
    covered={editingDefaults}
    onOpenDefaults={(target) => {
      defaults = { phase: "editing", target, dirty: false, confirmingDiscard: false };
    }}
  />
{/snippet}

{#if mobileLayout}
  <PickerDialog label={t("calendar.toolbar.options")} layer="panel" class={CALENDAR_OPTIONS_DIALOG.surface} {onClose}>
    <header class={CALENDAR_OPTIONS_DIALOG.header}>
      <h2 class={CALENDAR_OPTIONS_DIALOG.title}>{t("calendar.toolbar.options")}</h2>
      <button type="button" class={[CALENDAR_OPTIONS_DIALOG.close, "active:bg-accent"]} aria-label={t("common.close")} onclick={onClose}>
        <X class="size-5" aria-hidden="true" />
      </button>
    </header>
    <div class={[CALENDAR_OPTIONS_DIALOG.rows, "overflow-y-auto overscroll-contain"]}>{@render rows()}</div>
  </PickerDialog>
{:else}
  <!-- Takes the press that dismisses the panel, so it does not also create or open an event under the pointer. -->
  <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" aria-hidden="true"></div>
  <CollectionSettings label={t("calendar.toolbar.options")} {anchor} covered={editingDefaults} {onClose}>
    {@render rows()}
  </CollectionSettings>
{/if}

{#if defaults.phase === "editing"}
  {#key eventPlaceId(defaults.target)}
    <ProjectSettingsDialog
      subject={{ scope: "calendar", place: defaults.target }}
      {mobileLayout}
      onClose={requestCloseDefaults}
      onDirtyChange={setDirty}
    />
  {/key}
  {#if defaults.confirmingDiscard}
    <ConfirmDialog
      title={t("calendar.view.discardUnsavedTitle")}
      message={t("calendar.view.changesLost")}
      confirmLabel={t("calendar.view.discard")}
      cancelLabel={t("common.cancel")}
      onConfirm={() => {
        defaults = { phase: "closed" };
      }}
      onCancel={() => {
        if (defaults.phase === "editing") defaults = { ...defaults, confirmingDiscard: false };
      }}
    />
  {/if}
{/if}
