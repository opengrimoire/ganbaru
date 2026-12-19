import type { ScopeAccess, ScopeMember } from "$lib/api/collaboration";
import type { ProjectTaskCopy } from "$lib/api/project-task-copy";
import type { AccessRead } from "$lib/components/sharing/access-read";
import type { Project } from "./types";

/** The task a move starts from. */
export interface TaskMoveTarget {
  taskId: string;
  sourceProjectId: string;
}

/**
 * One move of a task into another project, which copies it there and then archives the original. A move copies only
 * once: after the copy commits, a failed archive retries the archive alone. The in-flight phases keep the token of
 * their request, so a late answer never lands on a newer move.
 */
export type TaskMoveState =
  | { phase: "closed" }
  | { phase: "choosing"; target: TaskMoveTarget; destinationProjectId: string | null; error: string | null }
  | { phase: "copying"; target: TaskMoveTarget; destinationProjectId: string; token: number }
  | { phase: "archiving"; target: TaskMoveTarget; destinationProjectId: string; copy: ProjectTaskCopy; token: number }
  | { phase: "archiveFailed"; target: TaskMoveTarget; destinationProjectId: string; copy: ProjectTaskCopy; error: string }
  | { phase: "done"; target: TaskMoveTarget; destinationProjectId: string; copy: ProjectTaskCopy };

export type TaskMoveEvent =
  | { type: "open"; target: TaskMoveTarget }
  | { type: "choose"; destinationProjectId: string }
  | { type: "confirm"; token: number }
  | { type: "copied"; token: number; copy: ProjectTaskCopy }
  | { type: "copyFailed"; token: number; error: string }
  | { type: "archived"; token: number }
  | { type: "archiveFailed"; token: number; error: string }
  | { type: "retryArchive"; token: number }
  | { type: "close" };

export const CLOSED_TASK_MOVE: TaskMoveState = { phase: "closed" };

/** The next state of a move; an event the current phase does not expect, or an answer for another token, changes nothing. */
export function transitionTaskMove(state: TaskMoveState, event: TaskMoveEvent): TaskMoveState {
  switch (event.type) {
    case "open":
      return state.phase === "closed" || state.phase === "done"
        ? { phase: "choosing", target: event.target, destinationProjectId: null, error: null }
        : state;
    case "choose":
      return state.phase === "choosing" ? { ...state, destinationProjectId: event.destinationProjectId, error: null } : state;
    case "confirm":
      if (state.phase !== "choosing" || state.destinationProjectId === null) return state;
      return { phase: "copying", target: state.target, destinationProjectId: state.destinationProjectId, token: event.token };
    case "copied":
      if (state.phase !== "copying" || state.token !== event.token) return state;
      return { phase: "archiving", target: state.target, destinationProjectId: state.destinationProjectId, copy: event.copy, token: event.token };
    case "copyFailed":
      if (state.phase !== "copying" || state.token !== event.token) return state;
      return { phase: "choosing", target: state.target, destinationProjectId: state.destinationProjectId, error: event.error };
    case "archived":
      if (state.phase !== "archiving" || state.token !== event.token) return state;
      return { phase: "done", target: state.target, destinationProjectId: state.destinationProjectId, copy: state.copy };
    case "archiveFailed":
      if (state.phase !== "archiving" || state.token !== event.token) return state;
      return { phase: "archiveFailed", target: state.target, destinationProjectId: state.destinationProjectId, copy: state.copy, error: event.error };
    case "retryArchive":
      if (state.phase !== "archiveFailed") return state;
      return { phase: "archiving", target: state.target, destinationProjectId: state.destinationProjectId, copy: state.copy, token: event.token };
    case "close":
      return state.phase === "copying" || state.phase === "archiving" ? state : CLOSED_TASK_MOVE;
  }
}

/** The projects a task of `sourceProjectId` can move into: every other project that is not archived and takes new tasks. */
export function taskMoveDestinations(
  projects: readonly Project[],
  sourceProjectId: string,
  acceptsTasks: (projectId: string) => boolean,
): Project[] {
  return projects.filter((project) => project.id !== sourceProjectId && project.status !== "archived" && acceptsTasks(project.id));
}

/**
 * What the move dialog knows about who can open its two projects. `ready` holds each project's access, or null for a
 * project whose access this device cannot read (`desktop_only`), so the dialog names no audience for it.
 */
export type TaskMovePeople =
  | { phase: "loading" }
  | { phase: "failed" }
  | { phase: "ready"; source: ScopeAccess | null; destination: ScopeAccess | null };

type ReadAnswer = { kind: "loading" } | { kind: "failed" } | { kind: "known"; access: ScopeAccess | null };

function readAnswer(read: AccessRead): ReadAnswer {
  if (read.phase === "loaded") return { kind: "known", access: read.access };
  if (read.phase === "failed") return read.code === "desktop_only" ? { kind: "known", access: null } : { kind: "failed" };
  if (read.phase === "loading" && read.previous?.kind === "access") return { kind: "known", access: read.previous.access };
  return { kind: "loading" };
}

/** The dialog's view of both access reads: a failure of either first, so its retry shows, then waiting, then both answers. */
export function taskMovePeople(source: AccessRead, destination: AccessRead): TaskMovePeople {
  const from = readAnswer(source);
  const to = readAnswer(destination);
  if (from.kind === "failed" || to.kind === "failed") return { phase: "failed" };
  if (from.kind === "loading" || to.kind === "loading") return { phase: "loading" };
  return { phase: "ready", source: from.access, destination: to.access };
}

/** Who a move changes access for, other than the viewer, who reaches both projects. */
export interface TaskMoveAudience {
  /** People of the destination who cannot open the source, so they start seeing the task. */
  gains: ScopeMember[];
  /** People of the source who cannot open the destination, so they stop seeing the task. */
  loses: ScopeMember[];
}

/** The active people other than the viewer who can open a project; nobody else in a project that is not shared. */
function openers(access: ScopeAccess, ownPersonId: string | null): Map<string, ScopeMember> {
  if (access.sharing === "private") return new Map();
  return new Map(access.members
    .filter((member) => member.status === "active" && member.personId !== ownPersonId)
    .map((member) => [member.personId, member]));
}

/** The people a move from `source` into `destination` gives the task to and takes it from. */
export function taskMoveAudience(source: ScopeAccess, destination: ScopeAccess, ownPersonId: string | null): TaskMoveAudience {
  const from = openers(source, ownPersonId);
  const to = openers(destination, ownPersonId);
  return {
    gains: [...to.values()].filter((member) => !from.has(member.personId)),
    loses: [...from.values()].filter((member) => !to.has(member.personId)),
  };
}

/** The people of one role on the original the destination cannot take, sorted and once each, as the copy reports them. */
export function predictedDroppedPeople(personIds: readonly string[], assignableIds: readonly string[]): string[] {
  const assignable = new Set(assignableIds);
  return [...new Set(personIds.filter((personId) => !assignable.has(personId)))].sort();
}
