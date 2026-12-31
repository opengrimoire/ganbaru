import { isValidPomodoroConfig, type PomodoroConfig } from "./rhythm";
import type { PauseReason, PersistedSegment, SegmentPhase } from "$lib/calendar/types";

export type FocusMode = "stopped" | "running" | "manual_pause" | "idle_pause" | "idle_failed" | "suspended" | "return_wait" | "expired";
/** What the user asks of a run that another device left when its application quit. */
export type FocusTakeoverStep = "resume" | "skip_break" | "stop";
export type FocusIntent =
  | { kind: "start_scheduled"; occurrenceId: string | null }
  | { kind: "pause" | "resume" | "stop" | "advance" | "skip_break" | "dismiss_paused_prompts" }
  | { kind: "set_skip_next_break"; enabled: boolean }
  | { kind: "extend_focus" | "extend_break"; seconds: number }
  | { kind: "resolve_idle" | "resolve_suspend"; resume: boolean }
  | { kind: "set_idle_timeout"; minutes: number | null }
  | { kind: "set_automatic_admission_suppressed"; suppressed: boolean }
  /** Continues on this device the run that another device left. */
  | { kind: "take_over"; runId: string; step: FocusTakeoverStep };

export interface FocusRun {
  id: string; eventId: string | null; occurrenceId: string; eventDate: string; title: string | null;
  startedAtMs: number; plannedStartMs: number; plannedEndMs: number; endedAtMs: number | null;
  inheritedFocusMs: number; inheritedPhaseMs: number; configuration: PomodoroConfig;
}
export interface FocusPause { startedAtMs: number; endedAtMs: number | null; reason: PauseReason }
export interface FocusSegment {
  id: string; runId: string; eventId: string | null; eventDate: string; phase: SegmentPhase;
  rhythmPosition: number; plannedStartMs: number; plannedEndMs: number; actualStartMs: number;
  actualEndMs: number | null; chosenDurationMs: number; status: PersistedSegment["status"];
  endReason: string | null; pauses: FocusPause[];
}
/** Idle, suspend, and return facts exist only beside the mode they belong to. */
export type FocusModeState =
  | { mode: "stopped" }
  | { mode: "running" }
  | { mode: "expired" }
  | { mode: "manual_pause"; pausedPromptsDismissed: boolean }
  | {
    mode: "idle_pause"; idleStartedAtMs: number; idleDetectedAtMs: number;
    /** Visibility acknowledged by the current controller; unseen warnings cannot trigger idle failure. */
    idleOverlayVisibleAtMs: number | null; pausedPromptsDismissed: boolean;
  }
  | { mode: "idle_failed"; idleStartedAtMs: number; idleDetectedAtMs: number; focusFailedAtMs: number; pausedPromptsDismissed: boolean }
  | { mode: "suspended"; suspendStartedAtMs: number; suspendReturnedAtMs: number; pausedPromptsDismissed: boolean }
  | { mode: "return_wait"; returnStartedAtMs: number; pausedPromptsDismissed: boolean };
interface FocusSnapshotBase {
  revision: number; observedAtMs: number; run: FocusRun | null; segment: FocusSegment | null;
  changedSegments: FocusSegment[]; phaseDeadlineMs: number | null; remainingMs: number; elapsedMs: number;
  completedFocusCount: number; skipNextBreak: boolean; focusExtensionUsed: boolean; breakExtensionMs: number;
  dismissedOccurrenceId: string | null; automaticAdmissionSuppressed: boolean;
  activitySourceUnavailable: boolean; effectiveIdleTimeoutMinutes: number | null;
}
export type FocusSnapshot = FocusSnapshotBase & FocusModeState;
export interface FocusProjection { vaultId: string | null; vaultGeneration: number; snapshot: FocusSnapshot | null; error: string | null }
export interface FocusCommand { commandId: string; expectedRevision: number; intent: FocusIntent }
export interface FocusRequest { vaultId: string; vaultGeneration: number; command: FocusCommand }
export interface FocusCommandResult { projection: FocusProjection; receipt: FocusSnapshot }
export interface FocusNotice { vaultGeneration: number; revision: number | null; available: boolean; hasError: boolean }

