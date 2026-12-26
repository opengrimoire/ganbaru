import { getLocalization } from "$lib/i18n/translator.svelte";
import { projectEditAccess } from "$lib/projects/edit-access";
import type { ProjectView } from "$lib/projects/types";
import { projectViewIdsMovedByStep } from "$lib/projects/views";
import { getProjectPeople } from "$lib/stores/project-people.svelte";
import { useProjects } from "$lib/stores/projects.svelte";
import { projectViewLabel, projectViewTypeLabel } from "./sidebar/project-view-presentation";

/** The changes a person makes to one project's views from the header breadcrumb or the phone view switcher. */
export interface ProjectViewActions {
  /** The project's views in display order, starred views first. */
  readonly views: ProjectView[];
  /** Whether the viewer may rename, move, add, or remove views; a project whose access is not read yet stays editable. */
  readonly structureEditable: boolean;
  /** The view waiting for its removal to be confirmed, if any. */
  readonly removeCandidate: ProjectView | null;
  /** The view's name, showing a rename that is still being saved. */
  viewName(view: ProjectView): string;
  /** Whether the view can move one place; starred views stay ahead of the rest, so it moves only past a neighbor with the same starred state. */
  canMove(viewId: string, step: -1 | 1): boolean;
  move(viewId: string, step: -1 | 1): void;
  /** Stores a new name unless it repeats the current one, so an unnamed view keeps following its localized type label. */
  rename(view: ProjectView, draft: string): void;
  toggleStar(viewId: string): void;
  requestRemove(view: ProjectView): void;
  cancelRemove(): void;
  confirmRemove(): void;
}

/**
 * Creates the view actions for the project `projectId` names. Call it while a component initializes, since it reads the
 * project's access and keeps it loaded. `source` names the surface in error logs.
 */
export function createProjectViewActions(projectId: () => string, source: string): ProjectViewActions {
  const projects = useProjects();
  const projectPeople = getProjectPeople();
  const { t } = getLocalization();

  /** The latest rename in flight, named by a token so an earlier rename settling cannot clear a later one's name. */
  let pendingRename = $state.raw<{ readonly viewId: string; readonly name: string; readonly token: symbol } | null>(null);
  let removeCandidate = $state.raw<ProjectView | null>(null);

  const views = $derived(projects.viewsForProject(projectId()));
  const structureEditable = $derived(projectEditAccess(projectPeople.read(projectId())).structure);

  $effect(() => {
    projectPeople.ensure(projectId());
  });

  function canMove(viewId: string, step: -1 | 1): boolean {
    const index = views.findIndex((view) => view.id === viewId);
    const view = views[index];
    const neighbor = views[index + step];
    if (!structureEditable || !view || !neighbor) return false;
    return projects.isViewStarred(view.id) === projects.isViewStarred(neighbor.id);
  }

  return {
    get views() {
      return views;
    },
    get structureEditable() {
      return structureEditable;
    },
    get removeCandidate() {
      return removeCandidate;
    },
    viewName(view) {
      return pendingRename?.viewId === view.id ? pendingRename.name : projectViewLabel(t, view);
    },
    canMove,
    move(viewId, step) {
      if (!canMove(viewId, step)) return;
      const viewIds = projectViewIdsMovedByStep(projects.views, views, viewId, step);
      if (!viewIds) return;
      void projects.reorderViews(projectId(), viewIds).catch((error: unknown) => {
        console.error(`Failed to reorder project views from the ${source}`, error);
      });
    },
    rename(view, draft) {
      if (!structureEditable) return;
      const name = draft.trim();
      const unchanged = view.name === undefined
        ? name.length === 0 || name === projectViewTypeLabel(t, view.viewType)
        : name === view.name;
      if (unchanged) return;
      const rename = { viewId: view.id, name: name || projectViewTypeLabel(t, view.viewType), token: Symbol("project view rename") };
      pendingRename = rename;
      void projects.renameView(view.id, name)
        .catch((error: unknown) => {
          console.error(`Failed to rename a project view from the ${source}`, error);
        })
        .finally(() => {
          if (pendingRename?.token === rename.token) pendingRename = null;
        });
    },
    toggleStar(viewId) {
      projects.setViewStarred(viewId, !projects.isViewStarred(viewId));
    },
    requestRemove(view) {
      if (structureEditable) removeCandidate = view;
    },
    cancelRemove() {
      removeCandidate = null;
    },
    confirmRemove() {
      const view = removeCandidate;
      removeCandidate = null;
      if (!view || !structureEditable) return;
      void projects.removeView(view.id).catch((error: unknown) => {
        console.error(`Failed to remove a project view from the ${source}`, error);
      });
    },
  };
}
