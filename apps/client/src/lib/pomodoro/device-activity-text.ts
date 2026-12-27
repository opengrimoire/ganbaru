import type { Translate } from "$lib/i18n/translator.svelte";
import { syncDeviceName } from "$lib/sync/status";
import type { FocusOtherDeviceActivity } from "./device-activity";

/**
 * Describes what another device is doing, naming it from its enrolled device record.
 * @param t Typed translator.
 * @param activity A fresh activity row.
 */
export function focusActivityLine(t: Translate, activity: FocusOtherDeviceActivity): string {
  const otherDevice = t("pomodoroNotification.activityOtherDevice");
  const device = syncDeviceName(activity.device, otherDevice, otherDevice);
  const title = activity.eventTitle?.trim() || null;
  switch (activity.state) {
    case "focus": return t("pomodoroNotification.activityFocusing", device, title);
    case "short_break":
    case "long_break": return t("pomodoroNotification.activityOnBreak", device, title);
    case "paused": return t("pomodoroNotification.activityPaused", device, title);
  }
}

/**
 * One line per device, keeping each device's newest row.
 * @param t Typed translator.
 * @param activities Fresh activity rows of other devices.
 */
export function focusActivityLines(t: Translate, activities: readonly FocusOtherDeviceActivity[]): string[] {
  const newest = new Map<string, FocusOtherDeviceActivity>();
  for (const activity of activities) {
    const current = newest.get(activity.device.deviceId);
    if (!current || activity.updatedAtMs > current.updatedAtMs) newest.set(activity.device.deviceId, activity);
  }
  return [...newest.values()]
    .sort((left, right) => right.updatedAtMs - left.updatedAtMs)
    .map((activity) => focusActivityLine(t, activity));
}
