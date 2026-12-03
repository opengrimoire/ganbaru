<script lang="ts">
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectHasLockedSystemIdentity } from "$lib/projects/system-defaults";
  import type { Project } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";

  /**
   * The actions on the whole project that take effect at once rather than through the settings draft: marking it a
   * favorite, which lists it first and is personal, and deleting it, which only its managers may do.
   */
  let {
    project,
    projectEditable,
  }: {
    project: Pick<Project, "id" | "name">;
    /** Whether the viewer manages the project, which deleting it requires. */
    projectEditable: boolean;
  } = $props();

  const projects = useProjects();
  const { t } = getLocalization();

  let confirmingDelete = $state(false);

  const starred = $derived(projects.isProjectStarred(project.id));
  const deletable = $derived(projectEditable && !projectHasLockedSystemIdentity(project));

  function confirmDelete(): void {
    confirmingDelete = false;
    if (!deletable) return;
    void projects.removeProject(project.id).catch((error: unknown) => {
      console.error("Failed to delete a project from its settings", error);
    });
  }
</script>

<section class="flex flex-col gap-0.5" data-project-settings-actions>
  <div class="mb-1.5 h-px bg-border/70" aria-hidden="true"></div>
  <button
    type="button"
    class="menu-item"
    aria-pressed={starred}
    onclick={() => projects.setProjectStarred(project.id, !starred)}
  >
    <Star class={starred ? "fill-current text-primary" : undefined} />
    <span>{starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span>
  </button>
  {#if deletable}
    <button type="button" class="menu-item menu-item-destructive" onclick={() => (confirmingDelete = true)}>
      <Trash2 />
      <span>{t("projects.sidebar.deleteProject")}</span>
    </button>
  {/if}
</section>

{#if confirmingDelete}
  <ConfirmDialog
    title={t("projects.sidebar.deleteProjectTitle", project.name)}
    message={t("projects.sidebar.deleteProjectMessage")}
    confirmLabel={t("projects.sidebar.deleteProjectConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDelete}
    onCancel={() => (confirmingDelete = false)}
  />
{/if}
