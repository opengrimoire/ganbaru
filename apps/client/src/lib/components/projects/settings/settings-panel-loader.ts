import { createLazyComponentLoader } from "$lib/lazy-component-loader";
import type { ProjectSettingsDialogScope } from "$lib/projects/toolbar";

export type ProjectSettingsPanelComponent = typeof import("./ProjectSettingsPanel.svelte").default;

type ProjectSettingsPanelModule = "settings" | "calendar";

/** Keeps the settings panels and their pickers out of the shells that host the project content headers and the Calendar. */
const loader = createLazyComponentLoader<ProjectSettingsPanelModule, ProjectSettingsPanelComponent>({
  settings: () => import("./ProjectSettingsPanel.svelte"),
  calendar: () => import("./ProjectCalendarDefaultsPanel.svelte"),
});

/** Loads and caches the constructor of the panel that edits `scope`. */
export function loadProjectSettingsPanel(scope: ProjectSettingsDialogScope): Promise<ProjectSettingsPanelComponent> {
  return loader.load(scope === "calendar" ? "calendar" : "settings");
}
