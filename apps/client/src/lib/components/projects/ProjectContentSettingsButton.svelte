<script lang="ts">
  import { untrack } from "svelte";
  import Settings from "@lucide/svelte/icons/settings";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import ProjectSettingsDialog from "./settings/ProjectSettingsDialog.svelte";

  /**
   * The project settings button at the end of the Notes and Chat headers inside a project. It owns its settings panel
   * and asks before discarding unsaved settings.
   */

  /** The project settings panel, with whether its draft holds unsaved changes and whether discarding them is being asked. */
  type SettingsState =
    | { phase: "closed" }
    | { phase: "open"; projectId: string; dirty: boolean; discard: { readonly then: () => void } | null };

  const projects = useProjects();
  const { t } = getLocalization();

  let settings = $state.raw<SettingsState>({ phase: "closed" });
  const projectId = $derived(projects.selectedProjectId);

  $effect(() => {
    if (settings.phase === "open" && settings.projectId !== projectId) settings = { phase: "closed" };
  });

  /** Closes the settings panel and then runs `then`, asking first when the draft holds unsaved changes. */
  export function closeSettingsThen(then: () => void): void {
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

  /** Closes the settings panel without its unsaved changes and runs what was waiting for that. */
  function discardSettings(): void {
    if (settings.phase !== "open" || !settings.discard) return;
    const { then } = settings.discard;
    settings = { phase: "closed" };
    then();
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
</script>

{#if projectId}
  <button
    type="button"
    class={cn(
      "flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent",
      settings.phase === "open" && "bg-accent",
    )}
    aria-label={t("projects.header.projectSettings")}
    title={t("projects.header.projectSettings")}
    aria-expanded={settings.phase === "open"}
    data-project-toolbar-trigger="settings"
    onclick={toggleSettings}
  >
    <Settings size={14} strokeWidth={1.75} />
  </button>
{/if}

{#if settings.phase === "open"}
  {#key settings.projectId}
    <ProjectSettingsDialog
      subject={{ scope: "project", projectId: settings.projectId }}
      onClose={requestClose}
      onRevealInactive={() => {
        projects.showInactiveProjects = true;
      }}
      onDirtyChange={setDirty}
    />
  {/key}
  {#if settings.discard}
    <ConfirmDialog
      title={t("calendar.view.discardUnsavedTitle")}
      message={t("calendar.view.changesLost")}
      confirmLabel={t("calendar.view.discard")}
      cancelLabel={t("common.cancel")}
      onConfirm={discardSettings}
      onCancel={() => {
        if (settings.phase === "open") settings = { ...settings, discard: null };
      }}
    />
  {/if}
{/if}