type Validator<T> = (value: unknown) => value is T;
type Schema<T> = { [K in keyof T]-?: Validator<T[K]> };
const MAX_TEXT_LENGTH = 64 * 1024;
const MAX_CHANGED_SEGMENTS = 128;
const MAX_SEGMENT_PAUSES = 1024;
const MAX_JS_TIMESTAMP_MS = 8_640_000_000_000_000;
const text: Validator<string> = (value): value is string => typeof value === "string" && value.length <= MAX_TEXT_LENGTH;
const integer: Validator<number> = (value): value is number => typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
const instant: Validator<number> = (value): value is number => integer(value) && value <= MAX_JS_TIMESTAMP_MS;
const boolean: Validator<boolean> = (value): value is boolean => typeof value === "boolean";
const nullable = <T>(validator: Validator<T>): Validator<T | null> => (value): value is T | null => value === null || validator(value);
const choice = <T extends string>(values: readonly T[]): Validator<T> => (value): value is T => typeof value === "string" && values.some((allowed) => allowed === value);
const list = <T>(validator: Validator<T>, limit: number): Validator<T[]> => (value): value is T[] => Array.isArray(value) && value.length <= limit && value.every(validator);
function record<T>(schema: Schema<T>): Validator<T> {
  return (value): value is T => {
    if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
    const object = value as Record<string, unknown>;
    return (Object.keys(schema) as (keyof T)[]).every((key) => schema[key](object[String(key)]));
  };
}
const pause = record<FocusPause>({ startedAtMs: instant, endedAtMs: nullable(instant), reason: choice(["manual", "idle", "suspend"]) });
const segment = record<FocusSegment>({
  id: text, runId: text, eventId: nullable(text), eventDate: text, phase: choice(["focus", "short_break", "long_break"]),
  rhythmPosition: (value): value is number => integer(value) && value > 0,
  plannedStartMs: instant, plannedEndMs: instant, actualStartMs: instant, actualEndMs: nullable(instant),
  chosenDurationMs: integer, status: choice(["active", "completed", "interrupted", "skipped", "planned"]),
  endReason: nullable(text), pauses: list(pause, MAX_SEGMENT_PAUSES),
});
const run = record<FocusRun>({
  id: text, eventId: nullable(text), occurrenceId: text, eventDate: text, title: nullable(text),
  startedAtMs: instant, plannedStartMs: instant, plannedEndMs: instant, endedAtMs: nullable(instant),
  inheritedFocusMs: integer, inheritedPhaseMs: integer, configuration: isValidPomodoroConfig,
});
const snapshotFields = record<FocusSnapshotBase>({
  revision: integer, observedAtMs: instant,
  run: nullable(run), segment: nullable(segment), changedSegments: list(segment, MAX_CHANGED_SEGMENTS),
  phaseDeadlineMs: nullable(instant), remainingMs: integer, elapsedMs: integer, completedFocusCount: integer,
  skipNextBreak: boolean, focusExtensionUsed: boolean, breakExtensionMs: integer, dismissedOccurrenceId: nullable(text),
  automaticAdmissionSuppressed: boolean, activitySourceUnavailable: boolean,
  effectiveIdleTimeoutMinutes: nullable(integer),
});
type ModeStateOf<M extends FocusMode> = Extract<FocusModeState, { mode: M }>;
const modeName = <M extends FocusMode>(mode: M): Validator<M> => (value): value is M => value === mode;
const modeStates: { [M in FocusMode]: Validator<ModeStateOf<M>> } = {
  stopped: record<ModeStateOf<"stopped">>({ mode: modeName("stopped") }),
  running: record<ModeStateOf<"running">>({ mode: modeName("running") }),
  expired: record<ModeStateOf<"expired">>({ mode: modeName("expired") }),
  manual_pause: record<ModeStateOf<"manual_pause">>({ mode: modeName("manual_pause"), pausedPromptsDismissed: boolean }),
  idle_pause: record<ModeStateOf<"idle_pause">>({
    mode: modeName("idle_pause"), idleStartedAtMs: instant, idleDetectedAtMs: instant,
    idleOverlayVisibleAtMs: nullable(instant), pausedPromptsDismissed: boolean,
  }),
  idle_failed: record<ModeStateOf<"idle_failed">>({
    mode: modeName("idle_failed"), idleStartedAtMs: instant, idleDetectedAtMs: instant,
    focusFailedAtMs: instant, pausedPromptsDismissed: boolean,
  }),
  suspended: record<ModeStateOf<"suspended">>({
    mode: modeName("suspended"), suspendStartedAtMs: instant, suspendReturnedAtMs: instant, pausedPromptsDismissed: boolean,
  }),
  return_wait: record<ModeStateOf<"return_wait">>({ mode: modeName("return_wait"), returnStartedAtMs: instant, pausedPromptsDismissed: boolean }),
};
const focusModes = Object.keys(modeStates) as FocusMode[];
const modeState: Validator<FocusModeState> = (value): value is FocusModeState => {
  if (typeof value !== "object" || value === null || !("mode" in value)) return false;
  const mode = focusModes.find((candidate) => candidate === value.mode);
  return mode !== undefined && modeStates[mode](value);
};
const snapshot: Validator<FocusSnapshot> = (value): value is FocusSnapshot => {
  if (!snapshotFields(value) || !modeState(value)) return false;
  if (value.mode === "idle_pause" && value.idleOverlayVisibleAtMs !== null
    && (value.idleOverlayVisibleAtMs < value.idleDetectedAtMs || value.idleOverlayVisibleAtMs > value.observedAtMs)) return false;
  if (value.segment && value.segment.runId !== value.run?.id) return false;
  if (value.mode !== "stopped" && (!value.run || !value.segment)) return false;
  if (value.mode === "running" && (value.run?.endedAtMs !== null
    || value.segment?.status !== "active" || value.segment.actualEndMs !== null || value.phaseDeadlineMs === null)) return false;
  return true;
};
const projection = record<FocusProjection>({ vaultId: nullable(text), vaultGeneration: integer, snapshot: nullable(snapshot), error: nullable(text) });

