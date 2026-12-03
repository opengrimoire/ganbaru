<script lang="ts">
  import { untrack } from "svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ProjectView } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import ProjectSettingsPopover from "./settings/ProjectSettingsPopover.svelte";
  import ProjectViewStrip from "./ProjectViewStrip.svelte";

  /**
   * The project view strip for a view that Projects hosts in another workspace, such as Notes or Chat, which owns its
   * project settings panel and asks before discarding unsaved settings.
   */
  let {
    onSelectView,
  }: {
    onSelectView: (view: ProjectView) => void;
  } = $props();

  /** The project settings panel, with whether its draft holds unsaved changes and whether discarding them is being asked. */
  type SettingsState =
    | { phase: "closed" }
    | { phase: "open"; projectId: string; dirty: boolean; discard: { readonly then: () => void } | null };

  const projects = useProjects();
  const { t } = getLocalization();

  let settings = $state.raw<SettingsState>({ phase: "closed" });
  let settingsTrigger = $state<HTMLButtonElement | null>(null);
  const projectId = $derived(projects.selectedProjectId);

  $effect(() => {
    if (settings.phase === "open" && settings.projectId !== projectId) settings = { phase: "closed" };
  });

  /** Closes the settings panel and then runs `then`, asking first when the draft holds unsaved changes. */
  function closeSettingsThen(then: () => void): void {
    if (settings.phase === "open" && settings.dirty) {
      settings = { ...settings, discard: { then } };
      return;
    }
    settings = { phase: "closed" };
    then();
  }

  function requestClose(): void {
    if (settings.phase === "open") closeSettingsThen(() => undefined);
  }

  function toggleSettings(): void {
    if (settings.phase === "open") {
      requestClose();
      return;
    }
    if (projectId) settings = { phase: "open", projectId, dirty: false, discard: null };
  }

  /** Records whether the draft holds unsaved changes, replacing the state only when that changes. */
  function setDirty(dirty: boolean): void {
    untrack(() => {
      if (settings.phase === "open" && settings.dirty !== dirty) settings = { ...settings, dirty };
    });
  }

  /** Opens a view once any unsaved settings are kept or discarded. */
  function selectView(view: ProjectView): void {
    closeSettingsThen(() => onSelectView(view));
  }
</script>

{#if projectId}
  <ProjectViewStrip
    bind:settingsTrigger
    {projectId}
    activeViewId={projects.activeViewId}
    settingsOpen={settings.phase === "open"}
    onSelectView={selectView}
    onToggleSettings={toggleSettings}
  />
{/if}

{#if settings.phase === "open"}
  {#key settings.projectId}
    <ProjectSettingsPopover
      projectId={settings.projectId}
      scope="project"
      trigger={() => settingsTrigger}
      onClose={requestClose}
      onRevealInactive={() => {
        projects.showInactiveProjects = true;
      }}
      onDirtyChange={setDirty}
    />
  {/key}
  {#if settings.discard}
    {@const then = settings.discard.then}
    <ConfirmDialog
      title={t("calendar.view.discardUnsavedTitle")}
      message={t("calendar.view.changesLost")}
      confirmLabel={t("calendar.view.discard")}
      cancelLabel={t("common.cancel")}
      onConfirm={() => {
        settings = { phase: "closed" };
        then();
      }}
      onCancel={() => {
        if (settings.phase === "open") settings = { ...settings, discard: null };
      }}
    />
  {/if}
{/if}
