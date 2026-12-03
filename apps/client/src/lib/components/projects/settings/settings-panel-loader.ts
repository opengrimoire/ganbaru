import { createLazyComponentLoader } from "$lib/lazy-component-loader";

export type ProjectSettingsPanelComponent = typeof import("./ProjectSettingsPanel.svelte").default;

/** Keeps the settings panel and its icon picker out of the shells that host the project view strip. */
const loader = createLazyComponentLoader<"panel", ProjectSettingsPanelComponent>({
  panel: () => import("./ProjectSettingsPanel.svelte"),
});

/** Loads and caches the project settings panel constructor. */
export function loadProjectSettingsPanel(): Promise<ProjectSettingsPanelComponent> {
  return loader.load("panel");
}
