import { getContext, setContext } from "svelte";
import { FULL_PROJECT_EDIT_ACCESS, type ProjectEditAccess } from "$lib/projects/edit-access";

/** What the viewer may change in a project, by project id, for the Projects surfaces under one root. */
export interface ProjectEditAccessContext {
  /** The access in project `projectId`; full for null and while the project's access is not known. */
  of(projectId: string | null): ProjectEditAccess;
  /** Starts reading project `projectId`'s access. Call it from an effect, not while rendering. */
  ensure(projectId: string): void;
}

const PROJECT_EDIT_ACCESS_CONTEXT = Symbol("project-edit-access");

const FULL_ACCESS_CONTEXT: ProjectEditAccessContext = {
  of: () => FULL_PROJECT_EDIT_ACCESS,
  ensure: () => undefined,
};

/** Shares the edit access of each project with the Projects surfaces below. */
export function setProjectEditAccessContext(context: ProjectEditAccessContext): void {
  setContext(PROJECT_EDIT_ACCESS_CONTEXT, context);
}

/** The edit access the Projects root shares, or full access for a surface mounted outside one. */
export function getProjectEditAccessContext(): ProjectEditAccessContext {
  return getContext<ProjectEditAccessContext | undefined>(PROJECT_EDIT_ACCESS_CONTEXT) ?? FULL_ACCESS_CONTEXT;
}
