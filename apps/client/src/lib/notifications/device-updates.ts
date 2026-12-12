import { getUpdateManager } from "$lib/stores/updates.svelte";

/** The release newer than this build, or null. The main window checks for it on its own schedule. */
export function availableAppUpdate(): string | null {
  const updates = getUpdateManager();
  return updates.status === "available" ? updates.latestVersion : null;
}

/** Starts this platform's automatic update checks. The desktop shell already runs its own. */
export function startAppUpdateChecks(): () => void {
  return () => undefined;
}
