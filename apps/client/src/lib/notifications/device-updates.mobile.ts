import {
  MOBILE_UPDATE_NOTICE_TAPPED_EVENT,
  syncMobileUpdateNotice,
  takeMobileUpdateNoticeTap,
} from "$lib/api/mobile-updates";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { getMobileUpdateManager } from "$lib/stores/mobile-updates.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import { UPDATE_AUTO_CHECK_INTERVAL_MS } from "$lib/stores/update-policy";

/** The release newer than this build, or null. A build another store updates never reports one. */
export function availableAppUpdate(): string | null {
  return getMobileUpdateManager().offeredVersion;
}

/**
 * Installs the available release after the person agrees that the app closes for it.
 *
 * @returns False when there is no release this build can install, so the caller shows what the last check found.
 */
export async function installAvailableAppUpdate(): Promise<boolean> {
  const updates = getMobileUpdateManager();
  if (updates.installInFlight) return true;
  if (updates.offeredVersion === null) return false;
  await updates.installOffered();
  return true;
}

/** How often a visible app looks at whether a daily check is due. */
const DUE_CHECK_INTERVAL_MS = 60 * 60 * 1_000;

/** Checks for a release when this build can install one, then brings the system notification in line with the answer. */
async function checkForAppUpdate(): Promise<void> {
  const updates = getMobileUpdateManager();
  await updates.loadInstallAvailability();
  // A release that is being installed must not change under the install.
  if (!updates.installAvailable || updates.installInFlight) return;
  await updates.checkForUpdates({ force: true });
  // A failed check says nothing about the version the notification offers.
  if (updates.status === "error") return;
  const version = updates.offeredVersion;
  const { t } = getLocalization();
  await syncMobileUpdateNotice(version === null ? null : {
    version,
    title: t("notifications.appUpdate"),
    body: t("notifications.appUpdateDetail", version),
    channelName: t("notifications.updateChannel.name"),
    channelDescription: t("notifications.updateChannel.description"),
  });
}

/** Offers the install when a tap on the system notification opened the app, checking first after a cold start. */
async function followNoticeTap(): Promise<void> {
  if (!(await takeMobileUpdateNoticeTap())) return;
  if (availableAppUpdate() === null) await checkForAppUpdate();
  if (!(await installAvailableAppUpdate())) getSettingsLauncher().open("about");
}

/**
 * Checks for a release when the app starts and once a day while it is used, and follows taps on the notification that
 * offers one. Only the directly installed release APK checks, since other builds cannot install what the check finds.
 *
 * @returns A function that stops the checks.
 */
export function startAppUpdateChecks(): () => void {
  if (import.meta.env.DEV) return () => undefined;
  let checkedAtMs: number | null = null;

  const checkWhenDue = (): void => {
    if (document.visibilityState !== "visible") return;
    const nowMs = Date.now();
    if (checkedAtMs !== null && nowMs >= checkedAtMs && nowMs - checkedAtMs < UPDATE_AUTO_CHECK_INTERVAL_MS) return;
    checkedAtMs = nowMs;
    checkForAppUpdate().catch((error: unknown) => {
      console.warn("The automatic update check failed:", error);
    });
  };
  const followTap = (): void => {
    followNoticeTap().catch((error: unknown) => {
      console.error("The update notification could not be followed:", error);
    });
  };

  checkWhenDue();
  followTap();
  const timer = setInterval(checkWhenDue, DUE_CHECK_INTERVAL_MS);
  document.addEventListener("visibilitychange", checkWhenDue);
  window.addEventListener(MOBILE_UPDATE_NOTICE_TAPPED_EVENT, followTap);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", checkWhenDue);
    window.removeEventListener(MOBILE_UPDATE_NOTICE_TAPPED_EVENT, followTap);
  };
}
