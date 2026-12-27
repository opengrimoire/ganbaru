import type { PersistedSegment } from "$lib/calendar/types";
import { mapSyncDeviceRef, type SyncDeviceRef } from "$lib/api/sync";
import type { ActivePomodoroState, TimelineEvent } from "./segments";
import {
  readArray,
  readEnum,
  readNonNegativeSafeInteger,
  readNullable,
  readRecord,
  readSafeInteger,
  readString,
} from "$lib/utils/readers";

/** Activity states another device can report; idle rows never reach the frontend. */
export const FOCUS_ACTIVITY_STATES = ["focus", "short_break", "long_break", "paused"] as const;

export type FocusActivityState = (typeof FOCUS_ACTIVITY_STATES)[number];

/** Sync change topic the Focus post-apply hook reports for applied runs and activity rows. */
export const FOCUS_SYNC_TOPIC = "focus";

const SEGMENT_PHASES = ["focus", "short_break", "long_break"] as const;
const SEGMENT_STATUSES = ["active", "completed", "interrupted"] as const;
const PAUSE_REASONS = ["manual", "idle", "suspend"] as const;

/** One pause of a phase another device published. */
export interface FocusActivityPause {
  startedAtMs: number;
  endedAtMs: number | null;
  reason: PersistedSegment["pauseLog"][number]["reason"];
}

/** The newest phase of a run that is open on another device. */
export interface FocusActivitySegment {
  id: string;
  eventDate: string;
  rhythmPosition: number;
  phase: (typeof SEGMENT_PHASES)[number];
  status: (typeof SEGMENT_STATUSES)[number];
  plannedStartMs: number;
  plannedEndMs: number;
  actualStartMs: number;
  actualEndMs: number | null;
  chosenDurationMs: number;
  pauses: FocusActivityPause[];
}

/** A fresh Focus activity row of another enrolled device. */
export interface FocusOtherDeviceActivity {
  device: SyncDeviceRef;
  state: FocusActivityState;
  occurrenceId: string | null;
  eventTitle: string | null;
  phaseStartedAtMs: number | null;
  phaseEndsAtMs: number | null;
  expiresAtMs: number;
  updatedAtMs: number;
  runId: string | null;
  /** Null when the device does not publish its phases. */
  segment: FocusActivitySegment | null;
}

function readPause(value: unknown, label: string): FocusActivityPause {
  const pause = readRecord(value, label);
  return {
    startedAtMs: readUtcMilliseconds(pause.startedAtMs, `${label}.startedAtMs`),
    endedAtMs: readNullable(pause.endedAtMs, `${label}.endedAtMs`, readUtcMilliseconds),
    reason: readEnum(pause.reason, PAUSE_REASONS, `${label}.reason`),
  };
}

/** Reads an instant the rail turns into a date, so it must be one a date can hold. */
function readUtcMilliseconds(value: unknown, label: string): number {
  const milliseconds = readNonNegativeSafeInteger(value, label);
  if (Number.isNaN(new Date(milliseconds).getTime())) throw new Error(`${label} must be a valid instant`);
  return milliseconds;
}

function readSegment(value: unknown, label: string): FocusActivitySegment {
  const segment = readRecord(value, label);
  return {
    id: readString(segment.id, `${label}.id`),
    eventDate: readString(segment.eventDate, `${label}.eventDate`),
    rhythmPosition: readNonNegativeSafeInteger(segment.rhythmPosition, `${label}.rhythmPosition`),
    phase: readEnum(segment.phase, SEGMENT_PHASES, `${label}.phase`),
    status: readEnum(segment.status, SEGMENT_STATUSES, `${label}.status`),
    plannedStartMs: readUtcMilliseconds(segment.plannedStartMs, `${label}.plannedStartMs`),
    plannedEndMs: readUtcMilliseconds(segment.plannedEndMs, `${label}.plannedEndMs`),
    actualStartMs: readUtcMilliseconds(segment.actualStartMs, `${label}.actualStartMs`),
    actualEndMs: readNullable(segment.actualEndMs, `${label}.actualEndMs`, readUtcMilliseconds),
    chosenDurationMs: readNonNegativeSafeInteger(segment.chosenDurationMs, `${label}.chosenDurationMs`),
    pauses: readArray(segment.pauses, `${label}.pauses`, readPause),
  };
}

