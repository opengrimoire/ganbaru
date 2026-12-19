import type { ProjectMutation, ProjectsSnapshot } from "$lib/projects/types";

/**
 * Drop the tasks of every project outside `keptProjectIds` with the rows that belong to those tasks. Structure
 * (sections, statuses, priorities, tags, fields, and views) stays for all projects.
 *
 * @returns The same snapshot and no tasks when there is nothing to drop.
 */
export function withoutTaskRowsOutside(
  source: ProjectsSnapshot,
  keptProjectIds: ReadonlySet<string>,
): { snapshot: ProjectsSnapshot; dropped: ProjectsSnapshot["tasks"] } {
  const dropped = source.tasks.filter((task) => !keptProjectIds.has(task.projectId));
  if (dropped.length === 0) return { snapshot: source, dropped };
  const droppedIds = new Set(dropped.map((task) => task.id));
  const staying = <T extends { taskId: string }>(rows: readonly T[]): T[] =>
    rows.filter((row) => !droppedIds.has(row.taskId));
  return {
    dropped,
    snapshot: {
      ...source,
      tasks: source.tasks.filter((task) => !droppedIds.has(task.id)),
      checklistItems: staying(source.checklistItems),
      taskTagLinks: staying(source.taskTagLinks),
      taskPeople: staying(source.taskPeople),
      customFieldValues: staying(source.customFieldValues),
      customFieldOptionValues: staying(source.customFieldOptionValues),
      dependencies: source.dependencies.filter((dependency) =>
        !droppedIds.has(dependency.blockingTaskId) && !droppedIds.has(dependency.blockedTaskId)),
      eventLinks: staying(source.eventLinks),
      taskChangeEvents: staying(source.taskChangeEvents),
    },
  };
}

/** Whether a committed mutation that names no project may still have changed task rows. */
export function mutationTouchesTaskRows({ changed, removals }: ProjectMutation): boolean {
  return removals.length > 0 || [
    changed.tasks, changed.checklistItems, changed.taskTagLinks, changed.taskPeople, changed.customFieldValues,
    changed.customFieldOptions, changed.customFieldOptionValues, changed.dependencies, changed.eventLinks,
    changed.taskChangeEvents,
  ].some((rows) => rows.length > 0);
}
