import { availableAppViews } from "$lib/navigation";
import { projectEditAccess } from "$lib/projects/edit-access";
import type { ProjectHostedViewType } from "$lib/projects/types";
import { canAddProjectViewType } from "$lib/projects/views";
import type { WorkspaceHostedPlace, WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import {
  hostedPlaceLocation,
  resolvePlaceOpen,
  type PlaceOpen,
  type PlaceOpenContext,
} from "$lib/workspace-tabs/place-open";
import { getProjectPeople } from "./project-people.svelte";
import { getProjects } from "./projects.svelte";
import { getWorkspaceTabs, type OpenWorkspaceLocationOptions } from "./workspace-tabs.svelte";

/** Return what resolving a place needs from this window's projects, the person's access, and the kinds it shows. */
export function placeOpenContext(): PlaceOpenContext {
  const projects = getProjects();
  const projectPeople = getProjectPeople();
  return {
    hostedViewId: (projectId, viewType) =>
      projects.viewsForProject(projectId).find((view) => view.viewType === viewType)?.id ?? null,
    canAddHostedView: (projectId: string, viewType: ProjectHostedViewType) => {
      if (!projects.hostableViewTypes.includes(viewType)) return false;
      const views = projects.views.filter((view) => view.projectId === projectId);
      return canAddProjectViewType(views, viewType) && projectEditAccess(projectPeople.read(projectId)).structure;
    },
    kinds: availableAppViews(),
  };
}

/**
 * Carry out a resolved open, adding the project's missing Notes or Chat view first when it asks for one, and hand the
 * location to `land`, which opens it in a new tab or takes the current tab there. When adding the view fails, the place
 * opens on its own if another kind can show it. Returns whether the place landed, which it does not once `isCurrent`
 * turns false while the view is added.
 *
 * @throws The failure to add the view when no other kind can show the place.
 */
export async function runPlaceOpen(
  open: PlaceOpen,
  land: (location: WorkspaceTabLocation) => void,
  isCurrent: () => boolean = () => true,
): Promise<boolean> {
  if (open.type === "open") {
    land(open.location);
    return true;
  }
  let viewId: string;
  try {
    viewId = await getProjects().addView(open.projectId, open.viewType);
  } catch (error) {
    if (!open.fallback || !isCurrent()) throw error;
    console.warn("Failed to add a project view; opening the place on its own:", error);
    land(open.fallback);
    return true;
  }
  if (!isCurrent()) return false;
  land(hostedPlaceLocation(open.projectId, viewId, open.place));
  return true;
}

/**
 * Open Notes or Chat in a new tab, at a page, channel, or reply thread when one is given. What belongs to a project
 * lands inside the project's own Notes or Chat view, so every tab inside a project shows that project. A failure is
 * logged, since the gesture that asked has nothing to show it in.
 */
export function openPlaceInTab(
  viewType: ProjectHostedViewType,
  projectId: string | null,
  place: WorkspaceHostedPlace | null,
  options: OpenWorkspaceLocationOptions = {},
): void {
  void openResolvedPlace(viewType, projectId, place, options).catch((error: unknown) => {
    console.error("Failed to open a place in a tab:", error);
  });
}

async function openResolvedPlace(
  viewType: ProjectHostedViewType,
  projectId: string | null,
  place: WorkspaceHostedPlace | null,
  options: OpenWorkspaceLocationOptions,
): Promise<void> {
  if (projectId !== null) await getProjects().ensureLoaded();
  const open = resolvePlaceOpen(viewType, projectId, place, placeOpenContext());
  if (open) await runPlaceOpen(open, (location) => getWorkspaceTabs().openLocation(location, options));
}

/**
 * Return the id of the project's view hosting `viewType`, adding that view first when the project lacks one and the
 * person may add it. Returns null when the project cannot host the kind here or adding the view failed, so the caller
 * shows the place on its own.
 */
export async function ensureHostedView(projectId: string, viewType: ProjectHostedViewType): Promise<string | null> {
  const projects = getProjects();
  await projects.ensureLoaded();
  const context = placeOpenContext();
  const existing = context.hostedViewId(projectId, viewType);
  if (existing) return existing;
  if (!context.canAddHostedView(projectId, viewType)) return null;
  try {
    return await projects.addView(projectId, viewType);
  } catch (error) {
    console.warn("Failed to add a project view; showing the place on its own:", error);
    return null;
  }
}
