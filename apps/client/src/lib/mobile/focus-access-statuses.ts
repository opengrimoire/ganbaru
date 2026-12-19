import { mobileBackgroundExecutionStatus } from "$lib/scheduling/mobile-background-execution";
import { mobileDistractionsAccessStatus } from "$lib/scheduling/mobile-distractions";
import { mobileNotificationAccessStatus } from "$lib/scheduling/mobile-notification-access";
import type { FocusAccessStatuses } from "./focus-access-steps";

/** No status read yet. */
export const UNREAD_FOCUS_ACCESS_STATUSES: FocusAccessStatuses = { background: null, notifications: null, distractions: null };

/**
 * Reads every access status Android reports. A status that cannot be read keeps its value in `previous`, and `complete`
 * tells whether all of them were read.
 */
export async function readFocusAccessStatuses(
  previous: FocusAccessStatuses = UNREAD_FOCUS_ACCESS_STATUSES,
): Promise<{ statuses: FocusAccessStatuses; complete: boolean }> {
  const [background, notifications, distractions] = await Promise.allSettled([
    mobileBackgroundExecutionStatus(),
    mobileNotificationAccessStatus(),
    mobileDistractionsAccessStatus(),
  ]);
  const failures = [background, notifications, distractions].filter((result) => result.status === "rejected");
  for (const failure of failures) console.warn("Android Focus access status failed", failure.reason);
  return {
    statuses: {
      background: background.status === "fulfilled" ? background.value : previous.background,
      notifications: notifications.status === "fulfilled" ? notifications.value : previous.notifications,
      distractions: distractions.status === "fulfilled" ? distractions.value : previous.distractions,
    },
    complete: failures.length === 0,
  };
}
