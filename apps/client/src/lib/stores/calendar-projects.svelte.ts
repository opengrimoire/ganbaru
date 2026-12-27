import {
  HIDDEN_PROJECT_IDS_CONFIG_KEY,
  HIDE_WITHOUT_PROJECT_CONFIG_KEY,
  loadHiddenCalendarProjects,
  saveHiddenCalendarProjects,
  withCalendarProjectsShown,
  type HiddenCalendarProjects,
} from "$lib/calendar/project-visibility";
import { getProjects } from "$lib/stores/projects.svelte";
import { configKeyChanged, onConfigChangedElsewhere } from "$lib/vault/config";

let hidden = $state.raw<HiddenCalendarProjects>(loadHiddenCalendarProjects());

onConfigChangedElsewhere((keys) => {
  if (configKeyChanged(keys, HIDDEN_PROJECT_IDS_CONFIG_KEY) || configKeyChanged(keys, HIDE_WITHOUT_PROJECT_CONFIG_KEY)) {
    hidden = loadHiddenCalendarProjects();
  }
});

function update(next: HiddenCalendarProjects): void {
  hidden = next;
  saveHiddenCalendarProjects(next);
}

/** Which projects' and groups' events the main Calendar shows. A project's own Calendar always shows its events. */
export function getCalendarProjects() {
  return {
    get hidden(): HiddenCalendarProjects {
      return hidden;
    },
    setProjectsShown(projectIds: readonly string[], shown: boolean): void {
      const { projects, groups } = getProjects();
      const known = new Set([...projects, ...groups].map((place) => place.id));
      update(withCalendarProjectsShown(hidden, projectIds, shown, known));
    },
    setWithoutProjectShown(shown: boolean): void {
      update({ ...hidden, withoutProject: !shown });
    },
  };
}
