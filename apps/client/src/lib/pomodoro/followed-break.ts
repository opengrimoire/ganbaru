import type { FocusOtherDeviceActivity } from "./device-activity";
import { newestFocusActivities } from "./device-activity-text";

/** A break that another device runs and this device shows too. */
export interface FollowedBreak {
  activity: FocusOtherDeviceActivity;
  phase: "short_break" | "long_break";
  endsAtMs: number;
}

/**
 * The break that the newest run of another device is on. Only a confirmed, running break counts: one that the plan
 * merely expects, or one that waits for the return, could cover this device while the other one is out of reach.
 *
 * @param activities Fresh activity rows of other devices.
 * @param nowMs The wall clock in milliseconds.
 * @returns Null also once this device asked to end the break, because an answer may never come.
 */
export function followedBreak(activities: readonly FocusOtherDeviceActivity[], nowMs: number): FollowedBreak | null {
  const activity = newestFocusActivities(activities)
    .find(({ runId, mode }) => runId !== null && mode && mode !== "stopped" && mode !== "expired");
  if (!activity || activity.mode !== "running" || activity.phaseEndsAtMs === null) return null;
  if (activity.state !== "short_break" && activity.state !== "long_break") return null;
  if (nowMs >= Math.min(activity.phaseEndsAtMs, activity.expiresAtMs) || endsHere(activity)) return null;
  return { activity, phase: activity.state, endsAtMs: activity.phaseEndsAtMs };
}

/** Whether a request from here ends the break and the other device did not refuse it. */
function endsHere({ control }: FocusOtherDeviceActivity): boolean {
  return !!control && control.state !== "rejected" && (control.intent === "skip_break" || control.intent === "stop");
}
