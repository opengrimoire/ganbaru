import { getConfigKey, setConfigKey } from "$lib/vault/config";
import { parseStarredIds } from "$lib/utils/sidebar-order";

export const HIDDEN_PROJECT_IDS_CONFIG_KEY = "calendar.hiddenProjectIds";
export const HIDE_WITHOUT_PROJECT_CONFIG_KEY = "calendar.hideEventsWithoutProject";

/** The projects and groups whose events the Calendar leaves out. Only hidden ones are kept, so a new one always shows. */
export interface HiddenCalendarProjects {
  /** Ids of hidden projects, and of groups whose own events are hidden. */
  projectIds: ReadonlySet<string>;
  /** Whether events that belong to no project or group are left out. */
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

/** Whether the Calendar shows the events of a project or group, or those without either for a missing id. */
export function calendarProjectShown(hidden: HiddenCalendarProjects, placeId: string | null | undefined): boolean {
  return placeId ? !hidden.projectIds.has(placeId) : !hidden.withoutProject;
}

/**
 * The choice after showing or hiding `projectIds`. Ids outside `knownIds` are dropped, so deleted projects and
 * groups do not accumulate.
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