/** Validate the complete native projection before it enters reactive UI state. */
export function parseFocusProjection(value: unknown): FocusProjection {
  if (!projection(value) || (value.snapshot !== null && value.vaultId === null)) throw new Error("Invalid native Focus projection");
  if (value.snapshot?.segment && value.snapshot.segment.runId !== value.snapshot.run?.id) throw new Error("Native Focus phase belongs to another run");
  return value;
}

/** Validate immutable action evidence separately from the current projection. */
export function parseFocusCommandResult(value: unknown, expectedRevision: number): FocusCommandResult {
  const valid = record<FocusCommandResult>({ projection, receipt: snapshot });
  if (!valid(value) || value.receipt.revision !== expectedRevision + 1) throw new Error("Invalid native Focus action receipt");
  parseFocusProjection(value.projection);
  return value;
}

/** Compact channel notices contain no writable execution fields. */
export function parseFocusNotice(value: unknown): FocusNotice {
  const valid = record<FocusNotice>({ vaultGeneration: integer, revision: nullable(integer), available: boolean, hasError: boolean });
  if (!valid(value)) throw new Error("Invalid native Focus notice");
  return value;
}

/**
 * Whether two projections hold the same native state, so accepting the second would change nothing shown.
 *
 * @param previous The accepted projection, or null before the first one.
 * @param next A projection native code returned.
 */
