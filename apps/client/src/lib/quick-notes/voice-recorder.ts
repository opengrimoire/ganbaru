import type { QuickNoteRecording, QuickNoteRecordingFile } from "$lib/quick-notes/types";
import {
  QUICK_NOTE_RECORDING_MAX_BYTES,
  QUICK_NOTE_RECORDING_MAX_DURATION_MS,
} from "$lib/quick-notes/types";

/** Recorder formats in order of preference; the native side accepts each of their containers. */
export const VOICE_RECORDING_MIME_TYPES = Object.freeze([
  "audio/webm;codecs=opus",
  "audio/ogg;codecs=opus",
  "audio/webm",
  "audio/mp4",
] as const);
/** Speech stays clear at this rate, and the longest recording stays far below the size limit. */
export const VOICE_RECORDING_BITS_PER_SECOND = 64_000;
/** How often the recorder hands over audio, which bounds the audio a crash loses and paces the size check. */
export const VOICE_RECORDING_TIMESLICE_MS = 1_000;
/** How often the elapsed time refreshes while recording. */
export const VOICE_RECORDING_TICK_MS = 200;
/** Room left below the size limit for the audio still in the recorder when it stops. */
export const VOICE_RECORDING_SIZE_MARGIN_BYTES = 512 * 1024;

/** Why a recording did not reach the note. */
export type VoiceRecorderFailure =
  /** The webview cannot record audio. */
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

/** The phases of one recorder; each phase holds what only that phase needs. */
export type VoiceRecorderPhase =
  | { kind: "idle" }
  | { kind: "starting" }
  | { kind: "recording"; elapsedMs: number; stream: MediaStream }
  | { kind: "saving"; durationMs: number }
  | { kind: "saved"; recording: QuickNoteRecording }
  | { kind: "cancelled" }
  | { kind: "failed"; failure: VoiceRecorderFailure };

/** Recorder events the controller listens to. */
export interface VoiceRecorderEvents {
  onData(blob: Blob): void;
  onStop(): void;
  onError(): void;
}

/** The parts of a media recorder the controller drives. */
export interface VoiceRecorderHandle {
  start(timesliceMs: number): void;
  stop(): void;
}

/** Browser and native services, injectable for tests. */
export interface VoiceRecorderDependencies {
  /** Null when the webview offers no microphone capture. */
  getUserMedia: ((constraints: MediaStreamConstraints) => Promise<MediaStream>) | null;
  /** Null when the webview cannot record media. */
  isTypeSupported: ((mimeType: string) => boolean) | null;
  createRecorder(stream: MediaStream, options: MediaRecorderOptions, events: VoiceRecorderEvents): VoiceRecorderHandle;
  importRecording(bytes: Uint8Array): Promise<QuickNoteRecordingFile>;
  now(): number;
  setInterval(callback: () => void, delayMs: number): ReturnType<typeof setInterval>;
  clearInterval(handle: ReturnType<typeof setInterval>): void;
}

/** One recorder: start once, then finish to keep the audio or cancel to drop it. */
export interface VoiceRecorder {
  readonly phase: VoiceRecorderPhase;
  /** Asks for the microphone and starts recording. */
  start(): Promise<void>;
  /** Stops recording and stores the audio. */
  finish(): void;
  /** Stops recording, or stops waiting for the microphone, and drops the audio. */
  cancel(): void;
}

/** The first recorder format the webview supports, or null to let the recorder choose. */
export function chooseVoiceRecordingMimeType(isTypeSupported: (mimeType: string) => boolean): string | null {
  return VOICE_RECORDING_MIME_TYPES.find((mimeType) => {
    try {
      return isTypeSupported(mimeType);
    } catch {
      return false;
    }
  }) ?? null;
}

/** Maps a capture failure to the reason the recorder shows. */
export function voiceRecorderFailureFrom(error: unknown): VoiceRecorderFailure {
  const name = typeof error === "object" && error !== null && "name" in error ? error.name : null;
  if (name === "NotAllowedError" || name === "SecurityError") return "denied";
  if (name === "NotFoundError" || name === "OverconstrainedError") return "no_microphone";
  return "failed";
}

/** Length of a recording from its start and stop times, within the limits a note accepts. */
export function voiceRecordingDurationMs(startedAtMs: number, stoppedAtMs: number): number {
  const elapsed = Math.round(stoppedAtMs - startedAtMs);
  return Math.min(QUICK_NOTE_RECORDING_MAX_DURATION_MS, Math.max(1, Number.isFinite(elapsed) ? elapsed : 1));
}

interface ActiveCapture {
  stream: MediaStream;
  recorder: VoiceRecorderHandle;
  chunks: Blob[];
  bytes: number;
  startedAtMs: number;
  /** What happens to the audio once the recorder stops. */
  outcome: "keep" | "drop" | null;
  stoppedAtMs: number | null;
  ticker: ReturnType<typeof setInterval>;
}

/**
 * Creates a recorder that reports each phase to `onPhase`. Recording stops by itself at the length and size limits
 * a note accepts.
 */
