import { readPreferredVoiceInput } from "$lib/quick-notes/voice-input-preference";
import { voiceRecorderFailureFrom } from "$lib/quick-notes/web-voice-capture";
import { DICTATION_SAMPLE_RATE, pcmFromSamples } from "./audio";
import { DictationError } from "./types";

/** The worklet that hands over microphone samples, bundled as a file of its own because the CSP allows no inline scripts. */
const CAPTURE_WORKLET_URL = new URL("../../../static/dictation-capture.js?no-inline", import.meta.url).href;
const CAPTURE_WORKLET_NAME = "ganbaru-dictation-capture";

/** What an open microphone delivers. */
export interface WebMicrophoneEvents {
  /** 16 kHz mono signed 16-bit little-endian audio. */
  onAudio(audio: Uint8Array): void;
  /** Loudness of the latest audio, between 0 and 1. */
  onLevel(level: number): void;
  /** The microphone stopped by itself. */
  onLost(): void;
}

function errorName(error: unknown): unknown {
  return typeof error === "object" && error !== null && "name" in error ? error.name : null;
}

async function openStream(inputId: string | null): Promise<MediaStream> {
  const devices = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  if (!devices?.getUserMedia) throw new DictationError("unavailable");
  const audio: MediaTrackConstraints = { echoCancellation: true, noiseSuppression: true, channelCount: 1 };
  if (inputId !== null) audio.deviceId = { exact: inputId };
  try {
    return await devices.getUserMedia({ audio, video: false });
  } catch (error: unknown) {
    // A remembered microphone that is gone falls back to the default one, as voice recordings do.
    if (inputId !== null && errorName(error) === "OverconstrainedError") return openStream(null);
    const failure = voiceRecorderFailureFrom(error);
    throw new DictationError(failure === "denied" || failure === "no_microphone" ? failure : "failed");
  }
}

function levelOf(samples: Float32Array): number {
  let sum = 0;
  for (const sample of samples) sum += sample * sample;
  return samples.length === 0 ? 0 : Math.min(1, Math.sqrt(sum / samples.length));
}

/**
 * Opens the microphone the user prefers and streams its audio until the returned function closes it.
 *
 * @throws DictationError When the webview gives no microphone or cannot process its audio.
 */
export async function openWebMicrophone(events: WebMicrophoneEvents): Promise<() => void> {
  const stream = await openStream(readPreferredVoiceInput());
  let context: AudioContext | null = null;
  let open = true;
  const close = () => {
    if (!open) return;
    open = false;
    for (const track of stream.getTracks()) track.stop();
    void context?.close();
  };
  try {
    context = new AudioContext({ sampleRate: DICTATION_SAMPLE_RATE });
    await context.audioWorklet.addModule(CAPTURE_WORKLET_URL);
    const capture = new AudioWorkletNode(context, CAPTURE_WORKLET_NAME, { numberOfInputs: 1, numberOfOutputs: 1 });
    capture.port.onmessage = ({ data }: MessageEvent<unknown>) => {
      if (!open || !(data instanceof Float32Array)) return;
      events.onLevel(levelOf(data));
      events.onAudio(pcmFromSamples(data));
    };
    context.createMediaStreamSource(stream).connect(capture);
    // Nodes run only on the way to the speakers. The worklet writes nothing there, so nothing is heard.
    capture.connect(context.destination);
    await context.resume();
  } catch (error: unknown) {
    close();
    throw new DictationError("unavailable", error instanceof Error ? error.message : "audio processing");
  }
  for (const track of stream.getAudioTracks()) {
    track.addEventListener("ended", () => {
      if (!open) return;
      close();
      events.onLost();
    });
  }
  return close;
}
