import { activeVaultIdentity } from "$lib/vault/active-vault";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";

/** The open task and the selected tasks of a pane's Projects view. */
export interface ProjectRouteSelection {
  taskId: string | null;
  taskIds: string[];
}

interface SavedProjectRouteSelection extends ProjectRouteSelection {
  vaultId: string | null;
  projectId: string;
}

const selections = new Map<WorkspacePaneScope, SavedProjectRouteSelection>();

/** Remembers the task selection of the pane's Projects view, as it is taken down. */
export function rememberProjectRouteSelection(
  scope: WorkspacePaneScope,
  projectId: string | null,
  selection: ProjectRouteSelection,
): void {
  if (projectId === null || (selection.taskId === null && selection.taskIds.length === 0)) {
    selections.delete(scope);
    return;
  }
  selections.set(scope, {
    vaultId: activeVaultIdentity(),
    projectId,
    taskId: selection.taskId,
    taskIds: [...selection.taskIds],
  });
}

/**
 * Returns the selection the pane's Projects view had on `projectId`, keeping only tasks `hasTask` still finds. A view
 * rebuilt on another project or in another vault starts with nothing selected.
 */
export function recallProjectRouteSelection(
  scope: WorkspacePaneScope,
  projectId: string | null,
  hasTask: (taskId: string) => boolean,
): ProjectRouteSelection | null {
  const saved = selections.get(scope);
  if (!saved || saved.projectId !== projectId || saved.vaultId !== activeVaultIdentity()) return null;
  const taskId = saved.taskId !== null && hasTask(saved.taskId) ? saved.taskId : null;
  const taskIds = saved.taskIds.filter(hasTask);
  return taskId === null && taskIds.length === 0 ? null : { taskId, taskIds };
}

/** Forgets every remembered Projects selection. */
export function forgetProjectRouteSelections(): void {
  selections.clear();
}
