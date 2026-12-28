import type { Translate } from "$lib/i18n/translator.svelte";
import { focusActivityDeviceName } from "./device-activity-text";
import type { FocusControlIntent, FocusOtherDeviceActivity } from "./device-activity";

/** The changes the menu asks another device to make to its run. */
export type RemoteFocusIntent = Extract<FocusControlIntent, "pause" | "resume" | "stop" | "skip_break">;

/** One press of a remote control, with the run and the state the user saw. */
export interface RemoteFocusRequest {
  targetDeviceId: string;
  runId: string;
  intent: RemoteFocusIntent;
  seenUpdatedAtMs: number;
}

/** The hand-over of a press to the native owner, which then follows the request until it settles. */
export type RemoteFocusSend =
  | { phase: "idle" }
  | { phase: "sending"; request: RemoteFocusRequest }
  | { phase: "failed"; request: RemoteFocusRequest };

/** What the menu shows about the last request for one run. */
export type RemoteFocusProgress =
  | { phase: "none" }
  | { phase: "pending"; intent: FocusControlIntent }
  | { phase: "failed"; intent: FocusControlIntent; reason: "not_sent" | "no_answer" | "state_changed" | "not_allowed" };

/**
 * The controls that the state of another device's run accepts, in menu order.
 * @param activity A fresh activity row.
 * @returns No intents when the device does not answer requests.
 */
export function remoteFocusIntents(activity: FocusOtherDeviceActivity): RemoteFocusIntent[] {
  if (activity.runId === null) return [];
  switch (activity.mode) {
    case "running": return [activity.state === "focus" ? "pause" : "skip_break", "stop"];
    case "manual_pause": return ["resume", "stop"];
    case "return_wait": return ["skip_break", "stop"];
    case "idle_pause":
    case "idle_failed":
    case "suspended": return ["stop"];
    case "stopped":
    case "expired":
    case null:
    case undefined: return [];
  }
}

/**
 * The request for a pressed control.
 * @param activity The activity row the control belongs to.
 * @param intent The pressed control.
 * @returns Null when the row names no run.
 */
export function remoteFocusRequest(
  activity: FocusOtherDeviceActivity,
  intent: RemoteFocusIntent,
): RemoteFocusRequest | null {
  if (activity.runId === null) return null;
  return {
    targetDeviceId: activity.device.deviceId,
    runId: activity.runId,
    intent,
    seenUpdatedAtMs: activity.updatedAtMs,
  };
}

/**
 * Joins the hand-over in this view with the native state of the request for one run.
 * @param activity The activity row of the run.
 * @param send The hand-over of the last press.
 */
export function remoteFocusProgress(activity: FocusOtherDeviceActivity, send: RemoteFocusSend): RemoteFocusProgress {
  if (send.phase !== "idle" && send.request.targetDeviceId === activity.device.deviceId
    && send.request.runId === activity.runId) {
    return send.phase === "sending"
      ? { phase: "pending", intent: send.request.intent }
      : { phase: "failed", intent: send.request.intent, reason: "not_sent" };
  }
  const control = activity.control ?? null;
  if (control === null) return { phase: "none" };
  switch (control.state) {
    case "pending": return { phase: "pending", intent: control.intent };
    case "timed_out": return { phase: "failed", intent: control.intent, reason: "no_answer" };
    case "rejected": return {
      phase: "failed",
      intent: control.intent,
      reason: control.code === "not_allowed" ? "not_allowed" : "state_changed",
    };
  }
}

/**
 * Whether a request still waits for any device. A device makes one request at a time.
 * @param activities Fresh activity rows of other devices.
 * @param send The hand-over of the last press.
 */
export function remoteFocusBusy(activities: readonly FocusOtherDeviceActivity[], send: RemoteFocusSend): boolean {
  return send.phase === "sending" || remoteFocusDeadline(activities) !== null;
}

/**
 * When the pending request ends without an answer.
 * @param activities Fresh activity rows of other devices.
 * @returns The wall clock instant in milliseconds, or null when nothing is pending.
 */
export function remoteFocusDeadline(activities: readonly FocusOtherDeviceActivity[]): number | null {
  for (const { control } of activities) {
    if (control?.state === "pending") return control.expiresAtMs;
  }
  return null;
}

/**
 * The label of a remote control, equal to the control of a local run.
 * @param t Typed translator.
 * @param intent The control.
 */
export function remoteFocusLabel(t: Translate, intent: RemoteFocusIntent): string {
  switch (intent) {
    case "pause": return t("titleBar.pomodoro.pauseFocus");
    case "resume": return t("titleBar.pomodoro.resumeFocus");
    case "skip_break": return t("titleBar.pomodoro.startFocusNow");
    case "stop": return t("focusDialog.stopSession");
  }
}

/**
 * Says why the last request had no effect.
 * @param t Typed translator.
 * @param activity The activity row of the run.
 * @param progress The progress of the request for that run.
 * @returns Null unless the request failed.
 */
export function remoteFocusError(
  t: Translate,
  activity: FocusOtherDeviceActivity,
  progress: RemoteFocusProgress,
): string | null {
  if (progress.phase !== "failed") return null;
  const device = focusActivityDeviceName(t, activity);
  switch (progress.reason) {
    case "not_sent": return t("pomodoroNotification.activityNotSent", device);
    case "no_answer": return t("pomodoroNotification.activityNoAnswer", device);
    case "state_changed": return t("pomodoroNotification.activityStateChanged", device);
    case "not_allowed": return t("pomodoroNotification.activityNotAllowed", device);
  }
}
