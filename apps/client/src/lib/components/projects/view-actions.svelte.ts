import { getLocalization } from "$lib/i18n/translator.svelte";
import { userErrorMessage } from "$lib/i18n/user-errors";
import { projectEditAccess } from "$lib/projects/edit-access";
import { PROJECT_CONTENT_VIEW_TYPES, type ProjectView, type ProjectViewType } from "$lib/projects/types";
import { projectViewAddOptions, projectViewsFor, reorderedProjectViewIds, type ProjectViewAddOption } from "$lib/projects/views";
import { getProjectPeople } from "$lib/stores/project-people.svelte";
import { useProjects } from "$lib/stores/projects.svelte";
import { sameStarredSiblings } from "$lib/utils/sidebar-order";
import { projectViewLabel, projectViewTypeLabel } from "./sidebar/project-view-presentation";

/** The changes a person makes to one project's views from the project settings or the phone view switcher. */
export interface ProjectViewActions {
  /** The project's views in display order, starred views first. */
  readonly views: ProjectView[];
  /** Whether the viewer may rename, move, add, or remove views; a project whose access is not read yet stays editable. */
  readonly structureEditable: boolean;
  /** The types a view can be added with, marking the content types the project already has as unavailable. */
  readonly addOptions: ProjectViewAddOption[];
  /** Whether a new order is still being saved, which holds the next move back. */
  readonly reordering: boolean;
  /** The view waiting for its removal to be confirmed, if any. */
  readonly removeCandidate: ProjectView | null;
  /** The view's name, showing a rename that is still being saved. */
  viewName(view: ProjectView): string;
  /** The views `viewId` may move among, itself included; starred views stay ahead of the rest, so each kind moves among itself. */
  siblingIds(viewId: string): string[];
  /** Whether the view can move one place among its siblings. */
  canMove(viewId: string, step: -1 | 1): boolean;
  move(viewId: string, step: -1 | 1): void;
  /** Moves a view to an index among its siblings and resolves once the order is saved or restored. */
  moveTo(viewId: string, targetIndex: number): Promise<void>;
  /** Adds a view, named after its type when `name` is blank, and tells whether it was stored. */
  add(viewType: ProjectViewType, name: string): Promise<boolean>;
  /** Stores a new name unless it repeats the current one, so an unnamed view keeps following its localized type label. */
  rename(view: ProjectView, draft: string): void;
  toggleStar(viewId: string): void;
  requestRemove(view: ProjectView): void;
  cancelRemove(): void;
  confirmRemove(): void;
}

/**
 * Creates the view actions for the project `projectId` names. Call it while a component initializes, since it reads the
 * project's access and keeps it loaded. `source` names the surface in error logs, and `onError` shows why a change did
 * not apply on surfaces with a place for it.
 */
export function createProjectViewActions(
  projectId: () => string,
  source: string,
  onError?: (message: string) => void,
): ProjectViewActions {
  const projects = useProjects();
  const projectPeople = getProjectPeople();
  const { t } = getLocalization();

  /** The latest rename in flight, named by a token so an earlier rename settling cannot clear a later one's name. */
  let pendingRename = $state.raw<{ readonly viewId: string; readonly name: string; readonly token: symbol } | null>(null);
  let removeCandidate = $state.raw<ProjectView | null>(null);
  let reordering = $state(false);

  const views = $derived(projects.viewsForProject(projectId()));
  const structureEditable = $derived(projectEditAccess(projectPeople.read(projectId())).structure);
  /** Every view of the project counts, including content views this window hides. */
  const addOptions = $derived(projectViewAddOptions(
    projectViewsFor(projects.views, projectId(), PROJECT_CONTENT_VIEW_TYPES),
    projects.contentViewTypes,
  ));

  $effect(() => {
    projectPeople.ensure(projectId());
  });

  function reportFailure(action: string, message: string, error: unknown): void {
    console.error(`Failed to ${action} from the ${source}`, error);
    onError?.(userErrorMessage(error, message));
  }

  function siblingIds(viewId: string): string[] {
    const ids = views.map((view) => view.id);
    return ids.includes(viewId) ? sameStarredSiblings(ids, viewId, (id) => projects.isViewStarred(id)) : [];
  }

  function canMove(viewId: string, step: -1 | 1): boolean {
    const siblings = siblingIds(viewId);
    return structureEditable && siblings[siblings.indexOf(viewId) + step] !== undefined;
  }

  async function moveTo(viewId: string, targetIndex: number): Promise<void> {
    if (!structureEditable || reordering) return;
    const siblings = siblingIds(viewId);
    const index = siblings.indexOf(viewId);
    const targetId = siblings[targetIndex];
    if (index < 0 || targetId === undefined) return;
    const placement = targetIndex < index ? "before" : "after";
    const viewIds = reorderedProjectViewIds(projects.views, projectId(), viewId, targetId, placement);
    if (!viewIds) return;
    reordering = true;
    try {
      await projects.reorderViews(projectId(), viewIds);
    } catch (error: unknown) {
      reportFailure("reorder project views", t("projects.sidebar.reorderViewsFailed"), error);
    } finally {
      reordering = false;
    }
  }

  return {
    get views() {
      return views;
    },
    get structureEditable() {
      return structureEditable;
    },
    get addOptions() {
      return addOptions;
    },
    get reordering() {
      return reordering;
    },
    get removeCandidate() {
      return removeCandidate;
    },
    viewName(view) {
      return pendingRename?.viewId === view.id ? pendingRename.name : projectViewLabel(t, view);
    },
    siblingIds,
    canMove,
    move(viewId, step) {
      if (canMove(viewId, step)) void moveTo(viewId, siblingIds(viewId).indexOf(viewId) + step);
    },
    moveTo,
    async add(viewType, name) {
      if (!structureEditable) return false;
      try {
        await projects.addView(projectId(), viewType, name.trim() || null);
        return true;
      } catch (error: unknown) {
        reportFailure("add a project view", t("projects.sidebar.addViewFailed"), error);
        return false;
      }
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
        .catch((error: unknown) => reportFailure("rename a project view", t("projects.sidebar.renameViewFailed"), error))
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
      void projects.removeView(view.id)
        .catch((error: unknown) => reportFailure("remove a project view", t("projects.sidebar.removeViewFailed"), error));
    },
  };
}
