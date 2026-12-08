import type { QuickNoteRecording, QuickNoteRecordingFile } from "$lib/quick-notes/types";
import {
  QUICK_NOTE_RECORDING_MAX_BYTES,
  QUICK_NOTE_RECORDING_MAX_DURATION_MS,
} from "$lib/quick-notes/types";

/** How often the elapsed time refreshes while recording. */
export const VOICE_RECORDING_TICK_MS = 200;
/** Room left below the size limit for the audio still in the recorder when it stops. */
export const VOICE_RECORDING_SIZE_MARGIN_BYTES = 512 * 1024;
/** Loudness above which audio counts as sound rather than the noise floor of a muted or dead microphone. */
export const VOICE_SOUND_LEVEL = 0.004;
/** How long a microphone stays silent before the recorder says it hears nothing. */
export const VOICE_SILENCE_HINT_MS = 3_000;

/** Why a recording did not reach the note. */
export type VoiceRecorderFailure =
  /** The device cannot record audio. */
  | "unavailable"
  /** The user or the system refused the microphone. */
  | "denied"
  /** The device has no microphone. */
  | "no_microphone"
  /** The recording produced no audio. */
  | "empty"
  /** The recording is larger than a note may hold. */
  | "too_large"
  /** Recording or storing the audio failed. */
  | "failed";

/** A microphone the user can record with. */
export interface VoiceInput {
  id: string;
  label: string;
  isDefault: boolean;
}

/** What a running capture reports while it records. */
export interface VoiceCaptureEvents {
  /** Loudness of the latest audio, between 0 and 1. */
  onLevel(level: number): void;
  /** Size of the encoded audio so far. */
  onBytes(bytes: number): void;
  /** The capture stopped on its own, for example because the microphone was unplugged. */
  onFailed(): void;
}

/** One running capture of one microphone. */
export interface VoiceCaptureSession {
  /** The microphone that records, or null when the device cannot name it. */
  readonly input: VoiceInput | null;
  /** Stops recording and stores the audio in the vault; rejects with a `VoiceCaptureFailure`. */
  finish(): Promise<QuickNoteRecordingFile>;
  /** Stops recording and drops the audio. */
  cancel(): void;
}

/** Where recordings come from: the webview's media recorder, or native capture where the webview cannot record. */
export interface VoiceCaptureBackend {
  /** The microphones to offer; labels may be missing until the user allows the microphone once. */
  listInputs(): Promise<VoiceInput[]>;
  /** Starts recording `inputId`, or the default microphone when it is gone or null. */
  open(inputId: string | null, events: VoiceCaptureEvents): Promise<VoiceCaptureSession>;
}

/** A capture failure with the reason the recorder shows. */
export class VoiceCaptureFailure extends Error {
  constructor(readonly failure: VoiceRecorderFailure, message: string = failure) {
    super(message);
    this.name = "VoiceCaptureFailure";
  }
}

/** The reason to show for an error a backend raised. */
export function voiceCaptureFailureOf(error: unknown): VoiceRecorderFailure {
  return error instanceof VoiceCaptureFailure ? error.failure : "failed";
}

/** The phases of one recorder; each phase holds what only that phase needs. */
export type VoiceRecorderPhase =
  | { kind: "idle" }
  | { kind: "starting"; inputId: string | null }
  | {
    kind: "recording";
    elapsedMs: number;
    input: VoiceInput | null;
    /** Whether the microphone delivered nothing above the noise floor for a while. */
    silent: boolean;
  }
  | { kind: "saving"; durationMs: number }
  | { kind: "saved"; recording: QuickNoteRecording }
  | { kind: "cancelled" }
  | { kind: "failed"; failure: VoiceRecorderFailure };

/** Clock services, injectable for tests. */
export interface VoiceRecorderDependencies {
  backend: VoiceCaptureBackend;
  now(): number;
  setInterval(callback: () => void, delayMs: number): ReturnType<typeof setInterval>;
  clearInterval(handle: ReturnType<typeof setInterval>): void;
}

/** One recorder: start, optionally switch microphones, then finish to keep the audio or cancel to drop it. */
export interface VoiceRecorder {
  readonly phase: VoiceRecorderPhase;
  /** Starts recording `inputId`, or the default microphone; also starts over after a failure. */
  start(inputId?: string | null): Promise<void>;
  /** Drops what was recorded so far and records `inputId` from the start. */
  switchInput(inputId: string | null): Promise<void>;
  /** Stops recording and stores the audio. */
  finish(): void;
  /** Stops recording, or stops waiting for the microphone, and drops the audio. */
  cancel(): void;
}

/** Length of a recording from its start and stop times, within the limits a note accepts. */
export function voiceRecordingDurationMs(startedAtMs: number, stoppedAtMs: number): number {
  const elapsed = Math.round(stoppedAtMs - startedAtMs);
  return Math.min(QUICK_NOTE_RECORDING_MAX_DURATION_MS, Math.max(1, Number.isFinite(elapsed) ? elapsed : 1));
}

