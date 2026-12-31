import type { FocusOtherDeviceActivity } from "./device-activity";
import type { FocusSessionView } from "./session-view";

/** A break that another device runs and this device shows too. */
export type FollowedBreak = {
  activity: FocusOtherDeviceActivity;
  phase: "short_break" | "long_break";
} & (
  | { kind: "running"; endsAtMs: number }
  /** The time is over and the run waits for the return. */
  | { kind: "finished"; endedAtMs: number }
);

/**
 * The break of another device that covers this one. Only a confirmed break counts: one that the plan merely expects
 * could cover this device while the other one is out of reach.
 *
 * @param session The session on show, which is of another device only while none is open here.
 * @param nowMs The wall clock in milliseconds.
 * @returns Null also once this device asked to end the break, because an answer may never come.
 */
export function followedBreak(session: FocusSessionView, nowMs: number): FollowedBreak | null {
  if (session.kind === "none" || session.source.kind === "local" || session.phase === "focus") return null;
  const { phase, mode, source: { activity } } = session;
  if (endsHere(activity)) return null;
  if (mode === "return_wait") {
    return { kind: "finished", activity, phase, endedAtMs: activity.segment?.actualEndMs ?? activity.phaseEndsAtMs ?? activity.updatedAtMs };
  }
  if (mode !== "running" || activity.phaseEndsAtMs === null || nowMs >= activity.phaseEndsAtMs) return null;
  return { kind: "running", activity, phase, endsAtMs: activity.phaseEndsAtMs };
}

/** Whether a request from here ends the break and the other device did not refuse it. */
function endsHere({ control }: FocusOtherDeviceActivity): boolean {
  return !!control && control.state !== "rejected" && (control.intent === "skip_break" || control.intent === "stop");
}
