import type { SearchResult } from "$lib/api/navigation-search";
import { isView, type View } from "$lib/navigation";
import type { ProjectHostedViewType } from "$lib/projects/types";
import type { WorkspaceHostedPlace, WorkspaceTabLocation } from "$lib/workspace-tabs/model";

/** What picking a search result does. */
export type SearchPick =
  /** Open an app kind such as Calendar. */
  | { type: "kind"; kind: View }
  /** Search inside a place that only holds others, such as a group or a Notes folder. */
  | { type: "scope"; key: string }
  /** Open a project, or a page or channel inside its hosted view. */
  | { type: "open"; level: "project" | "item"; location: WorkspaceTabLocation }
  /**
   * Add the project's missing Notes or Chat view, then open the place inside it. `fallback` opens the place on its own
   * when adding the view fails, or is null when no other kind can show it.
   */
  | {
    type: "add-view";
    projectId: string;
    viewType: ProjectHostedViewType;
    place: WorkspaceHostedPlace;
    fallback: WorkspaceTabLocation | null;
  };

/** What the search tab knows about projects and kinds when it resolves a pick. */
export interface SearchPickContext {
  /** The id of the project's view hosting this kind, or null when the project has none this window shows. */
  hostedViewId(projectId: string, viewType: ProjectHostedViewType): string | null;
  /** Whether this person may add a view hosting this kind to the project. */
  canAddHostedView(projectId: string, viewType: ProjectHostedViewType): boolean;
  /** The kinds this window can show on their own. */
  kinds: readonly View[];
}

/** Return the location of a project view showing a place inside it. */
export function hostedPlaceLocation(projectId: string, viewId: string, place: WorkspaceHostedPlace): WorkspaceTabLocation {
  return { kind: "projects", projectId, item: { type: "project-view", id: viewId, place } };
}

function standaloneLocation(
  viewType: ProjectHostedViewType,
  projectId: string | null,
  place: WorkspaceHostedPlace,
  kinds: readonly View[],
): WorkspaceTabLocation | null {
  return kinds.includes(viewType) ? { kind: viewType, projectId, item: place } : null;
}

function openPlace(
  viewType: ProjectHostedViewType,
  projectId: string | null,
  place: WorkspaceHostedPlace,
  context: SearchPickContext,
): SearchPick | null {
  const fallback = standaloneLocation(viewType, projectId, place, context.kinds);
  if (!projectId) return fallback && { type: "open", level: "item", location: fallback };
  const viewId = context.hostedViewId(projectId, viewType);
  if (viewId) return { type: "open", level: "item", location: hostedPlaceLocation(projectId, viewId, place) };
  if (context.canAddHostedView(projectId, viewType)) return { type: "add-view", projectId, viewType, place, fallback };
  return fallback && { type: "open", level: "item", location: fallback };
}

/**
 * Decide what picking a search result does. A page or channel opens inside its project's Notes or Chat view, adding
 * that view when the project lacks one and the person may add it. Otherwise, and for a page without a project, it
 * opens in Notes or Chat on its own. Returns null when this window cannot show the result.
 */
export function resolveSearchPick(result: SearchResult, context: SearchPickContext): SearchPick | null {
  switch (result.kind) {
    case "kind":
      return isView(result.id) && context.kinds.includes(result.id) ? { type: "kind", kind: result.id } : null;
    case "group":
    case "folder":
      return { type: "scope", key: result.key };
    case "project":
      return { type: "open", level: "project", location: { kind: "projects", projectId: result.id, item: null } };
    case "page":
      return openPlace("notes", result.projectId, { type: "notes-page", id: result.id }, context);
    case "channel":
      return openPlace("chat", result.projectId, { type: "chat-channel", id: result.id }, context);
  }
}
