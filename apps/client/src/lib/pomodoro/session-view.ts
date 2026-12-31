import type { SegmentPhase } from "$lib/calendar/types";
import type { FocusOtherDeviceActivity } from "./device-activity";
import { focusPhaseElapsedMs, type FocusMode, type FocusTakeoverStep } from "./native-focus";
import type { RemoteFocusIntent } from "./remote-control";

/** Modes that another device's run can be followed in. */
type FollowableMode = Exclude<FocusMode, "stopped" | "expired" | "idle_failed">;

/** The open run of this device, as its native projection shows it now. */
export interface LocalFocusSession {
  phase: SegmentPhase;
  mode: FocusMode;
  remainingSeconds: number;
  totalSeconds: number;
  /** Whether native execution still accepts more time for this phase. */
  canExtend: boolean;
}

/** The change a menu action makes, equal for a run of this device and of another one. */
export type LocalFocusCommand = "pause" | "resume" | "extend_focus" | "advance" | "stop";

/** Where a pressed action goes, or that the session does not accept it now. */
export type FocusSessionAction =
  | { kind: "unavailable" }
  | { kind: "local"; command: LocalFocusCommand }
  | { kind: "remote"; intent: RemoteFocusIntent }
  /** Continues the run here, because the application of its device quit. */
  | { kind: "take_over"; runId: string; step: FocusTakeoverStep };

/** The device whose run is the session. */
export type FocusSessionSource =
  | { kind: "local" }
  | { kind: "remote"; activity: FocusOtherDeviceActivity };

/** The four actions of the menu, in menu order. */
export interface FocusSessionActions {
  pauseResume: FocusSessionAction;
  extendFocus: FocusSessionAction;
  /** Goes to the break, or starts focus from a break. */
  changePhase: FocusSessionAction;
  stop: FocusSessionAction;
}

/** The one session that every Focus surface shows, whichever device executes it. */
export type FocusSessionView =
  | { kind: "none" }
  | {
    kind: "session";
    source: FocusSessionSource;
    phase: SegmentPhase;
    mode: FocusMode;
    remainingSeconds: number;
    totalSeconds: number;
    actions: FocusSessionActions;
  };

const UNAVAILABLE: FocusSessionAction = { kind: "unavailable" };

/** The actions of a menu without a session. */
export const NO_FOCUS_SESSION_ACTIONS: FocusSessionActions = {
  pauseResume: UNAVAILABLE, extendFocus: UNAVAILABLE, changePhase: UNAVAILABLE, stop: UNAVAILABLE,
};

function followableMode(mode: FocusOtherDeviceActivity["mode"]): FollowableMode | null {
  switch (mode) {
    case "running":
    case "manual_pause":
    case "idle_pause":
    case "suspended":
    case "return_wait": return mode;
    case "stopped":
    case "expired":
    case "idle_failed":
    case null:
    case undefined: return null;
  }
}

/** The phase of a row. A phase that stands still is published as paused, and only its segment names it. */
function activityPhase({ state, segment }: FocusOtherDeviceActivity): SegmentPhase {
  return state === "paused" ? segment?.phase ?? "focus" : state;
}

function remoteRemainingMs(activity: FocusOtherDeviceActivity, mode: FollowableMode, nowMs: number): number {
  if (mode === "return_wait") return 0;
  if (mode === "running" && activity.phaseEndsAtMs !== null) return Math.max(0, activity.phaseEndsAtMs - nowMs);
  if (!activity.segment) return 0;
  // A standing phase holds the time it had when the other device published it.
  const atMs = mode === "running" ? nowMs : activity.updatedAtMs;
  return activity.segment.chosenDurationMs - focusPhaseElapsedMs(activity.segment, atMs);
}

function remoteTotalMs({ segment, phaseStartedAtMs, phaseEndsAtMs }: FocusOtherDeviceActivity): number {
  if (segment) return segment.chosenDurationMs;
  return phaseStartedAtMs === null || phaseEndsAtMs === null ? 0 : Math.max(0, phaseEndsAtMs - phaseStartedAtMs);
}

/**
 * The commands that execution accepts in a state, for a run on any device.
 * @param canExtend Whether the phase still accepts more time, as far as this device knows.
 */
function acceptedCommands(phase: SegmentPhase, mode: FocusMode, canExtend: boolean) {
  const adjustable = phase === "focus" && (mode === "running" || mode === "manual_pause");
  return {
    pauseResume: !adjustable ? null : mode === "running" ? "pause" : "resume",
    extendFocus: adjustable && canExtend ? "extend_focus" : null,
    changePhase: mode === "running" || mode === "return_wait" ? "advance" : null,
    stop: "stop",
  } as const satisfies Record<keyof FocusSessionActions, LocalFocusCommand | null>;
}

