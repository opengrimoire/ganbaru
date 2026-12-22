import { getConfigKey, setConfigKey } from "$lib/vault/config";
import { parseStarredIds } from "$lib/utils/sidebar-order";

export const HIDDEN_PROJECT_IDS_CONFIG_KEY = "calendar.hiddenProjectIds";
export const HIDE_WITHOUT_PROJECT_CONFIG_KEY = "calendar.hideEventsWithoutProject";

/** The projects whose events the Calendar leaves out. Only hidden ones are kept, so a new project always shows. */
export interface HiddenCalendarProjects {
  projectIds: ReadonlySet<string>;
  /** Whether events that belong to no project are left out. */
  withoutProject: boolean;
}

/** Reads the saved choice, dropping malformed values. */
export function loadHiddenCalendarProjects(): HiddenCalendarProjects {
  return {
    projectIds: new Set(parseStarredIds(getConfigKey<unknown>(HIDDEN_PROJECT_IDS_CONFIG_KEY, undefined))),
    withoutProject: getConfigKey<unknown>(HIDE_WITHOUT_PROJECT_CONFIG_KEY, false) === true,
  };
}

/** Saves the choice, keeping no key for a value nothing is hidden by. */
export function saveHiddenCalendarProjects(hidden: HiddenCalendarProjects): void {
  setConfigKey(HIDDEN_PROJECT_IDS_CONFIG_KEY, hidden.projectIds.size > 0 ? [...hidden.projectIds] : undefined);
  setConfigKey(HIDE_WITHOUT_PROJECT_CONFIG_KEY, hidden.withoutProject || undefined);
}

/** Whether the Calendar shows the events of `projectId`, or those without a project for a missing one. */
export function calendarProjectShown(hidden: HiddenCalendarProjects, projectId: string | null | undefined): boolean {
  return projectId ? !hidden.projectIds.has(projectId) : !hidden.withoutProject;
}

/**
 * The choice after showing or hiding `projectIds`. Ids outside `knownIds` are dropped, so deleted projects do not
 * accumulate.
 */
export function withCalendarProjectsShown(
  hidden: HiddenCalendarProjects,
  projectIds: readonly string[],
  shown: boolean,
  knownIds: ReadonlySet<string>,
): HiddenCalendarProjects {
  const next = new Set([...hidden.projectIds].filter((id) => knownIds.has(id)));
  for (const id of projectIds) {
    if (shown) next.delete(id);
    else next.add(id);
  }
  return { ...hidden, projectIds: next };
}
