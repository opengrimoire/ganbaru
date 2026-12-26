<script lang="ts">
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import ProjectViewRemoveDialog from "$lib/components/projects/ProjectViewRemoveDialog.svelte";
  import { PROJECT_VIEW_TYPE_ICONS, projectViewTypeLabel } from "$lib/components/projects/sidebar/project-view-presentation";
  import { createProjectViewActions } from "$lib/components/projects/view-actions.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectSettingsIconButtonClass } from "$lib/projects/settings/ui";
  import type { ProjectView } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { createSortableDrag } from "$lib/utils/sortable-drag.svelte";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's views in settings: their order, names, favorites, and removal. Changes apply at once, apart from the
   * settings draft around them.
   */
  let {
    projectId,
    draftDirty,
    onError,
  }: {
    projectId: string;
    /** Whether the settings around this section hold unsaved changes. */
    draftDirty: boolean;
    /** Shows why a change did not apply, or clears that with null. */
    onError: (message: string | null) => void;
  } = $props();

  const projects = useProjects();
  const { t } = getLocalization();
  const actions = createProjectViewActions(() => projectId, "project settings", (error) => onError(error));

  const drag = createSortableDrag({
    getIds: (viewId) => actions.siblingIds(viewId),
    canStart: () => actions.structureEditable && !actions.reordering,
    commit: (viewId, targetIndex) => {
      onError(null);
      return actions.moveTo(viewId, targetIndex);
    },
  });
  $effect(() => drag.reset);

  /** Stores the typed name; an emptied field goes back to the view's type name. */
  function commitName(view: ProjectView, input: HTMLInputElement): void {
    if (input.value.trim() !== actions.viewName(view)) {
      onError(null);
      actions.rename(view, input.value);
    }
    input.value = actions.viewName(view);
  }

  function handleNameKeydown(event: KeyboardEvent & { currentTarget: HTMLInputElement }, view: ProjectView): void {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    commitName(view, event.currentTarget);
  }

  function handleHandleKeydown(event: KeyboardEvent, viewId: string): void {
    const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : null;
    if (step === null) return;
    event.preventDefault();
    if (actions.reordering) return;
    onError(null);
    actions.move(viewId, step);
  }

  /** Removing the open view can replace the page these settings belong to, which would drop their unsaved changes. */
  function requestRemove(view: ProjectView): void {
    if (draftDirty && view.id === projects.activeViewId) {
      onError(t("projects.settings.saveBeforeRemovingView"));
      return;
    }
    onError(null);
    actions.requestRemove(view);
  }
</script>

{#if actions.views.length > 0}
  <section class="flex flex-col gap-0.5" data-project-settings-views>
    <ProjectSettingsSectionHeading label={t("projects.settings.views")} />
    <div class="flex flex-col gap-2">
      {#each actions.views as view (view.id)}
        {@const Icon = PROJECT_VIEW_TYPE_ICONS[view.viewType]}
        {@const name = actions.viewName(view)}
        {@const starred = projects.isViewStarred(view.id)}
        {@const starLabel = starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}
        <div
          class="grid min-h-(--control-height) grid-cols-[auto_auto_minmax(0,1fr)_auto_auto] items-center gap-1.5 px-1 py-0.5"
          role="group"
          aria-label={name}
          data-project-settings-view={view.id}
          {@attach drag.item(view.id)}
        >
          <button
            type="button"
            class="flex size-(--control-height) shrink-0 cursor-grab touch-none items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground active:cursor-grabbing disabled:cursor-not-allowed disabled:opacity-40"
            disabled={!actions.structureEditable || actions.siblingIds(view.id).length <= 1}
            aria-label={t("projects.settings.dragView", name)}
            onpointerdown={(event) => drag.pointerDown(event, view.id)}
            onkeydown={(event) => handleHandleKeydown(event, view.id)}
          >
            <GripVertical size={13} strokeWidth={1.75} />
          </button>
          <span class="flex size-(--control-height) items-center justify-center text-muted-foreground" title={projectViewTypeLabel(t, view.viewType)}>
            <Icon size={14} strokeWidth={1.75} />
          </span>
          <input
            value={name}
            class="field min-w-0 text-foreground"
            aria-label={t("projects.sidebar.viewName")}
            placeholder={projectViewTypeLabel(t, view.viewType)}
            disabled={!actions.structureEditable}
            onpointerdown={moveTextInputCaretToPointer}
            onkeydown={(event) => handleNameKeydown(event, view)}
            onblur={(event) => commitName(view, event.currentTarget)}
          />
          <button
            type="button"
            class={projectSettingsIconButtonClass()}
            aria-pressed={starred}
            aria-label={starLabel}
            title={starLabel}
            onclick={() => actions.toggleStar(view.id)}
          >
            <Star size={13} strokeWidth={1.75} class={cn(starred && "fill-current text-primary")} />
          </button>
          <button
            type="button"
            class={projectSettingsIconButtonClass("danger")}
            disabled={!actions.structureEditable}
            aria-label={t("projects.sidebar.removeView")}
            title={t("projects.sidebar.removeView")}
            onclick={() => requestRemove(view)}
          >
            <Trash2 size={13} strokeWidth={1.75} />
          </button>
        </div>
      {/each}
    </div>
  </section>

  {#if actions.removeCandidate}
    <ProjectViewRemoveDialog view={actions.removeCandidate} onConfirm={actions.confirmRemove} onCancel={actions.cancelRemove} />
  {/if}
{/if}
