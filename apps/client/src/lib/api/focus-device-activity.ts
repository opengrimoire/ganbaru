import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import { listenSyncApplied } from "$lib/api/sync";
import {
  focusActivityChanged,
  otherDevicePomodoroState,
  parseFocusDeviceActivity,
  type FocusOtherDeviceActivity,
} from "$lib/pomodoro/device-activity";
import type { RemoteFocusRequest } from "$lib/pomodoro/remote-control";
import type { OtherDeviceRunLookup } from "$lib/pomodoro/segments";

/**
 * Read what other enrolled devices are focusing on, validated before the UI uses it.
 *
 * Kept apart from `$lib/api/focus` because Focus overlay windows import that module and
 * may reach only the commands their narrow permission set allows.
 */
export async function readFocusDeviceActivity(): Promise<FocusOtherDeviceActivity[]> {
  const dbUrl = await ensureDbUrl();
  return parseFocusDeviceActivity(await invoke<unknown>("focus_device_activity", { dbUrl }));
}

/**
 * Asks another device to change the run it executes. The answer arrives with its activity.
 * @param request The pressed control with the state the user saw.
 */
export async function requestRemoteFocusControl(request: RemoteFocusRequest): Promise<void> {
  await invoke<void>("focus_request_remote_control", { request });
}

/**
 * Follows the Focus activity of other devices until it is stopped.
 * @param onActivities Receives every newer read. A failed read finds no activity.
 * @param onChanged Runs when sync applied Focus changes, before the read that follows them.
 */
export function followFocusActivities(
  onActivities: (activities: FocusOtherDeviceActivity[]) => void,
  onChanged: () => void = () => {},
): { refresh: () => Promise<void>; stop: () => void } {
  let stopped = false;
  let newestRead = 0;
  let stopListening: (() => void) | null = null;

  async function read(): Promise<void> {
    const current = ++newestRead;
    let activities: FocusOtherDeviceActivity[] = [];
    try {
      activities = await readFocusDeviceActivity();
    } catch (error) {
      console.warn("Failed to read Focus activity of other devices:", error);
    }
    if (stopped || current !== newestRead) return;
    onActivities(activities);
  }

  async function start(): Promise<void> {
    try {
      const stop = await listenSyncApplied((tables) => {
        if (stopped || !focusActivityChanged(tables)) return;
        onChanged();
        void read();
      });
      if (stopped) stop();
      else stopListening = stop;
    } catch (error) {
      console.warn("Failed to follow Focus of other devices:", error);
    }
    if (!stopped) await read();
  }

  void start();
  return {
    refresh: read,
    stop: () => {
      stopped = true;
      stopListening?.();
    },
  };
}

/**
 * Follows the runs of other devices until the returned function is called.
 * @param onRuns Receives the lookup of every newer read. A failed read finds no run.
 * @param onChanged Runs when sync applied Focus changes, before the read that follows them.
 * @returns A function that stops following.
 */
export function followOtherDeviceRuns(
  onRuns: (lookup: OtherDeviceRunLookup) => void,
  onChanged: () => void,
): () => void {
  const { stop } = followFocusActivities(
    (activities) => onRuns((events, nowMs) => otherDevicePomodoroState(activities, events, nowMs)),
    onChanged,
  );
  return stop;
}
