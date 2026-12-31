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
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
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

  /** One open editor of event defaults and whether its draft holds unsaved changes. */
  type DefaultsEditor = { target: EventDefaultsTarget; dirty: boolean };

  type DefaultsState =
    | { phase: "closed" }
    | {
        phase: "open";
        /** The editor the options opened. */
        editor: DefaultsEditor;
        /**
         * The editor of the group of that project, opened from it to change the music of the group. It covers the
         * editor of the project, which keeps its draft and learns through `onReturn` that the person is back.
         */
        over: (DefaultsEditor & { onReturn: () => void }) | null;
        /** What covers the shown editor: nothing, the question about its unsaved draft, or Settings. */
        cover: "none" | "confirming-discard" | "settings";
      };

  const { t } = getLocalization();
  const projects = useProjects();
  const mobileBackStack = getMobileBackStack();
  const settingsLauncher = getSettingsLauncher();

  let defaults = $state.raw<DefaultsState>({ phase: "closed" });
  const editingDefaults = $derived(defaults.phase === "open");

  // The editor is as tall as its content, so its code loads ahead and it opens at its final height.
  onMount(() => {
    loadProjectSettingsDialogPanel("defaults").catch((error: unknown) => {
      console.error("preload the event defaults editor failed", error);
    });
  });

  // A project or group deleted elsewhere takes its editor with it.
  $effect(() => {
    if (defaults.phase !== "open") return;
    if (!targetExists(defaults.editor.target)) defaults = { phase: "closed" };
    else if (defaults.over && !targetExists(defaults.over.target)) untrack(leaveShownEditor);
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

  /** Closes the shown editor, asking first when its draft holds unsaved changes. */
  function requestCloseDefaults(): void {
    if (defaults.phase !== "open" || defaults.cover !== "none") return;
    if ((defaults.over ?? defaults.editor).dirty) defaults = { ...defaults, cover: "confirming-discard" };
    else leaveShownEditor();
  }

  /** Closes the shown editor. The editor of a group gives the screen back to the editor of its project. */
  function leaveShownEditor(): void {
    if (defaults.phase !== "open") return;
    const over = defaults.over;
    if (!over) {
      defaults = { phase: "closed" };
      return;
    }
    defaults = { ...defaults, over: null, cover: "none" };
    over.onReturn();
  }

  /** Records whether a draft holds unsaved changes, replacing the state only when that changes. */
  function setDirty(of: "editor" | "over", dirty: boolean): void {
    untrack(() => {
      if (defaults.phase !== "open") return;
      if (of === "editor") {
        if (defaults.editor.dirty !== dirty) defaults = { ...defaults, editor: { ...defaults.editor, dirty } };
      } else if (defaults.over && defaults.over.dirty !== dirty) {
        defaults = { ...defaults, over: { ...defaults.over, dirty } };
      }
    });
  }

  /** Opens the event defaults of a group over those of its project, whose draft stays as it is. */
  function openGroupDefaults(groupId: string, onReturn: () => void): void {
    if (defaults.phase !== "open" || defaults.over || defaults.cover !== "none") return;
    defaults = { ...defaults, over: { target: { kind: "group", id: groupId }, dirty: false, onReturn } };
  }

  /** Opens the global idle settings. The editors wait hidden with their drafts until Settings closes. */
  function openIdleSettings(): void {
    if (defaults.phase !== "open" || defaults.cover !== "none") return;
    defaults = { ...defaults, cover: "settings" };
    settingsLauncher.open("focus", {
      onClosed: () => {
        if (defaults.phase === "open" && defaults.cover === "settings") defaults = { ...defaults, cover: "none" };
      },
    });
  }
</script>

{#snippet rows()}
  <CalendarOptionsRows
    {projectId}
    {calendarImport}
    covered={editingDefaults}
    onOpenDefaults={(target) => {
      defaults = { phase: "open", editor: { target, dirty: false }, over: null, cover: "none" };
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

{#if defaults.phase === "open"}
  {@const open = defaults}
  {#key eventPlaceId(open.editor.target)}
    <ProjectSettingsDialog
      subject={{ scope: "calendar", place: open.editor.target }}
      {mobileLayout}
      suspended={open.over !== null || open.cover === "settings"}
      onClose={requestCloseDefaults}
      onDirtyChange={(dirty) => setDirty("editor", dirty)}
      onOpenIdleSettings={openIdleSettings}
      onOpenGroupDefaults={openGroupDefaults}
    />
  {/key}
  {#if open.over}
    <ProjectSettingsDialog
      subject={{ scope: "calendar", place: open.over.target }}
      {mobileLayout}
      suspended={open.cover === "settings"}
      onClose={requestCloseDefaults}
      onDirtyChange={(dirty) => setDirty("over", dirty)}
      onOpenIdleSettings={openIdleSettings}
    />
  {/if}
  {#if open.cover === "confirming-discard"}
    <ConfirmDialog
      title={t("calendar.view.discardUnsavedTitle")}
      message={t("calendar.view.changesLost")}
      confirmLabel={t("calendar.view.discard")}
      cancelLabel={t("common.cancel")}
      onConfirm={leaveShownEditor}
      onCancel={() => {
        if (defaults.phase === "open") defaults = { ...defaults, cover: "none" };
      }}
    />
  {/if}
{/if}
