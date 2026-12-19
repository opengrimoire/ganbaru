import type { View } from "$lib/navigation";
import type { ProjectContentViewType } from "$lib/projects/types";

/** What the phone shell knows about a project tab when choosing the workspace it shows. */
export interface MobileProjectContentState {
  /** The selected project's open Notes or Chat view, or null while a task view is open. */
  openContentView: ProjectContentViewType | null;
  /** Whether a project and its group are selected; Notes and Chat need them for their scope. */
  projectSelected: boolean;
}

/**
 * Returns the workspace the phone shows for the current tab. A project tab shows the project's Notes or Chat in place
 * of a task view when that view is open, as the desktop does, so the tab keeps the user inside the project.
 */
export function mobileWorkspaceSurface(current: View, project: MobileProjectContentState | null): View {
  if (current !== "projects" || !project?.openContentView || !project.projectSelected) return current;
  return project.openContentView;
}

/** What the phone shell knows about the Projects store and the tabs when choosing whether to show the Projects view. */
export interface MobileProjectsStartState {
  /** Whether the projects are read. */
  loaded: boolean;
  /** Whether reading the projects failed, which the Projects view reports with a retry. */
  loadFailed: boolean;
  /** Whether the shown tab is still restoring its place into the stores. */
  restoring: boolean;
}

/**
 * Returns whether the Projects view has something to show for the first time. Until then it has no project, or only a
 * stand-in for the tab's own, so showing it would flash an empty view before the tab's project or its Notes or Chat.
 * @param state The store and tabs state, or null before the Projects store loads.
 */
export function mobileProjectsStartSettled(state: MobileProjectsStartState | null): boolean {
  if (!state) return false;
  return state.loadFailed || (state.loaded && !state.restoring);
}
