import type { FocusBreakEndEscPresses, FocusBreakExtensionLimit } from "$lib/stores/preference-options";
import type { FocusMode, FocusSegment } from "./native-focus";

/** One accepted extension, the same step the desktop shortcut adds. */
export const BREAK_EXTENSION_STEP_SECONDS = 60;
/** Total extension native execution accepts for one break, whatever the setting allows. */
export const BREAK_EXTENSION_CAP_MS = 180_000;

/** Where a run stands, on this device or another, without any clock reading. */
export interface BreakPhaseProjection {
  phase: FocusSegment["phase"];
  mode: FocusMode;
}

/** Everything the break screen draws from: the accepted phase, its clock, and what the user may still do. */
export interface BreakScreenProjection extends BreakPhaseProjection {
  /** Accepted end of the break; null once the break has ended. */
  phaseDeadlineMs: number | null;
  /** End of the event that holds the run, which no extension passes. */
  runDeadlineMs: number;
  remainingSeconds: number;
  /** Time waited since the break ended. */
  overtimeSeconds: number;
  /** Extension already accepted for this break. */
  breakExtensionMs: number;
  /** Extension the user's setting allows, in minutes; null allows none. */
  extensionLimitMinutes: FocusBreakExtensionLimit;
  /** Presses the user's setting asks for to end a break early; null disables it. */
  endPresses: FocusBreakEndEscPresses;
}

type BreakPhase = Exclude<FocusSegment["phase"], "focus">;

export type BreakScreenView =
  | {
    kind: "countdown";
    phase: BreakPhase;
    remainingSeconds: number;
    canExtend: boolean;
    /** Taps that end the break early; null offers no early end. */
    endTaps: number | null;
  }
  | { kind: "finished"; overtimeSeconds: number };

/**
 * Whether a run is on an active break or waits for the return after one. A return wait also follows a focus phase on
 * Android, and pauses of any kind end the break screen, so both the phase and the mode decide.
 *
 * @param run The accepted phase and mode.
 */
export function breakScreenShown({ phase, mode }: BreakPhaseProjection): boolean {
  return phase !== "focus" && (mode === "running" || mode === "return_wait");
}

/** Whether native execution would accept one more extension within the user's own limit. */
function canExtendBreak(projection: BreakScreenProjection): boolean {
  const { phaseDeadlineMs, runDeadlineMs, remainingSeconds, breakExtensionMs, extensionLimitMinutes } = projection;
  if (extensionLimitMinutes === null || phaseDeadlineMs === null || remainingSeconds <= 0) return false;
  return breakExtensionMs < Math.min(extensionLimitMinutes * 60_000, BREAK_EXTENSION_CAP_MS)
    && phaseDeadlineMs < runDeadlineMs;
}

/**
 * What the break screen shows for a run. A countdown at zero stays a countdown until native execution accepts the end
 * of the break, because the screen never advances the run itself.
 *
 * @param projection The accepted phase with its clock and allowances.
 * @returns The screen, or null when the run has no break to show.
 */
export function breakScreenView(projection: BreakScreenProjection): BreakScreenView | null {
  const { phase } = projection;
  if (phase === "focus" || !breakScreenShown(projection)) return null;
  if (projection.mode === "return_wait") {
    return { kind: "finished", overtimeSeconds: Math.max(0, projection.overtimeSeconds) };
  }
  return {
    kind: "countdown",
    phase,
    remainingSeconds: Math.max(0, projection.remainingSeconds),
    canExtend: canExtendBreak(projection),
    endTaps: projection.endPresses,
  };
}

/**
 * Count one tap toward ending a break early.
 *
 * @param count Taps already counted.
 * @param required Taps the setting asks for.
 * @returns The new count, and whether it ends the break.
 */
export function countBreakEndTap(count: number, required: number): { count: number; ends: boolean } {
  const next = Math.min(required, count + 1);
  return { count: next, ends: next >= required };
}
