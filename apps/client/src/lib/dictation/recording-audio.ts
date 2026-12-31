import { DICTATION_MAX_PUSH_BYTES, DICTATION_SAMPLE_RATE, pcmFromSamples } from "./audio";

/** Decoded audio at the sample rate of the recognizer, with one array of samples for each channel. */
export interface DecodedRecording {
  readonly length: number;
  readonly numberOfChannels: number;
  getChannelData(channel: number): Float32Array;
}

/** Decodes a recorded file with the webview, at the sample rate of the recognizer. */
export function decodeRecording(bytes: ArrayBuffer): Promise<DecodedRecording> {
  return new OfflineAudioContext(1, 1, DICTATION_SAMPLE_RATE).decodeAudioData(bytes);
}

/** The recording as mono 16-bit audio, converted one message at a time because a long one takes much memory. */
export function* recordingAudio(recording: DecodedRecording): Generator<Uint8Array> {
  const channels = Array.from({ length: recording.numberOfChannels }, (_, channel) => recording.getChannelData(channel));
  const step = DICTATION_MAX_PUSH_BYTES / 2;
  for (let from = 0; from < recording.length; from += step) {
    const mixed = new Float32Array(Math.min(step, recording.length - from));
    for (const samples of channels) {
      for (let index = 0; index < mixed.length; index += 1) mixed[index] += (samples[from + index] ?? 0) / channels.length;
    }
    yield pcmFromSamples(mixed);
  }
}