export function createVoiceRecorder(
  dependencies: VoiceRecorderDependencies,
  onPhase: (phase: VoiceRecorderPhase) => void,
): VoiceRecorder {
  let phase: VoiceRecorderPhase = { kind: "idle" };
  let capture: ActiveCapture | null = null;

  /** The current phase kind, read through a call so checks after an await see changes made meanwhile. */
  function currentKind(): VoiceRecorderPhase["kind"] {
    return phase.kind;
  }

  function enter(next: VoiceRecorderPhase): void {
    phase = next;
    onPhase(next);
  }

  function release(active: ActiveCapture): void {
    dependencies.clearInterval(active.ticker);
    for (const track of active.stream.getTracks()) track.stop();
  }

  function stop(outcome: "keep" | "drop"): void {
    const active = capture;
    if (active === null || active.outcome !== null) return;
    active.outcome = outcome;
    active.stoppedAtMs = dependencies.now();
    dependencies.clearInterval(active.ticker);
    try {
      active.recorder.stop();
    } catch {
      settle(active);
    }
  }

  async function save(active: ActiveCapture, durationMs: number): Promise<void> {
    enter({ kind: "saving", durationMs });
    const blob = new Blob(active.chunks);
    if (blob.size === 0) {
      enter({ kind: "failed", failure: "empty" });
      return;
    }
    if (blob.size > QUICK_NOTE_RECORDING_MAX_BYTES) {
      enter({ kind: "failed", failure: "too_large" });
      return;
    }
    try {
      const file = await dependencies.importRecording(new Uint8Array(await blob.arrayBuffer()));
      enter({ kind: "saved", recording: { ...file, durationMs } });
    } catch (error: unknown) {
      const code = typeof error === "object" && error !== null && "code" in error ? error.code : null;
      enter({ kind: "failed", failure: code === "too_large" ? "too_large" : "failed" });
    }
  }

  function settle(active: ActiveCapture): void {
    if (capture !== active) return;
    capture = null;
    release(active);
    if (active.outcome === "drop") {
      enter({ kind: "cancelled" });
      return;
    }
    const stoppedAtMs = active.stoppedAtMs ?? dependencies.now();
    void save(active, voiceRecordingDurationMs(active.startedAtMs, stoppedAtMs));
  }

  function fail(active: ActiveCapture): void {
    if (capture !== active) return;
    capture = null;
    release(active);
    enter({ kind: "failed", failure: "failed" });
  }

  async function start(): Promise<void> {
    if (phase.kind !== "idle") return;
    const { getUserMedia, isTypeSupported } = dependencies;
    if (getUserMedia === null || isTypeSupported === null) {
      enter({ kind: "failed", failure: "unavailable" });
      return;
    }
    enter({ kind: "starting" });
    let stream: MediaStream;
    try {
      stream = await getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true }, video: false });
    } catch (error: unknown) {
      if (currentKind() === "starting") enter({ kind: "failed", failure: voiceRecorderFailureFrom(error) });
      return;
    }
    if (currentKind() !== "starting") {
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    const mimeType = chooseVoiceRecordingMimeType(isTypeSupported);
    const options: MediaRecorderOptions = { audioBitsPerSecond: VOICE_RECORDING_BITS_PER_SECOND };
    if (mimeType !== null) options.mimeType = mimeType;
    let active: ActiveCapture | null = null;
    const events: VoiceRecorderEvents = {
      onData(blob) {
        if (active === null || capture !== active || blob.size === 0) return;
        active.chunks.push(blob);
        active.bytes += blob.size;
        if (active.bytes >= QUICK_NOTE_RECORDING_MAX_BYTES - VOICE_RECORDING_SIZE_MARGIN_BYTES) stop("keep");
      },
      onStop() {
        if (active !== null) settle(active);
      },
      onError() {
        if (active !== null) fail(active);
      },
    };
    try {
      const recorder = dependencies.createRecorder(stream, options, events);
      const startedAtMs = dependencies.now();
      active = {
        stream,
        recorder,
        chunks: [],
        bytes: 0,
        startedAtMs,
        outcome: null,
        stoppedAtMs: null,
        ticker: dependencies.setInterval(() => tick(), VOICE_RECORDING_TICK_MS),
      };
      capture = active;
      recorder.start(VOICE_RECORDING_TIMESLICE_MS);
      enter({ kind: "recording", elapsedMs: 0, stream });
    } catch {
      if (active !== null) {
        fail(active);
      } else {
        for (const track of stream.getTracks()) track.stop();
        enter({ kind: "failed", failure: "unavailable" });
      }
    }
  }

  function tick(): void {
    const active = capture;
    if (active === null || active.outcome !== null || phase.kind !== "recording") return;
    const elapsedMs = Math.max(0, dependencies.now() - active.startedAtMs);
    if (elapsedMs >= QUICK_NOTE_RECORDING_MAX_DURATION_MS) {
      stop("keep");
      return;
    }
    enter({ kind: "recording", elapsedMs, stream: active.stream });
  }

  return {
    get phase() {
      return phase;
    },
    start,
    finish() {
      if (phase.kind === "recording") stop("keep");
    },
    cancel() {
      if (phase.kind === "starting") {
        enter({ kind: "cancelled" });
      } else if (phase.kind === "recording") {
        stop("drop");
      }
    },
  };
}

/** Wires a browser `MediaRecorder` to the controller's events. */
export function createBrowserVoiceRecorder(
  stream: MediaStream,
  options: MediaRecorderOptions,
  events: VoiceRecorderEvents,
): VoiceRecorderHandle {
  const recorder = new MediaRecorder(stream, options);
  recorder.addEventListener("dataavailable", (event) => events.onData(event.data));
  recorder.addEventListener("stop", () => events.onStop());
  recorder.addEventListener("error", () => events.onError());
  return recorder;
}

/** The browser services of the current webview, with null where it cannot record. */
export function browserVoiceRecorderSupport(): Pick<VoiceRecorderDependencies, "getUserMedia" | "isTypeSupported"> {
  const mediaDevices = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  const getUserMedia = mediaDevices?.getUserMedia
    ? (constraints: MediaStreamConstraints) => mediaDevices.getUserMedia(constraints)
    : null;
  const isTypeSupported = typeof MediaRecorder === "undefined"
    ? null
    : (mimeType: string) => MediaRecorder.isTypeSupported(mimeType);
  return { getUserMedia, isTypeSupported };
}
