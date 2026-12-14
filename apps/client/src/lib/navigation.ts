import {
  BUILD_PLATFORM_PROFILE,
  platformHasCapability,
  type PlatformCapability,
  type PlatformProfile,
} from "$lib/platform";

export const APP_VIEWS = ["calendar", "projects", "notes", "chat", "quickNotes", "music"] as const;
export type View = (typeof APP_VIEWS)[number];

/** Views that show one thing for the whole app, so a tab of theirs belongs to no project and shows no item. */
const STANDALONE_VIEWS = ["calendar", "quickNotes", "music"] as const satisfies readonly View[];
export type StandaloneView = (typeof STANDALONE_VIEWS)[number];

const VIEW_SET = new Set<string>(APP_VIEWS);
const STANDALONE_VIEW_SET = new Set<View>(STANDALONE_VIEWS);
/** Phones have their own spaces for Quick notes and Music in the bottom bar, so only desktops show them as views. */
const VIEW_CAPABILITIES = {
  calendar: "view.calendar",
  projects: "view.projects",
  notes: "view.notes",
  chat: "view.chat",
  quickNotes: "tab.quick-notes",
  music: "tab.music",
} as const satisfies Readonly<Record<View, PlatformCapability>>;

export function isView(value: unknown): value is View {
  return typeof value === "string" && VIEW_SET.has(value);
}

/** Return whether a view shows one thing for the whole app, with no project or item to choose. */
export function isStandaloneView(view: View): view is StandaloneView {
  return STANDALONE_VIEW_SET.has(view);
}

/** Return whether a registered app view is available on a platform profile. */
export function isViewAvailable(
  view: View,
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
): boolean {
  return platformHasCapability(profile, VIEW_CAPABILITIES[view]);
}

/** Return app views exposed by a platform profile in stable navigation order. */
export function availableAppViews(
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
): View[] {
  return APP_VIEWS.filter((view) => isViewAvailable(view, profile));
}

/** Parse an initial view only when the build profile exposes that destination. */
export function parseInitialViewSearch(
  search: string,
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
): View | undefined {
  const params = new URLSearchParams(search);
  const view = params.get("view");
  return isView(view) && isViewAvailable(view, profile) ? view : undefined;
}
