import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import { withLocalizedProjectsRefusal } from "$lib/projects/refusals";

/** A request to copy task `taskId` and its open subtasks into project `projectId`. */
export interface ProjectTaskCopyRequest {
  taskId: string;
  projectId: string;
  /** The section the copy goes into; the destination's first open section when absent. */
  sectionId?: string;
  /** The status the copy takes; the destination's first live status of the same category when absent. */
  statusId?: string;
}

/** What a task copy made and what it left behind. */
export interface ProjectTaskCopy {
  /** The id of the copied task. */
  taskId: string;
  /** The ids of the copied subtasks, in the original's section order. */
  subtaskIds: string[];
  /** Person ids assigned on the original who may not be assigned in the destination, sorted. */
  droppedAssignees: string[];
  /** Person ids reviewing the original who may not review in the destination, sorted. */
  droppedReviewers: string[];
}

function readStringList(value: unknown, label: string): string[] {
  if (!Array.isArray(value) || value.some((item) => typeof item !== "string")) {
    throw new Error(`Invalid task copy response: ${label} must be a list of strings`);
  }
  return value as string[];
}

/** Validates the native answer of a task copy before the interface relies on its ids. */
export function parseProjectTaskCopy(value: unknown): ProjectTaskCopy {
  if (typeof value !== "object" || value === null) throw new Error("Invalid task copy response: expected an object");
  const record = value as Record<string, unknown>;
  if (typeof record.taskId !== "string" || record.taskId.length === 0) {
    throw new Error("Invalid task copy response: taskId must be a non-empty string");
  }
  return {
    taskId: record.taskId,
    subtaskIds: readStringList(record.subtaskIds, "subtaskIds"),
    droppedAssignees: readStringList(record.droppedAssignees, "droppedAssignees"),
    droppedReviewers: readStringList(record.droppedReviewers, "droppedReviewers"),
  };
}

/**
 * Copies a task and its open subtasks into another project in one transaction, the form a move across spaces takes.
 * The original stays untouched; the caller archives it once the copy commits.
 */
export async function copyProjectTask(request: ProjectTaskCopyRequest): Promise<ProjectTaskCopy> {
  const dbUrl = await ensureDbUrl();
  const response = await withLocalizedProjectsRefusal(() => invoke<unknown>("projects_copy_task", { dbUrl, request }));
  return parseProjectTaskCopy(response);
}
