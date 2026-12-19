import { compareProjectOrder } from "./order";
import {
  PROJECT_CONTENT_VIEW_TYPES,
  PROJECT_VIEW_IDS,
  PROJECT_VIEW_TYPES,
  type ProjectContentViewType,
  type ProjectView,
  type ProjectViewId,
  type ProjectViewType,
} from "./types";

export function isProjectViewType(value: unknown): value is ProjectViewType {
  return typeof value === "string" && PROJECT_VIEW_TYPES.includes(value as ProjectViewType);
}

/** Task views render the project's tasks and may appear more than once per project. */
export function isProjectTaskViewType(value: unknown): value is ProjectViewId {
  return typeof value === "string" && PROJECT_VIEW_IDS.includes(value as ProjectViewId);
}

/** Content views show the project's notes or chat and appear at most once per project. */
export function isProjectContentViewType(value: unknown): value is ProjectContentViewType {
  return typeof value === "string" && PROJECT_CONTENT_VIEW_TYPES.includes(value as ProjectContentViewType);
}

function compareViews(first: ProjectView, second: ProjectView): number {
  return compareProjectOrder(first, second);
}

/**
 * Returns one project's views in sidebar order. Content views are kept only when their type is in `contentTypes`,
 * so a window that cannot show Notes never lists the project's Notes view.
 */
export function projectViewsFor(
  views: readonly ProjectView[],
  projectId: string | null | undefined,
  contentTypes: readonly ProjectContentViewType[],
): ProjectView[] {
  if (!projectId) return [];
  return views
    .filter((view) => view.projectId === projectId
      && (!isProjectContentViewType(view.viewType) || contentTypes.includes(view.viewType)))
    .sort(compareViews);
}

/** Opens the remembered view while it still exists, else the first view; a project without views has none. */
export function resolveActiveProjectView(
  projectViews: readonly ProjectView[],
  rememberedId: string | null | undefined,
): ProjectView | undefined {
  return projectViews.find((view) => view.id === rememberedId) ?? projectViews[0];
}

/** Returns the view of `viewType` to open: the active one when it already has that type, else the first match. */
export function projectViewForType(
  projectViews: readonly ProjectView[],
  active: ProjectView | undefined,
  viewType: ProjectViewType,
): ProjectView | undefined {
  if (active?.viewType === viewType) return active;
  return projectViews.find((view) => view.viewType === viewType);
}

/** Task views can repeat; content views can be added only while the project has none of that type. */
export function canAddProjectViewType(projectViews: readonly ProjectView[], viewType: ProjectViewType): boolean {
  return isProjectTaskViewType(viewType) || !projectViews.some((view) => view.viewType === viewType);
}

/** One entry of the add view menu; an unavailable type is a content view the project already has. */
export interface ProjectViewAddOption {
  viewType: ProjectViewType;
  available: boolean;
}

/**
 * Lists the view types the add view menu offers for one project, in menu order. Content types this window cannot show
 * are left out, since a view added there would never show in this window's sidebar.
 * @param projectViews Every view of the project, including content views this window cannot show.
 */
export function projectViewAddOptions(
  projectViews: readonly ProjectView[],
  contentTypes: readonly ProjectContentViewType[],
): ProjectViewAddOption[] {
  return PROJECT_VIEW_TYPES
    .filter((viewType) => !isProjectContentViewType(viewType) || contentTypes.includes(viewType))
    .map((viewType) => ({ viewType, available: canAddProjectViewType(projectViews, viewType) }));
}

/**
 * Returns the complete view order of a project after placing one view before or after another, or null when nothing
 * changes. The order lists every view of the project, including content views this window hides, because a reorder
 * must name each of them once.
 */
export function reorderedProjectViewIds(
  views: readonly ProjectView[],
  projectId: string,
  viewId: string,
  targetId: string,
  placement: "before" | "after",
): string[] | null {
  if (viewId === targetId) return null;
  const current = projectViewsFor(views, projectId, PROJECT_CONTENT_VIEW_TYPES).map((view) => view.id);
  if (!current.includes(viewId) || !current.includes(targetId)) return null;
  const remaining = current.filter((id) => id !== viewId);
  const targetIndex = remaining.indexOf(targetId) + (placement === "after" ? 1 : 0);
  const next = [...remaining.slice(0, targetIndex), viewId, ...remaining.slice(targetIndex)];
  return next.every((id, index) => id === current[index]) ? null : next;
}

/** Returns the full view order after moving a view one step past its visible neighbor, or null at either end. */
export function projectViewIdsMovedByStep(
  views: readonly ProjectView[],
  visibleViews: readonly ProjectView[],
  viewId: string,
  step: -1 | 1,
): string[] | null {
  const index = visibleViews.findIndex((view) => view.id === viewId);
  const neighbor = index < 0 ? undefined : visibleViews[index + step];
  if (!neighbor) return null;
  return reorderedProjectViewIds(views, neighbor.projectId, viewId, neighbor.id, step < 0 ? "before" : "after");
}
