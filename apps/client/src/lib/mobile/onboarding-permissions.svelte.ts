import { mobileFocusOnboardingCompleted } from "$lib/scheduling/mobile-background-execution";
import { readFocusAccessStatuses } from "./focus-access-statuses";
import { FOCUS_ACCESS_STEP_ORDER, focusAccessSteps } from "./focus-access-steps";

/** How many permission screens this phone will show, counting every possible one until Android reports its accesses. */
let count = $state(FOCUS_ACCESS_STEP_ORDER.length);

/** The permission screens the onboarding's progress bar counts. */
export function onboardingPermissionCount(): number {
  return count;
}

/** Fixes the count to the screens the access review is showing. */
export function setOnboardingPermissionCount(screens: number): void {
  count = screens;
}

/**
 * Counts the permission screens ahead before the onboarding reaches them, so the bar has its final length from the
 * start and advances one segment per screen. A phone that already finished the access review shows none.
 */
export async function loadOnboardingPermissionCount(storage: Pick<Storage, "getItem"> | undefined): Promise<void> {
  if (mobileFocusOnboardingCompleted(storage)) {
    count = 0;
    return;
  }
  const { statuses } = await readFocusAccessStatuses();
  count = focusAccessSteps(statuses).length;
}