export function focusProjectionsEqual(previous: FocusProjection | null, next: FocusProjection): boolean {
  return previous !== null && JSON.stringify(previous) === JSON.stringify(next);
}

/**
 * Whether a run is open: started, not ended, and neither stopped nor expired.
 *
 * @param snapshot The accepted native snapshot, if any.
 */
export function focusRunIsOpen(snapshot: FocusSnapshot | null | undefined): boolean {
  return Boolean(snapshot?.run && snapshot.run.endedAtMs === null && snapshot.mode !== "stopped" && snapshot.mode !== "expired");
}

/** Older responses cannot restore previous vaults, revisions, or countdown bases. */
export function focusProjectionIsCurrent(previous: FocusProjection | null, next: FocusProjection): boolean {
  if (!previous || next.vaultGeneration > previous.vaultGeneration) return true;
  if (next.vaultGeneration < previous.vaultGeneration) return false;
  if (next.vaultId !== previous.vaultId) return previous.vaultId === null && previous.snapshot === null;
  if (!next.snapshot || !previous.snapshot) return true;
  return next.snapshot.revision > previous.snapshot.revision
    || (next.snapshot.revision === previous.snapshot.revision && next.snapshot.observedAtMs >= previous.snapshot.observedAtMs);
}

/**
 * Measure how long ago native execution observed this snapshot.
 *
 * Visual counters start from this age instead of from receipt, so a cached snapshot delivered late shows the
 * same time as a fresh one.
 *
 * @param snapshot The accepted native snapshot, or null before the first projection.
 * @param wallNowMs The current wall clock, shared with native execution.
 * @returns Milliseconds since observation, never negative.
 */
export function focusSnapshotAgeMs(snapshot: FocusSnapshot | null | undefined, wallNowMs: number): number {
  return snapshot ? Math.max(0, wallNowMs - snapshot.observedAtMs) : 0;
}

/** Time one extension adds to a focus phase, on this device or another. */
export const FOCUS_EXTENSION_SECONDS = 180;

/**
 * Time a phase has run at `nowMs`, without its pauses and never past its chosen duration.
 * @param segment The start, the pauses, and the chosen duration of the phase.
 * @param nowMs The wall clock in milliseconds.
 */
export function focusPhaseElapsedMs(
  segment: Pick<FocusSegment, "actualStartMs" | "actualEndMs" | "chosenDurationMs"> & {
    pauses: readonly { startedAtMs: number; endedAtMs: number | null }[];
  },
  nowMs: number,
): number {
  const endMs = segment.actualEndMs ?? nowMs;
  const pausedMs = segment.pauses.reduce(
    (total, pause) => total + Math.max(0, (pause.endedAtMs ?? endMs) - pause.startedAtMs), 0,
  );
  return Math.min(segment.chosenDurationMs, Math.max(0, endMs - segment.actualStartMs - pausedMs));
}

/** How often Focus displays redraw between snapshots, which also steps the paused ring's pulse. */
export const FOCUS_VISUAL_INTERVAL_MS = 180;

/** One cycle of the paused ring's pulse, one step per visual interval: a rest, a fade, a hold, and a return. */
const PAUSED_PULSE = [0, 0, 0, 0, 0, 0.067, 0.25, 0.5, 0.75, 0.933, 1, 1, 1, 1, 1, 1, 0.933, 0.75, 0.5, 0.25, 0.067, 0] as const;

/** How far the paused ring's pulse has faded at `visualNowMs`, from 0 to 1. */
export function focusPausedPulseAmount(visualNowMs: number): number {
  const step = Math.floor(Math.max(0, visualNowMs) / FOCUS_VISUAL_INTERVAL_MS) % PAUSED_PULSE.length;
  return PAUSED_PULSE[step];
}

