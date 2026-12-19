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
