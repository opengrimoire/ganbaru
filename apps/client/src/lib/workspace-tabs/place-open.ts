import type { View } from "$lib/navigation";
import type { ProjectContentViewType } from "$lib/projects/types";
import type { ProjectContentPlace, WorkspaceTabLocation } from "./model";

/** How to open a place that may belong inside a project's Notes or Chat view. */
export type PlaceOpen =
  /** Open this location. */
  | { type: "open"; location: WorkspaceTabLocation }
  /**
   * Add the project's missing Notes or Chat view, then open the place inside it. `fallback` opens the place on its own
   * when adding the view fails, or is null when no other kind can show it.
   */
  | {
    type: "add-view";
    projectId: string;
    viewType: ProjectContentViewType;
    place: ProjectContentPlace | null;
    fallback: WorkspaceTabLocation | null;
  };

/** What resolving a place needs to know about the projects and kinds of this window. */
export interface PlaceOpenContext {
  /** The id of the project's Notes or Chat view, or null when the project has none this window shows. */
  contentViewId(projectId: string, viewType: ProjectContentViewType): string | null;
  /** Whether this person may add that view to the project. */
  canAddContentView(projectId: string, viewType: ProjectContentViewType): boolean;
  /** The kinds this window can show on their own. */
  kinds: readonly View[];
}

/** Return the location of a project view, showing a place inside it when one is given. */
export function projectViewLocation(
  projectId: string,
  viewId: string,
  place: ProjectContentPlace | null,
): WorkspaceTabLocation {
  const item = place ? { type: "project-view" as const, id: viewId, place } : { type: "project-view" as const, id: viewId };
  return { kind: "projects", projectId, item };
}

/**
 * Decide how to open a page or channel. One that belongs to a project opens inside the project's Notes or Chat view,
 * adding that view when the project lacks one and the person may add it. Otherwise, and for a page without a project,
 * it opens in Notes or Chat on its own. Returns null when this window cannot show it.
 */
export function resolvePlaceOpen(
  viewType: ProjectContentViewType,
  projectId: string | null,
  place: ProjectContentPlace | null,
  context: PlaceOpenContext,
): PlaceOpen | null {
  const fallback: WorkspaceTabLocation | null = context.kinds.includes(viewType)
    ? { kind: viewType, projectId, item: place }
    : null;
  if (!projectId) return fallback && { type: "open", location: fallback };
  const viewId = context.contentViewId(projectId, viewType);
  if (viewId) return { type: "open", location: projectViewLocation(projectId, viewId, place) };
  if (context.canAddContentView(projectId, viewType)) return { type: "add-view", projectId, viewType, place, fallback };
  return fallback && { type: "open", location: fallback };
}