interface ActiveCapture {
  session: VoiceCaptureSession;
  startedAtMs: number;
  lastSoundAtMs: number;
  ticker: ReturnType<typeof setInterval>;
}

/**
 * Creates a recorder that reports each phase to `onPhase` and the loudness of the microphone to `onLevel`. Recording
 * stops by itself at the length and size limits a note accepts.
 */
export function createVoiceRecorder(
  dependencies: VoiceRecorderDependencies,
  onPhase: (phase: VoiceRecorderPhase) => void,
  onLevel: (level: number) => void = () => undefined,
): VoiceRecorder {
  let phase: VoiceRecorderPhase = { kind: "idle" };
  let capture: ActiveCapture | null = null;
  /** Identifies the latest start, so a microphone that opens after a newer start or a cancel is released. */
  let attempt = 0;

  /** The current phase kind, read through a call so checks after an await see changes made meanwhile. */
  function currentKind(): VoiceRecorderPhase["kind"] {
    return phase.kind;
  }

  function enter(next: VoiceRecorderPhase): void {
    phase = next;
    onPhase(next);
  }

  /** Detaches the running capture, if any, and returns it. */
  function detach(): ActiveCapture | null {
    const active = capture;
    capture = null;
    if (active !== null) dependencies.clearInterval(active.ticker);
    onLevel(0);
    return active;
  }

  function drop(): void {
    detach()?.session.cancel();
  }

  async function save(active: ActiveCapture): Promise<void> {
    const durationMs = voiceRecordingDurationMs(active.startedAtMs, dependencies.now());
    enter({ kind: "saving", durationMs });
    try {
      const file = await active.session.finish();
      enter({ kind: "saved", recording: { ...file, durationMs } });
    } catch (error: unknown) {
      enter({ kind: "failed", failure: voiceCaptureFailureOf(error) });
    }
  }

  function keep(): void {
    const active = detach();
    if (active !== null) void save(active);
  }

  function eventsFor(token: number): VoiceCaptureEvents {
    const current = () => token === attempt && capture !== null;
    return {
      onLevel(level) {
        if (!current() || capture === null) return;
        if (level >= VOICE_SOUND_LEVEL) capture.lastSoundAtMs = dependencies.now();
        onLevel(level);
      },
      onBytes(bytes) {
        if (current() && bytes >= QUICK_NOTE_RECORDING_MAX_BYTES - VOICE_RECORDING_SIZE_MARGIN_BYTES) keep();
      },
      onFailed() {
        if (!current()) return;
        drop();
        enter({ kind: "failed", failure: "failed" });
      },
    };
  }

  async function start(inputId: string | null = null): Promise<void> {
    if (phase.kind !== "idle" && phase.kind !== "failed") return;
    const token = ++attempt;
    enter({ kind: "starting", inputId });
    let session: VoiceCaptureSession;
    try {
      session = await dependencies.backend.open(inputId, eventsFor(token));
    } catch (error: unknown) {
      if (token === attempt && currentKind() === "starting") {
        enter({ kind: "failed", failure: voiceCaptureFailureOf(error) });
      }
      return;
    }
    if (token !== attempt || currentKind() !== "starting") {
      session.cancel();
      return;
    }
    const startedAtMs = dependencies.now();
    capture = {
      session,
      startedAtMs,
      lastSoundAtMs: startedAtMs,
      ticker: dependencies.setInterval(() => tick(), VOICE_RECORDING_TICK_MS),
    };
    enter({ kind: "recording", elapsedMs: 0, input: session.input, silent: false });
  }

  function tick(): void {
    const active = capture;
    if (active === null || phase.kind !== "recording") return;
    const now = dependencies.now();
    const elapsedMs = Math.max(0, now - active.startedAtMs);
    if (elapsedMs >= QUICK_NOTE_RECORDING_MAX_DURATION_MS) {
      keep();
      return;
    }
    const silent = now - active.lastSoundAtMs >= VOICE_SILENCE_HINT_MS;
    enter({ kind: "recording", elapsedMs, input: active.session.input, silent });
  }

  return {
    get phase() {
      return phase;
    },
    start,
    async switchInput(inputId) {
      if (phase.kind === "starting" || phase.kind === "recording") {
        attempt += 1;
        drop();
        phase = { kind: "idle" };
      }
      await start(inputId);
    },
    finish() {
      if (phase.kind === "recording") keep();
    },
    cancel() {
      if (phase.kind === "starting") {
        attempt += 1;
        enter({ kind: "cancelled" });
      } else if (phase.kind === "recording") {
        drop();
        enter({ kind: "cancelled" });
      }
    },
  };
}