/** Interpolate the remaining time for display without passing the accepted event end. */
export function focusDisplayRemainingSeconds(snapshot: FocusSnapshot, visualElapsedMs: number): number {
  const elapsed = Math.max(0, visualElapsedMs);
  const phaseRemaining = snapshot.remainingMs - (snapshot.mode === "running" ? elapsed : 0);
  const eventRemaining = snapshot.run ? snapshot.run.plannedEndMs - snapshot.observedAtMs - elapsed : phaseRemaining;
  return Math.ceil(Math.max(0, Math.min(phaseRemaining, eventRemaining)) / 1000);
}

/**
 * Report whether presentation counters advance between native projections.
 *
 * Open runs clip their countdown by the event end, and idle or break-return
 * prompts count elapsed time. Every other state renders identically until the
 * next native projection, so no visual clock is needed.
 *
 * @param snapshot The latest accepted native snapshot, or null before the first projection.
 * @returns True when a periodic visual clock changes visible output.
 */
export function focusNeedsVisualClock(snapshot: FocusSnapshot | null | undefined): boolean {
  if (!snapshot) return false;
  return (snapshot.run !== null && snapshot.run.endedAtMs === null)
    || snapshot.mode === "idle_pause" || snapshot.mode === "idle_failed" || snapshot.mode === "return_wait";
}

/** A delayed native reply cannot make the visual counter credit extra phase work. */
export function focusDisplayElapsedSeconds(snapshot: FocusSnapshot, visualElapsedMs: number): number {
  return Math.floor(Math.min(snapshot.segment?.chosenDurationMs ?? 0,
    snapshot.elapsedMs + (snapshot.mode === "running" ? Math.max(0, visualElapsedMs) : 0)) / 1000);
}

/** Map accepted native evidence into the existing Calendar rail presentation DTO. */
export function focusSegmentForRail(segment: FocusSegment, occurrenceId: string): PersistedSegment {
  return {
    id: segment.id, runId: segment.runId, eventId: segment.eventId ?? occurrenceId, eventDate: segment.eventDate,
    rhythmPosition: segment.rhythmPosition, phase: segment.phase,
    plannedStart: new Date(segment.plannedStartMs).toISOString(), plannedEnd: new Date(segment.plannedEndMs).toISOString(),
    actualStart: new Date(segment.actualStartMs).toISOString(), actualEnd: segment.actualEndMs === null ? null : new Date(segment.actualEndMs).toISOString(),
    status: segment.status, pauseLog: segment.pauses.map((pause) => ({
      startedAt: new Date(pause.startedAtMs).toISOString(), endedAt: pause.endedAtMs === null ? null : new Date(pause.endedAtMs).toISOString(), reason: pause.reason,
    })),
  };
}

/** Bounds the closed segments one window keeps beside the live one. */
const MAX_RAIL_SEGMENTS = 128;

/**
 * Merge one accepted snapshot into the segments the Calendar rail overlays on recorded history.
 *
 * A window reads only the latest revision, so it can miss the one that closed a segment. The snapshot's own
 * segment is therefore the only one that may stay active. Any other active entry is dropped, and recorded
 * history supplies its closed form.
 *
 * @param segments Segments merged from earlier snapshots of the same vault generation.
 * @param snapshot The newly accepted native snapshot.
 * @returns At most {@link MAX_RAIL_SEGMENTS} segments, with no more than one active.
 */
export function mergeFocusRailSegments(segments: readonly PersistedSegment[], snapshot: FocusSnapshot): PersistedSegment[] {
  const occurrenceId = snapshot.run?.occurrenceId ?? "";
  const merged = new Map(segments.map((segment) => [segment.id, segment]));
  for (const changed of snapshot.changedSegments) merged.set(changed.id, focusSegmentForRail(changed, occurrenceId));
  if (snapshot.segment) merged.set(snapshot.segment.id, focusSegmentForRail(snapshot.segment, occurrenceId));
  return [...merged.values()]
    .filter((segment) => segment.status !== "active" || segment.id === snapshot.segment?.id)
    .slice(-MAX_RAIL_SEGMENTS);
}
