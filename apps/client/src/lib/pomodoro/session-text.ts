import type { Translate } from "$lib/i18n/translator.svelte";
import { syncDeviceName } from "$lib/sync/device-names.svelte";
import type { FocusOtherDeviceActivity } from "./device-activity";
import { formatFocusSessionTime, type FocusSessionView } from "./session-view";

/**
 * Names another device from its enrolled device record.
 * @param t Typed translator.
 * @param activity A fresh activity row.
 */
export function focusActivityDeviceName(t: Translate, activity: FocusOtherDeviceActivity): string {
  const otherDevice = t("pomodoroNotification.activityOtherDevice");
  return syncDeviceName(activity.device, otherDevice, otherDevice);
}

/**
 * Adds the device that executes the session to a text about it, unless that is this device.
 * @param t Typed translator.
 * @param view The session on show.
 * @param text The text about the session.
 */
export function onSessionDevice(t: Translate, view: FocusSessionView, text: string): string {
  if (view.kind === "none" || view.source.kind === "local") return text;
  return t("titleBar.pomodoro.onDevice", text, focusActivityDeviceName(t, view.source.activity));
}

/**
 * The label of the button that opens the Pomodoro menu.
 * @param t Typed translator.
 * @param view The session on show.
 */
export function focusSessionButtonLabel(t: Translate, view: FocusSessionView): string {
  if (view.kind === "none") return t("titleBar.control.pomodoro");
  return onSessionDevice(t, view, t("titleBar.pomodoro.remaining", formatFocusSessionTime(view.remainingSeconds)));
}
