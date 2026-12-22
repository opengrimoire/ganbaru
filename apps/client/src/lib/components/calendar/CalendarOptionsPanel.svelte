<!--
  @component
  What the gear of the Calendar header opens: a panel of what the Calendar shows, a bottom sheet on phones, and the
  editor of a project's event defaults that opens from it. The panel steps aside while the editor is open and returns
  after it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import CollectionSettings from "$lib/components/collections/CollectionSettings.svelte";
  import ProjectSettingsDialog from "$lib/components/projects/settings/ProjectSettingsDialog.svelte";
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

  type OptionsState =
    | { phase: "panel" }
    | { phase: "defaults"; projectId: string; dirty: boolean; confirmingDiscard: boolean };

  const { t } = getLocalization();
  const projects = useProjects();
  const settingsLauncher = getSettingsLauncher();
  const mobileBackStack = getMobileBackStack();

  let options = $state.raw<OptionsState>({ phase: "panel" });
  const editingDefaults = $derived(options.phase === "defaults");

  // A project deleted elsewhere takes its editor with it.
  $effect(() => {
    if (options.phase === "defaults" && !projects.projectById(options.projectId)) options = { phase: "panel" };
  });

  $effect(() => {
    if (!mobileLayout || !editingDefaults) return;
    return mobileBackStack.activate({ handle: requestCloseDefaults });
  });

  /** Returns from the defaults editor to the panel, asking first when its draft holds unsaved changes. */
  function requestCloseDefaults(): void {
    if (options.phase !== "defaults") return;
    options = options.dirty ? { ...options, confirmingDiscard: true } : { phase: "panel" };
  }

  /** Records whether the draft holds unsaved changes, replacing the state only when that changes. */
  function setDirty(dirty: boolean): void {
    untrack(() => {
      if (options.phase === "defaults" && options.dirty !== dirty) options = { ...options, dirty };
    });
  }
</script>

{#snippet rows()}
  <CalendarOptionsRows
    {projectId}
    onOpenDefaults={(id) => {
      options = { phase: "defaults", projectId: id, dirty: false, confirmingDiscard: false };
    }}
    onManageCalendars={() => {
      onClose();
      settingsLauncher.open("calendars");
    }}
  />
{/snippet}

{#if options.phase === "panel" && mobileLayout}
  <ActionSheet title={t("calendar.toolbar.options")} {onClose}>{@render rows()}</ActionSheet>
{:else if options.phase === "panel"}
  <!-- Takes the press that dismisses the panel, so it does not also create or open an event under the pointer. -->
  <div data-calendar-edit-close-ignore class="fixed inset-0 z-40" aria-hidden="true"></div>
  <CollectionSettings label={t("calendar.toolbar.options")} {anchor} {onClose}>{@render rows()}</CollectionSettings>
{:else if options.phase === "defaults"}
  {#key options.projectId}
    <ProjectSettingsDialog
      projectId={options.projectId}
      scope="calendar"
      {mobileLayout}
      onClose={requestCloseDefaults}
      onDirtyChange={setDirty}
    />
  {/key}
  {#if options.confirmingDiscard}
    <ConfirmDialog
      title={t("calendar.view.discardUnsavedTitle")}
      message={t("calendar.view.changesLost")}
      confirmLabel={t("calendar.view.discard")}
      cancelLabel={t("common.cancel")}
      onConfirm={() => {
        options = { phase: "panel" };
      }}
      onCancel={() => {
        if (options.phase === "defaults") options = { ...options, confirmingDiscard: false };
      }}
    />
  {/if}
{/if}
