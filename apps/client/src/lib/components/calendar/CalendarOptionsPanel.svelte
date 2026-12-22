<!--
  @component
  What the gear of the Calendar header opens: a panel of what the Calendar shows, a bottom sheet on phones, and the
  editor of a project's event defaults that opens over it. The panel stays open behind the editor.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import CollectionSettings from "$lib/components/collections/CollectionSettings.svelte";
  import ProjectSettingsDialog from "$lib/components/projects/settings/ProjectSettingsDialog.svelte";
  import { loadProjectSettingsPanel } from "$lib/components/projects/settings/settings-panel-loader";
  import ActionSheet from "$lib/components/ui/ActionSheet.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import CalendarOptionsRows from "./CalendarOptionsRows.svelte";

  let {
    projectId,
    mobileLayout,
    anchor,
    onClose,
  }: {
    /** The project this Calendar is scoped to, or null for the main Calendar. */
    projectId: string | null;
    mobileLayout: boolean;
    /** The gear the panel sits beside. */
    anchor: HTMLElement | null;
    onClose: () => void;
  } = $props();

  type DefaultsState =
    | { phase: "closed" }
    | { phase: "editing"; projectId: string; dirty: boolean; confirmingDiscard: boolean };

  const { t } = getLocalization();
  const projects = useProjects();
  const settingsLauncher = getSettingsLauncher();
  const mobileBackStack = getMobileBackStack();

  let defaults = $state.raw<DefaultsState>({ phase: "closed" });
  const editingDefaults = $derived(defaults.phase === "editing");

  // The editor is as tall as its content, so its code loads ahead and it opens at its final height.
  onMount(() => {
    loadProjectSettingsPanel("calendar").catch((error: unknown) => {
      console.error("preload the event defaults editor failed", error);
    });
  });

  // A project deleted elsewhere takes its editor with it.
  $effect(() => {
    if (defaults.phase === "editing" && !projects.projectById(defaults.projectId)) defaults = { phase: "closed" };
  });

  $effect(() => {
    if (!mobileLayout || !editingDefaults) return;
    return mobileBackStack.activate({ handle: requestCloseDefaults });
  });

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
    onOpenDefaults={(id) => {
      defaults = { phase: "editing", projectId: id, dirty: false, confirmingDiscard: false };
    }}
    onManageCalendars={() => {
      onClose();
      settingsLauncher.open("calendars");
    }}
  />
{/snippet}

{#if mobileLayout}
  <ActionSheet title={t("calendar.toolbar.options")} {onClose}>{@render rows()}</ActionSheet>
{:else}
  <!-- Takes the press that dismisses the panel, so it does not also create or open an event under the pointer. -->
  <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" aria-hidden="true"></div>
  <CollectionSettings label={t("calendar.toolbar.options")} {anchor} covered={editingDefaults} {onClose}>
    {@render rows()}
  </CollectionSettings>
{/if}

{#if defaults.phase === "editing"}
  {#key defaults.projectId}
    <ProjectSettingsDialog
      projectId={defaults.projectId}
      scope="calendar"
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
