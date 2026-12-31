import { describe, expect, it } from "vitest";
import { DICTATION_MAX_PUSH_BYTES } from "./audio";
import { recordingAudio } from "./recording-audio";

function decoded(...channels: Float32Array[]) {
  return {
    length: channels[0]?.length ?? 0,
    numberOfChannels: channels.length,
    getChannelData: (channel: number) => channels[channel] ?? new Float32Array(),
  };
}

function samplesOf(audio: Uint8Array): number[] {
  const view = new DataView(audio.buffer, audio.byteOffset, audio.byteLength);
  return Array.from({ length: audio.length / 2 }, (_, index) => view.getInt16(index * 2, true));
}

describe("recordingAudio", () => {
  it("mixes the channels into one", () => {
    const [audio] = recordingAudio(decoded(new Float32Array([1, 0, -1]), new Float32Array([1, 1, 0])));
    expect(audio && samplesOf(audio)).toEqual([32_767, 16_384, -16_383]);
  });

  it("splits a long recording into messages the native side takes", () => {
    const length = DICTATION_MAX_PUSH_BYTES / 2 + 3;
    const parts = [...recordingAudio(decoded(new Float32Array(length)))];
    expect(parts.map((part) => part.length)).toEqual([DICTATION_MAX_PUSH_BYTES, 6]);
  });
});