function sessionActions(
  commands: ReturnType<typeof acceptedCommands>,
  route: (command: LocalFocusCommand) => FocusSessionAction,
): FocusSessionActions {
  const action = (command: LocalFocusCommand | null) => command === null ? UNAVAILABLE : route(command);
  return {
    pauseResume: action(commands.pauseResume),
    extendFocus: action(commands.extendFocus),
    changePhase: action(commands.changePhase),
    stop: action(commands.stop),
  };
}

/** The mode of a run now. Nobody ends the break of a device that quit, so its run waits for the return by itself. */
function currentMode(activity: FocusOtherDeviceActivity, mode: FollowableMode, nowMs: number): FollowableMode {
  const breakOver = activity.released && mode === "running" && activityPhase(activity) !== "focus"
    && activity.phaseEndsAtMs !== null && nowMs >= activity.phaseEndsAtMs;
  return breakOver ? "return_wait" : mode;
}

/** The step that a command takes in a run whose device quit. Only a run that moves again accepts the others. */
function takeoverStep(command: LocalFocusCommand, phase: SegmentPhase): FocusTakeoverStep | null {
  switch (command) {
    case "resume": return "resume";
    // A finished focus phase continues with its break.
    case "advance": return phase === "focus" ? "resume" : "skip_break";
    case "stop": return "stop";
    case "pause":
    case "extend_focus": return null;
  }
}

function remoteSession(activity: FocusOtherDeviceActivity, publishedMode: FollowableMode, nowMs: number): FocusSessionView {
  const phase = activityPhase(activity);
  const mode = currentMode(activity, publishedMode, nowMs);
  const totalSeconds = remoteTotalMs(activity) / 1000;
  return {
    kind: "session",
    source: { kind: "remote", activity },
    phase,
    mode,
    remainingSeconds: Math.ceil(remoteRemainingMs(activity, mode, nowMs) / 1000),
    totalSeconds,
    // The other device does not publish whether it extended the phase already, so it refuses a second time itself.
    actions: sessionActions(acceptedCommands(phase, mode, true), (command) => {
      if (activity.released) {
        const step = takeoverStep(command, phase);
        return step === null || activity.runId === null ? UNAVAILABLE : { kind: "take_over", runId: activity.runId, step };
      }
      // Only the end of a break names what it ends, so a late request cannot end the focus phase after it.
      return { kind: "remote", intent: command === "advance" && phase !== "focus" ? "skip_break" : command };
    }),
  };
}

/**
 * Picks the one session to show: the open run of this device, or else the newest run of another device that can be
 * followed.
 *
 * @param local The open run of this device, or null.
 * @param activities Activity rows of other devices.
 * @param nowMs The wall clock in milliseconds.
 */
export function focusSessionView(
  local: LocalFocusSession | null,
  activities: readonly FocusOtherDeviceActivity[],
  nowMs: number,
): FocusSessionView {
  if (local) {
    const { phase, mode, remainingSeconds, totalSeconds, canExtend } = local;
    return {
      kind: "session",
      source: { kind: "local" },
      phase,
      mode,
      remainingSeconds,
      totalSeconds,
      actions: sessionActions(acceptedCommands(phase, mode, canExtend), (command) => ({ kind: "local", command })),
    };
  }
  let newest: { activity: FocusOtherDeviceActivity; mode: FollowableMode } | null = null;
  for (const activity of activities) {
    const mode = followableMode(activity.mode);
    if (mode === null || activity.runId === null || activity.expiresAtMs <= nowMs) continue;
    if (!newest || activity.updatedAtMs > newest.activity.updatedAtMs) newest = { activity, mode };
  }
  return newest ? remoteSession(newest.activity, newest.mode, nowMs) : { kind: "none" };
}

/**
 * Whether the session is a break whose time is over.
 * @param view The session on show.
 */
export function focusSessionBreakFinished(view: FocusSessionView): boolean {
  return view.kind === "session" && view.phase !== "focus" && view.remainingSeconds === 0;
}

/**
 * Whether the session is a focus phase that the user paused, which the progress ring marks.
 * @param view The session on show.
 */
export function focusSessionPaused(view: FocusSessionView): boolean {
  return view.kind === "session" && view.phase === "focus" && view.mode === "manual_pause";
}

/**
 * Formats the remaining time of a session as minutes and seconds.
 * @param seconds Whole seconds.
 */
export function formatFocusSessionTime(seconds: number): string {
  return `${String(Math.floor(seconds / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;
}
