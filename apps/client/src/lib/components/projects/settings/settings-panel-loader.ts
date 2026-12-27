import { createLazyComponentLoader } from "$lib/lazy-component-loader";

export type ProjectSettingsPanelComponent = typeof import("./ProjectSettingsPanel.svelte").default;
type ProjectDefaultsPanelComponent = typeof import("./ProjectCalendarDefaultsPanel.svelte").default;
type PlaceDefaultsPanelComponent = typeof import("./PlaceEventDefaultsPanel.svelte").default;

/** The constructors of the event defaults editors: one for a project, one for a group or no project. */
export interface EventDefaultsPanels {
  project: ProjectDefaultsPanelComponent;
  place: PlaceDefaultsPanelComponent;
}

/** A loaded settings dialog body. */
export type ProjectSettingsDialogPanel =
  | { kind: "settings"; component: ProjectSettingsPanelComponent }
  | { kind: "defaults"; panels: EventDefaultsPanels };

/** Keeps the settings panels and their pickers out of the shells that host the project content headers and the Calendar. */
const loader = createLazyComponentLoader<ProjectSettingsDialogPanel["kind"], ProjectSettingsDialogPanel>({
  settings: async () => ({
    default: { kind: "settings", component: (await import("./ProjectSettingsPanel.svelte")).default },
  }),
  defaults: async () => {
    const [project, place] = await Promise.all([
      import("./ProjectCalendarDefaultsPanel.svelte"),
      import("./PlaceEventDefaultsPanel.svelte"),
    ]);
    return { default: { kind: "defaults", panels: { project: project.default, place: place.default } } };
  },
});

/** Loads and caches the body of a settings dialog. */
export function loadProjectSettingsDialogPanel(
  kind: ProjectSettingsDialogPanel["kind"],
): Promise<ProjectSettingsDialogPanel> {
  return loader.load(kind);
}
