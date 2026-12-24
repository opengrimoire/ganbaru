import type { ScopeAccess } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";

/** Why a project's controls are limited, for the one line that says so. */
export type ProjectEditNotice = "view_only" | "tasks_only";

/**
 * What the viewer may change in a project, as the native write guard checks it: tasks, tags, checklists, assignees, reviewers,
 * dependencies, and field values need `edit_tasks`; the project itself, its sections, statuses, priorities, fields,
 * folders, and views need `manage_space`. Reminders are personal values a shared or pending project holds only empty,
 * whoever edits.
 */
export interface ProjectEditAccess {
  tasks: boolean;
  structure: boolean;
  reminders: boolean;
  notice: ProjectEditNotice | null;
}

/** Access in a private project, and while the project's access is not known yet. */
export const FULL_PROJECT_EDIT_ACCESS: ProjectEditAccess = { tasks: true, structure: true, reminders: true, notice: null };

/** The access a read last answered: the loaded one, or the last one while the same project reloads. */
function knownAccess(read: AccessRead): ScopeAccess | null {
  if (read.phase === "loaded") return read.access;
  if (read.phase === "loading" && read.previous?.kind === "access") return read.previous.access;
  return null;
}

/**
 * What the viewer may change in a project, from the read of its access. Only a known shared or pending answer limits
 * the controls: a read that has not answered, failed, or answers `desktop_only` on a device that never shares leaves
 * them enabled, and the native guard still refuses what the person may not do, with a localized reason.
 */
export function projectEditAccess(read: AccessRead): ProjectEditAccess {
  const access = knownAccess(read);
  if (access === null || access.sharing === "private") return FULL_PROJECT_EDIT_ACCESS;
  const tasks = access.ownCapabilities.includes("edit_tasks");
  const structure = access.ownCapabilities.includes("manage_space");
  const notice: ProjectEditNotice | null = !tasks && !structure ? "view_only" : !structure ? "tasks_only" : null;
  return { tasks, structure, reminders: false, notice };
}
