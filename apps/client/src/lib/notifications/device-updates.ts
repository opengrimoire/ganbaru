import { getUpdateManager, updateInProgress } from "$lib/stores/updates.svelte";

/** The release newer than this build, or null. The main window checks for it on its own schedule. */
export function availableAppUpdate(): string | null {
  const updates = getUpdateManager();
  return updates.status === "available" ? updates.latestVersion : null;
}

/**
 * Installs the available release after the person agrees to the restart.
 *
 * @returns False when this build cannot install it here, so the caller shows how to get it.
 */
export async function installAvailableAppUpdate(): Promise<boolean> {
  const updates = getUpdateManager();
  if (updateInProgress(updates.status)) return true;
  if (updates.status !== "available" || !updates.canInstallUpdate) return false;
  await updates.installOffered();
  return true;
}

/** Starts this platform's automatic update checks. The desktop shell already runs its own. */
export function startAppUpdateChecks(): () => void {
  return () => undefined;
}
