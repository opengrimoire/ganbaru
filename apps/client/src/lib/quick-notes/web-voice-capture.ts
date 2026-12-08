import type { QuickNoteRecordingFile } from "$lib/quick-notes/types";
import { QUICK_NOTE_RECORDING_MAX_BYTES } from "$lib/quick-notes/types";
import {
  VoiceCaptureFailure,
  type VoiceCaptureBackend,
  type VoiceCaptureEvents,
  type VoiceCaptureSession,
  type VoiceInput,
  type VoiceRecorderFailure,
} from "$lib/quick-notes/voice-recorder";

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
/** Chromium lists these aliases next to the real devices they point at. */
const ALIAS_DEVICE_IDS = new Set(["default", "communications"]);

/** Media recorder events the web capture listens to. */
export interface MediaRecorderEvents {
  onData(blob: Blob): void;
  onStop(): void;
  onError(): void;
}

/** The parts of a media recorder the web capture drives. */
export interface MediaRecorderHandle {
  start(timesliceMs: number): void;
  stop(): void;
}

/** Browser and native services, injectable for tests. */
export interface WebVoiceCaptureDependencies {
  /** Null when the webview offers no microphone capture. */
  getUserMedia: ((constraints: MediaStreamConstraints) => Promise<MediaStream>) | null;
  enumerateDevices: (() => Promise<MediaDeviceInfo[]>) | null;
  /** Null when the webview cannot record media. */
  isTypeSupported: ((mimeType: string) => boolean) | null;
  createRecorder(stream: MediaStream, options: MediaRecorderOptions, events: MediaRecorderEvents): MediaRecorderHandle;
  /** Reports the loudness of `stream` until the returned function stops it. */
  meterLevel(stream: MediaStream, onLevel: (level: number) => void): () => void;
  importRecording(bytes: Uint8Array): Promise<QuickNoteRecordingFile>;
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

/** Maps a media capture error to the reason the recorder shows. */
export function voiceRecorderFailureFrom(error: unknown): VoiceRecorderFailure {
  const name = errorName(error);
  if (name === "NotAllowedError" || name === "SecurityError") return "denied";
  if (name === "NotFoundError" || name === "OverconstrainedError") return "no_microphone";
  return "failed";
}

function errorName(error: unknown): unknown {
  return typeof error === "object" && error !== null && "name" in error ? error.name : null;
}

/** The microphones among `devices`, with the default first; Chromium's aliases mark the default instead of repeating it. */
export function webVoiceInputs(devices: readonly MediaDeviceInfo[]): VoiceInput[] {
  const inputs = devices.filter((device) => device.kind === "audioinput");
  const defaultGroup = inputs.find((device) => device.deviceId === "default")?.groupId ?? null;
  const real = inputs.filter((device) => device.deviceId !== "" && !ALIAS_DEVICE_IDS.has(device.deviceId));
  const listed = real.map((device, index) => ({
    id: device.deviceId,
    label: device.label,
    isDefault: defaultGroup === null ? index === 0 : device.groupId === defaultGroup,
  }));
  return listed.sort((left, right) => Number(right.isDefault) - Number(left.isDefault));
}

function constraints(inputId: string | null): MediaStreamConstraints {
  const audio: MediaTrackConstraints = { echoCancellation: true, noiseSuppression: true };
  if (inputId !== null) audio.deviceId = { exact: inputId };
  return { audio, video: false };
}

function release(stream: MediaStream): void {
  for (const track of stream.getTracks()) track.stop();
}

function streamInput(stream: MediaStream): VoiceInput | null {
  const track = stream.getAudioTracks?.()[0];
  if (track === undefined || track.label === "") return null;
  return { id: track.getSettings?.().deviceId ?? track.label, label: track.label, isDefault: false };
}

/** A capture through the webview's media recorder. */
export function createWebVoiceCaptureBackend(dependencies: WebVoiceCaptureDependencies): VoiceCaptureBackend {
  async function openStream(inputId: string | null): Promise<MediaStream> {
    const { getUserMedia } = dependencies;
    if (getUserMedia === null) throw new VoiceCaptureFailure("unavailable");
    try {
      return await getUserMedia(constraints(inputId));
    } catch (error: unknown) {
      // A remembered microphone that is gone falls back to the default one, as native capture does.
      if (inputId !== null && errorName(error) === "OverconstrainedError") return openStream(null);
      throw new VoiceCaptureFailure(voiceRecorderFailureFrom(error));
    }
  }

  return {
    async listInputs() {
      if (dependencies.enumerateDevices === null) return [];
      return webVoiceInputs(await dependencies.enumerateDevices());
    },
    async open(inputId, events) {
      const { isTypeSupported } = dependencies;
      if (isTypeSupported === null) throw new VoiceCaptureFailure("unavailable");
      const stream = await openStream(inputId);
      try {
        return startRecording(stream, isTypeSupported, events);
      } catch (error: unknown) {
        release(stream);
        throw error instanceof VoiceCaptureFailure ? error : new VoiceCaptureFailure("unavailable");
      }
    },
  };

  function startRecording(
    stream: MediaStream,
    isTypeSupported: (mimeType: string) => boolean,
    events: VoiceCaptureEvents,
  ): VoiceCaptureSession {
    const mimeType = chooseVoiceRecordingMimeType(isTypeSupported);
    const options: MediaRecorderOptions = { audioBitsPerSecond: VOICE_RECORDING_BITS_PER_SECOND };
    if (mimeType !== null) options.mimeType = mimeType;
    const chunks: Blob[] = [];
    let bytes = 0;
    let stopped: (() => void) | null = null;
    let ended = false;
    let stopMeter: () => void = () => undefined;
    const end = () => {
      if (ended) return;
      ended = true;
      stopMeter();
      release(stream);
    };
    const recorder = dependencies.createRecorder(stream, options, {
      onData(blob) {
        if (ended || blob.size === 0) return;
        chunks.push(blob);
        bytes += blob.size;
        events.onBytes(bytes);
      },
      onStop() {
        end();
        stopped?.();
      },
      onError() {
        if (ended) return;
        end();
        events.onFailed();
      },
    });
    recorder.start(VOICE_RECORDING_TIMESLICE_MS);
    stopMeter = dependencies.meterLevel(stream, (level) => events.onLevel(level));

    function stopRecorder(): Promise<void> {
      return new Promise<void>((resolve) => {
        stopped = resolve;
        try {
          recorder.stop();
        } catch {
          end();
          resolve();
        }
      });
    }

    return {
      input: streamInput(stream),
      async finish() {
        if (!ended) await stopRecorder();
        const blob = new Blob(chunks);
        if (blob.size === 0) throw new VoiceCaptureFailure("empty");
        if (blob.size > QUICK_NOTE_RECORDING_MAX_BYTES) throw new VoiceCaptureFailure("too_large");
        try {
          return await dependencies.importRecording(new Uint8Array(await blob.arrayBuffer()));
        } catch (error: unknown) {
          const code = typeof error === "object" && error !== null && "code" in error ? error.code : null;
          throw new VoiceCaptureFailure(code === "too_large" ? "too_large" : "failed");
        }
      },
      cancel() {
        chunks.length = 0;
        if (ended) return;
        try {
          recorder.stop();
        } catch {
          end();
        }
      },
    };
  }
}

/** Wires a browser `MediaRecorder` to the web capture's events. */
export function createBrowserMediaRecorder(
  stream: MediaStream,
  options: MediaRecorderOptions,
  events: MediaRecorderEvents,
): MediaRecorderHandle {
  const recorder = new MediaRecorder(stream, options);
  recorder.addEventListener("dataavailable", (event) => events.onData(event.data));
  recorder.addEventListener("stop", () => events.onStop());
  recorder.addEventListener("error", () => events.onError());
  return recorder;
}

/** Follows the loudness of a stream with an analyser on each animation frame. */
export function meterBrowserStreamLevel(stream: MediaStream, onLevel: (level: number) => void): () => void {
  if (typeof AudioContext === "undefined") return () => undefined;
  let context: AudioContext;
  try {
    context = new AudioContext();
  } catch {
    return () => undefined;
  }
  const analyser = context.createAnalyser();
  analyser.fftSize = 512;
  const samples = new Uint8Array(analyser.fftSize);
  let source: MediaStreamAudioSourceNode;
  try {
    source = context.createMediaStreamSource(stream);
    source.connect(analyser);
  } catch {
    void context.close();
    return () => undefined;
  }
  let frame = 0;
  const measure = () => {
    analyser.getByteTimeDomainData(samples);
    let sum = 0;
    for (const sample of samples) {
      const centered = (sample - 128) / 128;
      sum += centered * centered;
    }
    onLevel(Math.sqrt(sum / samples.length));
    frame = requestAnimationFrame(measure);
  };
  frame = requestAnimationFrame(measure);
  return () => {
    cancelAnimationFrame(frame);
    source.disconnect();
    void context.close();
  };
}

/** The browser services of the current webview, with null where it cannot record. */
export function browserVoiceCaptureSupport(): Pick<
  WebVoiceCaptureDependencies,
  "getUserMedia" | "enumerateDevices" | "isTypeSupported"
> {
  const mediaDevices = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  const getUserMedia = mediaDevices?.getUserMedia
    ? (constraints: MediaStreamConstraints) => mediaDevices.getUserMedia(constraints)
    : null;
  const enumerateDevices = mediaDevices?.enumerateDevices ? () => mediaDevices.enumerateDevices() : null;
  const isTypeSupported = typeof MediaRecorder === "undefined"
    ? null
    : (mimeType: string) => MediaRecorder.isTypeSupported(mimeType);
  return { getUserMedia, enumerateDevices, isTypeSupported };
}
