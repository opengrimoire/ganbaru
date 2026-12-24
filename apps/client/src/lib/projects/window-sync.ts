import { listenSyncApplied } from "$lib/api/sync";
import { coalesceRefresh } from "$lib/sync/refresh-coalescer";
import type { ProjectMutation } from "$lib/projects/types";
import { createVaultChangeChannel } from "$lib/windows/vault-change-channel";
import { PROJECTS_SYNC_TABLES } from "./sync-events";

/** Key published when a committed change names no project, such as a group edit. */
export const PROJECTS_WORKSPACE_CHANGE_KEY = "workspace";

/**
 * Key for changes sync made to Projects rows. Applied rows can be deleted ones that no longer name their project, so it
 * marks every project as changed.
 */
export const PROJECTS_SYNC_CHANGE_KEY = "sync";

const projectChanges = createVaultChangeChannel("projects-changed");

/** Removal kinds that change rows the whole workspace shows, such as the sidebar. */
const WORKSPACE_REMOVAL_KINDS = new Set(["group", "project", "custom_emoji"]);

/**
 * Ids of the projects a committed mutation touched or deleted, else the projects the window shows, else the workspace
 * key. The workspace key also joins the ids when the commit changed workspace rows (projects, groups, or custom
 * emojis), so other windows read the workspace again only then.
 */
export function projectMutationChangeKeys(mutation: ProjectMutation, shownProjectIds: readonly (string | null)[]): string[] {
  const { changed } = mutation;
  const keys = new Set<string>([
    ...changed.projects.map((project) => project.id),
    ...[
      ...changed.tasks, ...changed.sections, ...changed.statuses, ...changed.priorities,
      ...changed.tags, ...changed.customFields, ...changed.views,
    ].map((row) => row.projectId),
    ...mutation.removals.flatMap((removal) => (removal.kind === "project" ? [removal.id] : [])),
  ]);
  const workspaceRows = changed.projects.length > 0 || changed.groups.length > 0 || changed.customEmojis.length > 0
    || mutation.removals.some((removal) => WORKSPACE_REMOVAL_KINDS.has(removal.kind));
  if (workspaceRows) keys.add(PROJECTS_WORKSPACE_CHANGE_KEY);
  if (keys.size > 0) return [...keys];
  const shown = new Set(shownProjectIds.filter((projectId): projectId is string => Boolean(projectId)));
  return shown.size > 0 ? [...shown] : [PROJECTS_WORKSPACE_CHANGE_KEY];
}

/** Whether a change names no project in particular, so every project's rows may have changed. */
export function changeNamesEveryProject(changedKeys: readonly string[]): boolean {
  return changedKeys.includes(PROJECTS_SYNC_CHANGE_KEY)
    || changedKeys.every((key) => key === PROJECTS_WORKSPACE_CHANGE_KEY);
}

/**
 * The shown projects another window's or device's change requires reading again, and whether the workspace has to
 * be read with them. A change to projects no pane shows reads nothing: those projects read when next shown.
 */
export function projectsToRefresh(
  changedKeys: ReadonlySet<string>,
  shownProjectIds: readonly string[],
): { workspace: boolean; projectIds: string[] } {
  const keys = [...changedKeys];
  const workspace = changeNamesEveryProject(keys) || changedKeys.has(PROJECTS_WORKSPACE_CHANGE_KEY);
  if (changeNamesEveryProject(keys)) return { workspace, projectIds: [...shownProjectIds] };
  return { workspace, projectIds: shownProjectIds.filter((projectId) => changedKeys.has(projectId)) };
}

/** Loaded projects whose data is still current after a change elsewhere: the shown ones, which reload, and the unchanged ones. */
export function projectsStillLoaded(
  loadedProjectIds: readonly string[],
  shownProjectIds: ReadonlySet<string>,
  changedKeys: ReadonlySet<string>,
): string[] {
  const everyProjectChanged = changedKeys.has(PROJECTS_SYNC_CHANGE_KEY);
  return loadedProjectIds.filter((projectId) =>
    shownProjectIds.has(projectId) || (!everyProjectChanged && !changedKeys.has(projectId)));
}

/** Tell other windows of this vault that Projects data changed. */
export function publishProjectChanges(mutation: ProjectMutation, shownProjectIds: readonly (string | null)[]): void {
  projectChanges.publish(projectMutationChangeKeys(mutation, shownProjectIds));
}

/** Tell other windows of this vault that a command whose answer carries no rows changed projects `projectIds`. */
export function publishProjectIdChanges(projectIds: readonly string[]): void {
  projectChanges.publish([...new Set(projectIds)]);
}

/** Tell other windows of this vault that sync recovery changed Projects rows, so every project reloads. */
export function publishProjectsSyncChange(): void {
  projectChanges.publish([PROJECTS_SYNC_CHANGE_KEY]);
}

/** Whether replicated changes to these tables affect Projects views. */
export function touchesProjects(tables: readonly string[]): boolean {
  return tables.some((table) => PROJECTS_SYNC_TABLES.has(table));
}

/**
 * Receive the project ids (or the workspace key) other windows changed, gathered per pause in their editing, and the
 * sync key when an enrolled device changed Projects rows.
 */
export async function listenForProjectChanges(onChange: (keys: ReadonlySet<string>) => void): Promise<() => void> {
  const stopWindows = await projectChanges.listen(onChange);
  // A catch-up applies a burst of notices; the first reloads at once and the rest fold into one more reload.
  const replicated = coalesceRefresh(
    () => onChange(new Set([PROJECTS_SYNC_CHANGE_KEY])),
    (error: unknown) => console.warn("Projects reload after sync failed", error),
  );
  try {
    const stopReplicated = await listenSyncApplied((tables) => {
      if (touchesProjects(tables)) replicated();
    });
    return () => {
      stopWindows();
      stopReplicated();
    };
  } catch (error: unknown) {
    stopWindows();
    throw error;
  }
}
