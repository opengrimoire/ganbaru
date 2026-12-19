import { getMobileUpdateManager } from "$lib/stores/mobile-updates.svelte";
import { UPDATE_AUTO_CHECK_INTERVAL_MS } from "$lib/stores/update-policy";
import { compareVersions } from "$lib/utils/semver";

/** The release newer than this build, or null. A build another store updates never reports one. */
export function availableAppUpdate(): string | null {
  const updates = getMobileUpdateManager();
  const { installAvailable, installedVersion, latestVersion } = updates;
  // The last release found stays listed while another check runs or fails.
  if (!installAvailable || installedVersion === null || latestVersion === null) return null;
  return compareVersions(latestVersion, installedVersion) > 0 ? latestVersion : null;
}

/** How often a visible app looks at whether a daily check is due. */
const DUE_CHECK_INTERVAL_MS = 60 * 60 * 1_000;

/**
 * Checks for a release when the app starts and once a day while it is used. Only the directly installed release APK
 * checks, since other builds cannot install what the check finds.
 *
 * @returns A function that stops the checks.
 */
export function startAppUpdateChecks(): () => void {
  if (import.meta.env.DEV) return () => undefined;
  const updates = getMobileUpdateManager();
  let checkedAtMs: number | null = null;

  async function checkWhenDue(): Promise<void> {
    if (document.visibilityState !== "visible") return;
    const nowMs = Date.now();
    if (checkedAtMs !== null && nowMs >= checkedAtMs && nowMs - checkedAtMs < UPDATE_AUTO_CHECK_INTERVAL_MS) return;
    checkedAtMs = nowMs;
    await updates.loadInstallAvailability();
    // A release that is being installed must not change under the install.
    if (!updates.installAvailable || updates.installInFlight) return;
    await updates.checkForUpdates({ force: true });
  }

  const check = () => void checkWhenDue();
  check();
  const timer = setInterval(check, DUE_CHECK_INTERVAL_MS);
  document.addEventListener("visibilitychange", check);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", check);
  };
}