function readActivity(value: unknown, label: string): FocusOtherDeviceActivity {
  const row = readRecord(value, label);
  return {
    device: mapSyncDeviceRef(row.device, `${label}.device`),
    state: readEnum(row.state, FOCUS_ACTIVITY_STATES, `${label}.state`),
    occurrenceId: readNullable(row.occurrenceId, `${label}.occurrenceId`, readString),
    eventTitle: readNullable(row.eventTitle, `${label}.eventTitle`, readString),
    phaseStartedAtMs: readNullable(row.phaseStartedAtMs, `${label}.phaseStartedAtMs`, readSafeInteger),
    phaseEndsAtMs: readNullable(row.phaseEndsAtMs, `${label}.phaseEndsAtMs`, readSafeInteger),
    expiresAtMs: readSafeInteger(row.expiresAtMs, `${label}.expiresAtMs`),
    updatedAtMs: readSafeInteger(row.updatedAtMs, `${label}.updatedAtMs`),
    runId: readNullable(row.runId, `${label}.runId`, readString),
    segment: readNullable(row.segment, `${label}.segment`, readSegment),
  };
}

/**
 * Validates the native activity response before the UI uses it.
 * @param value Untrusted command response.
 * @returns The activity rows in response order.
 */
export function parseFocusDeviceActivity(value: unknown): FocusOtherDeviceActivity[] {
  return readArray(value, "focusDeviceActivity", readActivity);
}

/**
 * Whether a sync applied notice touched Focus rows.
 * @param tables Tables and topics from the applied notice.
 */
export function focusActivityChanged(tables: readonly string[]): boolean {
  return tables.includes(FOCUS_SYNC_TOPIC);
}

/** Time a phase has run at `nowMs`, without its pauses and never past its chosen duration. */
function phaseElapsedMs(segment: FocusActivitySegment, nowMs: number): number {
  const endMs = segment.actualEndMs ?? nowMs;
  const pausedMs = segment.pauses.reduce(
    (total, pause) => total + Math.max(0, (pause.endedAtMs ?? endMs) - pause.startedAtMs), 0,
  );
  return Math.min(segment.chosenDurationMs, Math.max(0, endMs - segment.actualStartMs - pausedMs));
}

/**
 * The run open on another device as the live state of this device's Calendar rail.
 *
 * Its finished phases come with the recorded history, so the state holds only the newest phase. The other device
 * publishes transitions, not a countdown, so the elapsed time is counted here from the phase and its pauses.
 *
 * @param activities Activity rows of other devices.
 * @param events The events the rail draws.
 * @param nowMs The current wall clock.
 * @returns The most recently updated run that belongs to one of the events and has not expired, or null.
 */
export function otherDevicePomodoroState(
  activities: readonly FocusOtherDeviceActivity[],
  events: readonly TimelineEvent[],
  nowMs: number,
): ActivePomodoroState | null {
  const newest = activities
    .filter((activity) => activity.expiresAtMs > nowMs && activity.segment !== null && activity.runId !== null
      && events.some((event) => event.id === activity.occurrenceId))
    .sort((left, right) => right.updatedAtMs - left.updatedAtMs)
    .at(0);
  const event = events.find((candidate) => candidate.id === newest?.occurrenceId);
  if (!newest?.segment || newest.runId === null || !event) return null;
  const { segment } = newest;
  const instant = (ms: number): string => new Date(ms).toISOString();
  const elapsedMs = phaseElapsedMs(segment, nowMs);
  return {
    activeOccurrenceId: event.id,
    segments: [{
      id: segment.id,
      runId: newest.runId,
      eventId: event.id,
      eventDate: segment.eventDate,
      rhythmPosition: segment.rhythmPosition,
      phase: segment.phase,
      plannedStart: instant(segment.plannedStartMs),
      plannedEnd: instant(segment.plannedEndMs),
      actualStart: instant(segment.actualStartMs),
      actualEnd: segment.actualEndMs === null ? null : instant(segment.actualEndMs),
      status: segment.status,
      pauseLog: segment.pauses.map((pause) => ({
        startedAt: instant(pause.startedAtMs),
        endedAt: pause.endedAtMs === null ? null : instant(pause.endedAtMs),
        reason: pause.reason,
      })),
    }],
    remainingSeconds: (segment.chosenDurationMs - elapsedMs) / 1000,
    phaseElapsedSeconds: elapsedMs / 1000,
    phaseWorkDurationSeconds: segment.chosenDurationMs / 1000,
    currentConfig: event.config,
    breakOvertimeSeconds: 0,
  };
}
